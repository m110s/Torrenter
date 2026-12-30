//! Preferences (Ctrl+,; Linux: dialogs/preferences.rs) — tabovi General / Downloading /
//! Network, isti nazivi i redosled grupa kao AdwPreferencesDialog.
//!
//! Podešavanja aplikacije (tema, single click, adresa daemona, folder, globalni limiti)
//! se odmah snimaju u config.json i odmah primenjuju. Podešavanja daemona (DHT / PEX,
//! red čekanja, alternativni limiti, enkripcija, port, peer limiti) stižu async
//! (session-get); dok ne stignu grupe su neaktivne, a bez veze piše „Not available“.
//! Svaka izmena šalje SAMO svoje polje (session-set); polja za unos čekaju 500 ms.

use crate::fluent::{Fluent, fluent, glyph, glyph_sized, icon, s};
use crate::rpc;
use crate::widgets::{Tip as _, dialog_tabs, group, menu_item, row, row_title, status_line, toggle_group};
use crate::AppView;
use gpui_kit::component::{
    Disableable as _, WindowExt as _,
    button::{Button, ButtonVariants as _},
    input::{InputEvent, InputState},
    notification::Notification,
    scroll::ScrollableElement as _,
    switch::Switch,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;
use torrenter_core::config::{self, AppConfig};
use torrenter_core::format_size;
use torrenter_core::health::Dot;
use torrenter_core::layout::SidebarLayout;
use torrenter_core::transmission::SessionSettings;
use torrenter_core::why::SeedGoal;

const PAGES: [(char, &str); 3] =
    [(icon::SETTINGS, "General"), (icon::DOWNLOAD, "Downloading"), (icon::NETWORK, "Network")];
const THEMES: [(&str, &str); 3] = [("light", "Light"), ("auto", "Auto"), ("dark", "Dark")];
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

pub struct PreferencesView {
    app: WeakEntity<AppView>,
    page: usize,
    cfg: AppConfig,
    inputs: Vec<(Field, Entity<InputState>)>,
    /// Debounce: poslednja izmena po polju
    generations: HashMap<Field, u64>,
    daemon: Daemon,
    free_space: Option<i64>,
    test: Test,
    page_scroll: ScrollHandle,
    _subscriptions: Vec<Subscription>,
}

impl PreferencesView {
    fn new(app: WeakEntity<AppView>, window: &mut Window, cx: &mut Context<Self>) -> Self {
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
        let mut this = Self {
            app,
            page: 0,
            cfg,
            inputs,
            generations: HashMap::new(),
            daemon: Daemon::Loading,
            free_space: None,
            test: Test::Idle,
            page_scroll: ScrollHandle::new(),
            _subscriptions: subscriptions,
        };
        this.load_daemon(window, cx);
        this.load_free_space(cx);
        this
    }

    fn input(&self, field: Field) -> &Entity<InputState> {
        &self.inputs.iter().find(|(f, _)| *f == field).expect("field").1
    }

    /// Ispravan broj iz polja (u opsegu)
    fn number(&self, field: Field, cx: &App) -> Option<u32> {
        let (min, max) = field.range()?;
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
                        eprintln!("⚠️ Preferences: daemon settings unavailable: {}", e);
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
        let generation = self.generations.entry(field).or_default();
        *generation += 1;
        let generation = *generation;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(DEBOUNCE).await;
            let _ = this.update_in(cx, |this, window, cx| {
                if this.generations.get(&field) == Some(&generation) {
                    this.apply_field(field, window, cx);
                }
            });
        })
        .detach();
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
                self.session_set("Alternative speed limit", serde_json::json!({ "alt-speed-down": value }), window, cx);
            }
            Field::AltUp => {
                self.with_daemon(|s| s.alt_speed_up = value);
                self.session_set("Alternative speed limit", serde_json::json!({ "alt-speed-up": value }), window, cx);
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

impl Render for PreferencesView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let f = fluent(cx).clone();
        // Kao Properties: nikad viši od prozora
        let height = (f32::from(window.viewport_size().height) - 96.).clamp(364., 864.);
        let this = cx.entity().downgrade();
        let page = match self.page {
            0 => self.general_page(&f, window, cx),
            1 => self.downloading_page(&f, window, cx),
            _ => self.network_page(&f, window, cx),
        };
        div()
            .h(px(height))
            .w_full()
            .flex()
            .flex_col()
            .font_family(crate::fluent::ui_font())
            .child(div().mx(px(-16.)).pb(s(16.)).child(dialog_tabs("prefs-pages", &f, "Preferences", &PAGES, self.page, move |ix, _, cx| {
                let _ = this.update(cx, |this, cx| {
                    if this.page != ix {
                        this.page = ix;
                        // Port se proverava tek kad se strana prikaže (pita spoljni server)
                        if ix == 2 {
                            let app = this.app.clone();
                            cx.defer(move |cx| {
                                let _ = app.update(cx, |app, cx| app.check_port_if_old(cx));
                            });
                        }
                        this.page_scroll.set_offset(point(px(0.), px(0.)));
                    }
                    cx.notify();
                });
            })))
            .child(
                // Scrollbar u desnoj margini dijaloga: ne prekriva kartice
                div().relative().flex_1().min_h_0().mr(s(-12.)).child(
                    div()
                        .id(("prefs-page", self.page))
                        .size_full()
                        .overflow_y_scroll()
                        .track_scroll(&self.page_scroll)
                        .child(div().flex().flex_col().gap(s(24.)).pb(s(12.)).pr(s(12.)).children(page)),
                )
                .vertical_scrollbar(&self.page_scroll),
            )
    }
}

