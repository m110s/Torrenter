//! Properties (Linux: dialogs/torrent_properties/): tabovi Info, Peers, Trackers, Files,
//! Limits, Health. Otvara se duplim klikom / Enter-om / iz menija; klik na ikonicu limita
//! otvara tab Limits. Detalji torrenta se osvežavaju na 3 s (i odmah posle izmene),
//! dok je dijalog otvoren. Ctrl+PageUp / Ctrl+PageDown menjaju tab.
//!
//! Files: stablo foldera (torrenter_core::file_tree) — klik na folder ulazi u njega,
//! strelica nazad izlazi (Linux: push_subpage). Wanted stanje menja samo korisnik;
//! osvežavanje donosi samo napredak.
//!
//! Isti prikaz je i u bočnoj traci (izgled Tabs), sa drugim rasporedom: `properties/panel.rs`.

pub mod panel;

use crate::density::Density;
use crate::content_card::content_card;
use crate::fluent::{Fluent, fluent, glyph, icon, s};
use crate::icons::{self, Svg};
use crate::rpc;
use crate::widgets::{Cell, Tip as _, card, cell, dialog_tabs, eta_cell, group, health_cell, pairs, row, row_title, status_line};
use gpui_kit::component::{
    Disableable as _, WindowExt as _,
    button::{Button, ButtonCustomVariant, ButtonVariants as _},
    checkbox::Checkbox,
    input::{InputEvent, InputState},
    notification::Notification,
    scroll::ScrollableElement as _,
    switch::Switch,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;
use std::time::{Duration, Instant};
use torrenter_core::config::AppConfig;
use torrenter_core::details::{self, PeerAnalysis};
use torrenter_core::content::Content;
use torrenter_core::health;
use torrenter_core::play;
use torrenter_core::port::PortStatus;
use torrenter_core::file_tree::{Check, FileTree, file_name};
use torrenter_core::transmission::{SessionSettings, TorrentInfo};
use torrenter_core::wanted::*;
use torrenter_core::why::{self, SeedGoal, eta_text};
use torrenter_core::{format_duration, format_size, format_speed, format_time_ago};

actions!(properties, [NextTab, PrevTab]);

pub const CONTEXT: &str = "Properties";
const REFRESH_INTERVAL: Duration = Duration::from_secs(3);
/// Toliko se posle klika na prekidač veruje njemu, a ne odgovoru daemona
const SWITCH_WAIT: Duration = Duration::from_secs(6);
/// Linux .limit-indicator
use crate::list::LIMIT_COLOR;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Info = 0,
    Limits = 4,
}

const TABS: [(char, &str); 6] = [
    (icon::INFO, "Info"),
    (icon::PEOPLE, "Peers"),
    (icon::NETWORK, "Trackers"),
    (icon::FOLDER, "Files"),
    (icon::SPEED_MEDIUM, "Limits"),
    (icon::HEALTH, "Health"),
];

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("ctrl-pagedown", NextTab, Some(CONTEXT)),
        KeyBinding::new("ctrl-pageup", PrevTab, Some(CONTEXT)),
    ]);
}

/// Health › Session Config: jednom pri otvaranju (port-test pita spoljni server)
enum Session {
    Loading,
    Loaded(SessionSettings, PortStatus),
    Unavailable,
}

pub struct PropertiesView {
    id: i32,
    /// Naslov dijaloga (crta ga `dialog_tabs`)
    title: String,
    torrent: TorrentInfo,
    /// Osvežavanje liste u glavnom prozoru (posle izmene)
    app_refresh: tokio::sync::mpsc::UnboundedSender<()>,
    /// (downloaded_ever, uploaded_ever) kad ga je aplikacija prvi put videla — „Session“
    session_base: (i64, i64),
    app_start: i64,
    tab: usize,
    /// Torrent je obrisan dok je dijalog otvoren
    gone: bool,
    // Files
    tree: Option<FileTree>,
    folder: Vec<String>,
    free_space: Option<i64>,
    /// „Download in order“ koji daemon još nije potvrdio
    order_chosen: Option<(bool, Instant)>,
    // Trackers
    /// Obrisani trackeri: ostaju sakriveni i u odgovoru koji je krenuo pre brisanja
    trackers_removed: HashSet<i32>,
    /// Šta Undo vraća dok je obaveštenje na ekranu
    trackers_undo: Rc<RefCell<Vec<String>>>,
    tracker_url: Entity<InputState>,
    adding_tracker: bool,
    // Limits
    dl_on: bool,
    ul_on: bool,
    dl_input: Entity<InputState>,
    ul_input: Entity<InputState>,
    limit_generation: u64,
    // Health
    session: Session,
    refresh_tx: tokio::sync::mpsc::UnboundedSender<()>,
    focus: FocusHandle,
    page_scroll: ScrollHandle,
    /// U bočnoj traci (izgled Tabs); `None` = dijalog
    panel: Option<panel::Panel>,
    _subscriptions: Vec<Subscription>,
}

impl PropertiesView {
    /// Dijalog: sam osvežava torrent dok je otvoren
    fn new_dialog(
        torrent: TorrentInfo,
        tab: Tab,
        app_refresh: tokio::sync::mpsc::UnboundedSender<()>,
        session_base: (i64, i64),
        app_start: i64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (refresh_tx, refresh_rx) = tokio::sync::mpsc::unbounded_channel();
        let mut this = Self::new(torrent, tab as usize, app_refresh, refresh_tx, session_base, app_start, window, cx);
        // Dijalog pri otvaranju fokusira sebe — fokus u prikaz posle toga (Ctrl+PageUp/Down)
        let handle = this.focus.clone();
        window.defer(cx, move |window, cx| handle.focus(window, cx));
        this.start_refresh(refresh_rx, window, cx);
        this.load_session(window, cx);
        this
    }

    #[allow(clippy::too_many_arguments)]
    /// Bočna traka: podatke donosi `AppView::sync_panel` posle svakog osvežavanja liste
    pub fn new_panel(
        app: WeakEntity<crate::AppView>,
        torrent: TorrentInfo,
        live: panel::Live,
        tab: usize,
        app_refresh: tokio::sync::mpsc::UnboundedSender<()>,
        app_start: i64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut this = Self::new(torrent, tab, app_refresh.clone(), app_refresh, (0, 0), app_start, window, cx);
        this.panel = Some(panel::Panel::new(app, live));
        if let Some(dir) = this.torrent.download_dir.clone() {
            this.load_free_space(dir, cx);
        }
        this
    }

