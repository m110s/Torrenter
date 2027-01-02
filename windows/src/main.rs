//! Torrenter za Windows: GPUI Kit UI nad torrenter-core (ista logika kao GTK verzija).
//!
//! Raspored prati Linux verziju (libadwaita): levo sidebar sa svojom header trakom
//! („Torrenter“, + i glavni meni) i statistikom sesije / izabranog torrenta, desno lista
//! torrenta po sekcijama (Downloading → Waiting → Queued → Stopped → Seeding) sa
//! pretragom, filterom i sortiranjem, dole statusna traka (kornjača, brzine, veza).
//! Instalacija nosi svoj transmission-daemon.exe (bin\), sa svojim folderom i portom 9092.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod about;
mod add;
mod choose_files;
mod clipboard;
mod content_card;
mod density;
mod fixes;
#[allow(dead_code)]
mod fluent;
mod icons;
mod layout;
mod list;
mod piece_map;
mod play;
mod port;
mod properties;
mod remove;
mod rpc;
mod settings;
#[allow(dead_code)]
mod settings_ui;
mod shell;
mod shortcuts;
mod single_instance;
mod site_panel;
mod tiles;
mod tray;
mod sidebar;
mod speed_menu;
mod split_view;
#[allow(dead_code)]
mod widgets;
mod why;
mod window_state;

