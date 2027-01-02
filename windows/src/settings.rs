//! Settings (Ctrl+,): a page over the whole window, as in Windows apps (`settings_ui.rs`).
//! Linux keeps its AdwPreferencesDialog (dialogs/preferences.rs) with the same options.
//!
//! Podešavanja aplikacije (tema, single click, adresa daemona, folder, globalni limiti)
//! se odmah snimaju u config.json i odmah primenjuju. Podešavanja daemona (DHT / PEX,
//! red čekanja, alternativni limiti, enkripcija, port, peer limiti) stižu async
//! (session-get); dok ne stignu kartice su neaktivne, a bez veze to piše na vrhu strane.
//! Svaka izmena šalje SAMO svoje polje (session-set); polja za unos čekaju 500 ms.

use crate::fluent::{Fluent, fluent, glyph, icon, s};
use crate::rpc;
use crate::settings_ui::{Card, ItemList, ListChange, NavItem, Pager, Picture, Section, button, choice, info_bar, pictures, switch};
use crate::widgets::{status_line, text_input};
use crate::{AppView, icons};
use gpui_kit::component::{
    Disableable as _, WindowExt as _,
    button::{Button, ButtonVariants as _},
    input::{InputEvent, InputState},
    notification::Notification,
};
use gpui_kit::*;
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;
use torrenter_core::config::{self, AppConfig};
use torrenter_core::format_size;
use torrenter_core::health::Dot;
use torrenter_core::layout::SidebarLayout;
use torrenter_core::play;
use torrenter_core::sites::Site;
use torrenter_core::speed_limit;
use torrenter_core::transmission::SessionSettings;
use torrenter_core::why::SeedGoal;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Page {
    General,
    Appearance,
    Downloads,
    Speed,
    Peers,
    Network,
    Transmission,
    Shortcuts,
    About,
}

/// The navigation, in the order of `PAGES`
const PAGES: [Page; 9] = [
    Page::General,
    Page::Appearance,
    Page::Downloads,
    Page::Speed,
    Page::Peers,
    Page::Network,
    Page::Transmission,
    Page::Shortcuts,
    Page::About,
];
const NAV: &[NavItem] = &[
    NavItem { icon: icon::SETTINGS, label: "General", separated: false },
    NavItem { icon: icon::COLOR, label: "Appearance", separated: false },
    NavItem { icon: icon::DOWNLOAD, label: "Downloads", separated: false },
    NavItem { icon: icon::SPEED_HIGH, label: "Speed", separated: false },
    NavItem { icon: icon::PEOPLE, label: "Peers", separated: false },
    NavItem { icon: icon::GLOBE, label: "Network", separated: false },
    NavItem { icon: icon::SERVER, label: "Transmission", separated: false },
    NavItem { icon: icon::KEYBOARD, label: "Keyboard shortcuts", separated: true },
    NavItem { icon: icon::INFO, label: "About", separated: false },
];

const THEMES: [(&str, Picture, &str); 3] =
    [("auto", Picture::System, "System"), ("light", Picture::Light, "Light"), ("dark", Picture::Dark, "Dark")];
const LAYOUTS: [(SidebarLayout, Picture, &str); 2] = [
    (SidebarLayout::Classic, Picture::SidebarGroups, "Classic"),
    (SidebarLayout::Tabs, Picture::SidebarTabs, "Tabs"),
];
/// Linux: Prefer / Require / Tolerate (ComboRow)
const ENCRYPTION: [(&str, &str); 3] = [("preferred", "Prefer"), ("required", "Require"), ("tolerated", "Tolerate")];
const DEBOUNCE: Duration = Duration::from_millis(500);

/// Polja za unos
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Field {
    Url,
    Download,
    Upload,
    AltDown,
    AltUp,
    QueueSize,
    Port,
    PeersTorrent,
    PeersGlobal,
}

impl Field {
    /// Dozvoljen opseg brojeva (`None` = tekst)
    fn range(self) -> Option<(u32, u32)> {
        match self {
            Field::Url => None,
            Field::Port => Some((1, 65535)),
            Field::Download | Field::Upload | Field::AltDown | Field::AltUp => Some((1, 999_999)),
            Field::QueueSize | Field::PeersTorrent | Field::PeersGlobal => Some((1, 99_999)),
        }
    }

    /// Polje daemona: neaktivno dok ne stignu podešavanja
    fn from_daemon(self) -> bool {
        !matches!(self, Field::Url | Field::Download | Field::Upload)
    }
}

enum Daemon {
    Loading,
    Loaded(SessionSettings),
    Unavailable,
}

#[derive(PartialEq)]
enum Test {
    Idle,
    Testing,
    Ok,
    Failed,
}

pub struct SettingsView {
    app: WeakEntity<AppView>,
    pager: Pager,
    cfg: AppConfig,
    inputs: Vec<(Field, Entity<InputState>)>,
    /// Adresa novog torrent sajta; `true` = nije ispravna
    site: Entity<InputState>,
    site_error: bool,
    /// Debounce: izmena koja u polju čeka da se primeni
    generations: HashMap<Field, u64>,
    last_change: u64,
    daemon: Daemon,
    free_space: Option<i64>,
    test: Test,
    _subscriptions: Vec<Subscription>,
}