    #[allow(clippy::too_many_arguments)]
    fn new(
        torrent: TorrentInfo,
        tab: usize,
        app_refresh: tokio::sync::mpsc::UnboundedSender<()>,
        refresh_tx: tokio::sync::mpsc::UnboundedSender<()>,
        session_base: (i64, i64),
        app_start: i64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let number = |value: u32, window: &mut Window, cx: &mut Context<Self>| {
            cx.new(|cx| InputState::new(window, cx).placeholder("KB/s").default_value(value.to_string()))
        };
        let dl_input = number(torrent.download_limit.max(1), window, cx);
        let ul_input = number(torrent.upload_limit.max(1), window, cx);
        let tracker_url = cx.new(|cx| InputState::new(window, cx).placeholder("Announce URL"));
        let subscriptions = vec![
            cx.subscribe_in(&dl_input, window, |this, _, e: &InputEvent, _, cx| {
                if matches!(e, InputEvent::Change) {
                    this.schedule_limits(cx);
                }
            }),
            cx.subscribe_in(&ul_input, window, |this, _, e: &InputEvent, _, cx| {
                if matches!(e, InputEvent::Change) {
                    this.schedule_limits(cx);
                }
            }),
            cx.subscribe_in(&tracker_url, window, |this, _, e: &InputEvent, window, cx| match e {
                InputEvent::PressEnter { .. } => this.add_tracker(window, cx),
                InputEvent::Change => cx.notify(),
                _ => {}
            }),
        ];

        let mut this = Self {
            id: torrent.id,
            title: format!("Properties - {}", torrenter_core::truncate_chars(&torrent.name, 40)),
            dl_on: torrent.download_limit_enabled,
            ul_on: torrent.upload_limit_enabled,
            tree: None,
            torrent,
            app_refresh,
            session_base,
            app_start,
            tab,
            gone: false,
            folder: Vec::new(),
            free_space: None,
            order_chosen: None,
            trackers_removed: HashSet::new(),
            trackers_undo: Rc::default(),
            tracker_url,
            adding_tracker: false,
            dl_input,
            ul_input,
            limit_generation: 0,
            session: Session::Loading,
            refresh_tx,
            focus: cx.focus_handle(),
            page_scroll: ScrollHandle::new(),
            panel: None,
            _subscriptions: subscriptions,
        };
        this.rebuild_tree();
        this
    }

    // ── Osvežavanje ─────────────────────────────────────────────────────────

    fn start_refresh(&mut self, mut rx: tokio::sync::mpsc::UnboundedReceiver<()>, window: &mut Window, cx: &mut Context<Self>) {
        let id = self.id;
        cx.spawn_in(window, async move |this, cx| {
            loop {
                let result = rpc::call(move |mut c| async move {
                    let r = match tokio::time::timeout(Duration::from_secs(5), c.get_torrent_details(id)).await {
                        Ok(r) => r,
                        Err(_) => Err(anyhow::anyhow!("Transmission did not respond within 5 s")),
                    };
                    (c, r)
                })
                .await;
                let need_space = match this.update(cx, |this, cx| this.apply(result, cx)) {
                    Ok(dir) => dir,
                    Err(_) => break,
                };
                if let Some(dir) = need_space {
                    let space = rpc::call(move |mut c| async move {
                        let r = c.free_space(&dir).await;
                        (c, r)
                    })
                    .await;
                    if this
                        .update(cx, |this, cx| {
                            this.free_space = space.ok();
                            cx.notify();
                        })
                        .is_err()
                    {
                        break;
                    }
                }
                let closed = {
                    let timer = cx.background_executor().timer(REFRESH_INTERVAL);
                    let trigger = rx.recv();
                    futures::pin_mut!(timer, trigger);
                    matches!(futures::future::select(timer, trigger).await, futures::future::Either::Right((None, _)))
                };
                if closed {
                    break;
                }
                while rx.try_recv().is_ok() {}
            }
        })
        .detach();
    }

    /// Novi detalji; vraća folder za `free-space` kad prostor još nije poznat
    fn apply(&mut self, result: Result<Option<TorrentInfo>, String>, cx: &mut Context<Self>) -> Option<String> {
        match result {
            Ok(Some(mut t)) => {
                // Odgovor koji je krenuo pre klika na prekidač još ima staru vrednost
                match self.order_chosen {
                    Some((on, at)) if t.sequential_download != Some(on) && at.elapsed() < SWITCH_WAIT => t.sequential_download = Some(on),
                    _ => self.order_chosen = None,
                }
                let files_changed = t.files.as_ref().map(|f| f.len()) != self.torrent.files.as_ref().map(|f| f.len());
                self.torrent = t;
                self.gone = false;
                if files_changed || self.tree.is_none() {
                    self.rebuild_tree();
                } else if let Some(tree) = &mut self.tree {
                    tree.apply_server_data(&self.torrent);
                }
            }
            Ok(None) => self.gone = true,
            Err(e) => eprintln!("⚠️ Properties refresh failed: {}", e),
        }
        cx.notify();
        if self.free_space.is_none() { self.torrent.download_dir.clone() } else { None }
    }

    fn rebuild_tree(&mut self) {
        self.tree = self.torrent.files.as_ref().filter(|f| !f.is_empty()).map(|_| FileTree::from_torrent(&self.torrent));
        if let Some(tree) = &self.tree {
            if tree.folder(&self.folder).is_none() {
                self.folder.clear();
            }
        }
    }

    fn refresh_now(&self) {
        let _ = self.refresh_tx.send(());
        let _ = self.app_refresh.send(());
    }