use fluent::{Fluent, fluent, glyph, icon, s};
use gpui_kit::component::{
    TitleBar, WindowExt as _,
    button::{Button, ButtonVariants as _},
    input::{InputEvent, InputState},
    notification::Notification,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::collections::{HashMap, HashSet};
use std::time::Duration;
use torrenter_core::config::{self, AppConfig};
use torrenter_core::link::Update;
use torrenter_core::sections::{SortCriteria, SortDirection};
use torrenter_core::transmission::{AltSpeed, SessionStats, TorrentInfo};
use widgets::{Tip as _, menu_item};

actions!(
    torrenter,
    [AddFile, AddMagnet, VerifyAll, Reconnect, Settings, TogglePieceMap, ShowShortcuts, About, Quit, ToggleSearch, SelectPrev, SelectNext, RemoveSelected, RemoveSelectedWithData, StartStopSelected, DownloadSelectedLater, OpenSelectedMenu, OpenProperties, HideSidebar, NextPanelTab, PrevPanelTab, ToggleSites, NewSiteTab, CloseSiteTab, NextSiteTab, PrevSiteTab]
);

/// Adwaita HeaderBar
pub const HEADER_HEIGHT: f32 = 47.;
/// Koliko je desna strana title bar-a šira od leve kad je bočna traka sklopljena
/// (dugmad prozora 3 × 34, jedno dugme više, razmaci, minus dugme izgleda levo)
const COLLAPSED_TITLE_OFFSET: f32 = 74.;
/// Dugmad prozora: 3 × 34
const WINDOW_CONTROLS: f32 = 102.;
const REFRESH_INTERVAL: Duration = Duration::from_secs(2);
const LIST_CONTEXT: &str = "TorrentList";
/// Bočna traka je prikazana preko liste
const SIDEBAR_CONTEXT: &str = "SidebarOverlay";
/// Polje za pretragu (Esc ga zatvara i vraća tastaturu u listu)
const SEARCH_CONTEXT: &str = "TorrentSearch";

/// Stanje veze sa daemonom (Linux: DAEMON_STATE + banner)
#[derive(Clone, PartialEq)]
pub enum Connection {
    /// Daemon se pokreće (ili čekamo da se ugasi onaj iz prethodnog pokretanja)
    Starting,
    Connected,
    /// Daemon nije mogao da se pokrene
    Failed(String),
    /// Bili smo povezani, fetch ne uspeva
    Lost(String),
}

pub struct AppView {
    pub torrents: Vec<TorrentInfo>,
    pub stats: Option<SessionStats>,
    pub alt: Option<AltSpeed>,
    pub conn: Connection,
    /// Koliko dugo Transmission ne odgovara (radi, ali čeka disk)
    pub busy: Option<Duration>,
    /// Bar jedan uspešan fetch (prazna lista tada znači „No torrents“)
    pub loaded: bool,
    pub selected: Option<i32>,
    /// Mesto izabranog u listi — posle brisanja se bira torrent na istom mestu
    selected_index: usize,
    pub sort: SortCriteria,
    pub direction: SortDirection,
    pub filter: HashSet<u8>,
    pub search: Entity<InputState>,
    pub search_open: bool,
    /// SlideDown animacije (GtkRevealer) za pretragu i banere
    search_reveal: widgets::Reveal,
    conn_reveal: widgets::Reveal,
    clip_reveal: widgets::Reveal,
    /// Tekst banera ostaje dok se baner zatvara
    conn_shown: String,
    clip_shown: String,
    /// Torrenti za koje je „Download Completed“ već prijavljen (ili su bili gotovi na startu)
    completed_seen: HashSet<i32>,
    /// (downloaded_ever, uploaded_ever) pri prvom viđenju — „Session“ vrednosti
    pub baseline: HashMap<i32, (i64, i64)>,
    pub app_start: i64,
    /// Settings › Open properties with one click (klik na već izabran torrent)
    pub single_click_open: bool,
    /// Brzine cele sesije (↓, ↑) za grafikon u bočnoj traci, najstarija prva
    pub speed_hist: crate::sidebar::SpeedHistory,
    /// Pločice iznad liste (tiles.rs)
    pub show_tiles: bool,
    /// Dugme Classic / Tabs u title bar-u (Settings › Appearance)
    pub show_layout_button: bool,
    /// „What to fix“ (fixes.rs)
    pub problems: Vec<torrenter_core::fixes::Problem>,
    /// Isto za svaki torrent (grafikon u tabovima Info i Limits)
    pub torrent_hist: HashMap<i32, crate::sidebar::SpeedHistory>,
    /// Download Later: ko čeka i koliko se torrenta preuzima
    pub waiting: torrenter_core::pending::Waiting,
    /// Držan Space je jedan pritisak
    key_guard: torrenter_core::pending::KeyGuard,
    /// Izgled bočne trake; menja ga dugme u title bar-u (layout.rs)
    pub layout: layout::SidebarLayout,
    /// Prebacivanje izgleda čeka novu širinu prozora
    fitting: Option<layout::Fitting>,
    /// Izgled Tabs: Properties izabranog torrenta (`None` = nijedan nije izabran)
    pub panel: Option<Entity<properties::PropertiesView>>,
    pub panel_tab: usize,
    /// Torrent sajtovi desno od liste (site_panel)
    pub site_panel: site_panel::SitePanel,
    /// Settings preko cele površine prozora (settings.rs)
    pub settings: Option<Entity<settings::SettingsView>>,
    /// Port dostupan spolja (tab Peers, Settings › Network)
    pub port: port::Port,
    /// Limiti za sve torrente iz podešavanja (KB/s, `None` = bez limita)
    pub global_limits: (Option<u32>, Option<u32>),
    /// Kornjača nikad nije brža od ovoga (`speed_limit::turtle_cap`)
    pub turtle_cap: (Option<u32>, Option<u32>),
    /// Otvoren meni za brzinu
    speed_menu: Option<Entity<speed_menu::SpeedMenu>>,
    /// Bočna traka u uskom prozoru (sklopljena, prikazuje se preko liste)
    split_view: split_view::SplitView,
    /// Sklopljene sekcije liste (`section_rank`), čuvaju se u config-u
    pub collapsed: HashSet<u8>,
    /// Meni desnog klika je otvoren (bez tooltip-a reda preko njega)
    pub menu_open: bool,
    /// Meni desnog klika: sopstveni umesto `context_menu`, da bi imao senku (list.rs)
    pub ctx_menu: Option<list::CtxMenu>,
    /// Piece map je otvoren dok postoji kanal (njegova petlja osvežavanja)
    pieces_tx: Option<tokio::sync::mpsc::UnboundedSender<()>>,
    pieces: Option<piece_map::Pieces>,
    /// Animacija panela (kao Rename u MKV Processor-u): zatvara se još CLOSE_DURATION
    piece_map_closing: bool,
    piece_map_anim: u64,
    /// Clipboard banner: poslednji viđeni tekst i magnet koji se nudi
    clip_last: String,
    clip_offer: Option<String>,
    /// Tray ikonica (Settings › Keep running in the tray)
    tray: Option<tray::Tray>,
    refresh_tx: tokio::sync::mpsc::UnboundedSender<()>,
    pub list_scroll: ScrollHandle,
    pub list_focus: FocusHandle,
    focus: FocusHandle,
    dark: bool,
    mica: bool,
    _subscriptions: Vec<Subscription>,
}

impl AppView {
    fn new(
        dark: bool,
        mica: bool,
        messages: Option<futures::channel::mpsc::UnboundedReceiver<String>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let cfg = AppConfig::load().unwrap_or_default();
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search torrents"));
        let subscriptions = vec![
            cx.observe_window_appearance(window, |this: &mut Self, window, cx| this.apply_theme(window, cx)),
            cx.observe_window_bounds(window, |this: &mut Self, _, _| this.site_panel_moved()),
            cx.observe_window_activation(window, |this: &mut Self, window, cx| {
                if window.is_window_active() {
                    this.check_clipboard(cx);
                }
            }),
            cx.subscribe_in(&search, window, |_, _, e: &InputEvent, _, cx| {
                if matches!(e, InputEvent::Change | InputEvent::Focus | InputEvent::Blur) {
                    cx.notify();
                }
            }),
        ];
        let (refresh_tx, refresh_rx) = tokio::sync::mpsc::unbounded_channel();
        let focus = cx.focus_handle();
        let list_focus = cx.focus_handle();
        list_focus.focus(window, cx);
        let app_start = now();

        let mut this = Self {
            torrents: Vec::new(),
            stats: None,
            alt: None,
            conn: Connection::Starting,
            busy: None,
            loaded: false,
            selected: None,
            selected_index: 0,
            sort: SortCriteria::from_string(&cfg.sort_criteria),
            direction: SortDirection::from_string(&cfg.sort_direction),
            filter: HashSet::new(),
            search,
            search_open: false,
            search_reveal: Default::default(),
            conn_reveal: Default::default(),
            clip_reveal: Default::default(),
            conn_shown: String::new(),
            clip_shown: String::new(),
            completed_seen: HashSet::new(),
            baseline: HashMap::new(),
            app_start,
            single_click_open: cfg.single_click_open,
            speed_hist: Default::default(),
            show_tiles: cfg.show_tiles,
            show_layout_button: cfg.show_layout_button,
            problems: Vec::new(),
            torrent_hist: HashMap::new(),
            waiting: Default::default(),
            key_guard: Default::default(),
            layout: layout::SidebarLayout::from_config(&cfg.sidebar_layout),
            fitting: None,
            panel: None,
            panel_tab: 0,
            site_panel: site_panel::SitePanel::load(&cfg),
            settings: None,
            port: Default::default(),
            global_limits: torrenter_core::details::global_limits(&cfg),
            turtle_cap: torrenter_core::speed_limit::turtle_cap(&cfg),
            speed_menu: None,
            split_view: Default::default(),
            collapsed: cfg.collapsed_sections.iter().copied().collect(),
            menu_open: false,
            ctx_menu: None,
            pieces_tx: None,
            pieces: None,
            piece_map_closing: false,
            piece_map_anim: 0,
            clip_last: String::new(),
            clip_offer: None,
            tray: None,
            refresh_tx,
            list_scroll: ScrollHandle::new(),
            list_focus,
            focus,
            dark,
            mica,
            _subscriptions: subscriptions,
        };
        this.start_refresh_loop(refresh_rx, window, cx);
        if cfg.close_to_tray && tray::is_available() {
            this.start_tray(window, cx);
        }
        this.set_show_tiles(cfg.show_tiles, cx);
        // Zatvaranje prozora: sa tray-om samo sakrij, inače izlaz (gasi naš daemon)
        let view = cx.entity().downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            let to_tray = view
                .update(cx, |this, cx| {
                    window_state::save(this.bounds_without_panel(window));
                    this.close_site_panel_now(window, cx);
                    this.hide_to_tray()
                })
                .unwrap_or(false);
            if to_tray {
                tray::hide_window(window);
                return false;
            }
            torrenter_core::history::save();
            torrenter_core::daemon::stop_daemon_if_started_by_us();
            true
        });

        // torrenter.exe <magnet | .torrent> („Open with“, magnet linkovi iz pregledača)
        if let Some(arg) = std::env::args().nth(1) {
            this.open_argument(arg, window, cx);
        }
        // Sledeća pokretanja (single instance): prozor napred, Add Torrent sa argumentom
        if let Some(mut messages) = messages {
            cx.spawn_in(window, async move |this, cx| {
                use futures::StreamExt as _;
                while let Some(message) = messages.next().await {
                    let ok = this.update_in(cx, |this, window, cx| {
                        tray::show_window(window);
                        if !message.is_empty() {
                            this.open_argument(message, window, cx);
                        }
                    });
                    if ok.is_err() {
                        break;
                    }
                }
            })
            .detach();
        }
        this
    }

    // ── Osvežavanje ─────────────────────────────────────────────────────────

    /// Pokreni daemon, pa osvežavaj na 2 s ili odmah na `refresh()` (Linux: REFRESH_TRIGGER).
    /// Jedan potrošač: fetch-ovi idu jedan za drugim, više zahteva tokom fetch-a = jedan.
    fn start_refresh_loop(
        &mut self,
        mut rx: tokio::sync::mpsc::UnboundedReceiver<()>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.spawn_in(window, async move |this, cx| {
            Self::start_daemon(&this, cx).await;
            loop {
                let Ok(selected) = this.read_with(cx, |this, _| this.selected) else { break };
                let url = config::transmission_url();
                // Dok Transmission čeka disk, čekamo i mi: lista ostaje, a statusna traka to kaže
                let mut updates = torrenter_core::link::refresh(rpc::RUNTIME.handle(), url, selected);
                let result = loop {
                    match updates.recv().await {
                        Some(Update::Waiting(quiet)) => {
                            let _ = this.update(cx, |this, cx| {
                                this.busy = Some(quiet);
                                cx.notify();
                            });
                        }
                        Some(Update::Done(result)) => break result,
                        None => break Err("The request was cancelled".into()),
                    }
                };

                let Ok(pending_check) = this.update_in(cx, |this, window, cx| {
                    let pending = this.apply_snapshot(result, cx);
                    this.sync_speed_menu(window, cx);
                    this.settle_turtle(window, cx);
                    this.sync_panel(window, cx);
                    pending
                }) else {
                    break;
                };
                // Pending red: pokreni prvi kad padne broj aktivnih (RPC, isto kao Linux)
                if let Some(torrents) = pending_check {
                    let url = config::transmission_url();
                    rpc::run(async move { torrenter_core::pending::check_and_start_auto_resume(&url, &torrents).await }).await;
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

    /// Blokirajuće pokretanje daemona u pozadinskoj niti; dok čeka, UI se osvežava
    /// (poruka „Previous Transmission session is still closing…“)
    async fn start_daemon(this: &WeakEntity<Self>, cx: &mut AsyncWindowContext) {
        let ticker = {
            let this = this.clone();
            cx.spawn(async move |cx| loop {
                cx.background_executor().timer(Duration::from_millis(500)).await;
                let Ok(starting) = this.update(cx, |this, cx| {
                    cx.notify();
                    this.conn == Connection::Starting
                }) else {
                    break;
                };
                if !starting {
                    break;
                }
            })
        };
        let result = cx
            .background_spawn(async { torrenter_core::daemon::ensure_daemon_running().map_err(|e| e.to_string()) })
            .await;
        drop(ticker);
        let _ = this.update(cx, |this, cx| {
            match result {
                Ok(()) => this.conn = Connection::Connected,
                Err(e) => {
                    eprintln!("❌ {}", e);
                    this.conn = Connection::Failed(e);
                }
            }
            cx.notify();
        });
    }

    /// Rezultat fetch-a → stanje; vraća listu za pending proveru
    fn apply_snapshot(
        &mut self,
        result: Result<torrenter_core::fetch::Snapshot, String>,
        cx: &mut Context<Self>,
    ) -> Option<Vec<TorrentInfo>> {
        self.busy = None;
        match result {
            Ok(snap) => {
                self.conn = Connection::Connected;
                self.loaded = true;
                for t in &snap.torrents {
                    self.baseline.entry(t.id).or_insert((t.downloaded_ever, t.uploaded_ever));
                }
                self.torrents = snap.torrents;
                self.waiting = torrenter_core::pending::Waiting::of(&self.torrents);
                self.stats = snap.stats;
                let (down, up) = self.session_speeds();
                self.speed_hist.push(down, up);
                self.torrent_hist.retain(|id, _| self.torrents.iter().any(|t| t.id == *id));
                for t in &self.torrents {
                    self.torrent_hist.entry(t.id).or_default().push(t.rate_download, t.rate_upload);
                }
                // Settings ih upisuje samo u config
                if let Ok(cfg) = AppConfig::load() {
                    self.global_limits = torrenter_core::details::global_limits(&cfg);
                    self.turtle_cap = torrenter_core::speed_limit::turtle_cap(&cfg);
                    self.find_problems(&cfg.hidden_problems);
                }
                if snap.alt_speed.is_some() {
                    self.alt = snap.alt_speed;
                }
                self.keep_selection(cx);
                self.check_completions(cx);
                self.check_clipboard(cx);
                self.update_tray();
                cx.notify();
                Some(self.torrents.clone())
            }
            Err(e) => {
                // Dok se daemon pokreće greška je očekivana; posle neuspelog starta ostaje ta poruka
                if matches!(self.conn, Connection::Connected | Connection::Lost(_)) {
                    if self.conn == Connection::Connected {
                        eprintln!("⚠️ Fetch failed: {}", e);
                    }
                    self.conn = Connection::Lost(e);
                    cx.notify();
                }
                None
            }
        }
    }

    /// Izabrani torrent nestao (obrisan) ili ga nema → torrent na istom mestu u listi
    /// (sledeći, ili prethodni kad je obrisan poslednji). Linux: SingleSelection autoselect.
    pub fn keep_selection_public(&mut self, cx: &App) {
        self.keep_selection(cx);
    }

    fn keep_selection(&mut self, cx: &App) {
        let before = self.selected;
        self.keep_selection_inner(cx);
        if self.selected != before {
            self.pieces_changed();
        }
    }

    fn keep_selection_inner(&mut self, cx: &App) {
        let visible = self.visible_ids(cx);
        match self.selected.and_then(|id| visible.iter().position(|v| *v == id)) {
            Some(ix) => self.selected_index = ix,
            None => {
                if visible.is_empty() {
                    self.selected = None;
                } else {
                    let ix = self.selected_index.min(visible.len() - 1);
                    self.selected = Some(visible[ix]);
                    self.selected_index = ix;
                }
            }
        }
    }

    /// Odmah osveži (posle akcije), bez čekanja 2 s
    pub fn refresh(&self) {
        let _ = self.refresh_tx.send(());
    }

    /// Sort / filter / pretraga: sačuvaj u config (sort) i prikaži odmah, bez RPC-a
    pub fn view_changed(&mut self, cx: &mut Context<Self>) {
        if let Ok(mut cfg) = AppConfig::load() {
            if cfg.sort_criteria != self.sort.as_str() || cfg.sort_direction != self.direction.as_str() {
                cfg.sort_criteria = self.sort.as_str().to_string();
                cfg.sort_direction = self.direction.as_str().to_string();
                let _ = cfg.save();
            }
        }
        self.keep_selection(cx);
        cx.notify();
    }

    fn reconnect(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.conn == Connection::Starting {
            return;
        }
        self.conn = Connection::Starting;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_spawn(async { torrenter_core::daemon::reconnect().map_err(|e| e.to_string()) })
                .await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(()) => this.conn = Connection::Connected,
                    Err(e) => this.conn = Connection::Failed(e),
                }
                this.refresh();
                cx.notify();
            });
        })
        .detach();
    }

    // ── Izbor ───────────────────────────────────────────────────────────────

    pub fn select(&mut self, id: i32, cx: &mut Context<Self>) {
        if self.selected != Some(id) {
            self.selected = Some(id);
            self.keep_selection(cx);
            self.pieces_changed();
            // Detalji izabranog torrenta (sidebar) stižu sa sledećim fetch-om — odmah
            self.refresh();
            cx.notify();
        }
    }

    fn move_selection(&mut self, delta: i32, cx: &mut Context<Self>) {
        let visible = self.visible_ids(cx);
        if visible.is_empty() {
            return;
        }
        let current = self.selected.and_then(|id| visible.iter().position(|v| *v == id));
        let next = match current {
            Some(ix) => (ix as i32 + delta).clamp(0, visible.len() as i32 - 1) as usize,
            None => 0,
        };
        self.show_in_list(visible[next], cx);
    }

    /// Prikaži torrent koji možda nije u listi: sklopljena sekcija se otvori, a pretraga i filter
    /// se ne diraju — tada samo kaže zašto se torrent ne vidi
    pub fn find_in_list(&mut self, id: i32, window: &mut Window, cx: &mut Context<Self>) {
        let Some(rank) = self.visible(cx).iter().find(|t| t.id == id).map(|t| torrenter_core::sections::section_rank(t)) else {
            if self.torrents.iter().any(|t| t.id == id) {
                let note = Notification::info(torrenter_core::sections::HIDDEN_TORRENT);
                crate::widgets::notify(note, false, window, cx);
            }
            return;
        };
        if self.collapsed.contains(&rank) {
            self.toggle_section(rank, cx);
        }
        self.show_in_list(id, cx);
    }

    /// Izaberi torrent i pomeri listu do njega
    pub fn show_in_list(&mut self, id: i32, cx: &mut Context<Self>) {
        self.select(id, cx);
        if let Some(slot) = self.scroll_slot(id, cx) {
            self.list_scroll.scroll_to_item(slot);
        }
    }

    pub fn selected_torrent(&self) -> Option<&TorrentInfo> {
        let id = self.selected?;
        self.torrents.iter().find(|t| t.id == id)
    }

    // ── Akcije nad torrentima ───────────────────────────────────────────────

    /// RPC pa odmah osvežavanje; greška kao obaveštenje
    pub fn run_action<T: Send + 'static>(
        &mut self,
        what: &'static str,
        fut: impl std::future::Future<Output = Result<T, String>> + Send + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.spawn_in(window, async move |this, cx| {
            let result = rpc::run(fut).await.unwrap_or_else(|| Err("The request was cancelled".into()));
            let _ = this.update_in(cx, |this, window, cx| {
                if let Err(e) = result {
                    eprintln!("❌ {}: {}", what, e);
                    crate::widgets::notify(Notification::error(format!("{}: {}", what, e)), true, window, cx);
                }
                this.refresh();
            });
        })
        .detach();
    }

    pub fn start_stop(&mut self, t: &TorrentInfo, window: &mut Window, cx: &mut Context<Self>) {
        let start = t.status == 0;
        // Torrent sa greškom se ne pokreće — prikaži grešku (kao Linux)
        if start && t.error > 0 {
            let msg = if t.error_string.is_empty() { "Unknown error".to_string() } else { t.error_string.clone() };
            crate::widgets::notify(Notification::error(format!("Cannot start torrent: {}", msg)), true, window, cx);
            return;
        }
        let (id, pending) = (t.id, torrenter_core::pending::has_pending_label(&t.labels));
        let url = config::transmission_url();
        self.run_action(
            if start { "Start" } else { "Stop" },
            async move { torrenter_core::pending::start_stop(&url, id, start, pending).await.map_err(|e| e.to_string()) },
            window,
            cx,
        );
    }

    /// Stopiraj torrent koji se preuzima; krenuće sam kad se neki drugi završi
    pub fn download_later(&mut self, id: i32, window: &mut Window, cx: &mut Context<Self>) {
        let url = config::transmission_url();
        cx.spawn_in(window, async move |this, cx| {
            let result = rpc::run(async move { torrenter_core::pending::download_later(&url, id).await.map_err(|e| e.to_string()) })
                .await
                .unwrap_or_else(|| Err("The request was cancelled".into()));
            let _ = this.update_in(cx, |this, window, cx| {
                match result {
                    Ok(true) => {}
                    Ok(false) => crate::widgets::notify(
                        Notification::info(torrenter_core::pending::LATER_BLOCKED),
                        false,
                        window,
                        cx,
                    ),
                    Err(e) => crate::widgets::notify(Notification::error(format!("Download Later: {}", e)), true, window, cx),
                }
                this.refresh();
            });
        })
        .detach();
    }

    /// Update Tracker (Linux: context meni › torrent-reannounce)
    pub fn reannounce(&mut self, id: i32, window: &mut Window, cx: &mut Context<Self>) {
        self.run_action(
            "Update Tracker",
            rpc::call(move |mut c| async move {
                let r = c.set_torrent_action(id, "torrent-reannounce").await;
                (c, r)
            }),
            window,
            cx,
        );
    }

    /// Uporedi fajlove na disku sa torrentom (`None` = svi); oštećeni delovi se ponovo preuzimaju
    pub fn verify(&mut self, id: Option<i32>, window: &mut Window, cx: &mut Context<Self>) {
        self.run_action(
            "Verify",
            rpc::call(move |mut c| async move {
                let ids = id.map_or(serde_json::json!({}), |id| serde_json::json!({ "ids": [id] }));
                let r = c.raw_request("torrent-verify", ids).await;
                (c, r)
            }),
            window,
            cx,
        );
    }

    /// Verify All čita sve fajlove sa diska (satima), zato pita
    fn ask_verify_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use torrenter_core::details::{VERIFY_ALL_TITLE, verify_all_text};
        if window.has_active_dialog(cx) || self.torrents.is_empty() {
            return;
        }
        let text = verify_all_text(&self.torrents);
        let view = cx.entity().downgrade();
        window.open_alert_dialog(cx, move |alert, _, cx| {
            let view = view.clone();
            alert
                .bg(fluent(cx).card)
                .confirm()
                .title(VERIFY_ALL_TITLE)
                .description(text.clone())
                .ok_text("Verify All")
                .on_ok(move |_, window, cx| {
                    let _ = view.update(cx, |this, cx| this.verify(None, window, cx));
                    true
                })
        });
    }

    /// „Download Completed“ (Linux: torrent_list/refresh.rs): obaveštenje kad torrent
    /// završi preuzimanje. Prvih 30 s se završeni samo beleže (bez obaveštenja za
    /// torrente koji su već bili gotovi); merilo je ukupni napredak, ne wanted fajlovi.
    fn check_completions(&mut self, cx: &mut Context<Self>) {
        let startup = now() - self.app_start < 30;
        for t in &self.torrents {
            if t.percent_done >= 1.0 && t.status == 6 {
                if self.completed_seen.insert(t.id) && !startup {
                    cx.show_system_notification(SystemNotification {
                        tag: "download-completed".into(),
                        title: "Download Completed".into(),
                        body: torrenter_core::truncate_chars(&t.name, 50).into(),
                        actions: Vec::new(),
                    });
                }
            } else if t.percent_done < 1.0 && !matches!(t.status, 1 | 2) {
                // (Tokom provere napredak privremeno pada: to nije novo preuzimanje)
                self.completed_seen.remove(&t.id);
            }
        }
    }

    pub fn set_priority(&mut self, id: i32, priority: i32, window: &mut Window, cx: &mut Context<Self>) {
        self.run_action(
            "Set priority",
            rpc::call(move |mut c| async move {
                let name = match priority {
                    1 => "high",
                    -1 => "low",
                    _ => "normal",
                };
                let r = c.set_torrent_priority(id, name).await;
                (c, r)
            }),
            window,
            cx,
        );
    }

    pub fn copy_magnet(&mut self, id: i32, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |_, cx| {
            let result = rpc::call(move |mut c| async move {
                let r = c.get_magnet_link(id).await;
                (c, r)
            })
            .await;
            let _ = cx.update(|window, cx| match result {
                Ok(Some(link)) => {
                    cx.write_to_clipboard(ClipboardItem::new_string(link));
                    crate::widgets::notify(Notification::success("Magnet link copied"), false, window, cx);
                }
                Ok(None) => crate::widgets::notify(Notification::error("No magnet link for this torrent"), true, window, cx),
                Err(e) => crate::widgets::notify(Notification::error(format!("Copy Magnet Link: {}", e)), true, window, cx),
            });
        })
        .detach();
    }

    /// Folder torrenta u Explorer-u (fajl / folder torrenta izabran, ako postoji)
    pub fn open_folder(&self, t: &TorrentInfo) {
        let Some(dir) = t.download_dir.clone().or_else(|| AppConfig::load().ok().map(|c| c.download_dir.display().to_string())) else {
            return;
        };
        let item = std::path::Path::new(&dir).join(&t.name);
        if item.exists() {
            shell::show_in_explorer(&item);
        } else {
            shell::open_folder(std::path::Path::new(&dir));
        }
    }

    /// Magnet link ili putanja do .torrent fajla sa komandne linije
    fn open_argument(&mut self, arg: String, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.entity().downgrade();
        window.defer(cx, move |window, cx| {
            let initial = if arg.starts_with("magnet:") {
                add::Initial::Link(torrenter_core::magnet::normalize_magnet(&arg))
            } else {
                add::Initial::File(std::path::PathBuf::from(arg))
            };
            add::open(this, initial, window, cx);
        });
    }

    fn open_add(&mut self, focus_file: bool, window: &mut Window, cx: &mut Context<Self>) {
        if window.has_active_dialog(cx) {
            return;
        }
        let initial = if focus_file { add::Initial::Browse } else { add::Initial::Empty };
        add::open(cx.entity().downgrade(), initial, window, cx);
    }

    /// Properties izabranog / datog torrenta (dupli klik, Enter, meni, ikonica limita): dijalog,
    /// a u izgledu Tabs su već u bočnoj traci — izaberi torrent i prikaži traku ako je sklopljena
    pub fn open_properties(&mut self, id: i32, tab: properties::Tab, window: &mut Window, cx: &mut Context<Self>) {
        if window.has_active_dialog(cx) {
            return;
        }
        if self.layout == layout::SidebarLayout::Tabs {
            self.select(id, cx);
            if tab == properties::Tab::Limits {
                self.set_panel_tab(properties::panel::TAB_LIMITS, cx);
            }
            self.reveal_sidebar(window, cx);
            return;
        }
        let Some(t) = self.torrents.iter().find(|t| t.id == id).cloned() else { return };
        let base = self.baseline.get(&id).copied().unwrap_or((t.downloaded_ever, t.uploaded_ever));
        properties::open(self.refresh_tx.clone(), t, tab, base, self.app_start, window, cx);
    }

    // ── Tray ────────────────────────────────────────────────────────────────

    pub fn start_tray(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.tray.is_some() {
            return;
        }
        let (tx, mut rx) = futures::channel::mpsc::unbounded();
        self.tray = tray::Tray::start(tx);
        if self.tray.is_none() {
            eprintln!("⚠️ Tray icon could not start");
            return;
        }
        self.update_tray();
        cx.spawn_in(window, async move |this, cx| {
            use futures::StreamExt as _;
            while let Some(event) = rx.next().await {
                let ok = this.update_in(cx, |this, window, cx| match event {
                    tray::TrayEvent::Show => tray::show_window(window),
                    tray::TrayEvent::ResumeAll => this.all_torrents("torrent-start", window, cx),
                    tray::TrayEvent::PauseAll => this.all_torrents("torrent-stop", window, cx),
                    tray::TrayEvent::AltSpeed(on) => this.set_alt_speed(on, window, cx),
                    tray::TrayEvent::Quit => this.quit(window, cx),
                });
                if ok.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    /// Opcija isključena: ikonica nestaje (Drop), zatvaranje prozora opet gasi aplikaciju
    pub fn stop_tray(&mut self) {
        self.tray = None;
    }

    /// Zatvaranje prozora sa tray-om: jednom po pokretanju obaveštenje da aplikacija radi
    fn hide_to_tray(&mut self) -> bool {
        static NOTIFIED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        let Some(tray) = &self.tray else { return false };
        if !NOTIFIED.swap(true, std::sync::atomic::Ordering::SeqCst) {
            tray.notify(
                "Torrenter is still running",
                "Torrents keep downloading. Open the window or quit from the tray icon.",
            );
        }
        true
    }

    fn update_tray(&self) {
        let Some(tray) = &self.tray else { return };
        let (down, up) = self.torrents.iter().fold((0, 0), |(d, u), t| (d + t.rate_download, u + t.rate_upload));
        tray.update(
            &format!("Torrenter\n↓ {} · ↑ {}", torrenter_core::format_speed(down), torrenter_core::format_speed(up)),
            self.alt.map(|a| a.enabled),
        );
    }

    /// Resume All / Pause All iz tray menija (bez `ids` = svi torrenti)
    fn all_torrents(&mut self, method: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        self.run_action(
            if method == "torrent-start" { "Resume all" } else { "Pause all" },
            rpc::call(move |mut c| async move {
                let r = c.raw_request(method, serde_json::json!({})).await;
                (c, r)
            }),
            window,
            cx,
        );
    }

    pub fn ask_remove(&mut self, id: i32, with_data: bool, window: &mut Window, cx: &mut Context<Self>) {
        if window.has_active_dialog(cx) {
            return;
        }
        remove::open(cx.entity().downgrade(), id, with_data, window, cx);
    }

    // ── Tema ────────────────────────────────────────────────────────────────

    pub fn apply_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dark = wants_dark(window.appearance());
        if dark != self.dark {
            self.dark = dark;
            self.site_panel_dark(dark);
            fluent::apply(dark, self.mica, 14., cx);
            cx.refresh_windows();
        }
        window_state::set_dark_frame(window, dark, cx);
    }

    // ── Title bar ───────────────────────────────────────────────────────────

    /// Dve header trake u jednom title bar-u: sidebar (+, „Torrenter“, meni) i
    /// lista (pretraga, filter, sortiranje desno), pa dugmad prozora. Sa sklopljenom
    /// bočnom trakom jedna: traka, +, piece map | „Torrenter“ | pretraga … meni.
    fn render_title_bar(&self, f: &Fluent, sidebar_w: Pixels, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let search_active = !self.search.read(cx).value().is_empty();
        let collapsed = self.split_view.is_collapsed();
        // Dok je sajt otvoren, dugmad prozora su u njegovoj header traci
        let controls = !self.site_panel_visible();
        let title_offset = COLLAPSED_TITLE_OFFSET
            - if controls { 0. } else { WINDOW_CONTROLS }
            + if self.problems.is_empty() { 0. } else { fixes::BUTTON_WIDTH }
            + if self.show_layout_button { 0. } else { layout::BUTTON_WIDTH + 6. };
        // Izgled Tabs: naslov i tabovi su jedna površina, linija bi je prekinula
        let tabs = !collapsed && self.layout == layout::SidebarLayout::Tabs;
        let bar = TitleBar::new().window_controls(controls).pl_0().bg(f.layer).h(s(HEADER_HEIGHT)).when(tabs, |d| d.border_b_0());
        let bar = if collapsed {
            bar.child(
                div()
                    .flex_none()
                    .h_full()
                    .flex()
                    .items_center()
                    .pl(s(6.))
                    .child(title_bar_button(
                        "toggle-sidebar",
                        img(icons::image(icons::Svg::Sidebar, if self.split_view.is_shown() { f.accent } else { f.text1 })).size(s(16.)),
                        "Show sidebar",
                        cx.listener(|this, _, window, cx| this.toggle_sidebar(window, cx)),
                    ))
                    .child(self.add_button(cx))
                    .child(self.piece_map_button(f, cx))
                    .children(self.show_layout_button.then(|| div().ml(s(6.)).child(self.layout_button(f, cx))))
                    .children(self.globe_button(f, cx)),
            )
            .child(
                // Naslov na sredini prozora: desno ima jedno dugme više i dugmad prozora, pa
                // sleva ide isto toliko praznog; u uskom prozoru se ta praznina prva skupi
                div()
                    .flex_1()
                    .h_full()
                    .flex()
                    .items_center()
                    .child(div().w(px(title_offset.max(0.))).min_w_0())
                    .child(div().flex_1().flex().justify_center().child(app_title(f))),
            )
        } else {
            bar.child(
                div()
                    .w(sidebar_w)
                    .flex_none()
                    .h_full()
                    .bg(f.chrome)
                    .border_r_1()
                    .border_color(f.stroke)
                    .child(self.render_sidebar_header("main-menu", f, window, cx)),
            )
        };
        bar.child(
            div()
                .map(|d| if collapsed { d.flex_none() } else { d.flex_1() })
                .h_full()
                .flex()
                .items_center()
                .justify_end()
                .gap(s(4.))
                .px(s(8.))
                // Leva ivica u ravni sa kornjačom u statusnoj traci
                .when(!collapsed, |d| d.pl(s(24.)).children(self.show_layout_button.then(|| self.layout_button(f, cx))).children(self.globe_button(f, cx)).child(div().flex_1()))
                .children(self.render_fix_button(f, cx))
                .child(title_bar_button(
                    "search",
                    glyph(icon::SEARCH).when(self.search_open || search_active, |g| g.text_color(f.accent)),
                    "Search torrents",
                    cx.listener(|this, _, window, cx| this.toggle_search(window, cx)),
                ))
                .child(self.render_filter_button(f, cx))
                .child(self.render_sort_button(f, window, cx))
                .when(collapsed, |d| d.child(self.main_menu("main-menu", f, window, cx))),
        )
    }

    /// Header bočne trake: + i piece map levo, naslov na sredini, meni desno. `menu_id` je
    /// poseban za traku preko liste — tada su na ekranu dva glavna menija.
    pub fn render_sidebar_header(&self, menu_id: &'static str, f: &Fluent, window: &mut Window, cx: &mut Context<Self>) -> Div {
        div()
            .size_full()
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .when(self.layout == layout::SidebarLayout::Tabs, |d| d.child(widgets::sidebar_title_shade(f)))
            .child(app_title(f))
            .child(
                div()
                    .absolute()
                    .left(s(6.))
                    .top_0()
                    .bottom_0()
                    .flex()
                    .items_center()
                    .child(self.add_button(cx))
                    .child(self.piece_map_button(f, cx)),
            )
            .child(
                div()
                    .absolute()
                    .right(s(6.))
                    .top_0()
                    .bottom_0()
                    .flex()
                    .items_center()
                    .child(self.main_menu(menu_id, f, window, cx)),
            )
    }

    fn add_button(&self, cx: &mut Context<Self>) -> AnyElement {
        title_bar_button("add-torrent", glyph(icon::ADD), "Add torrent", cx.listener(|this, _, window, cx| this.open_add(false, window, cx)))
    }

    fn piece_map_button(&self, f: &Fluent, cx: &mut Context<Self>) -> AnyElement {
        title_bar_button(
            "piece-map",
            glyph(icon::VIEW_ALL).when(self.pieces_tx.is_some(), |g| g.text_color(f.accent)),
            "Show piece map",
            cx.listener(|this, _, window, cx| this.toggle_piece_map(window, cx)),
        )
    }

    fn toggle_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings.is_some() {
            return;
        }
        self.search_open = !self.search_open;
        if self.search_open {
            let search = self.search.clone();
            window.defer(cx, move |window, cx| search.update(cx, |input, cx| input.focus(window, cx)));
        } else {
            // Zatvorena pretraga ne filtrira (kao GtkSearchBar)
            self.search.update(cx, |input, cx| input.set_value("", window, cx));
            self.list_focus.focus(window, cx);
        }
        self.view_changed(cx);
    }

    /// Glavni meni (Linux: gio::Menu u sidebar header-u)
    fn main_menu(&self, id: &'static str, f: &Fluent, window: &mut Window, cx: &mut App) -> impl IntoElement + use<> {
        let focus = self.focus.clone();
        let trigger = Button::new(id).ghost().tooltip("Main Menu").child(glyph(icon::MENU));
        crate::widgets::shadow_dropdown(format!("{id}-popup"), Anchor::TopRight, trigger, f, window, cx, move |menu, _, _| {
                menu.min_w(px(280.))
                    .action_context(focus.clone())
                    .item(menu_item("Add Torrent File…").action(Box::new(AddFile)))
                    .item(menu_item("Add Magnet Link…").action(Box::new(AddMagnet)))
                    .separator()
                    .item(menu_item("Verify All…").action(Box::new(VerifyAll)))
                    .item(menu_item("Reconnect").action(Box::new(Reconnect)))
                    .separator()
                    .item(menu_item("Settings").action(Box::new(Settings)))
                    .item(menu_item("Keyboard Shortcuts").action(Box::new(ShowShortcuts)))
                    .item(menu_item("About Torrenter").action(Box::new(About)))
                    .separator()
                    .item(menu_item("Quit").action(Box::new(Quit)))
            })
    }
}

impl Render for AppView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let f = fluent(cx).clone();
        self.sync_site_panel(window, cx);
        self.sync_reveals();
        self.sync_split_view(window);
        let sidebar_w = self.sidebar_width(window);
        let sidebar_overlay = if self.settings.is_some() { None } else { self.render_sidebar_overlay(&f, sidebar_w, window, cx) };
        let settings = self.settings.clone();
        let window_content = match settings {
            Some(settings) => settings_ui::window_page(settings.into(), HEADER_HEIGHT, cx, Self::leave_settings, Self::close_settings),
            None => self.render_main(&f, sidebar_w, window, cx),
        };
        let list_width = self.list_area(window);
        // Settings: the navigation is a shade darker than the page next to it
        let main = div()
            .flex_none()
            .w(px(list_width))
            .h_full()
            .relative()
            .overflow_hidden()
            .bg(if self.settings.is_some() { f.chrome } else { f.layer })
            .child(window_content)
            .children(sidebar_overlay)
            .child(self.render_piece_map(&f, cx))
            .children(self.render_list_handle(&f, cx));
        div()
            .size_full()
            .flex()
            .track_focus(&self.focus)
            // Tastatura se vraća iz strane sajta čim se klikne pored nje
            .capture_any_mouse_down(cx.listener(|this, _, window, _| this.keyboard_to_window(window)))
            .when(self.is_dragging_site_handle(), |d| {
                d.cursor(CursorStyle::ResizeLeftRight)
                    .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, window, cx| this.drag_site_handle(e.position.x, window, cx)))
                    .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| {
                        this.drop_site_handle();
                        cx.notify();
                    }))
            })
            .on_action(cx.listener(|this, _: &AddFile, window, cx| this.open_add(true, window, cx)))
            .on_action(cx.listener(|this, _: &AddMagnet, window, cx| this.open_add(false, window, cx)))
            .on_action(cx.listener(|this, _: &VerifyAll, window, cx| this.ask_verify_all(window, cx)))
            .on_action(cx.listener(|this, _: &Reconnect, window, cx| this.reconnect(window, cx)))
            .on_action(cx.listener(|this, _: &Settings, window, cx| this.open_settings(None, window, cx)))
            .on_action(cx.listener(|this, _: &TogglePieceMap, window, cx| this.toggle_piece_map(window, cx)))
            .on_action(cx.listener(|this, _: &ShowShortcuts, window, cx| this.open_settings(Some(settings::Page::Shortcuts), window, cx)))
            .on_action(cx.listener(|this, _: &About, window, cx| this.open_settings(Some(settings::Page::About), window, cx)))
            .on_action(cx.listener(|this, _: &Quit, window, cx| this.quit(window, cx)))
            // Esc zatvara traku preko liste; inače ga niko ovde ne hvata
            .when(self.split_view.is_shown(), |d| {
                d.key_context(SIDEBAR_CONTEXT)
                    .on_action(cx.listener(|this, _: &HideSidebar, window, cx| this.show_sidebar(false, window, cx)))
            })
            .on_action(cx.listener(|this, _: &ToggleSearch, window, cx| this.toggle_search(window, cx)))
            .on_action(cx.listener(|this, _: &NextPanelTab, window, cx| this.step_panel_tab(true, window, cx)))
            .on_action(cx.listener(|this, _: &PrevPanelTab, window, cx| this.step_panel_tab(false, window, cx)))
            .on_action(cx.listener(|this, _: &ToggleSites, window, cx| {
                if !window.has_active_dialog(cx) {
                    this.toggle_site_panel(window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &NewSiteTab, window, cx| this.site_key(site_panel::Key::NewTab, window, cx)))
            .on_action(cx.listener(|this, _: &CloseSiteTab, window, cx| this.site_key(site_panel::Key::CloseTab, window, cx)))
            .on_action(cx.listener(|this, _: &NextSiteTab, window, cx| this.site_key(site_panel::Key::NextTab, window, cx)))
            .on_action(cx.listener(|this, _: &PrevSiteTab, window, cx| this.site_key(site_panel::Key::PreviousTab, window, cx)))
            .relative()
            .font_family(fluent::ui_font())
            .text_color(f.text1)
            .child(main)
            .children(self.render_site_panel(&f, window, cx))
            .children(self.render_ctx_menu(&f, cx))
    }
}

impl AppView {
    /// Title bar, bočna traka i lista
    fn render_main(&self, f: &Fluent, sidebar_w: Pixels, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let collapsed = self.split_view.is_collapsed();
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(self.render_title_bar(f, sidebar_w, window, cx))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .when(!collapsed, |d| d.child(self.render_sidebar(f, sidebar_w, window, cx)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .flex()
                            .flex_col()
                            .key_context(LIST_CONTEXT)
                            .track_focus(&self.list_focus)
                            .on_action(cx.listener(|this, _: &SelectPrev, window, cx| {
                                this.list_focus.focus(window, cx);
                                this.move_selection(-1, cx);
                            }))
                            .on_action(cx.listener(|this, _: &SelectNext, window, cx| {
                                this.list_focus.focus(window, cx);
                                this.move_selection(1, cx);
                            }))
                            // Space = Stop / Start, Shift+Space = Download Later. U pretrazi je
                            // razmak, a na dugmetu koje ima fokus klik — zato samo fokus liste.
                            .on_action(cx.listener(|this, _: &StartStopSelected, window, cx| {
                                if !this.list_focus.is_focused(window) {
                                    return cx.propagate();
                                }
                                if let Some(t) = this.selected_torrent().cloned().filter(|_| this.key_guard.press()) {
                                    this.start_stop(&t, window, cx);
                                }
                            }))
                            .on_action(cx.listener(|this, _: &DownloadSelectedLater, window, cx| {
                                if !this.list_focus.is_focused(window) {
                                    return cx.propagate();
                                }
                                // Samo torrent koji se preuzima; sam ne može da čeka (piše zašto)
                                if let Some(t) = this.selected_torrent().cloned().filter(|t| this.key_guard.press() && t.status == 4) {
                                    this.download_later(t.id, window, cx);
                                }
                            }))
                            .on_key_up(cx.listener(|this, e: &KeyUpEvent, _, _| {
                                if e.keystroke.key == "space" {
                                    this.key_guard.release();
                                }
                            }))
                            .on_action(cx.listener(|this, _: &OpenSelectedMenu, window, cx| this.open_selected_menu(window, cx)))
                            .on_action(cx.listener(|this, _: &RemoveSelected, window, cx| {
                                if let Some(id) = this.selected {
                                    this.ask_remove(id, false, window, cx);
                                }
                            }))
                            .on_action(cx.listener(|this, _: &OpenProperties, window, cx| {
                                if let Some(id) = this.selected {
                                    this.open_properties(id, properties::Tab::Info, window, cx);
                                }
                            }))
                            .on_action(cx.listener(|this, _: &RemoveSelectedWithData, window, cx| {
                                if let Some(id) = this.selected {
                                    this.ask_remove(id, true, window, cx);
                                }
                            }))
                            .child(self.search_reveal.render("search-reveal", || {
                                self.render_search_bar(f, window, cx).into_any_element()
                            }))
                            .child(self.conn_reveal.render("conn-reveal", || self.render_banner(f, cx)))
                            .child(self.clip_reveal.render("clip-reveal", || self.render_clipboard_banner(cx)))
                            .children(self.render_tiles(f, cx))
                            .child(div().flex_1().min_h_0().child(self.render_list(f, window, cx)))
                            .child(self.render_status_bar(f, cx)),
                    ),
            )
    }
}

impl AppView {
    /// Stanje panela / banera → revealer-i (animacija kreće pri promeni)
    fn sync_reveals(&mut self) {
        self.search_reveal.sync(self.search_open);
        if let Connection::Lost(error) = &self.conn {
            self.conn_shown = error.clone();
        }
        self.conn_reveal.sync(matches!(self.conn, Connection::Lost(_)));
        if let Some(link) = &self.clip_offer {
            self.clip_shown = link.clone();
        }
        self.clip_reveal.sync(self.clip_offer.is_some());
    }

    fn render_search_bar(&self, f: &Fluent, window: &Window, cx: &App) -> impl IntoElement {
        div()
            .key_context(SEARCH_CONTEXT)
            .flex()
            .justify_center()
            .py(s(8.))
            .border_b_1()
            .border_color(f.stroke)
            .child(
                div()
                    .w(s(400.))
                    .child(
                        crate::widgets::text_input(&self.search, f, window, cx)
                            .cleanable(true)
                            .prefix(glyph(icon::SEARCH).text_color(f.text2)),
                    ),
            )
    }

    /// „Not connected to Transmission“ + Reconnect (Linux: AdwBanner)
    fn render_banner(&self, f: &Fluent, cx: &mut Context<Self>) -> AnyElement {
        div()
            .id("conn-banner")
            .tip(self.conn_shown.clone())
            .flex()
            .items_center()
            .justify_center()
            .gap(s(16.))
            .py(s(8.))
            .bg(f.accent.opacity(0.15))
            .child(div().font_weight(FontWeight::BOLD).child("Not connected to Transmission"))
            .child(
                Button::new("banner-reconnect")
                    .label("Reconnect")
                    .on_click(cx.listener(|this, _, window, cx| this.reconnect(window, cx))),
            )
            .into_any_element()
    }
}

/// Dugme sa ikonicom u title bar-u. Reaguje na mouse down: u Windows title bar-u
/// otpuštanje tastera „pojede“ petlja pomeranja prozora, pa on_click ne stigne.
pub fn title_bar_button(
    id: &'static str,
    icon: impl IntoElement,
    tooltip: impl Into<SharedString>,
    on_press: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    div()
        .on_mouse_down(MouseButton::Left, move |e, window, cx| {
            cx.stop_propagation();
            on_press(e, window, cx);
        })
        .child(
            Button::new(id)
                .ghost()
                .tooltip(tooltip)
                .child(icon.into_any_element()),
        )
        .into_any_element()
}

/// „Torrenter“ u header-u bočne trake i u header-u sklopljenog prikaza
fn app_title(f: &Fluent) -> Div {
    div().text_base().font_weight(FontWeight::BOLD).text_color(f.text2).child("Torrenter")
}

pub fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// TT_THEME=dark|light (testiranje) > Settings › Appearance > Windows
fn wants_dark(system: WindowAppearance) -> bool {
    match std::env::var("TT_THEME").as_deref() {
        Ok("dark") => return true,
        Ok("light") => return false,
        _ => {}
    }
    match AppConfig::load().map(|c| c.theme).unwrap_or_default().as_str() {
        "dark" => true,
        "light" => false,
        _ => fluent::is_dark(system),
    }
}

impl AppView {
    /// Izlaz: veličina prozora, pa gašenje našeg daemona (session-close, ne čeka)
    fn quit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window_state::save(self.bounds_without_panel(window));
        self.close_site_panel_now(window, cx);
        torrenter_core::history::save();
        torrenter_core::daemon::stop_daemon_if_started_by_us();
        cx.quit();
    }
}