impl SettingsView {
    pub fn new(app: WeakEntity<AppView>, page: Page, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let cfg = AppConfig::load().unwrap_or_default();
        let initial = |field: Field| match field {
            Field::Url => cfg.transmission_url.clone(),
            Field::Download => cfg.max_download_speed.to_string(),
            Field::Upload => cfg.max_upload_speed.to_string(),
            // Daemon: popunjava se kad stignu podešavanja
            _ => String::new(),
        };
        let fields = [
            Field::Url,
            Field::Download,
            Field::Upload,
            Field::AltDown,
            Field::AltUp,
            Field::QueueSize,
            Field::Port,
            Field::PeersTorrent,
            Field::PeersGlobal,
        ];
        let mut inputs = Vec::new();
        let mut subscriptions = Vec::new();
        for field in fields {
            let placeholder = if field == Field::Url { config::default_transmission_url() } else { String::new() };
            let value = initial(field);
            let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder).default_value(value));
            subscriptions.push(cx.subscribe_in(&input, window, move |this, _, e: &InputEvent, window, cx| {
                if matches!(e, InputEvent::Change) {
                    this.schedule(field, window, cx);
                }
            }));
            inputs.push((field, input));
        }
        let site = cx.new(|cx| InputState::new(window, cx).placeholder("example.org"));
        subscriptions.push(cx.subscribe_in(&site, window, |this, _, e: &InputEvent, window, cx| match e {
            InputEvent::PressEnter { .. } => this.add_site(window, cx),
            InputEvent::Change => {
                this.site_error = false;
                cx.notify();
            }
            _ => {}
        }));
        let (pager, subscription) = Pager::new(page as usize, window, cx);
        subscriptions.push(subscription);
        let mut this = Self {
            app,
            pager,
            cfg,
            inputs,
            site,
            site_error: false,
            generations: HashMap::new(),
            last_change: 0,
            daemon: Daemon::Loading,
            free_space: None,
            test: Test::Idle,
            _subscriptions: subscriptions,
        };
        this.load_daemon(window, cx);
        this.load_free_space(cx);
        this.page_shown(cx);
        this
    }

    fn page(&self) -> Page {
        PAGES[self.pager.page]
    }

    pub fn show_page(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        self.show(page as usize, window, cx);
    }

    fn show(&mut self, page: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.pager.show(page, window, cx) {
            self.page_shown(cx);
        }
        cx.notify();
    }

    /// Esc: `true` when it was used to clear the search
    pub fn clear_search(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        cx.notify();
        self.pager.clear_search(window, cx)
    }

    /// Port se proverava tek kad se strana prikaže (pita spoljni server)
    fn page_shown(&self, cx: &mut Context<Self>) {
        if self.page() == Page::Network {
            let app = self.app.clone();
            cx.defer(move |cx| {
                let _ = app.update(cx, |app, cx| app.check_port_if_old(cx));
            });
        }
    }

    fn input(&self, field: Field) -> &Entity<InputState> {
        &self.inputs.iter().find(|(f, _)| *f == field).expect("field").1
    }

    /// Kornjača najviše koliko i obični limit
    fn turtle_cap(&self, field: Field) -> Option<u32> {
        let (down, up) = speed_limit::turtle_cap(&self.cfg);
        match field {
            Field::AltDown => down,
            Field::AltUp => up,
            _ => None,
        }
    }

    fn range(&self, field: Field) -> Option<(u32, u32)> {
        let (min, max) = field.range()?;
        Some((min, self.turtle_cap(field).map_or(max, |cap| cap.min(max))))
    }

    /// Ispravan broj iz polja (u opsegu)
    fn number(&self, field: Field, cx: &App) -> Option<u32> {
        let (min, max) = self.range(field)?;
        self.input(field).read(cx).value().trim().parse::<u32>().ok().filter(|v| (min..=max).contains(v))
    }

    fn invalid(&self, field: Field, cx: &App) -> bool {
        field.range().is_some() && !self.input(field).read(cx).value().trim().is_empty() && self.number(field, cx).is_none()
    }

    // ── Učitavanje ──────────────────────────────────────────────────────────

    fn load_daemon(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.daemon = Daemon::Loading;
        cx.spawn_in(window, async move |this, cx| {
            let result = rpc::call(|mut c| async move {
                let r = match tokio::time::timeout(Duration::from_secs(5), c.get_session_settings()).await {
                    Ok(r) => r,
                    Err(_) => Err(anyhow::anyhow!("Transmission did not respond within 5 s")),
                };
                (c, r)
            })
            .await;
            let _ = this.update_in(cx, |this, window, cx| {
                match result {
                    Ok(s) => {
                        for (field, value) in [
                            (Field::AltDown, s.alt_speed_down),
                            (Field::AltUp, s.alt_speed_up),
                            (Field::QueueSize, s.download_queue_size),
                            (Field::Port, s.peer_port as u32),
                            (Field::PeersTorrent, s.peer_limit_per_torrent),
                            (Field::PeersGlobal, s.peer_limit_global),
                        ] {
                            // set_value ne šalje InputEvent::Change → ništa se ne vraća daemonu
                            this.input(field).update(cx, |input, cx| input.set_value(value.to_string(), window, cx));
                        }
                        this.daemon = Daemon::Loaded(s);
                    }
                    Err(e) => {
                        eprintln!("⚠️ Settings: daemon settings unavailable: {}", e);
                        this.daemon = Daemon::Unavailable;
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn load_free_space(&mut self, cx: &mut Context<Self>) {
        let dir = self.cfg.download_dir.to_string_lossy().to_string();
        self.free_space = None;
        cx.spawn(async move |this, cx| {
            let space = rpc::call(move |mut c| async move {
                let r = c.free_space(&dir).await;
                (c, r)
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                this.free_space = space.ok().filter(|s| *s > 0);
                cx.notify();
            });
        })
        .detach();
    }

    // ── Snimanje ────────────────────────────────────────────────────────────

    /// Izmena config.json: učitaj sveže (sort, veličina prozora …), promeni, snimi
    fn save(&mut self, change: impl Fn(&mut AppConfig)) {
        let mut fresh = AppConfig::load().unwrap_or_else(|_| self.cfg.clone());
        change(&mut fresh);
        change(&mut self.cfg);
        if let Err(e) = fresh.save() {
            eprintln!("❌ Failed to save config: {}", e);
        }
    }

    /// session-set sa jednim poljem; greška kao obaveštenje
    fn session_set(&mut self, what: &'static str, args: serde_json::Value, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            let result = rpc::call(move |mut c| async move {
                let r = c.session_set(args).await;
                (c, r)
            })
            .await;
            let _ = this.update_in(cx, |this, window, cx| {
                if let Err(e) = result {
                    eprintln!("❌ {}: {}", what, e);
                    crate::widgets::notify(Notification::error(format!("{}: {}", what, e)), true, window, cx);
                }
                // Statusna traka (kornjača, tooltip) dobija nove vrednosti
                this.refresh_app(cx);
            });
        })
        .detach();
    }

    fn check_port_soon(&self, cx: &mut App) {
        let _ = self.app.update(cx, |app, cx| app.check_port_soon(cx));
    }

    fn refresh_app(&self, cx: &mut App) {
        let _ = self.app.update(cx, |app, _| app.refresh());
    }

    /// Izmena lokalne kopije podešavanja daemona (da prekidač odmah pokaže novo stanje)
    fn with_daemon(&mut self, change: impl FnOnce(&mut SessionSettings)) {
        if let Daemon::Loaded(s) = &mut self.daemon {
            change(s);
        }
    }

    fn schedule(&mut self, field: Field, window: &mut Window, cx: &mut Context<Self>) {
        self.last_change += 1;
        let generation = self.last_change;
        self.generations.insert(field, generation);
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(DEBOUNCE).await;
            let _ = this.update_in(cx, |this, window, cx| {
                if this.generations.get(&field) == Some(&generation) {
                    this.generations.remove(&field);
                    this.apply_field(field, window, cx);
                }
            });
        })
        .detach();
    }

    /// Closing: what was typed just now still counts
    pub fn flush(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Novi limit može da zakaže i kornjačin
        while !self.generations.is_empty() {
            for field in std::mem::take(&mut self.generations).into_keys() {
                self.apply_field(field, window, cx);
            }
        }
    }

    fn apply_field(&mut self, field: Field, window: &mut Window, cx: &mut Context<Self>) {
        if field == Field::Url {
            let url = self.input(Field::Url).read(cx).value().trim().to_string();
            if url.is_empty() || url == self.cfg.transmission_url {
                return;
            }
            self.save(|c| c.transmission_url = url.clone());
            config::set_transmission_url(&url);
            self.test = Test::Idle;
            self.refresh_app(cx);
            // Drugi daemon → njegova podešavanja
            self.load_daemon(window, cx);
            self.load_free_space(cx);
            return;
        }
        let Some(value) = self.number(field, cx) else { return };
        if field.from_daemon() && !matches!(self.daemon, Daemon::Loaded(_)) {
            return;
        }
        match field {
            Field::Download => {
                self.save(|c| c.max_download_speed = value);
                self.apply_speed_limits(window, cx);
            }
            Field::Upload => {
                self.save(|c| c.max_upload_speed = value);
                self.apply_speed_limits(window, cx);
            }
            Field::AltDown => {
                self.with_daemon(|s| s.alt_speed_down = value);
                self.session_set("Turtle limits", serde_json::json!({ "alt-speed-down": value }), window, cx);
            }
            Field::AltUp => {
                self.with_daemon(|s| s.alt_speed_up = value);
                self.session_set("Turtle limits", serde_json::json!({ "alt-speed-up": value }), window, cx);
            }
            Field::QueueSize => {
                self.with_daemon(|s| s.download_queue_size = value);
                self.session_set("Maximum active downloads", serde_json::json!({ "download-queue-size": value }), window, cx);
            }
            Field::Port => {
                self.with_daemon(|s| s.peer_port = value as u16);
                // Samo port — Random Port ostaje kakav jeste
                self.session_set("Peer port", serde_json::json!({ "peer-port": value }), window, cx);
                self.check_port_soon(cx);
            }
            Field::PeersTorrent => {
                self.with_daemon(|s| s.peer_limit_per_torrent = value);
                self.session_set("Maximum peers per torrent", serde_json::json!({ "peer-limit-per-torrent": value }), window, cx);
            }
            Field::PeersGlobal => {
                self.with_daemon(|s| s.peer_limit_global = value);
                self.session_set("Maximum peers overall", serde_json::json!({ "peer-limit-global": value }), window, cx);
            }
            Field::Url => {}
        }
    }

    /// Globalni limiti iz config-a → daemon (Linux: apply_speed_limits_to_transmission)
    fn apply_speed_limits(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Broj kornjače koji je do sada bio prevelik možda je tek sad ispravan
        if let Daemon::Loaded(s) = &self.daemon {
            for (field, sent) in [(Field::AltDown, s.alt_speed_down), (Field::AltUp, s.alt_speed_up)] {
                if self.number(field, cx).is_some_and(|value| value != sent) {
                    self.schedule(field, window, cx);
                }
            }
        }
        let dl = if self.cfg.download_speed_enabled { self.cfg.max_download_speed } else { 0 };
        let ul = if self.cfg.upload_speed_enabled { self.cfg.max_upload_speed } else { 0 };
        cx.spawn_in(window, async move |this, cx| {
            let result = rpc::call(move |mut c| async move {
                let r = c.set_speed_limits(dl, ul).await;
                (c, r)
            })
            .await;
            let _ = this.update_in(cx, |this, window, cx| {
                if let Err(e) = result {
                    eprintln!("❌ Speed limits: {}", e);
                    crate::widgets::notify(Notification::error(format!("Speed limits: {}", e)), true, window, cx);
                }
                this.refresh_app(cx);
            });
        })
        .detach();
    }

    fn test_connection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.test == Test::Testing {
            return;
        }
        self.test = Test::Testing;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let ok = rpc::call(|mut c| async move {
                let r = match tokio::time::timeout(Duration::from_secs(5), c.test_connection()).await {
                    Ok(r) => r,
                    Err(_) => Ok(false),
                };
                (c, r)
            })
            .await
            .unwrap_or(false);
            let _ = this.update(cx, |this, cx| {
                this.test = if ok { Test::Ok } else { Test::Failed };
                cx.notify();
            });
        })
        .detach();
    }

    fn pick_download_dir(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let start = self.cfg.download_dir.clone();
        cx.spawn_in(window, async move |this, cx| {
            let picked = cx
                .background_spawn(async move {
                    let mut dialog = rfd::FileDialog::new().set_title("Select Download Directory");
                    if start.is_dir() {
                        dialog = dialog.set_directory(start);
                    }
                    dialog.pick_folder()
                })
                .await;
            let Some(path) = picked else { return };
            let _ = this.update_in(cx, |this, window, cx| {
                let dir = path.to_string_lossy().to_string();
                this.save(|c| c.download_dir = PathBuf::from(&dir));
                this.load_free_space(cx);
                this.session_set("Download directory", serde_json::json!({ "download-dir": dir }), window, cx);
            });
        })
        .detach();
    }
}