// ── Stranice ─────────────────────────────────────────────────────────────────

impl PreferencesView {
    fn general_page(&mut self, f: &Fluent, window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let this = cx.entity().downgrade();
        let theme_ix = THEMES.iter().position(|(id, _)| *id == self.cfg.theme).unwrap_or(1);
        let labels: Vec<&str> = THEMES.iter().map(|(_, l)| *l).collect();
        let appearance = group(
            f,
            "Appearance",
            None,
            None,
            vec![toggle_group("theme", f, &labels, theme_ix, move |ix, window, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.save(|c| c.theme = THEMES[ix].0.to_string());
                    let _ = this.app.update(cx, |app, cx| app.apply_theme(window, cx));
                    cx.notify();
                });
            })
            .into_any_element()],
            false,
        );

        let hidden_row = (!self.cfg.hidden_problems.is_empty()).then(|| {
            row()
                .child(row_title(f, "Hidden problems", Some(&torrenter_core::fixes::hidden_text(&self.cfg.hidden_problems))))
                .child(Button::new("show-problems").min_w(s(96.)).child("Show Again").on_click(cx.listener(|this, _, _, cx| {
                    this.save(|c| c.hidden_problems.clear());
                    let _ = this.app.update(cx, |app, cx| {
                        app.find_problems(&[]);
                        cx.notify();
                    });
                    cx.notify();
                })))
                .into_any_element()
        });
        let mut overview_rows = vec![self.switch_row(
            "show-tiles",
            "Overview above the list",
            Some("Speeds, time left and today's transfer of all torrents. Off: speeds are in the sidebar and the status bar"),
            self.cfg.show_tiles,
            true,
            f,
            cx,
            |this, on, _, cx| {
                this.save(|c| c.show_tiles = on);
                let _ = this.app.update(cx, |app, cx| app.set_show_tiles(on, cx));
            },
        )];
        overview_rows.extend(hidden_row);
        let overview = group(f, "Overview", None, None, overview_rows, true);

        let classic = SidebarLayout::from_config(&self.cfg.sidebar_layout) == SidebarLayout::Classic;
        let interaction = group(
            f,
            "Interaction",
            Some("How the torrent list responds to clicks"),
            None,
            // Izgled Tabs nema Properties dijalog — tabovi prate izbor u listi
            vec![self.switch_row(
                "single-click",
                "Open properties with single click",
                Some(if classic {
                    "Off: double click opens properties (default)"
                } else {
                    "Only for the Classic sidebar — Tabs always shows the selected torrent"
                }),
                self.cfg.single_click_open,
                classic,
                f,
                cx,
                |this, on, _, cx| {
                    this.save(|c| c.single_click_open = on);
                    let _ = this.app.update(cx, |app, _| app.single_click_open = on);
                },
            )],
            true,
        );

        let available = crate::tray::is_available();
        let background = group(
            f,
            "Background",
            None,
            None,
            vec![self.switch_row(
                "close-to-tray",
                "Keep running in the tray",
                Some(if available {
                    "Closing the window keeps torrents downloading — click the tray icon to open it again"
                } else {
                    "Needs a system tray"
                }),
                self.cfg.close_to_tray && available,
                available,
                f,
                cx,
                |this, on, window, cx| {
                    this.save(|c| c.close_to_tray = on);
                    let _ = this.app.update(cx, |app, cx| {
                        if on {
                            app.start_tray(window, cx);
                        } else {
                            app.stop_tray();
                        }
                    });
                },
            )],
            true,
        );

        let connection = group(
            f,
            "Connection",
            Some("Configure connection to Transmission daemon"),
            None,
            vec![self.entry_row(Field::Url, "Transmission URL", None, true, s(340.), f, window, cx)],
            true,
        );

        let (test_text, test_dot) = match self.test {
            Test::Idle => ("Check if daemon responds", None),
            Test::Testing => ("Testing connection…", Some(Dot::Unknown)),
            Test::Ok => ("Connection successful", Some(Dot::Good)),
            Test::Failed => ("Connection failed", Some(Dot::Bad)),
        };
        let testing = self.test == Test::Testing;
        let test = group(
            f,
            "Connection Test",
            Some("Verify that Transmission daemon is reachable"),
            None,
            vec![row()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .py(s(6.))
                        .flex()
                        .flex_col()
                        .child("Test Connection")
                        .child(status_line(test_dot, test_text, f).text_xs().text_color(f.text2)),
                )
                .child(
                    Button::new("test-connection")
                        .label(if testing { "Testing…" } else { "Test" })
                        .disabled(testing)
                        .on_click(cx.listener(|this, _, window, cx| this.test_connection(window, cx))),
                )
                .into_any_element()],
            true,
        );

        let loaded = self.loaded();
        let (dht, pex) = match &self.daemon {
            Daemon::Loaded(s) => (s.dht_enabled, s.pex_enabled),
            _ => (self.cfg.dht_enabled, self.cfg.pex_enabled),
        };
        let discovery = self.daemon_group(
            f,
            "Peer Discovery",
            "DHT and PEX settings for finding peers",
            vec![
                self.switch_row(
                    "dht",
                    "Enable DHT",
                    Some("Improve peer discovery and connection speeds"),
                    dht,
                    loaded,
                    f,
                    cx,
                    |this, on, window, cx| {
                        this.save(|c| c.dht_enabled = on);
                        this.with_daemon(|s| s.dht_enabled = on);
                        this.session_set("DHT", serde_json::json!({ "dht-enabled": on }), window, cx);
                    },
                ),
                self.switch_row(
                    "pex",
                    "Enable PEX",
                    Some("Peer Exchange — share peer lists between connected peers"),
                    pex,
                    loaded,
                    f,
                    cx,
                    |this, on, window, cx| {
                        this.save(|c| c.pex_enabled = on);
                        this.with_daemon(|s| s.pex_enabled = on);
                        this.session_set("PEX", serde_json::json!({ "pex-enabled": on }), window, cx);
                    },
                ),
            ],
        );

        vec![
            appearance.into_any_element(),
            overview.into_any_element(),
            interaction.into_any_element(),
            background.into_any_element(),
            connection.into_any_element(),
            test.into_any_element(),
            discovery,
        ]
    }

    fn downloading_page(&mut self, f: &Fluent, window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let dir = self.cfg.download_dir.to_string_lossy().to_string();
        let free = self.free_space.map(|b| format!("{} free", format_size(b)));
        let location = group(
            f,
            "Location",
            None,
            None,
            vec![row()
                .id("download-dir")
                .cursor_pointer()
                .hover(|st| st.bg(f.subtle_hover))
                .tip(dir.clone())
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .py(s(6.))
                        .flex()
                        .flex_col()
                        .child("Download Directory")
                        .child(
                            div()
                                .flex()
                                .gap(s(6.))
                                .text_xs()
                                .text_color(f.text2)
                                .child(div().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis_start().child(dir))
                                .when_some(free, |d, free| d.child(div().flex_none().child(format!("• {}", free)))),
                        ),
                )
                .child(div().px_2().child(glyph(icon::FOLDER_OPEN).text_color(f.text1)))
                .on_click(cx.listener(|this, _, window, cx| this.pick_download_dir(window, cx)))
                .into_any_element()],
            true,
        );

        let speed = group(
            f,
            "Speed Limits",
            None,
            None,
            vec![
                self.switch_row(
                    "limit-download",
                    "Limit download speed",
                    Some("Enable download speed limiting"),
                    self.cfg.download_speed_enabled,
                    true,
                    f,
                    cx,
                    |this, on, window, cx| {
                        this.save(|c| c.download_speed_enabled = on);
                        this.apply_speed_limits(window, cx);
                    },
                ),
                self.entry_row(Field::Download, "Download speed limit (KB/s)", None, self.cfg.download_speed_enabled, s(140.), f, window, cx),
                self.switch_row(
                    "limit-upload",
                    "Limit upload speed",
                    Some("Enable upload speed limiting"),
                    self.cfg.upload_speed_enabled,
                    true,
                    f,
                    cx,
                    |this, on, window, cx| {
                        this.save(|c| c.upload_speed_enabled = on);
                        this.apply_speed_limits(window, cx);
                    },
                ),
                self.entry_row(Field::Upload, "Upload speed limit (KB/s)", None, self.cfg.upload_speed_enabled, s(140.), f, window, cx),
            ],
            true,
        );

        let loaded = self.loaded();
        let alt = self.daemon_group(
            f,
            "Alternative Speed Limits",
            "Used while the turtle button in the status bar is on — e.g. while you watch something",
            vec![
                self.entry_row(Field::AltDown, "Alternative download limit (KB/s)", None, loaded, s(140.), f, window, cx),
                self.entry_row(Field::AltUp, "Alternative upload limit (KB/s)", None, loaded, s(140.), f, window, cx),
            ],
        );

        let goal = match &self.daemon {
            Daemon::Loaded(s) => SeedGoal::from_session(s.seed_ratio_limited, s.seed_ratio_limit),
            _ => SeedGoal::Forever,
        };
        let this = cx.weak_entity();
        let seeding = self.daemon_group(
            f,
            "Seeding",
            "How much of a torrent's size to upload before it stops",
            vec![
                row()
                    .child(row_title(f, "Seed up to", goal.index().is_none().then(|| format!("Now {}", goal.label())).as_deref()))
                    .child(crate::why::seed_goal_choice("seed-goal-all", &SeedGoal::ALL[1..], goal, f, move |goal, window, cx| {
                        let _ = this.update(cx, |this, cx| {
                            if !this.loaded() {
                                return;
                            }
                            this.with_daemon(|s| {
                                s.seed_ratio_limited = goal != SeedGoal::Forever;
                                if let SeedGoal::Ratio(ratio) = goal {
                                    s.seed_ratio_limit = ratio;
                                }
                            });
                            this.session_set("Seeding goal", goal.session_arguments(), window, cx);
                            cx.notify();
                        });
                    }))
                    .into_any_element(),
            ],
        );

        let queue_on = matches!(&self.daemon, Daemon::Loaded(s) if s.download_queue_enabled);
        let queue = self.daemon_group(
            f,
            "Queue Management",
            "",
            vec![
                self.switch_row(
                    "queue",
                    "Limit Active Downloads",
                    Some("Automatically queue downloads when limit is reached"),
                    queue_on,
                    loaded,
                    f,
                    cx,
                    |this, on, window, cx| {
                        this.with_daemon(|s| s.download_queue_enabled = on);
                        this.session_set("Download queue", serde_json::json!({ "download-queue-enabled": on }), window, cx);
                    },
                ),
                self.entry_row(Field::QueueSize, "Maximum Active Downloads", None, loaded && queue_on, s(140.), f, window, cx),
            ],
        );

        vec![location.into_any_element(), speed.into_any_element(), alt, seeding, queue]
    }

    fn network_page(&mut self, f: &Fluent, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let loaded = self.loaded();
        let (encryption, random, forwarding) = match &self.daemon {
            Daemon::Loaded(s) => (s.encryption.clone(), s.peer_port_random, s.port_forwarding_enabled),
            _ => ("preferred".to_string(), false, false),
        };
        let encryption = self.daemon_group(
            f,
            "Connection Encryption",
            "BitTorrent Protocol Encryption for improved privacy",
            vec![self.encryption_row(&encryption, loaded, f, window, cx)],
        );
        let port = self.daemon_group(
            f,
            "Listening Port",
            "Port used for incoming peer connections",
            vec![
                self.entry_row(Field::Port, "Port", None, loaded, s(140.), f, window, cx),
                self.port_status_row(f, cx),
                self.switch_row(
                    "random-port",
                    "Random Port",
                    Some("Select a random port on each session startup"),
                    random,
                    loaded,
                    f,
                    cx,
                    |this, on, window, cx| {
                        this.with_daemon(|s| s.peer_port_random = on);
                        this.session_set("Random port", serde_json::json!({ "peer-port-random-on-start": on }), window, cx);
                        this.check_port_soon(cx);
                    },
                ),
                self.switch_row(
                    "port-forwarding",
                    "Port Forwarding",
                    Some("Try using UPnP/NAT-PMP for automatic port forwarding"),
                    forwarding,
                    loaded,
                    f,
                    cx,
                    |this, on, window, cx| {
                        this.with_daemon(|s| s.port_forwarding_enabled = on);
                        this.session_set("Port forwarding", serde_json::json!({ "port-forwarding-enabled": on }), window, cx);
                        this.check_port_soon(cx);
                    },
                ),
            ],
        );
        let peers = self.daemon_group(
            f,
            "Peer Limits",
            "Control maximum number of peer connections",
            vec![
                self.entry_row(Field::PeersTorrent, "Maximum Peers per Torrent", None, loaded, s(140.), f, window, cx),
                self.entry_row(Field::PeersGlobal, "Maximum Peers Overall", None, loaded, s(140.), f, window, cx),
            ],
        );
        vec![encryption, port, peers]
    }
}