fn main() {
    // Već radi: pošalji mu argument (magnet link / .torrent) i izađi
    let messages = match single_instance::claim(&single_instance::message(std::env::args().nth(1))) {
        single_instance::Claim::Primary(rx) => rx,
        single_instance::Claim::Secondary => return,
    };
    let mut messages = Some(messages);
    let cfg = AppConfig::load().unwrap_or_default();
    config::set_transmission_url(&cfg.transmission_url);

    gpui_kit::application().with_assets(gpui_kit::assets::Assets).run(move |cx| {
        gpui_kit::init(cx);
        // Windows AppUserModelID — potreban za toast obaveštenja („Download Completed“)
        cx.set_app_identity("io.github.m110s.Torrenter", "Torrenter");
        // Klik na obaveštenje: prikaži prozor (i kad je sakriven u tray-u)
        cx.on_system_notification_response(|_, cx| {
            for handle in cx.windows() {
                let _ = handle.update(cx, |_, window, _| tray::show_window(window));
            }
        });
        cx.bind_keys([
            KeyBinding::new("ctrl-o", AddFile, None),
            KeyBinding::new("ctrl-u", AddMagnet, None),
            KeyBinding::new("ctrl-,", Settings, None),
            KeyBinding::new("ctrl-m", TogglePieceMap, None),
            KeyBinding::new("ctrl-?", ShowShortcuts, None),
            KeyBinding::new("ctrl-q", Quit, None),
            KeyBinding::new("ctrl-f", ToggleSearch, None),
            KeyBinding::new("ctrl-b", ToggleSites, None),
            KeyBinding::new("ctrl-t", NewSiteTab, None),
            KeyBinding::new("ctrl-w", CloseSiteTab, None),
            KeyBinding::new("ctrl-tab", NextSiteTab, None),
            KeyBinding::new("ctrl-shift-tab", PrevSiteTab, None),
            // U dijalogu Properties važe njegove (properties::bind_keys)
            KeyBinding::new("ctrl-pagedown", NextPanelTab, None),
            KeyBinding::new("ctrl-pageup", PrevPanelTab, None),
            // Vezano za samo polje, da pobedi njegov Escape
            KeyBinding::new("escape", ToggleSearch, Some(&format!("{SEARCH_CONTEXT} > Input"))),
            KeyBinding::new("escape", HideSidebar, Some(SIDEBAR_CONTEXT)),
            KeyBinding::new("up", SelectPrev, Some(LIST_CONTEXT)),
            KeyBinding::new("down", SelectNext, Some(LIST_CONTEXT)),
            KeyBinding::new("delete", RemoveSelected, Some(LIST_CONTEXT)),
            KeyBinding::new("shift-delete", RemoveSelectedWithData, Some(LIST_CONTEXT)),
            KeyBinding::new("enter", OpenProperties, Some(LIST_CONTEXT)),
            KeyBinding::new("space", StartStopSelected, Some(LIST_CONTEXT)),
            KeyBinding::new("shift-space", DownloadSelectedLater, Some(LIST_CONTEXT)),
            KeyBinding::new("shift-f10", OpenSelectedMenu, Some(LIST_CONTEXT)),
            KeyBinding::new("menu", OpenSelectedMenu, Some(LIST_CONTEXT)),
        ]);
        properties::bind_keys(cx);
        settings_ui::bind_keys(cx);
        let dark = wants_dark(cx.window_appearance());
        let mica = fluent::mica_supported();
        fluent::apply(dark, mica, 14., cx);

        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        let options = WindowOptions {
            window_bounds: Some(window_state::restore(cx)),
            window_min_size: Some(size(px(window_state::MIN_WIDTH), px(window_state::MIN_HEIGHT))),
            window_background: if mica {
                WindowBackgroundAppearance::MicaBackdrop
            } else if cfg!(windows) {
                // Strana sajta je ispod prozora (site_panel); sve ostalo je neprovidno
                WindowBackgroundAppearance::Transparent
            } else {
                WindowBackgroundAppearance::Opaque
            },
            ..TitleBar::window_options()
        };
        gpui_kit::open_window(options, cx, move |window, cx| {
            let messages = messages.take();
            // Alt+Tab i traka zadataka
            window.set_window_title("Torrenter");
            window_state::set_dark_frame(window, dark, cx);
            cx.new(|cx| AppView::new(dark, mica, messages, window, cx))
        })
        .detach_and_log_err(cx);
    });
}
