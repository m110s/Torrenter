//! Torrenter za Windows: GPUI Kit UI nad torrenter-core (ista logika kao GTK verzija).
//!
//! Raspored prati Linux verziju (libadwaita): levo sidebar sa svojom header trakom
//! („Torrenter“, + i glavni meni) i statistikom sesije / izabranog torrenta, desno lista
//! torrenta po sekcijama (Downloading → Pending → Queued → Stopped → Seeding) sa
//! pretragom, filterom i sortiranjem, dole statusna traka (kornjača, brzine, veza).
//! Instalacija nosi svoj transmission-daemon.exe (bin\), sa svojim folderom i portom 9092.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod about;
mod add;
mod choose_files;
mod clipboard;
#[allow(dead_code)]
mod fluent;
mod icons;
mod list;
mod piece_map;
mod preferences;
mod properties;
mod remove;
mod rpc;
mod shell;
mod shortcuts;
mod single_instance;
mod tray;
mod sidebar;
#[allow(dead_code)]
mod widgets;
mod window_state;

use fluent::{Fluent, fluent, glyph, icon, s};
use gpui_kit::component::{
    TitleBar, WindowExt as _,
    button::{Button, ButtonVariants as _},
    input::{InputEvent, InputState},
    menu::DropdownMenu as _,
    notification::Notification,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::collections::{HashMap, HashSet};
use std::time::Duration;
use torrenter_core::config::{self, AppConfig};
use torrenter_core::sections::{SortCriteria, SortDirection};
use torrenter_core::transmission::{AltSpeed, SessionStats, TorrentInfo};
use widgets::{Tip as _, menu_item};

actions!(
    torrenter,
    [AddFile, AddMagnet, Reconnect, Preferences, TogglePieceMap, ShowShortcuts, About, Quit, ToggleSearch, SelectPrev, SelectNext, RemoveSelected, RemoveSelectedWithData, OpenProperties]
);

/// Adwaita HeaderBar
pub const HEADER_HEIGHT: f32 = 47.;
const REFRESH_INTERVAL: Duration = Duration::from_secs(2);
const LIST_CONTEXT: &str = "TorrentList";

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
    pub filter_open: bool,
    pub sort_open: bool,
    /// SlideDown animacije (GtkRevealer) za pretragu, filter, sortiranje i banere
    search_reveal: widgets::Reveal,
    filter_reveal: widgets::Reveal,
    sort_reveal: widgets::Reveal,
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
    /// Preferences › Open properties with single click (klik na već izabran torrent)
    pub single_click_open: bool,
    /// Brzine cele sesije (↓, ↑) za grafikon u bočnoj traci, najstarija prva
    pub speed_hist: crate::sidebar::SpeedHistory,
    /// Sklopljene sekcije liste (`section_rank`), čuvaju se u config-u
    pub collapsed: HashSet<u8>,
    /// Traka napretka kao mapa delova za torrente koji se preuzimaju (id → ćelije 0..1)
    pub piece_bars: HashMap<i32, Vec<f32>>,
    /// Meni desnog klika je otvoren (bez tooltip-a reda preko njega)
    pub menu_open: bool,
    /// Piece map je otvoren dok postoji kanal (njegova petlja osvežavanja)
    pieces_tx: Option<tokio::sync::mpsc::UnboundedSender<()>>,
    pieces: Option<piece_map::Pieces>,
    /// Animacija panela (kao Rename u MKV Processor-u): zatvara se još CLOSE_DURATION
    piece_map_closing: bool,
    piece_map_anim: u64,
    /// Clipboard banner: poslednji viđeni tekst i magnet koji se nudi
    clip_last: String,
    clip_offer: Option<String>,
    /// Tray ikonica (Preferences › Keep running in the tray)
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
            loaded: false,
            selected: None,
            selected_index: 0,
            sort: SortCriteria::from_string(&cfg.sort_criteria),
            direction: SortDirection::from_string(&cfg.sort_direction),
            filter: HashSet::new(),
            search,
            search_open: false,
            filter_open: false,
            sort_open: false,
            search_reveal: Default::default(),
            filter_reveal: Default::default(),
            sort_reveal: Default::default(),
            conn_reveal: Default::default(),
            clip_reveal: Default::default(),
            conn_shown: String::new(),
            clip_shown: String::new(),
            completed_seen: HashSet::new(),
            baseline: HashMap::new(),
            app_start,
            single_click_open: cfg.single_click_open,
            speed_hist: Default::default(),
            collapsed: cfg.collapsed_sections.iter().copied().collect(),
            piece_bars: HashMap::new(),
            menu_open: false,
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
        // Zatvaranje prozora: sa tray-om samo sakrij, inače izlaz (gasi naš daemon)
        let view = cx.entity().downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            window_state::save(window.window_bounds());
            let to_tray = view.update(cx, |this, _| this.hide_to_tray()).unwrap_or(false);
            if to_tray {
                tray::hide_window(window);
                return false;
            }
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
                let (result, bars) = rpc::run(async move {
                    let result = match tokio::time::timeout(Duration::from_secs(10), torrenter_core::fetch::fetch_snapshot(&url, selected)).await {
                        Ok(result) => result,
                        Err(_) => Err("Transmission did not respond within 10 s".to_string()),
                    };
                    let bars = match &result {
                        Ok(snap) => torrenter_core::live::fetch_piece_bars(&url, &snap.torrents).await,
                        Err(_) => HashMap::new(),
                    };
                    (result, bars)
                })
                .await
                .unwrap_or_else(|| (Err("The request was cancelled".into()), HashMap::new()));

                let Ok(pending_check) = this.update(cx, |this, cx| {
                    this.piece_bars = bars;
                    this.apply_snapshot(result, cx)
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
        match result {
            Ok(snap) => {
                self.conn = Connection::Connected;
                self.loaded = true;
                for t in &snap.torrents {
                    self.baseline.entry(t.id).or_insert((t.downloaded_ever, t.uploaded_ever));
                }
                self.torrents = snap.torrents;
                self.stats = snap.stats;
                let (down, up) = self.session_speeds();
                self.speed_hist.push(down, up);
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
                .background_spawn(async { torrenter_core::daemon::restart_daemon().map_err(|e| e.to_string()) })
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
        self.select(visible[next], cx);
        if let Some(slot) = self.scroll_slot(visible[next], cx) {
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
                    window.push_notification(Notification::error(format!("{}: {}", what, e)), cx);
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
            window.push_notification(Notification::error(format!("Cannot start torrent: {}", msg)), cx);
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

    pub fn send_to_pending(&mut self, id: i32, window: &mut Window, cx: &mut Context<Self>) {
        let url = config::transmission_url();
        cx.spawn_in(window, async move |this, cx| {
            let result = rpc::run(async move { torrenter_core::pending::send_to_pending(&url, id).await.map_err(|e| e.to_string()) })
                .await
                .unwrap_or_else(|| Err("The request was cancelled".into()));
            let _ = this.update_in(cx, |this, window, cx| {
                match result {
                    Ok(true) => {}
                    Ok(false) => window.push_notification(
                        Notification::info("Pending needs at least two downloading torrents"),
                        cx,
                    ),
                    Err(e) => window.push_notification(Notification::error(format!("Send to Pending: {}", e)), cx),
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
                        body: format!("✅ {}", torrenter_core::truncate_chars(&t.name, 50)).into(),
                        actions: Vec::new(),
                    });
                }
            } else if t.percent_done < 1.0 {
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
                    window.push_notification(Notification::success("Magnet link copied"), cx);
                }
                Ok(None) => window.push_notification(Notification::error("No magnet link for this torrent"), cx),
                Err(e) => window.push_notification(Notification::error(format!("Copy Magnet Link: {}", e)), cx),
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

    pub fn set_alt_speed(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(alt) = &mut self.alt {
            alt.enabled = on;
        }
        cx.notify();
        self.run_action(
            "Alternative speed limits",
            rpc::call(move |mut c| async move {
                let r = c.session_set(serde_json::json!({ "alt-speed-enabled": on })).await;
                (c, r)
            }),
            window,
            cx,
        );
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

    /// Properties izabranog / datog torrenta (dupli klik, Enter, meni, ikonica limita)
    pub fn open_properties(&mut self, id: i32, tab: properties::Tab, window: &mut Window, cx: &mut Context<Self>) {
        if window.has_active_dialog(cx) {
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
                    tray::TrayEvent::Quit => quit(window, cx),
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

    fn open_preferences(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if window.has_active_dialog(cx) {
            return;
        }
        preferences::open(cx.entity().downgrade(), window, cx);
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
            fluent::apply(dark, self.mica, 14., cx);
            cx.refresh_windows();
        }
    }

    /// Kao Linux: bočna traka najmanje 320 px
    fn sidebar_width(window: &Window) -> Pixels {
        let w = f32::from(window.viewport_size().width);
        px((w * 0.27).clamp(320., 420.))
    }

    // ── Title bar ───────────────────────────────────────────────────────────

    /// Dve header trake u jednom title bar-u: sidebar (+, „Torrenter“, meni) i
    /// lista (pretraga, filter, sortiranje desno), pa dugmad prozora
    fn render_title_bar(&self, f: &Fluent, sidebar_w: Pixels, cx: &mut Context<Self>) -> impl IntoElement {
        let filter_active = !self.filter.is_empty();
        let search_active = !self.search.read(cx).value().is_empty();
        TitleBar::new()
            .pl_0()
            .bg(f.layer)
            .h(s(HEADER_HEIGHT))
            .child(
                div()
                    .w(sidebar_w)
                    .flex_none()
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(f.chrome)
                    .border_r_1()
                    .border_color(f.stroke)
                    .relative()
                    .child(div().text_base().font_weight(FontWeight::BOLD).text_color(f.text2).child("Torrenter"))
                    .child(
                        div()
                            .absolute()
                            .left(s(6.))
                            .top_0()
                            .bottom_0()
                            .flex()
                            .items_center()
                            .child(title_bar_button(
                                "add-torrent",
                                icon::ADD,
                                "Add torrent",
                                false,
                                f,
                                cx.listener(|this, _, window, cx| this.open_add(false, window, cx)),
                            ))
                            .child(title_bar_button(
                                "piece-map",
                                icon::VIEW_ALL,
                                "Show piece map",
                                self.pieces_tx.is_some(),
                                f,
                                cx.listener(|this, _, window, cx| this.toggle_piece_map(window, cx)),
                            )),
                    )
                    .child(
                        div()
                            .absolute()
                            .right(s(6.))
                            .top_0()
                            .bottom_0()
                            .flex()
                            .items_center()
                            .child(self.main_menu()),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(s(4.))
                    .px(s(8.))
                    .child(title_bar_button(
                        "search",
                        icon::SEARCH,
                        "Search torrents",
                        self.search_open || search_active,
                        f,
                        cx.listener(|this, _, window, cx| this.toggle_search(window, cx)),
                    ))
                    .child(title_bar_button(
                        "filter",
                        icon::FILTER,
                        "Filter torrents",
                        self.filter_open || filter_active,
                        f,
                        cx.listener(|this, _, _, cx| {
                            this.filter_open = !this.filter_open;
                            cx.notify();
                        }),
                    ))
                    .child(title_bar_button(
                        "sort",
                        icon::SORT,
                        "Sort torrents",
                        self.sort_open,
                        f,
                        cx.listener(|this, _, _, cx| {
                            this.sort_open = !this.sort_open;
                            cx.notify();
                        }),
                    )),
            )
    }

    fn toggle_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
    fn main_menu(&self) -> impl IntoElement {
        let focus = self.focus.clone();
        Button::new("main-menu")
            .ghost()
            .tooltip("Main Menu")
            .child(glyph(icon::MENU))
            .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
                menu.min_w(px(280.))
                    .action_context(focus.clone())
                    .item(menu_item("Add Torrent File…").action(Box::new(AddFile)))
                    .item(menu_item("Add Magnet Link…").action(Box::new(AddMagnet)))
                    .separator()
                    .item(menu_item("Reconnect").action(Box::new(Reconnect)))
                    .separator()
                    .item(menu_item("Preferences").action(Box::new(Preferences)))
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
        let sidebar_w = Self::sidebar_width(window);
        self.sync_reveals();
        div()
            .size_full()
            .flex()
            .flex_col()
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &AddFile, window, cx| this.open_add(true, window, cx)))
            .on_action(cx.listener(|this, _: &AddMagnet, window, cx| this.open_add(false, window, cx)))
            .on_action(cx.listener(|this, _: &Reconnect, window, cx| this.reconnect(window, cx)))
            .on_action(cx.listener(|this, _: &Preferences, window, cx| this.open_preferences(window, cx)))
            .on_action(cx.listener(|this, _: &TogglePieceMap, window, cx| this.toggle_piece_map(window, cx)))
            .on_action(cx.listener(|_, _: &ShowShortcuts, window, cx| shortcuts::open(window, cx)))
            .on_action(cx.listener(|_, _: &About, window, cx| about::open(window, cx)))
            .on_action(cx.listener(|_, _: &Quit, window, cx| quit(window, cx)))
            .on_action(cx.listener(|this, _: &ToggleSearch, window, cx| this.toggle_search(window, cx)))
            .relative()
            .bg(f.layer)
            .font_family(fluent::ui_font())
            .text_color(f.text1)
            .child(self.render_title_bar(&f, sidebar_w, cx))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(self.render_sidebar(&f, sidebar_w, cx))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .flex()
                            .flex_col()
                            .key_context(LIST_CONTEXT)
                            .track_focus(&self.list_focus)
                            .on_action(cx.listener(|this, _: &SelectPrev, _, cx| this.move_selection(-1, cx)))
                            .on_action(cx.listener(|this, _: &SelectNext, _, cx| this.move_selection(1, cx)))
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
                                self.render_search_bar(&f, window, cx).into_any_element()
                            }))
                            .child(self.filter_reveal.render("filter-reveal", || {
                                self.render_filter_panel(&f, cx).into_any_element()
                            }))
                            .child(self.sort_reveal.render("sort-reveal", || {
                                self.render_sort_panel(&f, cx).into_any_element()
                            }))
                            .child(self.conn_reveal.render("conn-reveal", || self.render_banner(&f, cx)))
                            .child(self.clip_reveal.render("clip-reveal", || self.render_clipboard_banner(cx)))
                            .child(div().flex_1().min_h_0().child(self.render_list(&f, window, cx)))
                            .child(self.render_status_bar(&f, cx)),
                    ),
            )
            .child(self.render_piece_map(&f, cx))
    }
}

impl AppView {
    /// Stanje panela / banera → revealer-i (animacija kreće pri promeni)
    fn sync_reveals(&mut self) {
        self.search_reveal.sync(self.search_open);
        self.filter_reveal.sync(self.filter_open);
        self.sort_reveal.sync(self.sort_open);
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
fn title_bar_button(
    id: &'static str,
    ch: char,
    tooltip: &'static str,
    active: bool,
    f: &Fluent,
    on_press: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .on_mouse_down(MouseButton::Left, move |e, window, cx| {
            cx.stop_propagation();
            on_press(e, window, cx);
        })
        .child(
            Button::new(id)
                .ghost()
                .tooltip(tooltip)
                .child(glyph(ch).when(active, |g| g.text_color(f.accent))),
        )
}

pub fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// TT_THEME=dark|light (testiranje) > Preferences › Appearance > Windows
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

/// Izlaz: veličina prozora, pa gašenje našeg daemona (session-close, ne čeka)
fn quit(window: &mut Window, cx: &mut App) {
    window_state::save(window.window_bounds());
    torrenter_core::daemon::stop_daemon_if_started_by_us();
    cx.quit();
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
            KeyBinding::new("ctrl-,", Preferences, None),
            KeyBinding::new("ctrl-m", TogglePieceMap, None),
            KeyBinding::new("ctrl-?", ShowShortcuts, None),
            KeyBinding::new("ctrl-q", Quit, None),
            KeyBinding::new("ctrl-f", ToggleSearch, None),
            KeyBinding::new("up", SelectPrev, Some(LIST_CONTEXT)),
            KeyBinding::new("down", SelectNext, Some(LIST_CONTEXT)),
            KeyBinding::new("delete", RemoveSelected, Some(LIST_CONTEXT)),
            KeyBinding::new("shift-delete", RemoveSelectedWithData, Some(LIST_CONTEXT)),
            KeyBinding::new("enter", OpenProperties, Some(LIST_CONTEXT)),
        ]);
        properties::bind_keys(cx);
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
            window_min_size: Some(size(px(760.), px(560.))),
            window_background: if mica {
                WindowBackgroundAppearance::MicaBackdrop
            } else {
                WindowBackgroundAppearance::Opaque
            },
            ..TitleBar::window_options()
        };
        gpui_kit::open_window(options, cx, move |window, cx| {
            let messages = messages.take();
            cx.new(|cx| AppView::new(dark, mica, messages, window, cx))
        })
        .detach_and_log_err(cx);
    });
}