impl Render for SettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let f = fluent(cx).clone();
        let note = self.daemon_note(self.page(), &f, cx);
        let pager = self.pager.clone();
        pager.render(NAV, None, note, &f, window, cx, |ix, window, cx| self.sections(PAGES[ix], &f, window, cx), Self::show)
    }
}

// ── Pages ────────────────────────────────────────────────────────────────────

impl SettingsView {
    fn sections(&mut self, page: Page, f: &Fluent, window: &mut Window, cx: &mut Context<Self>) -> Vec<Section> {
        match page {
            Page::General => self.general_page(f, window, cx),
            Page::Appearance => self.appearance_page(f, cx),
            Page::Downloads => self.downloads_page(f, window, cx),
            Page::Speed => self.speed_page(f, window, cx),
            Page::Peers => self.peers_page(f, window, cx),
            Page::Network => self.network_page(f, window, cx),
            Page::Transmission => self.transmission_page(f, window, cx),
            Page::Shortcuts => crate::shortcuts::sections(),
            Page::About => crate::about::sections(f),
        }
    }

    /// Above the cards of Transmission's own settings while they cannot be changed
    fn daemon_note(&self, page: Page, f: &Fluent, cx: &mut Context<Self>) -> Option<AnyElement> {
        let own = matches!(page, Page::Downloads | Page::Speed | Page::Peers | Page::Network);
        (own && matches!(self.daemon, Daemon::Unavailable)).then(|| {
            let retry = button("retry-daemon", "Try again").on_click(cx.listener(|this, _, window, cx| {
                this.load_daemon(window, cx);
                this.load_free_space(cx);
                cx.notify();
            }));
            info_bar(f, "Transmission does not answer, so its settings cannot be changed now.", Some(retry.into_any_element()))
        })
    }