impl PreferencesView {
    /// Da li je port dostupan spolja (i u Properties: Classic › Health, Tabs › Peers)
    fn port_status_row(&self, f: &Fluent, cx: &mut Context<Self>) -> AnyElement {
        let (dot, text, checking) =
            self.app.read_with(cx, |app, _| (app.port.dot(), app.port.text(), app.port.checking)).unwrap_or((Dot::Unknown, String::new(), false));
        row()
            .child(row_title(f, "Port Status", None).child(status_line(Some(dot), text, f).text_xs().text_color(f.text2)))
            .child(
                Button::new("check-port")
                    .ghost()
                    .tooltip("Check again")
                    .disabled(checking)
                    .child(glyph(icon::REFRESH).text_color(f.text1))
                    .on_click(cx.listener(|this, _, _, cx| {
                        let _ = this.app.update(cx, |app, cx| app.check_port(cx));
                    })),
            )
            .into_any_element()
    }
}

// ── Redovi ───────────────────────────────────────────────────────────────────

impl PreferencesView {
    fn loaded(&self) -> bool {
        matches!(self.daemon, Daemon::Loaded(_))
    }

    /// Grupa sa podešavanjima daemona: opis govori kad podešavanja još nisu tu
    fn daemon_group(&self, f: &Fluent, title: &str, description: &str, rows: Vec<AnyElement>) -> AnyElement {
        let description = match self.daemon {
            Daemon::Loading => "Loading from Transmission…",
            Daemon::Unavailable => "Not available — Transmission is not connected",
            Daemon::Loaded(_) => description,
        };
        let description = (!description.is_empty()).then_some(description);
        group(f, title, description, None, rows, true)
            .when(!self.loaded(), |d| d.opacity(0.6))
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn switch_row(
        &self,
        id: &'static str,
        title: &str,
        subtitle: Option<&str>,
        on: bool,
        enabled: bool,
        f: &Fluent,
        cx: &mut Context<Self>,
        apply: fn(&mut Self, bool, &mut Window, &mut Context<Self>),
    ) -> AnyElement {
        row()
            .child(row_title(f, title, subtitle))
            .child(
                Switch::new(id)
                    .checked(on)
                    .disabled(!enabled)
                    .on_click(cx.listener(move |this, on: &bool, window, cx| {
                        apply(this, *on, window, cx);
                        cx.notify();
                    })),
            )
            .into_any_element()
    }

    /// Polje za unos (Linux: EntryRow); pogrešan broj → crveni podnaslov
    #[allow(clippy::too_many_arguments)]
    fn entry_row(
        &self,
        field: Field,
        title: &str,
        subtitle: Option<&str>,
        enabled: bool,
        width: Rems,
        f: &Fluent,
        window: &Window,
        cx: &App,
    ) -> AnyElement {
        let error = self.invalid(field, cx).then(|| {
            let (min, max) = field.range().unwrap_or((1, 1));
            format!("Enter a number from {} to {}", min, max)
        });
        row()
            .when(!enabled, |d| d.opacity(0.5))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .py(s(6.))
                    .flex()
                    .flex_col()
                    .child(title.to_string())
                    .when_some(error, |d, e| d.child(div().text_xs().text_color(f.critical).child(e)))
                    .when_some(subtitle, |d, sub| d.child(div().text_xs().text_color(f.text2).child(sub.to_string()))),
            )
            .child(div().w(width).child(crate::widgets::text_input(self.input(field), f, window, cx).disabled(!enabled)))
            .into_any_element()
    }