    fn load_session(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            let result = rpc::call(|mut c| async move {
                let settings = match tokio::time::timeout(Duration::from_secs(5), c.get_session_settings()).await {
                    Ok(r) => r,
                    Err(_) => Err(anyhow::anyhow!("timeout")),
                };
                let r = match settings {
                    Ok(s) => {
                        let port = PortStatus::test(&mut c, &s).await;
                        Ok((s, port))
                    }
                    Err(e) => Err(e),
                };
                (c, r)
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                this.session = match result {
                    Ok((s, port)) => Session::Loaded(s, port),
                    Err(_) => Session::Unavailable,
                };
                cx.notify();
            });
        })
        .detach();
    }

    /// RPC iz dijaloga: greška kao obaveštenje, pa osvežavanje dijaloga i liste
    fn rpc_action<T: Send + 'static>(
        &mut self,
        what: &'static str,
        fut: impl std::future::Future<Output = Result<T, String>> + Send + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.spawn_in(window, async move |this, cx| {
            let result = fut.await;
            let _ = this.update_in(cx, |this, window, cx| {
                if let Err(e) = result {
                    eprintln!("❌ {}: {}", what, e);
                    crate::widgets::notify(Notification::error(format!("{}: {}", what, e)), true, window, cx);
                }
                this.refresh_now();
            });
        })
        .detach();
    }

    pub fn set_tab(&mut self, tab: usize, cx: &mut Context<Self>) {
        if self.tab != tab {
            self.tab = tab;
            self.page_scroll.set_offset(point(px(0.), px(0.)));
        }
        cx.notify();
    }

    // ── Files ───────────────────────────────────────────────────────────────

    fn send_wanted(&mut self, changes: Vec<(Vec<usize>, bool)>, window: &mut Window, cx: &mut Context<Self>) {
        let changes: Vec<(Vec<usize>, bool)> = changes.into_iter().filter(|(ix, _)| !ix.is_empty()).collect();
        if changes.is_empty() {
            return;
        }
        cx.notify();
        let id = self.id;
        self.rpc_action(
            "Change files",
            rpc::call(move |mut c| async move {
                let mut result = Ok(());
                for (indices, wanted) in changes {
                    if let Err(e) = c.set_files_wanted(id, indices, wanted).await {
                        result = Err(e);
                    }
                }
                (c, result)
            }),
            window,
            cx,
        );
    }

    /// Drugi folder se vidi od početka
    fn scroll_files_to_top(&self) {
        let top = point(px(0.), px(0.));
        self.page_scroll.set_offset(top);
        if let Some(panel) = &self.panel {
            panel.files_scroll.set_offset(top);
        }
    }

    fn files_op(&mut self, op: fn(&mut FileTree) -> Vec<(Vec<usize>, bool)>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tree) = &mut self.tree else { return };
        let changes = op(tree);
        self.send_wanted(changes, window, cx);
    }

    // ── Trackers ────────────────────────────────────────────────────────────

    fn reannounce(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let id = self.id;
        self.rpc_action(
            "Update tracker",
            rpc::call(move |mut c| async move {
                let r = c.set_torrent_action(id, "torrent-reannounce").await;
                (c, r)
            }),
            window,
            cx,
        );
    }

    fn add_tracker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let url = self.tracker_url.read(cx).value().trim().to_string();
        if url.is_empty() {
            return;
        }
        self.tracker_url.update(cx, |input, cx| input.set_value("", window, cx));
        self.adding_tracker = false;
        self.add_trackers(vec![url], window, cx);
    }

    /// Posle svake promene se ostali trackeri odmah pitaju ponovo (kao Linux)
    fn add_trackers(&mut self, urls: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        let id = self.id;
        self.rpc_action(
            "Add tracker",
            rpc::call(move |mut c| async move {
                let mut r = Ok(());
                for url in &urls {
                    r = c.add_tracker(id, url).await;
                    if r.is_err() {
                        break;
                    }
                }
                let _ = c.set_torrent_action(id, "torrent-reannounce").await;
                (c, r)
            }),
            window,
            cx,
        );
    }

    fn trackers(&self) -> Vec<details::Tracker> {
        details::trackers(&self.torrent).into_iter().filter(|t| !self.trackers_removed.contains(&t.id)).collect()
    }

    /// Red nestaje odmah, a Transmission stiže za njim
    fn remove_tracker(&mut self, tracker: i32, announce: String, window: &mut Window, cx: &mut Context<Self>) {
        if !self.trackers_removed.insert(tracker) {
            return;
        }
        cx.notify();
        let id = self.id;
        cx.spawn_in(window, async move |this, cx| {
            let result = rpc::call(move |mut c| async move {
                let r = c.remove_tracker(id, tracker).await;
                let _ = c.set_torrent_action(id, "torrent-reannounce").await;
                (c, r)
            })
            .await;
            let _ = this.update_in(cx, |this, window, cx| {
                match result {
                    Ok(()) => this.offer_tracker_undo(announce, window, cx),
                    Err(e) => {
                        this.trackers_removed.remove(&tracker);
                        crate::widgets::notify(Notification::error(format!("Remove tracker: {}", e)), true, window, cx);
                    }
                }
                this.refresh_now();
                cx.notify();
            });
        })
        .detach();
    }

    /// Jedno obaveštenje za sve što je obrisano dok je bilo na ekranu (isti `id` ga zamenjuje)
    fn offer_tracker_undo(&mut self, announce: String, window: &mut Window, cx: &mut Context<Self>) {
        struct Removed;
        let urls = Rc::new(RefCell::new([self.trackers_undo.take(), vec![announce]].concat()));
        self.trackers_undo = urls.clone();
        let text = details::trackers_removed_text(urls.borrow().len());
        let this = cx.weak_entity();
        let note = Notification::new()
            .id::<Removed>()
            .message(text)
            .on_close({
                let urls = urls.clone();
                move |_, _| urls.borrow_mut().clear()
            })
            .action(move |_, _, cx| {
                let (this, urls) = (this.clone(), urls.clone());
                Button::new("undo-tracker").label("Undo").on_click(cx.listener(move |note, _, window, cx| {
                    let urls = urls.take();
                    if !urls.is_empty() {
                        let _ = this.update(cx, |this, cx| this.add_trackers(urls, window, cx));
                    }
                    note.dismiss(window, cx);
                }))
            })
            .autohide(true);
        crate::widgets::notify(note, false, window, cx);
    }

    // ── Limits ──────────────────────────────────────────────────────────────

    fn limit_value(input: &Entity<InputState>, cx: &App) -> Option<u32> {
        input.read(cx).value().trim().parse::<u32>().ok().filter(|v| *v >= 1)
    }

    /// Polje: posle 500 ms bez kucanja (inače svaki taster = RPC)
    fn schedule_limits(&mut self, cx: &mut Context<Self>) {
        self.limit_generation += 1;
        let generation = self.limit_generation;
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(500)).await;
            let _ = this.update(cx, |this, cx| {
                if this.limit_generation == generation {
                    this.apply_limits(cx);
                }
            });
        })
        .detach();
    }

    fn apply_limits(&mut self, cx: &mut Context<Self>) {
        let dl = Self::limit_value(&self.dl_input, cx);
        let ul = Self::limit_value(&self.ul_input, cx);
        // Uključen limit sa neispravnom vrednošću: ne šalji (polje je označeno)
        if (self.dl_on && dl.is_none()) || (self.ul_on && ul.is_none()) {
            return;
        }
        let (dl, ul) = (dl.filter(|_| self.dl_on), ul.filter(|_| self.ul_on));
        let id = self.id;
        cx.spawn(async move |this, cx| {
            let result = rpc::call(move |mut c| async move {
                let r = c.set_torrent_speed_limits(id, dl, ul).await;
                (c, r)
            })
            .await;
            if let Err(e) = result {
                eprintln!("❌ Failed to set torrent speed limits: {}", e);
            }
            // Lista odmah pokaže / skloni ikonicu limita
            let _ = this.update(cx, |this, _| this.refresh_now());
        })
        .detach();
    }
}

impl Render for PropertiesView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let f = fluent(cx).clone();
        if self.panel.is_some() {
            return self.render_panel(&f, window, cx);
        }
        // Linux: 650 × 870, a nikad viši od prozora
        let height = (f32::from(window.viewport_size().height) - 96.).clamp(364., 864.);
        let this = cx.entity().downgrade();
        let page = match self.tab {
            0 => self.info_page(&f),
            1 => self.peers_page(&f),
            2 => self.trackers_page(&f, window, cx),
            3 => self.files_page(&f, window, cx),
            4 => self.limits_page(&f, window, cx),
            _ => self.health_page(&f),
        };
        div()
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &NextTab, _, cx| this.set_tab((this.tab + 1) % TABS.len(), cx)))
            .on_action(cx.listener(|this, _: &PrevTab, _, cx| this.set_tab((this.tab + TABS.len() - 1) % TABS.len(), cx)))
            .h(px(height))
            .w_full()
            .flex()
            .flex_col()
            .font_family(crate::fluent::ui_font())
            .child(div().mx(px(-16.)).pb(s(16.)).child(dialog_tabs("props-tabs", &f, &self.title, &TABS, self.tab, move |ix, _, cx| {
                let _ = this.update(cx, |this, cx| this.set_tab(ix, cx));
            })))
            .when(self.gone, |d| {
                d.child(
                    div()
                        .mb(s(12.))
                        .px(s(12.))
                        .py(s(8.))
                        .rounded(px(8.))
                        .bg(f.critical.opacity(0.12))
                        .text_color(f.critical)
                        .child("This torrent is no longer in Transmission"),
                )
            })
            .child(
                // Scrollbar u desnoj margini dijaloga: ne prekriva kartice (kao MKV Preferences)
                div().relative().flex_1().min_h_0().mr(s(-12.)).child(
                    div()
                        .id(("props-page", self.tab))
                        .size_full()
                        .overflow_y_scroll()
                        .track_scroll(&self.page_scroll)
                        .child(div().flex().flex_col().gap(s(24.)).pb(s(12.)).pr(s(12.)).children(page)),
                )
                .vertical_scrollbar(&self.page_scroll),
            )
            .into_any_element()
    }
}