    fn add_site(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.site.read(cx).value().to_string();
        let Some(site) = Site::parse(&text) else {
            self.site_error = !text.trim().is_empty();
            return cx.notify();
        };
        self.save(|c| {
            if !c.sites.iter().any(|s| s.url == site.url) {
                c.sites.push(site.clone());
            }
        });
        self.site.update(cx, |input, cx| input.set_value("", window, cx));
        self.tell_sites(window, cx);
    }

    fn tell_sites(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let _ = self.app.update(cx, |app, cx| app.sites_changed(window, cx));
        cx.notify();
    }

    /// Linux: Preferences › General › Torrent Sites
    fn sites_card(&mut self, f: &Fluent, window: &mut Window, cx: &mut Context<Self>) -> Card {
        let this = cx.weak_entity();
        let list = ItemList {
            id: "sites",
            rows: self.cfg.sites.iter().map(|site| (site.name().into(), SharedString::default())).collect(),
            ordered: false,
            min_len: 0,
            empty: "No sites yet",
            reveal: None,
        };
        let list = list.render(f, window, cx, move |change, window, cx| {
            let ListChange::Remove(at) = change else { return };
            let _ = this.update(cx, |this, cx| {
                let Some(url) = this.cfg.sites.get(at).map(|site| site.url.clone()) else { return };
                this.save(|c| c.sites.retain(|site| site.url != url));
                this.tell_sites(window, cx);
            });
        });
        let field = div().w(s(220.)).child(text_input(&self.site, f, window, cx));
        let add = button("add-site", "Add").on_click(cx.listener(|this, _, window, cx| this.add_site(window, cx)));
        Card::new(glyph(icon::GLOBE), "Torrent sites")
            .about("The globe in the title bar opens them next to the list")
            .error(self.site_error.then(|| "This is not an address of a site".to_string()))
            .keywords("search web browser page ads globe")
            .control(div().flex().items_center().gap(s(8.)).child(field).child(add))
            .full(list)
    }