    /// Encryption Mode (Linux: ComboRow): vrednost + strelica, meni
    fn encryption_row(&self, current: &str, enabled: bool, f: &Fluent, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let view = cx.weak_entity();
        let current = current.to_string();
        let label = ENCRYPTION.iter().find(|(v, _)| *v == current).map(|(_, l)| *l).unwrap_or(ENCRYPTION[0].1);
        let trigger = Button::new("encryption").disabled(!enabled).child(
            div()
                .flex()
                .items_center()
                .gap(s(8.))
                .text_base()
                .font_weight(FontWeight::NORMAL)
                .child(label)
                .child(glyph_sized(icon::CHEVRON_DOWN, 10.)),
        );
        let menu = crate::widgets::shadow_dropdown("encryption-menu", Anchor::TopRight, trigger, f, window, cx, move |mut menu, _, _| {
            menu = menu.min_w(px(180.));
            for (value, label) in ENCRYPTION {
                let view = view.clone();
                menu = menu.item(menu_item(label).checked(value == current).on_click(move |_, window, cx| {
                    let _ = view.update(cx, |this, cx| {
                        this.with_daemon(|s| s.encryption = value.to_string());
                        this.session_set("Encryption mode", serde_json::json!({ "encryption": value }), window, cx);
                        cx.notify();
                    });
                }));
            }
            menu
        });
        row()
            .child(row_title(f, "Encryption Mode", None))
            .child(menu)
            .into_any_element()
    }
}

/// Otvori Preferences (Ctrl+, i glavni meni)
pub fn open(app: WeakEntity<AppView>, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| PreferencesView::new(app, window, cx));
    window.open_dialog(cx, move |dialog, _, cx| {
        dialog
            .bg(fluent(cx).chrome_solid)
            // The title is drawn by `dialog_tabs`, on the same surface as the tabs
            .pt(px(0.))
            .w(px(600.))
            // Enter pripada poljima: ne zatvara dijalog
            .on_ok(|_, _, _| false)
            // content() umesto child(): klikovi posle skrolovanja točkićem (MKV)
            .content({
                let view = view.clone();
                move |content, _, _| content.child(view.clone())
            })
    });
}