// ── Tabovi ───────────────────────────────────────────────────────────────────

impl PropertiesView {
    /// Red kartice: u dijalogu uvek iste visine, u bočnoj traci prema visini prozora
    fn row(&self, window: &Window) -> Div {
        match self.panel {
            Some(_) => {
                let height = Density::of(window).row();
                row().min_h(height).h(height).flex_none()
            }
            None => row(),
        }
    }

    fn eta(&self) -> Cell {
        let t = &self.torrent;
        let eta = match t.eta {
            Some(eta) if eta >= 0 => eta_text(eta),
            _ if t.rate_download > 0 => {
                let stats = calculate_wanted_files_stats(t);
                eta_text((stats.wanted_total_size - stats.wanted_downloaded).max(0) / t.rate_download)
            }
            _ => "Unknown".to_string(),
        };
        eta_cell(get_effective_progress(t) >= 1.0, eta)
    }

    /// Da li povezani peer-ovi imaju sve što fali
    fn availability(&self) -> Cell {
        Cell { tooltip: Some(why::AVAILABILITY_TIP.to_string()), ..cell(icon::VIEW_ALL, "Availability", why::availability_text(&self.torrent)) }
    }

    fn info_page(&self, f: &Fluent) -> Vec<AnyElement> {
        let t = &self.torrent;
        let stats = calculate_wanted_files_stats(t);
        let wanted = should_show_wanted_size(t);
        let progress = get_effective_progress(t);
        let size = if wanted { format!("{} ✴️", format_size(stats.wanted_total_size)) } else { format_size(t.total_size) };
        let downloaded = if wanted { format!("{} ✴️", format_size(stats.wanted_downloaded)) } else { format_size(t.downloaded_ever) };
        // Šta znači zvezdica
        let star = |cell: Cell| Cell { tooltip: star_tip(t), ..cell };
        let (d0, u0) = self.session_base;
        let ratio = t.upload_ratio.filter(|r| *r >= 0.0).unwrap_or(if stats.wanted_downloaded > 0 {
            t.uploaded_ever as f64 / stats.wanted_downloaded as f64
        } else {
            0.0
        });
        let now = crate::now();
        let session_time = t.start_date.filter(|d| *d > 0).map(|d| format_duration(now - d.max(self.app_start))).unwrap_or_else(|| "Unknown".into());
        let added = t.added_date.or(t.date_created).filter(|d| *d > 0).map(format_time_ago).unwrap_or_else(|| "Unknown".into());
        let started = if progress >= 1.0 {
            match t.done_date.filter(|d| *d > 0) {
                Some(d) => format!("Completed {}", format_time_ago(d).to_lowercase()),
                None => "Completed".to_string(),
            }
        } else if t.status == 0 {
            "Not started".to_string()
        } else {
            t.start_date.filter(|d| *d > 0).map(format_time_ago).unwrap_or_else(|| "Not started".into())
        };
        let location = t.download_dir.clone().unwrap_or_else(|| "Unknown".into());
        let mut location_cell = cell(icon::FOLDER, "Download Location", location.clone());
        location_cell.tooltip = Some(location);
        let mut name_cell = cell(icon::DOCUMENT, "Torrent file name", t.name.clone());
        name_cell.tooltip = Some(t.name.clone());

        vec![
            group(f, "File Information", None, None, vec![pairs(f, vec![[name_cell]]).into_any_element()], false).into_any_element(),
            group(
                f,
                "General",
                None,
                None,
                vec![pairs(
                    f,
                    vec![
                        [location_cell, cell(icon::INFO, "Status", details::status_text(t.status))],
                        [star(cell(icon::HARD_DRIVE, "Total Size", size)), cell(icon::DOWNLOAD, "Progress", format!("{:.1}% complete", progress * 100.0))],
                    ],
                )
                .into_any_element()],
                false,
            )
            .into_any_element(),
            group(
                f,
                "Transfer Statistics",
                None,
                None,
                vec![pairs(
                    f,
                    vec![
                        [
                            cell(icon::CHEVRON_DOWN, "Download Speed", format_speed(t.rate_download)),
                            cell(icon::CHEVRON_UP, "Upload Speed", format_speed(t.rate_upload)),
                        ],
                        [
                            cell(icon::CHEVRON_DOWN, "Session Downloaded", format_size((t.downloaded_ever - d0).max(0))),
                            star(cell(icon::CHEVRON_DOWN, "Total Downloaded", downloaded)),
                        ],
                        [
                            cell(icon::CHEVRON_UP, "Session Uploaded", format_size((t.uploaded_ever - u0).max(0))),
                            cell(icon::CHEVRON_UP, "Total Uploaded", format_size(t.uploaded_ever)),
                        ],
                        [cell(icon::CLOCK, "Session Time", session_time), cell(icon::SYNC, "Share Ratio", format!("{:.2}", ratio))],
                        {
                            let [_, swarm] = crate::widgets::people_cells(t);
                            [swarm, self.availability()]
                        },
                    ],
                )
                .into_any_element()],
                false,
            )
            .into_any_element(),
            group(
                f,
                "Timeline",
                None,
                None,
                vec![pairs(
                    f,
                    vec![
                        [cell(icon::CALENDAR, "Added", added), cell(icon::PLAY, "Started", started)],
                        [
                            self.eta(),
                            cell(icon::SYNC, "Active Time", t.seconds_downloading.map(format_duration).unwrap_or_else(|| "Unknown".into())),
                        ],
                    ],
                )
                .into_any_element()],
                false,
            )
            .into_any_element(),
        ]
    }