    fn general_page(&mut self, f: &Fluent, window: &mut Window, cx: &mut Context<Self>) -> Vec<Section> {
        let sites = self.sites_card(f, window, cx);
        let tray = crate::tray::is_available();
        let classic = SidebarLayout::from_config(&self.cfg.sidebar_layout) == SidebarLayout::Classic;
        let hidden = self.cfg.hidden_problems.len();
        vec![
            Section::new(
                "Window",
                vec![
                    Card::new(glyph(icon::TRAY), "Keep running in the tray")
                        .about(if tray {
                            "Closing the window keeps torrents downloading. Click the tray icon to open it again."
                        } else {
                            "Needs a system tray"
                        })
                        .keywords("background close minimize exit")
                        .enabled(tray)
                        .control(self.switch("close-to-tray", self.cfg.close_to_tray && tray, tray, f, cx, |this, on, window, cx| {
                            this.save(|c| c.close_to_tray = on);
                            let _ = this.app.update(cx, |app, cx| {
                                if on {
                                    app.start_tray(window, cx);
                                } else {
                                    app.stop_tray();
                                }
                            });
                        })),
                ],
            ),
            Section::new(
                "Torrent list",
                vec![
                    // Izgled Tabs nema Properties dijalog — tabovi prate izbor u listi
                    Card::new(glyph(icon::MOUSE), "Open properties with one click")
                        .about(if classic {
                            "Click the selected torrent once more. Off: a double click opens them."
                        } else {
                            "Only for the Classic sidebar. Tabs always shows the selected torrent."
                        })
                        .keywords("single click double interaction")
                        .enabled(classic)
                        .control(self.switch("single-click", self.cfg.single_click_open, classic, f, cx, |this, on, _, cx| {
                            this.save(|c| c.single_click_open = on);
                            let _ = this.app.update(cx, |app, _| app.single_click_open = on);
                        })),
                    sites,
                    Card::new(glyph(icon::HIDE), "Hidden problems")
                        .about(if hidden == 0 {
                            "Problems you hide in “What to fix” can be shown again here".to_string()
                        } else {
                            torrenter_core::fixes::hidden_text(&self.cfg.hidden_problems)
                        })
                        .control(button("show-problems", "Show again").disabled(hidden == 0).on_click(cx.listener(|this, _, _, cx| {
                            this.save(|c| c.hidden_problems.clear());
                            let _ = this.app.update(cx, |app, cx| {
                                app.find_problems(&[]);
                                cx.notify();
                            });
                            cx.notify();
                        }))),
                ],
            ),
        ]
    }

    fn appearance_page(&mut self, f: &Fluent, cx: &mut Context<Self>) -> Vec<Section> {
        let theme = THEMES.iter().position(|(id, ..)| *id == self.cfg.theme).unwrap_or(0);
        let this = cx.entity().downgrade();
        let themes = pictures("theme", &THEMES.map(|(_, picture, label)| (picture, label)), theme, f, move |ix, window, cx| {
            let _ = this.update(cx, |this, cx| {
                this.save(|c| c.theme = THEMES[ix].0.to_string());
                let _ = this.app.update(cx, |app, cx| app.apply_theme(window, cx));
                cx.notify();
            });
        });
        let layout = SidebarLayout::from_config(&self.cfg.sidebar_layout);
        let layout = LAYOUTS.iter().position(|(l, ..)| *l == layout).unwrap_or(0);
        let this = cx.entity().downgrade();
        let layouts = pictures("layout", &LAYOUTS.map(|(_, picture, label)| (picture, label)), layout, f, move |ix, window, cx| {
            let _ = this.update(cx, |this, cx| {
                let layout = LAYOUTS[ix].0;
                // The window saves it, see `set_layout`
                this.cfg.sidebar_layout = layout.key().to_string();
                let _ = this.app.update(cx, |app, cx| app.set_layout(layout, window, cx));
                cx.notify();
            });
        });
        vec![
            Section::new(
                "",
                vec![Card::new(glyph(icon::COLOR), "Theme").about("System follows the mode set in Windows").keywords("dark light mode colors").below(themes)],
            ),
            Section::new(
                "Main window",
                vec![
                    Card::new(glyph(icon::DOCK_LEFT), "Sidebar")
                        .about("Classic: overview of the session and the torrent. Tabs: properties of the selected torrent, always there.")
                        .keywords("layout classic tabs")
                        .below(layouts)
                        .sub(
                            Card::plain("Layout button in the title bar")
                                .about("Classic / Tabs with one click. Off: the layout is changed only here.")
                                .keywords("header switch hide")
                                .control(self.switch("layout-button", self.cfg.show_layout_button, true, f, cx, |this, on, _, cx| {
                                    this.save(|c| c.show_layout_button = on);
                                    let _ = this.app.update(cx, |app, cx| {
                                        app.show_layout_button = on;
                                        cx.notify();
                                    });
                                })),
                        ),
                    Card::new(glyph(icon::TILES), "Overview above the list")
                        .about("Speeds, time left and today's transfer. Off: speeds are in the sidebar and the status bar.")
                        .keywords("tiles statistics today")
                        .control(self.switch("show-tiles", self.cfg.show_tiles, true, f, cx, |this, on, _, cx| {
                            this.save(|c| c.show_tiles = on);
                            let _ = this.app.update(cx, |app, cx| app.set_show_tiles(on, cx));
                        })),
                ],
            ),
        ]
    }

    fn downloads_page(&mut self, f: &Fluent, window: &mut Window, cx: &mut Context<Self>) -> Vec<Section> {
        let loaded = self.loaded();
        let dir = self.cfg.download_dir.to_string_lossy().to_string();
        let place = match self.free_space {
            Some(free) => format!("{dir}  •  {} free", format_size(free)),
            None => dir,
        };
        let (queue, goal) = match &self.daemon {
            Daemon::Loaded(s) => (s.download_queue_enabled, SeedGoal::from_session(s.seed_ratio_limited, s.seed_ratio_limit)),
            _ => (false, SeedGoal::Forever),
        };
        let in_order = match &self.daemon {
            Daemon::Loaded(s) => s.sequential_download,
            _ => None,
        };
        vec![
            Section::new(
                "New torrents",
                vec![
                    Card::new(glyph(icon::FOLDER), "Download folder")
                        .about(place)
                        .keywords("directory location disk space")
                        .control(button("download-dir", "Change…").on_click(cx.listener(|this, _, window, cx| this.pick_download_dir(window, cx)))),
                    Card::new(glyph(icon::MULTI_SELECT), "Choose files before downloading")
                        .about("See what is in a torrent and pick its files and folder first")
                        .keywords("add magnet select")
                        .control(self.switch("choose-files", self.cfg.choose_files_on_add, true, f, cx, |this, on, _, _| {
                            this.save(|c| c.choose_files_on_add = on);
                        })),
                    Card::new(glyph(icon::SORT), play::ORDER_TITLE)
                        .about(play::ORDER_ALL_ABOUT)
                        .keywords("sequential stream watch listen play video film music")
                        .enabled(in_order.is_some())
                        .control(self.switch("in-order", in_order.unwrap_or(false), in_order.is_some(), f, cx, |this, on, window, cx| {
                            this.with_daemon(|s| s.sequential_download = Some(on));
                            this.session_set(play::ORDER_TITLE, serde_json::json!({ "sequential_download": on }), window, cx);
                        })),
                ],
            ),
            Section::new(
                "Queue",
                vec![
                    Card::new(glyph(icon::QUEUE), "Limit active downloads")
                        .about("The rest wait in the queue for their turn")
                        .enabled(loaded)
                        .control(self.switch("queue", queue, loaded, f, cx, |this, on, window, cx| {
                            this.with_daemon(|s| s.download_queue_enabled = on);
                            this.session_set("Download queue", serde_json::json!({ "download-queue-enabled": on }), window, cx);
                        }))
                        .sub(self.number_card(Field::QueueSize, "Downloads at the same time", loaded && queue, f, window, cx)),
                ],
            ),
            Section::new(
                "Seeding",
                vec![
                    Card::new(glyph(icon::UPLOAD), "Seed up to")
                        .about("How much of its size a torrent uploads before it stops")
                        .keywords("ratio share upload goal")
                        .enabled(loaded)
                        .control(self.seed_goal(goal, loaded, f, window, cx)),
                ],
            ),
        ]
    }

    fn speed_page(&mut self, f: &Fluent, window: &mut Window, cx: &mut Context<Self>) -> Vec<Section> {
        let loaded = self.loaded();
        let (down, up) = (self.cfg.download_speed_enabled, self.cfg.upload_speed_enabled);
        let turtle = self.app.read_with(cx, |app, _| app.alt.map(|a| a.enabled)).ok().flatten();
        let turtle_icon = img(icons::image(icons::Svg::Turtle, f.text1)).size(s(17.));
        vec![
            Section::new(
                "Limits for all torrents",
                vec![
                    Card::new(glyph(icon::DOWNLOAD), "Limit download speed")
                        .keywords("bandwidth")
                        .control(self.switch("limit-download", down, true, f, cx, |this, on, window, cx| {
                            this.save(|c| c.download_speed_enabled = on);
                            this.apply_speed_limits(window, cx);
                        }))
                        .sub(self.number_card(Field::Download, "Highest download speed", down, f, window, cx)),
                    Card::new(glyph(icon::UPLOAD), "Limit upload speed")
                        .keywords("bandwidth")
                        .control(self.switch("limit-upload", up, true, f, cx, |this, on, window, cx| {
                            this.save(|c| c.upload_speed_enabled = on);
                            this.apply_speed_limits(window, cx);
                        }))
                        .sub(self.number_card(Field::Upload, "Highest upload speed", up, f, window, cx)),
                ],
            ),
            Section::new(
                "Temporary limits",
                vec![
                    Card::new(turtle_icon, "Turtle limits")
                        .about("Slower for a while, never faster than the limits above. Also in the speed menu of the status bar.")
                        .keywords("alternative temporary bandwidth slow")
                        .enabled(loaded)
                        .control(self.switch("turtle-now", turtle == Some(true), loaded && turtle.is_some(), f, cx, |this, on, window, cx| {
                            let _ = this.app.update(cx, |app, cx| app.set_alt_speed(on, window, cx));
                        }))
                        .sub(self.number_card(Field::AltDown, "Highest download speed", loaded, f, window, cx))
                        .sub(self.number_card(Field::AltUp, "Highest upload speed", loaded, f, window, cx)),
                ],
            ),
        ]
    }