    fn peers_page(&self, f: &Fluent) -> Vec<AnyElement> {
        let peers = details::peers(&self.torrent);
        let seeders = peers.iter().filter(|p| p.is_seeder()).count();
        let summary = group(
            f,
            "Peer Summary",
            None,
            None,
            vec![pairs(
                f,
                vec![[
                    cell(icon::PEOPLE, "Connected Peers", peers.len().to_string()),
                    cell(icon::UPLOAD, "Seeders", seeders.to_string()),
                    cell(icon::DOWNLOAD, "Leechers", (peers.len() - seeders).to_string()),
                ]],
            )
            .into_any_element()],
            false,
        );
        let list = if peers.is_empty() {
            card(f)
                .child(row().child(glyph(icon::PEOPLE).text_color(f.text3)).child(row_title(
                    f,
                    "No active peers",
                    Some("This torrent is not currently connected to any peers"),
                )))
                .into_any_element()
        } else {
            let count = peers.len();
            card(f)
                .overflow_hidden()
                .children(peers.into_iter().enumerate().map(|(i, p)| {
                    let seeder = p.is_seeder();
                    let progress = if seeder {
                        format!("{} Complete", p.circle())
                    } else {
                        format!("{} Progress: {:.1}%", p.circle(), p.progress * 100.0)
                    };
                    row()
                        .when(i + 1 < count, |d| d.border_b_1().border_color(f.divider))
                        .child(glyph(if seeder { icon::UPLOAD } else { icon::DOWNLOAD }).text_color(f.accent))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .py(s(6.))
                                .flex()
                                .flex_col()
                                .child(div().truncate().child(format!(
                                    "{} {} {}",
                                    torrenter_core::countries::get_country_flag(&p.address),
                                    p.address,
                                    p.client_name
                                )))
                                .child(div().text_xs().text_color(f.text2).truncate().child(format!(
                                    "{} • ↓ {} • ↑ {}",
                                    progress,
                                    format_speed(p.rate_to_client),
                                    format_speed(p.rate_to_peer)
                                ))),
                        )
                        .child(div().w(s(80.)).flex_none().child(bar(p.progress as f32, if seeder { f.success } else { f.accent }, f)))
                }))
                .into_any_element()
        };
        let count = details::peers(&self.torrent).len();
        vec![
            summary.into_any_element(),
            group(
                f,
                &format!("Peer List ({} total)", count),
                Some("Sorted by completion: seeders first, then by progress"),
                None,
                vec![list],
                false,
            )
            .into_any_element(),
        ]
    }

    fn trackers_page(&self, f: &Fluent, window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let trackers = self.trackers();
        let actions = group(
            f,
            "Tracker Actions",
            None,
            None,
            vec![row()
                .child(glyph(icon::SYNC).text_color(f.accent))
                .child(row_title(f, "Update Tracker", Some("Force announce to all trackers")))
                .child(Button::new("reannounce").label("Update").on_click(cx.listener(|this, _, window, cx| this.reannounce(window, cx))))
                .into_any_element()],
            true,
        );

        let add = Button::new("add-tracker").label("Add Tracker").on_click(cx.listener(|this, _, window, cx| this.toggle_add_tracker(window, cx)));

        let mut rows: Vec<AnyElement> = Vec::new();
        if self.adding_tracker {
            rows.push(self.add_tracker_row(f, window, cx).into_any_element());
        }
        if trackers.is_empty() {
            rows.push(row().child(row_title(f, "No trackers", Some("Magnet links without trackers use DHT and PEX"))).into_any_element());
        }
        rows.extend(trackers.iter().map(|t| self.tracker_row(t, true, f, window, cx).into_any_element()));
        vec![
            actions.into_any_element(),
            group(
                f,
                &format!("Tracker List ({} total)", trackers.len()),
                Some("Tracker status, refreshed every 3 seconds"),
                Some(add.into_any_element()),
                rows,
                true,
            )
            .into_any_element(),
        ]
    }

    fn toggle_add_tracker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.adding_tracker = !self.adding_tracker;
        if self.adding_tracker {
            let input = self.tracker_url.clone();
            window.defer(cx, move |window, cx| input.update(cx, |i, cx| i.focus(window, cx)));
        }
        cx.notify();
    }

    fn add_tracker_row(&self, f: &Fluent, window: &Window, cx: &mut Context<Self>) -> Div {
        let has_url = !self.tracker_url.read(cx).value().trim().is_empty();
        self.row(window)
            .py(s(8.))
            .child(glyph(icon::NETWORK).text_color(f.text2))
            .child(div().flex_1().min_w_0().child(crate::widgets::text_input(&self.tracker_url, f, window, cx).cleanable(true)))
            .child(
                Button::new("add-tracker-ok")
                    .label("Add")
                    .primary()
                    .disabled(!has_url)
                    .on_click(cx.listener(|this, _, window, cx| this.add_tracker(window, cx))),
            )
    }

    /// Red trackera; `full` = i „Last announce“ i „Working / Failed“ (u bočnoj traci nema mesta)
    fn tracker_row(&self, t: &details::Tracker, full: bool, f: &Fluent, window: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let id = t.id;
        let (title, text) = t.texts(full);
        let announce = t.announce.clone();
        self.row(window)
            .id(("tracker", id as u64))
            .child(glyph(icon::NETWORK).text_color(f.accent).when(!t.working, |g| g.opacity(0.4)))
            .child(
                div()
                    .id(("tracker-text", id as u64))
                    .tip(t.announce.clone())
                    .flex_1()
                    .min_w_0()
                    .py(s(6.))
                    .flex()
                    .flex_col()
                    .child(status_line(Some(t.dot()), title, f))
                    .child(div().text_xs().text_color(f.text2).truncate().child(text)),
            )
            .child(
                // Siva kanta, crvena tek pod mišem (inače bi cela kolona bila crvena)
                Button::new(("tracker-delete", id as u64))
                    .custom(
                        ButtonCustomVariant::new(cx)
                            .foreground(f.text2)
                            .hover_foreground(f.critical)
                            .hover(f.critical.opacity(0.12))
                            .active(f.critical.opacity(0.2)),
                    )
                    .accessibility_label("Remove this tracker")
                    .child(glyph(icon::DELETE))
                    .on_click(cx.listener(move |this, _, window, cx| this.remove_tracker(id, announce.clone(), window, cx))),
            )
    }

    fn files_page(&self, f: &Fluent, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let location = group(f, "Download Location", None, None, vec![self.location_row(f, window).into_any_element()], true);

        let Some(tree) = &self.tree else {
            return vec![
                location.into_any_element(),
                group(
                    f,
                    "File List",
                    None,
                    None,
                    vec![row()
                        .child(row_title(f, "No Files Available", Some("File information is not yet available for this torrent")))
                        .into_any_element()],
                    true,
                )
                .into_any_element(),
            ];
        };
        let mut page = vec![location.into_any_element()];
        let play = self.play_rows(f, window, cx);
        if !play.is_empty() {
            page.push(group(f, "Play", None, None, play, true).into_any_element());
        }
        page.push(group(f, "Content", None, None, vec![content_card(&tree_content(tree), f).into_any_element()], false).into_any_element());
        let (title, description, suffix, rows) = self.file_rows(tree, f, window, cx);
        let list = group(f, &title, description.as_deref(), suffix, rows, true);
        page.push(list.into_any_element());
        page
    }

    fn location_row(&self, f: &Fluent, window: &Window) -> Stateful<Div> {
        let t = &self.torrent;
        let dir = t.download_dir.clone().unwrap_or_else(|| "Unknown".into());
        let space = match self.free_space {
            Some(bytes) => format!("Available Space: {}  •  Click to open folder", format_size(bytes)),
            None => "Click to open folder".to_string(),
        };
        let open_dir = dir.clone();
        self.row(window)
        .id("open-download-dir")
        .cursor_pointer()
        .hover(|s| s.bg(f.subtle_hover))
        .tip(dir.clone())
        .on_click(move |_, _, _| crate::shell::open_folder(std::path::Path::new(&open_dir)))
        .child(glyph(icon::FOLDER).text_color(f.accent))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .py(s(6.))
                .flex()
                .flex_col()
                .child(div().truncate().child(dir.clone()))
                .child(div().text_xs().text_color(f.text2).truncate().child(space)),
        )
        .child(glyph(icon::FOLDER_OPEN).text_color(f.text2))
    }

    /// Šta može da se gleda ili sluša i prekidač „Download in order“; prazno kod torrenta bez
    /// videa i muzike (Linux: `PlayCard`)
    fn play_rows(&self, f: &Fluent, window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let t = &self.torrent;
        let Some(playable) = &t.play else { return Vec::new() };
        let ready = playable.can_start();
        let hover = f.subtle_hover;
        let text = |title: String, about: String| {
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(div().truncate().child(title))
                .child(div().text_xs().text_color(f.text2).truncate().child(about))
        };
        let mut rows = vec![
            self.row(window)
                .id("play-file")
                .tip(if ready { format!("{}\n{}", playable.tooltip(), playable.name()) } else { playable.name().to_string() })
                .when(ready, |d| {
                    d.cursor_pointer().hover(move |s| s.bg(hover)).on_click(cx.listener(|this, _, window, cx| {
                        crate::play::play_torrent(&this.torrent, window, cx);
                    }))
                })
                .child(
                    div()
                        .size(s(28.))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .bg(if ready { f.accent } else { f.text1.opacity(0.1) })
                        .child(glyph(icon::PLAY).text_color(if ready { f.on_accent } else { f.text3 })),
                )
                .child(text(playable.name().to_string(), playable.text(t)))
                .into_any_element(),
        ];
        if play::can_order(t) {
            rows.push(
                self.row(window)
                    .id("play-order")
                    .tip(play::ORDER_TIP)
                    // Ista širina kao dugme iznad, da tekst bude u istoj koloni
                    .child(div().w(s(28.)).flex_none().flex().justify_center().child(glyph(icon::SORT).text_color(f.accent)))
                    .child(text(play::ORDER_TITLE.to_string(), play::ORDER_ABOUT.to_string()))
                    .child(
                        Switch::new("order")
                            .checked(t.sequential_download == Some(true))
                            .on_click(cx.listener(|this, on: &bool, window, cx| this.set_order(*on, window, cx))),
                    )
                    .into_any_element(),
            );
        }
        rows
    }

    fn set_order(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.order_chosen = Some((on, Instant::now()));
        self.torrent.sequential_download = Some(on);
        cx.notify();
        let id = self.id;
        self.rpc_action(
            play::ORDER_TITLE,
            rpc::call(move |mut c| async move {
                let r = c.set_sequential(id, on).await;
                (c, r)
            }),
            window,
            cx,
        );
    }

    /// ⋯ u zaglavlju spiska: izbor svih fajlova odjednom
    fn select_menu(&self, f: &Fluent, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        type Op = fn(&mut FileTree) -> Vec<(Vec<usize>, bool)>;
        const ITEMS: [(&str, Op); 3] = [
            ("Select All", |t| vec![(t.select_all(), true)]),
            ("Select None", |t| vec![(t.select_none(), false)]),
            ("Invert Selection", |t| match t.invert() {
                Some((want, skip)) => vec![(want, true), (skip, false)],
                None => Vec::new(),
            }),
        ];
        let this = cx.weak_entity();
        let trigger = Button::new("select-menu-button").ghost().tooltip("Select files").child(glyph(icon::MORE));
        crate::widgets::shadow_dropdown("select-menu", Anchor::TopRight, trigger, f, window, cx, move |menu, _, _| {
            ITEMS.into_iter().fold(menu, |menu, (label, op)| {
                let this = this.clone();
                menu.item(crate::widgets::menu_item(label).on_click(move |_, window, cx| {
                    let _ = this.update(cx, |this, cx| this.files_op(op, window, cx));
                }))
            })
        })
        .into_any_element()
    }

    /// Spisak otvorenog foldera: naslov, opis, checkbox celog foldera, redovi
    fn file_rows(&self, tree: &FileTree, f: &Fluent, window: &mut Window, cx: &mut Context<Self>) -> (String, Option<String>, Option<AnyElement>, Vec<AnyElement>) {
        let Some(node) = tree.folder(&self.folder) else { return ("File List".to_string(), None, None, Vec::new()) };
        let in_sub = !self.folder.is_empty();
        let single = tree.file_count() == 1;
        let title = if in_sub { node.name.clone() } else { format!("File List ({} total)", tree.file_count()) };
        let description = if in_sub {
            Some(node.path.clone())
        } else if !std::ptr::eq(node, &tree.root) {
            // Jedan folder na vrhu je otvoren odmah (kao Linux)
            Some(format!("📁 {}", node.name))
        } else if !node.folders.is_empty() {
            Some("Click a folder to open it".to_string())
        } else {
            None
        };

        // Podfolder: strelica nazad + checkbox celog foldera (Linux: podstrana)
        let suffix = in_sub.then(|| {
            let indices = node.all_files.clone();
            let check = tree.check(&indices);
            // Desni razmak = padding reda + okvir kartice: ista kolona kao checkbox-ovi ispod
            div()
                .flex()
                .items_center()
                .pr(s(8.))
                .mr(px(1.))
                .child(
                    Checkbox::new("folder-check")
                        .checked(check == Check::All)
                        .indeterminate(check == Check::Some)
                        .tooltip("Download all files in this folder")
                        .on_click(cx.listener(move |this, _: &bool, window, cx| {
                            let Some(tree) = &mut this.tree else { return };
                            let change = tree.toggle_folder(&indices);
                            this.send_wanted(vec![change], window, cx);
                        })),
                )
                .into_any_element()
        });
        // Bez izbora kod jednog fajla; u podfolderu tu stoji njegov checkbox
        let suffix = suffix.or_else(|| (!in_sub && !single).then(|| self.select_menu(f, window, cx)));

        let mut rows: Vec<AnyElement> = Vec::new();
        if in_sub {
            rows.push(
                self.row(window)
                    .id("folder-back")
                    .cursor_pointer()
                    .hover(|s| s.bg(f.subtle_hover))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.folder.pop();
                        this.scroll_files_to_top();
                        cx.notify();
                    }))
                    .child(glyph(icon::BACK).text_color(f.accent))
                    .child(row_title(f, "Back", Some(&if self.folder.len() > 1 { self.folder[self.folder.len() - 2].clone() } else { "File List".to_string() })))
                    .into_any_element(),
            );
        }
        let in_panel = self.panel.is_some();
        for folder in &node.folders {
            let name = folder.name.clone();
            let indices = folder.all_files.clone();
            let st = tree.stats(&indices);
            let check = tree.check(&indices);
            let count = format!("{} file{}", st.file_count, if st.file_count == 1 { "" } else { "s" });
            let about = if st.wanted_count == 0 {
                format!("{count}  •  {}  •  {:.1}%  •  skipped", format_size(st.size), st.downloaded() * 100.0)
            } else {
                let files = if st.wanted_count == st.file_count { count } else { format!("{} of {} files", st.wanted_count, st.file_count) };
                format!("{}  •  {}  •  {:.1}%", files, format_size(st.wanted_size), st.progress() * 100.0)
            };
            let progress = if st.wanted_count == 0 { st.downloaded() } else { st.progress() } as f32;
            rows.push(
                self.row(window)
                    .relative()
                    .when(in_panel, |d| d.child(row_progress(progress, st.wanted_count == 0, f)))
                    .id(SharedString::from(format!("folder-{}", folder.path)))
                    .cursor_pointer()
                    .hover(|s| s.bg(f.subtle_hover))
                    .tip(folder.name.clone())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.folder.push(name.clone());
                        this.scroll_files_to_top();
                        cx.notify();
                    }))
                    .child(row_icon(icon::FOLDER).text_color(f.accent))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .py(s(6.))
                            .flex()
                            .flex_col()
                            .child(div().truncate().child(folder.name.clone()))
                            .child(div().text_xs().text_color(f.text2).truncate().child(about)),
                    )
                    // Strelica ispred: checkbox-ovi foldera i fajlova su u istoj koloni
                    .child(glyph(icon::CHEVRON_RIGHT).text_color(f.text3))
                    .child(
                        div().on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()).child(
                            Checkbox::new(SharedString::from(format!("folder-check-{}", folder.path)))
                                .checked(check == Check::All)
                                .indeterminate(check == Check::Some)
                                .tooltip("Download all files in this folder")
                                .on_click(cx.listener(move |this, _: &bool, window, cx| {
                                    cx.stop_propagation();
                                    let Some(tree) = &mut this.tree else { return };
                                    let change = tree.toggle_folder(&indices);
                                    this.send_wanted(vec![change], window, cx);
                                })),
                        ),
                    )
                    .into_any_element(),
            );
        }
        for &i in &node.files {
            let name = file_name(&tree.names[i]).to_string();
            let progress = tree.file_progress(i);
            let done = progress >= 1.0;
            let wanted = tree.wanted[i];
            let (ch, color) = file_icon(&name, f);
            rows.push(
                self.row(window)
                    .relative()
                    .when(in_panel, |d| d.child(row_progress(progress as f32, !wanted, f)))
                    .id(("file", i as u64))
                    .tip(if done { format!("{name}\nDouble-click to open") } else { name.clone() })
                    .when(done, |d| {
                        d.on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
                            let Some(path) = this.tree.as_ref().and_then(|t| t.names.get(i)).filter(|_| e.click_count() == 2) else { return };
                            crate::play::open(this.torrent.download_dir.clone().unwrap_or_default(), path.clone(), window, cx);
                        }))
                    })
                    .child(row_icon(ch).text_color(color))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .py(s(6.))
                            .flex()
                            .flex_col()
                            .child(div().truncate().child(name))
                            .child(div().text_xs().text_color(f.text2).truncate().child(format!(
                                "{}  •  {:.1}%{}",
                                format_size(tree.lengths[i]),
                                progress * 100.0,
                                if wanted { "" } else { "  •  skipped" }
                            ))),
                    )
                    .when(!in_panel, |d| {
                        let color = if progress >= 1.0 { f.success } else if wanted { f.accent } else { f.text3 };
                        d.child(div().w(s(60.)).flex_none().child(bar(progress as f32, color, f)))
                    })
                    .child(
                        // Dva brza klika na checkbox ne otvaraju fajl
                        div().on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()).child(Checkbox::new(("file-check", i as u64))
                            .checked(wanted)
                            .disabled(single)
                            .tooltip(if single { "Single file torrents cannot be unchecked" } else { "Download this file" })
                            .on_click(cx.listener(move |this, _: &bool, window, cx| {
                                let Some(tree) = &mut this.tree else { return };
                                match tree.toggle_file(i) {
                                    Some((changed, value)) => this.send_wanted(vec![(changed, value)], window, cx),
                                    // Poslednji izabrani fajl ostaje izabran
                                    None => cx.notify(),
                                }
                            }))),
                    )
                    .into_any_element(),
            );
        }
        (title, description, suffix, rows)
    }

    /// Prekidač i polje za svaki smer; `width` = širina polja
    fn limit_rows(&self, f: &Fluent, width: Rems, window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let dl_bad = self.dl_on && Self::limit_value(&self.dl_input, cx).is_none();
        let ul_bad = self.ul_on && Self::limit_value(&self.ul_input, cx).is_none();
        let switch_row = |id: &'static str, title: &str, on: bool, set: fn(&mut Self, bool)| {
            self.row(window)
                .child(row_title(f, title, None))
                .child(Switch::new(id).checked(on).on_click(cx.listener(move |this, on: &bool, _, cx| {
                    set(this, *on);
                    this.apply_limits(cx);
                    cx.notify();
                })))
                .into_any_element()
        };
        let entry_row = |title: &str, input: &Entity<InputState>, on: bool, bad: bool| {
            self.row(window)
                .when(!on, |d| d.opacity(0.5))
                .child(row_title(f, title, bad.then_some("Enter a number of 1 or more")))
                .child(div().w(width).child(crate::widgets::text_input(input, f, window, cx).disabled(!on)))
                .into_any_element()
        };
        vec![
            switch_row("limit-dl", "Limit download speed", self.dl_on, |this, on| this.dl_on = on),
            entry_row("Download speed limit (KB/s)", &self.dl_input, self.dl_on, dl_bad),
            switch_row("limit-ul", "Limit upload speed", self.ul_on, |this, on| this.ul_on = on),
            entry_row("Upload speed limit (KB/s)", &self.ul_input, self.ul_on, ul_bad),
        ]
    }

    fn seed_goal_row(&self, f: &Fluent, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let goal = SeedGoal::of(&self.torrent);
        let this = cx.weak_entity();
        let other = goal.index().is_none().then(|| format!("Now {}", goal.label()));
        self.row(window)
            .child(row_title(f, "Seed up to", other.as_deref()))
            .child(crate::why::seed_goal_choice("seed-goal", &SeedGoal::ALL, goal, f, move |goal, _, cx| {
                let _ = this.update(cx, |this, cx| this.set_seed_goal(goal, cx));
            }))
            .into_any_element()
    }

    fn set_seed_goal(&mut self, goal: SeedGoal, cx: &mut Context<Self>) {
        (self.torrent.seed_ratio_mode, self.torrent.seed_ratio_limit) = match goal {
            SeedGoal::Default => (0, 0.),
            SeedGoal::Ratio(ratio) => (1, ratio),
            SeedGoal::Forever => (2, 0.),
        };
        cx.notify();
        let mut arguments = goal.torrent_arguments();
        arguments["ids"] = serde_json::json!([self.id]);
        cx.spawn(async move |this, cx| {
            let result = rpc::call(move |mut c| async move {
                let r = c.raw_request("torrent-set", arguments).await;
                (c, r)
            })
            .await;
            if let Err(e) = result {
                eprintln!("❌ Failed to set the seeding goal: {}", e);
            }
            let _ = this.update(cx, |this, _| this.refresh_now());
        })
        .detach();
    }

    fn limits_page(&self, f: &Fluent, window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let cfg = AppConfig::load().unwrap_or_default();
        let global = |on: bool, value: u32| if on { format!("{} KB/s", value) } else { "Unlimited".to_string() };
        let rows = self.limit_rows(f, s(140.), window, cx);
        vec![
            group(
                f,
                "Global Speed Limits",
                Some("Current limits from Settings apply to all torrents"),
                None,
                vec![
                    row()
                        .child(glyph(icon::CHEVRON_DOWN).text_color(f.accent))
                        .child(row_title(f, "Download", Some(&global(cfg.download_speed_enabled, cfg.max_download_speed))))
                        .into_any_element(),
                    row()
                        .child(glyph(icon::CHEVRON_UP).text_color(f.accent))
                        .child(row_title(f, "Upload", Some(&global(cfg.upload_speed_enabled, cfg.max_upload_speed))))
                        .into_any_element(),
                ],
                true,
            )
            .into_any_element(),
            group(
                f,
                "Torrent Speed Limits",
                Some("Override global limits for this torrent only"),
                None,
                rows,
                true,
            )
            .into_any_element(),
            group(
                f,
                "Seeding",
                Some("How much of the torrent's size to upload before it stops"),
                None,
                vec![self.seed_goal_row(f, window, cx)],
                true,
            )
            .into_any_element(),
            group(
                f,
                "Legend",
                None,
                None,
                vec![row()
                    .child(img(icons::image(Svg::SpeedLimit, rgb(LIMIT_COLOR).into())).size(s(16.)))
                    .child(row_title(f, "Speed limit active", Some("Shown next to the pause button when this torrent has its own limit")))
                    .into_any_element()],
                true,
            )
            .into_any_element(),
        ]
    }

    fn health_page(&self, f: &Fluent) -> Vec<AnyElement> {
        let t = &self.torrent;
        let a: PeerAnalysis = details::analyze_peers(t);
        let [dht, pex, port, encryption] = match &self.session {
            Session::Loading => std::array::from_fn(|_| ("Loading…".to_string(), None)),
            Session::Unavailable => std::array::from_fn(|_| ("Unavailable".to_string(), None)),
            Session::Loaded(s, port) => health::session(s, port),
        };
        vec![
            group(
                f,
                "Metadata",
                None,
                None,
                vec![pairs(
                    f,
                    vec![
                        [
                            health_cell(icon::DOCUMENT, "Metadata fetch", health::metadata(t)),
                            health_cell(icon::LOCK, "Private torrent", health::private(t)),
                        ],
                        [
                            health_cell(icon::WARNING, "Stalled", health::stalled(t)),
                            health_cell(icon::ERROR, "Error", health::error(t)),
                        ],
                    ],
                )
                .into_any_element()],
                false,
            )
            .into_any_element(),
            group(
                f,
                "Peer Analysis",
                None,
                None,
                vec![pairs(
                    f,
                    vec![
                        [cell(icon::PEOPLE, "Total connected", a.total.to_string()), health_cell(icon::STOP, "Choking us", health::choking(&a))],
                        [cell(icon::DOWNLOAD, "Downloading from", a.downloading.to_string()), cell(icon::LOCK, "Encrypted", a.encrypted.to_string())],
                        [cell(icon::NETWORK, "Via DHT", a.via_dht.to_string()), cell(icon::SYNC, "Via PEX", a.via_pex.to_string())],
                    ],
                )
                .into_any_element()],
                false,
            )
            .into_any_element(),
            group(
                f,
                "Session Config",
                None,
                None,
                vec![pairs(
                    f,
                    vec![
                        [
                            health_cell(icon::NETWORK, "DHT", dht),
                            health_cell(icon::SYNC, "PEX", pex),
                        ],
                        [
                            health_cell(icon::WIFI, "Port", port),
                            health_cell(icon::LOCK, "Encryption", encryption),
                        ],
                    ],
                )
                .into_any_element()],
                false,
            )
            .into_any_element(),
        ]
    }
}