    fn peers_page(&mut self, f: &Fluent, window: &mut Window, cx: &mut Context<Self>) -> Vec<Section> {
        let loaded = self.loaded();
        let (dht, pex, encryption) = match &self.daemon {
            Daemon::Loaded(s) => (s.dht_enabled, s.pex_enabled, s.encryption.clone()),
            _ => (self.cfg.dht_enabled, self.cfg.pex_enabled, "preferred".to_string()),
        };
        vec![
            Section::new(
                "Finding peers",
                vec![
                    Card::new(glyph(icon::GLOBE), "DHT")
                        .about("Finds peers without a tracker. Magnet links start faster.")
                        .keywords("distributed hash table discovery")
                        .enabled(loaded)
                        .control(self.switch("dht", dht, loaded, f, cx, |this, on, window, cx| {
                            this.save(|c| c.dht_enabled = on);
                            this.with_daemon(|s| s.dht_enabled = on);
                            this.session_set("DHT", serde_json::json!({ "dht-enabled": on }), window, cx);
                        })),
                    Card::new(glyph(icon::PEOPLE), "Peer exchange (PEX)")
                        .about("Connected peers tell each other about more peers")
                        .keywords("discovery")
                        .enabled(loaded)
                        .control(self.switch("pex", pex, loaded, f, cx, |this, on, window, cx| {
                            this.save(|c| c.pex_enabled = on);
                            this.with_daemon(|s| s.pex_enabled = on);
                            this.session_set("PEX", serde_json::json!({ "pex-enabled": on }), window, cx);
                        })),
                ],
            ),
            Section::new(
                "Connections",
                vec![
                    Card::new(glyph(icon::LOCK), "Encryption")
                        .about("Require: only encrypted connections, so fewer peers")
                        .keywords("privacy protocol prefer require tolerate")
                        .enabled(loaded)
                        .control(self.encryption(&encryption, loaded, f, window, cx)),
                    self.number_card(Field::PeersTorrent, "Peers per torrent", loaded, f, window, cx)
                        .with_icon(glyph(icon::FLAG))
                        .about("Most connections one torrent can have"),
                    self.number_card(Field::PeersGlobal, "Peers in total", loaded, f, window, cx)
                        .with_icon(glyph(icon::NETWORK))
                        .about("Most connections of all torrents together"),
                ],
            ),
        ]
    }

    fn network_page(&mut self, f: &Fluent, window: &mut Window, cx: &mut Context<Self>) -> Vec<Section> {
        let loaded = self.loaded();
        let (random, forwarding) = match &self.daemon {
            Daemon::Loaded(s) => (s.peer_port_random, s.port_forwarding_enabled),
            _ => (false, false),
        };
        // Da li je port dostupan spolja (i u Properties: Classic › Health, Tabs › Peers)
        let (dot, text, checking) =
            self.app.read_with(cx, |app, _| (app.port.dot(), app.port.text(), app.port.checking)).unwrap_or((Dot::Unknown, String::new(), false));
        let status = div()
            .flex()
            .items_center()
            .gap(s(8.))
            .child(status_line(Some(dot), text, f))
            .child(
                Button::new("check-port")
                    .ghost()
                    .tooltip("Check again")
                    .disabled(checking)
                    .child(glyph(icon::REFRESH).text_color(f.text1))
                    .on_click(cx.listener(|this, _, _, cx| {
                        let _ = this.app.update(cx, |app, cx| app.check_port(cx));
                    })),
            );
        vec![Section::new(
            "Listening port",
            vec![
                self.number_card(Field::Port, "Port", loaded, f, window, cx)
                    .with_icon(glyph(icon::NETWORK))
                    .about("Peers connect to you through it")
                    .sub(Card::plain("Seen from the internet").keywords("open closed test").enabled(loaded).control(status)),
                Card::new(glyph(icon::SHUFFLE), "Random port")
                    .about("Another port every time Transmission starts")
                    .enabled(loaded)
                    .control(self.switch("random-port", random, loaded, f, cx, |this, on, window, cx| {
                        this.with_daemon(|s| s.peer_port_random = on);
                        this.session_set("Random port", serde_json::json!({ "peer-port-random-on-start": on }), window, cx);
                        this.check_port_soon(cx);
                    })),
                Card::new(glyph(icon::SWITCH), "Port forwarding")
                    .about("Asks the router to open the port (UPnP or NAT-PMP)")
                    .keywords("router nat")
                    .enabled(loaded)
                    .control(self.switch("port-forwarding", forwarding, loaded, f, cx, |this, on, window, cx| {
                        this.with_daemon(|s| s.port_forwarding_enabled = on);
                        this.session_set("Port forwarding", serde_json::json!({ "port-forwarding-enabled": on }), window, cx);
                        this.check_port_soon(cx);
                    })),
            ],
        )]
    }

    fn transmission_page(&mut self, f: &Fluent, window: &mut Window, cx: &mut Context<Self>) -> Vec<Section> {
        let (text, dot) = match self.test {
            Test::Idle => ("", None),
            Test::Testing => ("Testing…", Some(Dot::Unknown)),
            Test::Ok => ("Transmission answers", Some(Dot::Good)),
            Test::Failed => ("No answer", Some(Dot::Bad)),
        };
        let testing = self.test == Test::Testing;
        let test = div().flex().items_center().gap(s(12.)).child(status_line(dot, text, f)).child(
            button("test-connection", "Test").disabled(testing).on_click(cx.listener(|this, _, window, cx| this.test_connection(window, cx))),
        );
        vec![Section::new(
            "Connection",
            vec![
                Card::new(glyph(icon::LINK), "Address")
                    .about("Torrenter starts its own Transmission at the default address. Another computer: http://address:9091/transmission/rpc")
                    .keywords("url rpc remote daemon server connect")
                    .below(div().max_w(s(460.)).child(text_input(self.input(Field::Url), f, window, cx)))
                    .sub(Card::plain("Connection").keywords("test check").control(test)),
            ],
        )]
    }
}

// ── Controls ─────────────────────────────────────────────────────────────────

impl SettingsView {
    fn loaded(&self) -> bool {
        matches!(self.daemon, Daemon::Loaded(_))
    }

    fn switch(
        &self,
        id: &'static str,
        on: bool,
        enabled: bool,
        f: &Fluent,
        cx: &mut Context<Self>,
        apply: fn(&mut Self, bool, &mut Window, &mut Context<Self>),
    ) -> Div {
        switch(
            id,
            on,
            enabled,
            f,
            cx.listener(move |this, on: &bool, window, cx| {
                apply(this, *on, window, cx);
                cx.notify();
            }),
        )
    }

    /// Broj u polju za unos; pogrešan → crveno ispod naslova
    fn number_card(&self, field: Field, title: &'static str, enabled: bool, f: &Fluent, window: &Window, cx: &App) -> Card {
        let error = self.invalid(field, cx).then(|| {
            let (min, max) = self.range(field).unwrap_or((1, 1));
            let why = if self.turtle_cap(field).is_some() { ": Turtle is never faster than the usual limit" } else { "" };
            format!("Enter a number from {} to {}{}", min, max, why)
        });
        let speed = matches!(field, Field::Download | Field::Upload | Field::AltDown | Field::AltUp);
        let mut input = text_input(self.input(field), f, window, cx).disabled(!enabled);
        if speed {
            input = input.suffix(div().text_color(f.text2).child("KB/s"));
        }
        Card::plain(title).enabled(enabled).error(error).control(div().w(s(134.)).child(input))
    }

    fn seed_goal(&self, goal: SeedGoal, enabled: bool, f: &Fluent, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let options = &SeedGoal::ALL[1..];
        let label = |goal: &SeedGoal| if *goal == SeedGoal::Forever { "No limit".to_string() } else { goal.label() };
        let this = cx.weak_entity();
        choice(
            "seed-goal-all",
            options.iter().map(|g| label(g).into()).collect(),
            options.iter().position(|g| *g == goal),
            label(&goal),
            enabled,
            f,
            window,
            cx,
            move |ix, window, cx| {
                let goal = options[ix];
                let _ = this.update(cx, |this, cx| {
                    this.with_daemon(|s| {
                        s.seed_ratio_limited = goal != SeedGoal::Forever;
                        if let SeedGoal::Ratio(ratio) = goal {
                            s.seed_ratio_limit = ratio;
                        }
                    });
                    this.session_set("Seeding goal", goal.session_arguments(), window, cx);
                    cx.notify();
                });
            },
        )
    }

    fn encryption(&self, current: &str, enabled: bool, f: &Fluent, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let this = cx.weak_entity();
        choice(
            "encryption",
            ENCRYPTION.iter().map(|(_, label)| (*label).into()).collect(),
            ENCRYPTION.iter().position(|(value, _)| *value == current),
            current.to_string(),
            enabled,
            f,
            window,
            cx,
            move |ix, window, cx| {
                let value = ENCRYPTION[ix].0;
                let _ = this.update(cx, |this, cx| {
                    this.with_daemon(|s| s.encryption = value.to_string());
                    this.session_set("Encryption mode", serde_json::json!({ "encryption": value }), window, cx);
                    cx.notify();
                });
            },
        )
    }
}

// ── In the main window ───────────────────────────────────────────────────────

impl AppView {
    /// Settings take the place of the list and the sidebar until closed (Ctrl+, again, Esc, ←)
    pub fn open_settings(&mut self, page: Option<Page>, window: &mut Window, cx: &mut Context<Self>) {
        if window.has_active_dialog(cx) {
            return;
        }
        match (&self.settings, page) {
            (Some(_), None) => return self.close_settings(window, cx),
            (Some(settings), Some(page)) => settings.clone().update(cx, |s, cx| s.show_page(page, window, cx)),
            (None, page) => {
                self.close_piece_map(cx);
                self.show_site_page(false);
                let app = cx.weak_entity();
                self.settings = Some(cx.new(|cx| SettingsView::new(app, page.unwrap_or(Page::General), window, cx)));
            }
        }
        cx.notify();
    }

    pub fn close_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(settings) = self.settings.take() else { return };
        self.show_site_page(true);
        // It may change something here too, and this window is being updated now
        window.defer(cx, move |window, cx| settings.update(cx, |s, cx| s.flush(window, cx)));
        self.list_focus.focus(window, cx);
        self.sync_panel(window, cx);
        self.refresh();
        cx.notify();
    }

    /// Esc
    pub fn leave_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(settings) = self.settings.clone() else { return };
        if !settings.update(cx, |s, cx| s.clear_search(window, cx)) {
            self.close_settings(window, cx);
        }
    }
}