/// Ikonica fajla po tipu (Linux: media accent, PDF crveno, arhive narandžasto, ostalo sivo)
pub(crate) fn file_icon(name: &str, f: &Fluent) -> (char, Hsla) {
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "mkv" | "mp4" | "avi" | "mov" | "webm" | "m4v" | "wmv" | "ts" => (icon::VIDEO, f.accent),
        "mp3" | "flac" | "wav" | "ogg" | "m4a" | "opus" | "aac" => (icon::AUDIO, f.accent),
        "jpg" | "jpeg" | "png" | "gif" | "webp" | "bmp" => (icon::PICTURE, f.accent),
        "iso" | "img" => (icon::DISC, f.accent),
        "pdf" => (icon::DOCUMENT, f.critical),
        "zip" | "rar" | "7z" | "tar" | "gz" | "xz" => (icon::ZIP, rgb(LIMIT_COLOR).into()),
        "srt" | "ass" | "ssa" | "sub" => (icon::SUBTITLE, f.text2),
        _ => (icon::DOCUMENT, f.text2),
    }
}

/// Ikonica reda u bočnoj traci: stalna širina, da linija napretka počne tačno ispod imena
fn tree_content(tree: &FileTree) -> Content {
    Content::new(&tree.names, &tree.lengths, &tree.completed, &tree.wanted)
}

fn row_icon(ch: char) -> Div {
    glyph(ch).w(s(16.))
}

/// Bočna traka: napredak je tanka linija ispod imena (roditelj je `relative`), pa traka pored
/// imena ne uzima širinu. Počinje iza ikonice, a završava se u ravni sa desnom ivicom checkbox-a
/// (fajlovi, trackeri). `dimmed` = preskočen fajl. Linux: progress_row.rs
fn row_progress(progress: f32, dimmed: bool, f: &Fluent) -> Div {
    let color = match dimmed {
        true => f.text1.opacity(0.3),
        // Gotovo je bleđe: u listi se ističu oni koji još preuzimaju
        false => f.accent.opacity(if progress >= 1. { 0.4 } else { 0.8 }),
    };
    div().absolute().left(s(12. + 16. + 12.)).right(s(8.)).bottom(px(3.)).h(px(3.)).rounded_full().bg(f.text1.opacity(0.1)).when(
        progress > 0.,
        |d| d.child(div().h_full().min_w(px(3.)).w(relative(progress.min(1.))).rounded_full().bg(color)),
    )
}

fn bar(progress: f32, color: Hsla, f: &Fluent) -> Div {
    div()
        .w_full()
        .h(px(4.))
        .rounded_full()
        .bg(f.text1.opacity(0.1))
        .child(div().h_full().rounded_full().bg(color).w(relative(progress.clamp(0., 1.))))
}

/// Otvori Properties za torrent iz liste (podaci iz liste odmah, sveži detalji odmah zatim)
pub fn open(app_refresh: tokio::sync::mpsc::UnboundedSender<()>, torrent: TorrentInfo, tab: Tab, session_base: (i64, i64), app_start: i64, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| PropertiesView::new_dialog(torrent, tab, app_refresh, session_base, app_start, window, cx));
    window.open_dialog(cx, move |dialog, _, cx| {
        dialog
            .bg(fluent(cx).chrome_solid)
            // The title is drawn by `dialog_tabs`, on the same surface as the tabs
            .pt(px(0.))
            .w(px(650.))
            .on_ok(|_, _, _| false)
            .content({
                let view = view.clone();
                move |content, _, _| content.child(view.clone())
            })
    });
}
