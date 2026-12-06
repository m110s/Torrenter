use gtk::prelude::*;
use libadwaita::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use crate::config::AppConfig;
use crate::transmission::TorrentInfo;
use crate::ui::dialogs::torrent_properties::helpers::{
    format_duration, format_eta, format_time_ago,
};
use crate::ui::sidebar::SidebarWidgets;
use crate::utils::{ensure_daemon_running, format_size, format_speed};
use crate::{get_transmission_client, update_client_session_id, TOKIO_RUNTIME};

use super::types::*;

static FIRST_LIST_LOGGED: AtomicBool = AtomicBool::new(false);

// Stanje daemona tokom starta (postavlja ga startup thread)
const DAEMON_STARTING: u8 = 0;
const DAEMON_READY: u8 = 1;
const DAEMON_FAILED: u8 = 2;
pub(crate) static DAEMON_STATE: AtomicU8 = AtomicU8::new(DAEMON_STARTING);

// Placeholder liste: "loading" (spinner) → "empty" (No torrents) / "error"
thread_local! {
    static LIST_PLACEHOLDER: RefCell<Option<(gtk::Stack, libadwaita::StatusPage, libadwaita::StatusPage)>> =
        const { RefCell::new(None) };
}

thread_local! {
    static CONNECTION_BANNER: RefCell<Option<libadwaita::Banner>> = const { RefCell::new(None) };
}

/// Registruj banner "Not connected to Transmission" (iz window.rs)
pub fn register_connection_banner(banner: libadwaita::Banner) {
    CONNECTION_BANNER.with(|b| *b.borrow_mut() = Some(banner));
}

fn set_connection_banner(revealed: bool) {
    CONNECTION_BANNER.with(|b| {
        if let Some(banner) = b.borrow().as_ref() {
            if banner.is_revealed() != revealed {
                println!("{}", if revealed { "⚠️ Connection lost — showing banner" } else { "✅ Connection restored — hiding banner" });
                banner.set_revealed(revealed);
            }
        }
    });
}

/// Registruj placeholder stack torrent liste (iz window.rs)
pub fn register_list_placeholder(
    stack: gtk::Stack,
    loading_page: libadwaita::StatusPage,
    error_page: libadwaita::StatusPage,
) {
    LIST_PLACEHOLDER.with(|p| *p.borrow_mut() = Some((stack, loading_page, error_page)));
}

/// Poruka ispod spinnera dok se čeka da se prethodni daemon ugasi
fn update_loading_description() {
    let waiting = crate::utils::daemon::WAITING_FOR_OLD_DAEMON.load(Ordering::SeqCst);
    let text = waiting.then_some("Previous Transmission session is still closing…");
    LIST_PLACEHOLDER.with(|p| {
        if let Some((_, loading_page, _)) = p.borrow().as_ref() {
            if loading_page.description().as_deref() != text {
                loading_page.set_description(text);
            }
        }
    });
}

fn set_list_placeholder(name: &str, error: Option<&str>) {
    LIST_PLACEHOLDER.with(|p| {
        if let Some((stack, _, error_page)) = p.borrow().as_ref() {
            if let Some(err) = error {
                error_page.set_description(Some(err));
            }
            if stack.visible_child_name().as_deref() != Some(name) {
                stack.set_visible_child_name(name);
            }
        }
    });
}

/// Pozvati pre Reconnect-a — lista ponovo prikazuje "Connecting…"
pub fn mark_daemon_starting() {
    DAEMON_STATE.store(DAEMON_STARTING, Ordering::SeqCst);
    set_list_placeholder("loading", None);
    start_loading_description_watch();
}

/// Dok se daemon pokreće, osvežava poruku ispod spinnera (npr. "Previous session is
/// still closing…"). Tajmer se sam gasi čim start završi.
fn start_loading_description_watch() {
    gtk::glib::timeout_add_local(std::time::Duration::from_millis(250), || {
        update_loading_description();
        if DAEMON_STATE.load(Ordering::SeqCst) == DAEMON_STARTING {
            gtk::glib::ControlFlow::Continue
        } else {
            gtk::glib::ControlFlow::Break
        }
    });
}

pub fn mark_daemon_result(result: &anyhow::Result<()>) {
    match result {
        Ok(()) => DAEMON_STATE.store(DAEMON_READY, Ordering::SeqCst),
        Err(e) => {
            if let Ok(mut msg) = DAEMON_ERROR.lock() {
                *msg = Some(e.to_string());
            }
            DAEMON_STATE.store(DAEMON_FAILED, Ordering::SeqCst);
        }
    }
    trigger_immediate_refresh();
}

// Thread-safe channel for triggering immediate refresh
use std::sync::Mutex;
use std::collections::HashMap;

static REFRESH_TRIGGER: std::sync::LazyLock<Mutex<Option<tokio::sync::mpsc::UnboundedSender<()>>>> =
    std::sync::LazyLock::new(|| Mutex::new(None));

// Veličine fajlova po torrentu (ne menjaju se) — za wanted statistiku bez teškog fetch-a
static FILE_LENGTHS_CACHE: std::sync::LazyLock<Mutex<HashMap<i32, Vec<i64>>>> =
    std::sync::LazyLock::new(|| Mutex::new(HashMap::new()));

// Poruka greške ako daemon nije mogao da se pokrene
static DAEMON_ERROR: std::sync::LazyLock<Mutex<Option<String>>> =
    std::sync::LazyLock::new(|| Mutex::new(None));

// Track initial downloaded_ever/uploaded_ever for each torrent when app starts
// Key: torrent ID, Value: (initial_downloaded, initial_uploaded)
static TORRENT_SESSION_BASELINE: std::sync::LazyLock<Mutex<HashMap<i32, (i64, i64)>>> =
    std::sync::LazyLock::new(|| Mutex::new(HashMap::new()));

// Track app start time (for "Started" display - shows time from app start for active torrents)
static APP_START_TIME: std::sync::LazyLock<Mutex<Option<i64>>> =
    std::sync::LazyLock::new(|| Mutex::new(None));

/// Public function to trigger immediate refresh after user actions (add, remove, pause, etc.)
/// This bypasses the 2-second polling loop and updates UI instantly
pub fn trigger_immediate_refresh() {
    if let Ok(trigger) = REFRESH_TRIGGER.lock() {
        if let Some(sender) = trigger.as_ref() {
            let _ = sender.send(());
        }
    }
}

/// Trigger sidebar-only refresh when torrent selection changes
/// This is lighter than full refresh - only updates sidebar for currently selected torrent
pub fn trigger_sidebar_refresh() {
    // Jednostavno pozovi puni refresh - sidebar se ažurira kao deo toga
    trigger_immediate_refresh();
}

// Kontekst za ponovno iscrtavanje liste bez RPC-a (sort, filter, pretraga)
struct ViewContext {
    torrent_list: gtk::ListBox,
    config: Rc<RefCell<AppConfig>>,
    search_entry: gtk::SearchEntry,
    widget_cache: TorrentWidgetCache,
}

thread_local! {
    static VIEW_CONTEXT: RefCell<Option<ViewContext>> = const { RefCell::new(None) };
    static LAST_TORRENTS: RefCell<Option<Vec<TorrentInfo>>> = const { RefCell::new(None) };
}

/// Sort, filter ili pretraga su promenjeni: odmah ponovo složi listu iz poslednjih
/// podataka sa servera (bez čekanja na sledeći 2s fetch i bez RPC poziva).
pub fn apply_view_change() {
    let Some(torrents) = LAST_TORRENTS.with(|last| last.borrow().clone()) else {
        // Još nema podataka (daemon se pokreće) — prvi fetch će primeniti nova podešavanja
        return;
    };
    VIEW_CONTEXT.with(|ctx| {
        if let Some(ctx) = ctx.borrow().as_ref() {
            render_torrent_list(
                torrents,
                &ctx.torrent_list,
                &ctx.config,
                &ctx.search_entry,
                &ctx.widget_cache,
                true,
            );
        }
    });
}

/// Pretraga + status filter + sortiranje + iscrtavanje (in-place ili full rebuild).
fn render_torrent_list(
    torrents: Vec<TorrentInfo>,
    torrent_list: &gtk::ListBox,
    config: &Rc<RefCell<AppConfig>>,
    search_entry: &gtk::SearchEntry,
    widget_cache: &TorrentWidgetCache,
    force_rebuild: bool,
) {
    let (sort_criteria, sort_direction) = {
        let c = config.borrow();
        (
            SortCriteria::from_string(&c.sort_criteria),
            SortDirection::from_string(&c.sort_direction),
        )
    };

    let search_query = search_entry.text().to_lowercase();
    let filtered_torrents: Vec<TorrentInfo> = torrents
        .into_iter()
        .filter(|t| search_query.is_empty() || t.name.to_lowercase().contains(&search_query))
        .filter(|t| super::types::torrent_matches_filter_with_labels(t.status, &t.labels))
        .collect();

    // Update torrent info cache (for keyboard Enter → properties)
    super::types::update_torrent_info_cache(&filtered_torrents);

    let force_rebuild = force_rebuild
        || should_rebuild_for_progress_order_change(&filtered_torrents, &sort_criteria, &sort_direction);

    // Obrisani (ili filtrirani) torrenti: ukloni samo njihove redove (bez full rebuild-a
    // koji vraća scroll na vrh), pa nastavi sa in-place refresh-om ostatka
    super::refresh::remove_vanished_rows(&filtered_torrents, widget_cache, torrent_list);
    if !force_rebuild && super::refresh::try_in_place_refresh(&filtered_torrents, widget_cache) {
        crate::ui::piece_map_panel::update_piece_map_from_cache();
        return;
    }

    super::sections::full_rebuild_torrent_list(
        torrent_list,
        filtered_torrents,
        widget_cache.clone(),
        &sort_criteria,
        &sort_direction,
    );
    crate::ui::piece_map_panel::update_piece_map_from_cache();
}

pub fn start_torrent_updates(
    torrent_list: gtk::ListBox,
    config: Rc<RefCell<AppConfig>>,
    dl_speed_label: Rc<RefCell<gtk::Label>>,
    ul_speed_label: Rc<RefCell<gtk::Label>>,
    count_label: Rc<RefCell<gtk::Label>>,
    search_entry: gtk::SearchEntry,
    sidebar_widgets: Rc<RefCell<SidebarWidgets>>,
) -> TorrentWidgetCache {
    // Pokreni/proveri daemon u OS threadu (ne blokira GTK). Čim daemon odgovori na RPC,
    // odmah okini refresh — ne čekaj sledeći 2s tick.
    std::thread::spawn(|| {
        let result = ensure_daemon_running();
        if let Err(e) = &result {
            eprintln!("❌ {}", e);
        }
        mark_daemon_result(&result);
    });

    let widget_cache: TorrentWidgetCache = Rc::new(RefCell::new(std::collections::HashMap::new()));

    // Kanal za refresh okidače. Jedan consumer na GTK threadu izvršava fetch-ove
    // jedan za drugim — nema 50ms polling-a (GTK se budi samo kad stigne okidač),
    // nema preklapanja fetch-ova, a okidač poslat tokom fetch-a se ne gubi.
    let (refresh_sender, mut refresh_receiver) = tokio::sync::mpsc::unbounded_channel::<()>();
    if let Ok(mut trigger) = REFRESH_TRIGGER.lock() {
        *trigger = Some(refresh_sender);
    }

    let widget_cache_for_return = widget_cache.clone();
    VIEW_CONTEXT.with(|ctx| {
        *ctx.borrow_mut() = Some(ViewContext {
            torrent_list: torrent_list.clone(),
            config: config.clone(),
            search_entry: search_entry.clone(),
            widget_cache: widget_cache.clone(),
        })
    });
    gtk::glib::spawn_future_local(async move {
        while refresh_receiver.recv().await.is_some() {
            // Više okidača dok je prethodni fetch trajao = jedan refresh
            while refresh_receiver.try_recv().is_ok() {}

            update_torrent_list(
                torrent_list.clone(),
                config.clone(),
                dl_speed_label.clone(),
                ul_speed_label.clone(),
                count_label.clone(),
                search_entry.clone(),
                widget_cache.clone(),
                sidebar_widgets.clone(),
            )
            .await;
        }
    });

    // Simple 2-second polling for background sync — samo šalje okidač
    gtk::glib::timeout_add_local(std::time::Duration::from_secs(2), move || {
        // Don't fetch if context menu is open
        let menu_open = CONTEXT_MENU_OPEN.lock().map(|m| *m).unwrap_or(false);
        if !menu_open {
            trigger_immediate_refresh();
        }
        gtk::glib::ControlFlow::Continue
    });

    // Poruka ispod spinnera dok se daemon pokreće
    start_loading_description_watch();

    // Initial update
    trigger_immediate_refresh();

    widget_cache_for_return
}

pub async fn update_torrent_list(
    torrent_list: gtk::ListBox,
    config: Rc<RefCell<AppConfig>>,
    dl_speed_label: Rc<RefCell<gtk::Label>>,
    ul_speed_label: Rc<RefCell<gtk::Label>>,
    count_label: Rc<RefCell<gtk::Label>>,
    search_entry: gtk::SearchEntry,
    widget_cache: TorrentWidgetCache,
    sidebar_widgets: Rc<RefCell<SidebarWidgets>>,
) {
    let url = config.borrow().transmission_url.clone();

    // Create oneshot channel for receiving results - NON-BLOCKING
    let (tx, rx) = tokio::sync::oneshot::channel::<
        Result<(Vec<TorrentInfo>, Option<crate::transmission::SessionStats>), String>,
    >();

    // Spawn async task on global runtime - does NOT block GTK main thread
    let url_clone = url.clone();
    TOKIO_RUNTIME.spawn(async move {
        // Timeout: fetch-ovi idu jedan za drugim, pa daemon koji visi ne sme da zaustavi
        // sve buduće refresh-ove
        let result = match tokio::time::timeout(
            std::time::Duration::from_secs(10),
            fetch_torrents_and_stats_async(&url_clone),
        )
        .await
        {
            Ok(result) => result,
            Err(_) => Err("Transmission did not respond within 10 s".to_string()),
        };
        let _ = tx.send(result);
    });

    // Wait for result using async/await - GTK main loop stays responsive
    let result = rx.await;

    match result {
        Ok(Ok((torrents, session_stats))) => {
            if !FIRST_LIST_LOGGED.swap(true, Ordering::SeqCst) {
                println!(
                    "📋 First torrent list: {} torrents, {} ms after start",
                    torrents.len(),
                    crate::APP_LAUNCH.elapsed().as_millis()
                );
            }

            // Povezani smo — prazna lista sada stvarno znači "No torrents"
            DAEMON_STATE.store(DAEMON_READY, Ordering::SeqCst);
            set_list_placeholder("empty", None);
            set_connection_banner(false);

            // === PENDING LOGIC ===
            // Check if we should start any pending torrents. Šalje RPC (labele, start) — mora na
            // TOKIO_RUNTIME: direktan await ovde (GTK executor) je pucao sa "no reactor running"
            // čim treba nova konekcija, i to je gasilo petlju osvežavanja liste.
            {
                let url = url.clone();
                let torrents = torrents.clone();
                crate::run_on_tokio(async move {
                    check_and_start_auto_resume(&url, &torrents, None).await;
                })
                .await;
            }

            // Calculate total speeds and torrent count
            let mut total_download_speed = 0i64;
            let mut total_upload_speed = 0i64;
            let torrent_count = torrents.len();

            for torrent in &torrents {
                total_download_speed += torrent.rate_download;
                total_upload_speed += torrent.rate_upload;
            }

            crate::ui::status_bar::sync_turtle();

            crate::tray::update(
                format!("↓ {} · ↑ {}", format_speed(total_download_speed), format_speed(total_upload_speed)),
                crate::ui::status_bar::alt_speed_enabled(),
            );

            // Update status bar labels
            dl_speed_label
                .borrow()
                .set_text(&format!("↓ {}", format_speed(total_download_speed)));
            ul_speed_label
                .borrow()
                .set_text(&format!("↑ {}", format_speed(total_upload_speed)));

            let count_text = if torrent_count == 1 {
                "1 torrent".to_string()
            } else {
                format!("{} torrents", torrent_count)
            };
            count_label.borrow().set_text(&count_text);

            // Update sidebar widgets
            update_sidebar(
                &sidebar_widgets,
                &torrents,
                total_download_speed,
                total_upload_speed,
                session_stats.as_ref(),
            );

            // Poslednja lista sa servera — sort/filter/pretraga se primenjuju odmah iz nje
            LAST_TORRENTS.with(|last| *last.borrow_mut() = Some(torrents.clone()));

            render_torrent_list(torrents, &torrent_list, &config, &search_entry, &widget_cache, false);
        }
        Ok(Err(e)) => {
            // Check if error is connection refused - daemon is stopped
            let error_msg = e.to_string();
            if error_msg.contains("Connection refused") || error_msg.contains("connect error") {
                // Daemon is stopped - stop spamming errors
                // (Only print once per session, not every 2 seconds)
            } else {
                eprintln!("Error fetching torrents: {}", e);
            }
            // Dok se daemon još pokreće, placeholder ostaje "Connecting…";
            // tek kad start stvarno ne uspe, prikaži grešku.
            if DAEMON_STATE.load(Ordering::SeqCst) == DAEMON_FAILED {
                let msg = DAEMON_ERROR.lock().ok().and_then(|m| m.clone());
                set_list_placeholder("error", msg.as_deref());
            }
            // Banner tek kad daemon ne startuje (ne tokom pokretanja) — lista može da prikazuje
            // zastarele podatke, korisnik mora da zna da veza ne radi
            if DAEMON_STATE.load(Ordering::SeqCst) != DAEMON_STARTING {
                set_connection_banner(true);
            }
            // Update status bar with error state
            dl_speed_label.borrow().set_text("↓ 0");
            ul_speed_label.borrow().set_text("↑ 0");
            count_label.borrow().set_text("0 torrents");
        }
        Err(_) => {
            // Channel receive error - don't spam
            // Update status bar with error state
            dl_speed_label.borrow().set_text("↓ 0");
            ul_speed_label.borrow().set_text("↑ 0");
            count_label.borrow().set_text("0 torrents");
        }
    }
}

// Async function to fetch torrents and session stats - runs on Tokio runtime, NOT on GTK thread
async fn fetch_torrents_and_stats_async(
    url: &str,
) -> Result<(Vec<TorrentInfo>, Option<crate::transmission::SessionStats>), String> {
    let mut client = get_transmission_client(url).map_err(|e| e.to_string())?;

    // 1. Laka polja za sve torrente (~25 KB umesto ~1.2 MB sa peers/trackers/files)
    let mut torrents = client.get_torrents_light().await.map_err(|e| e.to_string())?;

    // 2. Sva polja samo za selektovani torrent (sidebar "Selected Torrent", piece map)
    let selected = super::types::get_selected_torrent_id()
        .filter(|id| torrents.iter().any(|t| t.id == *id));
    if let Some(sel) = selected {
        if let Ok(details) = client.get_torrents_details_by_ids(&[sel]).await {
            if let Some(detail) = details.into_iter().next() {
                if let Some(t) = torrents.iter_mut().find(|t| t.id == sel) {
                    *t = detail;
                }
            }
        }
    }

    // 3. Peers lista samo za torrente koji imaju povezane peer-ove
    //    (podnaslov ∙seeders ∙leechers i tooltip u listi)
    let peer_ids: Vec<i32> = torrents
        .iter()
        .filter(|t| t.peers_connected > 0 && Some(t.id) != selected)
        .map(|t| t.id)
        .collect();
    if let Ok(mut peers) = client.get_torrents_array_field(&peer_ids, "peers").await {
        for t in torrents.iter_mut() {
            if let Some(p) = peers.remove(&t.id) {
                t.peers = Some(p);
            }
        }
    }

    // 4. Wanted statistika za torrente sa preskočenim fajlovima (✴️).
    //    `sizeWhenDone` tu NE pomaže: kad torrent ima sve delove, Transmission vraća punu
    //    veličinu. Treba zbir veličina wanted fajlova:
    //    - veličine fajlova se ne menjaju → dohvate se JEDNOM po torrentu i keširaju
    //    - napredak po fajlu (`fileStats`: samo brojevi, bez imena) svaki ciklus
    let partial_ids: Vec<i32> = torrents
        .iter()
        .filter(|t| t.files.is_none())
        .filter(|t| t.wanted.as_ref().is_some_and(|w| w.contains(&0)))
        .map(|t| t.id)
        .collect();
    if !partial_ids.is_empty() {
        let missing: Vec<i32> = {
            let cache = FILE_LENGTHS_CACHE.lock().unwrap();
            partial_ids.iter().copied().filter(|id| !cache.contains_key(id)).collect()
        };
        if let Ok(files) = client.get_torrents_array_field(&missing, "files").await {
            let mut cache = FILE_LENGTHS_CACHE.lock().unwrap();
            for (id, list) in files {
                let lengths = list
                    .iter()
                    .map(|f| f.get("length").and_then(|l| l.as_i64()).unwrap_or(0))
                    .collect();
                cache.insert(id, lengths);
            }
        }

        if let Ok(mut stats) = client.get_torrents_array_field(&partial_ids, "fileStats").await {
            let cache = FILE_LENGTHS_CACHE.lock().unwrap();
            for t in torrents.iter_mut() {
                let (Some(file_stats), Some(lengths)) = (stats.remove(&t.id), cache.get(&t.id)) else {
                    continue;
                };
                // Sintetička files lista (bez imena) — dovoljna za calculate_wanted_files_stats
                let files: Vec<serde_json::Value> = lengths
                    .iter()
                    .zip(file_stats.iter())
                    .map(|(len, fs)| {
                        serde_json::json!({
                            "length": len,
                            "bytesCompleted": fs.get("bytesCompleted").and_then(|b| b.as_i64()).unwrap_or(0),
                        })
                    })
                    .collect();
                t.files = Some(files);
            }
        }
    }

    // Get session stats for sidebar
    let session_stats = client.get_session_stats().await.ok();

    // Kornjača (alternativni limiti) — dugme u statusnoj traci prati daemon
    if let Ok(alt) = client.get_alt_speed().await {
        crate::ui::status_bar::store_alt_speed(alt);
    }

    // Update session ID if changed
    if let Some(session_id) = &client.session_id {
        update_client_session_id(url, session_id.clone());
    }

    Ok((torrents, session_stats))
}

/// Updates all sidebar widgets with current data
fn update_sidebar(
    sidebar_widgets: &Rc<RefCell<SidebarWidgets>>,
    torrents: &[TorrentInfo],
    total_download_speed: i64,
    total_upload_speed: i64,
    session_stats: Option<&crate::transmission::SessionStats>,
) {
    let widgets = sidebar_widgets.borrow();

    // === SESSION SPEED ===
    widgets
        .session_download_speed
        .set_subtitle(&format!("↓ {}", format_speed(total_download_speed)));
    widgets
        .session_upload_speed
        .set_subtitle(&format!("↑ {}", format_speed(total_upload_speed)));

    // === SESSION TOTALS ===
    // Calculate session transfer as delta from app start baseline
    let (session_downloaded, session_uploaded) = {
        let mut baseline = TORRENT_SESSION_BASELINE.lock().unwrap();

        // Initialize app start time on first run
        let mut app_start = APP_START_TIME.lock().unwrap();
        if app_start.is_none() {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs() as i64;
            *app_start = Some(now);
        }
        drop(app_start);

        let result = torrents
            .iter()
            .fold((0i64, 0i64), |(total_dl, total_ul), torrent| {
                // Initialize baseline for this torrent if not exists
                baseline.entry(torrent.id).or_insert((torrent.downloaded_ever, torrent.uploaded_ever));

                // Get baseline values
                let (initial_dl, initial_ul) = baseline.get(&torrent.id).unwrap_or(&(0, 0));

                // Calculate delta from app start
                let torrent_session_dl = torrent.downloaded_ever - initial_dl;
                let torrent_session_ul = torrent.uploaded_ever - initial_ul;

                (total_dl + torrent_session_dl, total_ul + torrent_session_ul)
            });

        // Release lock before continuing
        drop(baseline);
        result
    };

    // Count active torrents
    let active_count = if let Some(stats) = session_stats {
        stats.active_torrent_count.unwrap_or(0)
    } else {
        torrents
            .iter()
            .filter(|t| t.status == 4 || t.status == 6)
            .count() as i32
    };

    widgets
        .session_downloaded
        .set_subtitle(&format_size(session_downloaded));
    widgets
        .session_uploaded
        .set_subtitle(&format_size(session_uploaded));

    let active_text = if active_count == 1 {
        "1 torrent".to_string()
    } else {
        format!("{} torrents", active_count)
    };
    widgets.session_active.set_subtitle(&active_text);

    // Session ratio
    let session_ratio = if session_downloaded > 0 {
        session_uploaded as f64 / session_downloaded as f64
    } else {
        0.0
    };
    widgets
        .session_ratio
        .set_subtitle(&format!("{:.2}", session_ratio));

    // === TORRENT INFO (selected torrent) ===
    let selected_id = super::types::get_selected_torrent_id();

    if let Some(id) = selected_id {
        // Find selected torrent
        if let Some(torrent) = torrents.iter().find(|t| t.id == id) {
            update_selected_torrent_info(&widgets, torrent);
        } else {
            // Torrent not found (maybe removed)
            clear_torrent_info(&widgets);
        }
    } else {
        // No torrent selected
        clear_torrent_info(&widgets);
    }
}

/// Updates sidebar with selected torrent info
fn update_selected_torrent_info(widgets: &SidebarWidgets, torrent: &TorrentInfo) {
    // Torrent Info - koristi title umesto subtitle
    let display_name = truncate_name(&torrent.name, 28); // Povećano sa 25 na 34
    widgets.torrent_file.set_title(&display_name);
    widgets.torrent_file.set_tooltip_text(Some(&torrent.name));

    // Size/Progress: samo wanted fajlovi kad su neki preskočeni (✴️) — isto kao lista i Properties
    if super::wanted_files::should_show_wanted_size(torrent) {
        let wanted = super::wanted_files::calculate_wanted_files_stats(torrent);
        widgets
            .torrent_size
            .set_subtitle(&format!("{} ✴️", format_size(wanted.wanted_total_size)));
        widgets.torrent_size.set_tooltip_text(Some(&format!(
            "Wanted files only\nFull torrent: {}",
            format_size(torrent.total_size)
        )));
        widgets
            .torrent_progress
            .set_subtitle(&format!("{:.1}%", wanted.wanted_progress * 100.0));
    } else {
        widgets
            .torrent_size
            .set_subtitle(&format_size(torrent.total_size));
        widgets.torrent_size.set_tooltip_text(None);
        widgets
            .torrent_progress
            .set_subtitle(&format!("{:.1}%", torrent.percent_done * 100.0));
    }

    // Torrent Transfer
    widgets
        .torrent_download_speed
        .set_subtitle(&format!("↓ {}", format_speed(torrent.rate_download)));
    widgets
        .torrent_upload_speed
        .set_subtitle(&format!("↑ {}", format_speed(torrent.rate_upload)));

    // Session DL/UL - calculate as delta from app start baseline (same as Session Statistics)
    let baseline = TORRENT_SESSION_BASELINE.lock().unwrap();
    let (initial_dl, initial_ul) = baseline.get(&torrent.id).unwrap_or(&(0, 0));

    let session_dl = torrent.downloaded_ever - initial_dl;
    let session_ul = torrent.uploaded_ever - initial_ul;

    widgets.torrent_session_dl.set_subtitle(&format_size(session_dl));
    widgets.torrent_session_ul.set_subtitle(&format_size(session_ul));

    // Total DL/UL
    widgets
        .torrent_total_dl
        .set_subtitle(&format_size(torrent.downloaded_ever));
    widgets
        .torrent_total_ul
        .set_subtitle(&format_size(torrent.uploaded_ever));

    // Ratio
    let ratio = if let Some(r) = torrent.upload_ratio {
        r
    } else if torrent.downloaded_ever > 0 {
        torrent.uploaded_ever as f64 / torrent.downloaded_ever as f64
    } else {
        0.0
    };
    widgets.torrent_ratio.set_subtitle(&format!("{:.2}", ratio));

    // Time (seeding/downloading time)
    let time_text = if let Some(seconds) = torrent.seconds_downloading {
        format_duration(seconds)
    } else {
        "—".to_string()
    };
    widgets.torrent_time.set_subtitle(&time_text);

    // Timeline
    // Added - kada je torrent dodat u klijent
    let added_text = if let Some(added_date) = torrent.added_date {
        format_time_ago(added_date)
    } else {
        "Unknown".to_string()
    };
    widgets.torrent_added.set_subtitle(&added_text);

    // Started - show app start time if torrent was active when app started, otherwise show actual start_date
    let started_text = if torrent.status == 0 {
        "Not started".to_string()
    } else {
        // Get app start time
        let app_start = APP_START_TIME.lock().unwrap();
        let app_start_time = app_start.unwrap_or(0);
        drop(app_start);

        if let Some(start_date) = torrent.start_date {
            // If torrent was started before app started, show app start time
            // Otherwise show actual torrent start time
            let display_time = if start_date < app_start_time {
                app_start_time
            } else {
                start_date
            };
            format_time_ago(display_time)
        } else {
            "—".to_string()
        }
    };
    widgets.torrent_started.set_subtitle(&started_text);

    // ETA
    let eta_text = if torrent.percent_done >= 1.0 || torrent.status == 6 {
        // Status 6 = seeding, percent_done >= 1.0 = completed
        "Completed".to_string()
    } else if let Some(eta) = torrent.eta {
        format_eta(eta)
    } else {
        "—".to_string()
    };
    widgets.torrent_eta.set_subtitle(&eta_text);

    // Active time (cumulative downloading time)
    let active_text = if let Some(seconds) = torrent.seconds_downloading {
        if seconds > 0 {
            format_duration(seconds)
        } else {
            "—".to_string()
        }
    } else {
        "—".to_string()
    };
    widgets.torrent_active.set_subtitle(&active_text);

    // Speed Limits
    {
        let config = AppConfig::load().unwrap_or_default();

        let dl_text = if torrent.download_limit_enabled {
            format!("{} KB/s", torrent.download_limit)
        } else if config.download_speed_enabled {
            format!("{} KB/s", config.max_download_speed)
        } else {
            "Unlimited".to_string()
        };

        let ul_text = if torrent.upload_limit_enabled {
            format!("{} KB/s", torrent.upload_limit)
        } else if config.upload_speed_enabled {
            format!("{} KB/s", config.max_upload_speed)
        } else {
            "Unlimited".to_string()
        };

        widgets.torrent_speed_dl.set_subtitle(&dl_text);
        widgets.torrent_speed_ul.set_subtitle(&ul_text);
    }
}

/// Clears torrent info when no torrent is selected
fn clear_torrent_info(widgets: &SidebarWidgets) {
    widgets.torrent_file.set_title("No torrent selected");
    widgets
        .torrent_file
        .set_tooltip_text(Some("No torrent selected"));
    widgets.torrent_size.set_subtitle("0 B");
    widgets.torrent_progress.set_subtitle("0%");

    widgets.torrent_download_speed.set_subtitle("↓ 0 B/s");
    widgets.torrent_upload_speed.set_subtitle("↑ 0 B/s");
    widgets.torrent_session_dl.set_subtitle("0 B");
    widgets.torrent_session_ul.set_subtitle("0 B");
    widgets.torrent_total_dl.set_subtitle("0 B");
    widgets.torrent_total_ul.set_subtitle("0 B");
    widgets.torrent_ratio.set_subtitle("0.00");
    widgets.torrent_time.set_subtitle("0:00:00");

    widgets.torrent_speed_dl.set_subtitle("—");
    widgets.torrent_speed_ul.set_subtitle("—");

    widgets.torrent_added.set_subtitle("—");
    widgets.torrent_started.set_subtitle("—");
    widgets.torrent_eta.set_subtitle("—");
    widgets.torrent_active.set_subtitle("—");
}

/// Truncates a name to max_len characters with ellipsis
fn truncate_name(name: &str, max_len: usize) -> String {
    if name.len() <= max_len {
        name.to_string()
    } else {
        // BEZBEDNA UTF-8 truncation
        let mut truncate_at = max_len.saturating_sub(1);

        // Osiguraj da ne sekemo u sredini UTF-8 karaktera
        while truncate_at > 0 && !name.is_char_boundary(truncate_at) {
            truncate_at -= 1;
        }

        format!("{}…", &name[..truncate_at])
    }
}

// ===== PENDING QUEUE LOGIC =====

use std::sync::atomic::{AtomicI32, Ordering as AtomicOrdering};

// Track previous active and pending counts to detect new torrents being added
static PREVIOUS_ACTIVE_COUNT: AtomicI32 = AtomicI32::new(0);
static PREVIOUS_PENDING_COUNT: AtomicI32 = AtomicI32::new(0);

/// Checks if any pending torrents should be started based on queue system
/// Each pending torrent has its own target (stored in label: "pending:target:queue_position")
/// Only the first torrent in queue (queue_position=0) checks its target
async fn check_and_start_auto_resume(
    url: &str,
    torrents: &[TorrentInfo],
    _session_stats: Option<&crate::transmission::SessionStats>,
) {
    // Count CURRENTLY active DOWNLOADING torrents (status 4, NOT pending)
    let current_active = torrents
        .iter()
        .filter(|t| {
            // Count only downloading torrents (not pending)
            t.status == 4 && !super::types::has_pending_label(&t.labels)
        })
        .count() as i32;

    // Find all pending torrents
    let mut pending_torrents: Vec<&TorrentInfo> = torrents
        .iter()
        .filter(|t| t.status == 0 && super::types::has_pending_label(&t.labels))
        .collect();

    if pending_torrents.is_empty() {
        // Reset previous counts ako nema pending torrenta
        PREVIOUS_ACTIVE_COUNT.store(current_active, AtomicOrdering::SeqCst);
        PREVIOUS_PENDING_COUNT.store(0, AtomicOrdering::SeqCst);
        return;
    }

    // Proveri da li je broj aktivnih PORASTAO (novi torrent dodat)
    let previous_active = PREVIOUS_ACTIVE_COUNT.load(AtomicOrdering::SeqCst);
    let previous_pending = PREVIOUS_PENDING_COUNT.load(AtomicOrdering::SeqCst);
    let current_pending = pending_torrents.len() as i32;

    // Razlikuj: pending→active vs novi torrent dodat
    // - Pending→Active: pending_count OPADA, active_count RASTE (ne povećavaj target - prirodan prelaz)
    // - Novi torrent ili RUČNO startovan pending: pending_count OSTAJE ISTI, active_count RASTE (povećaj target)
    // NAPOMENA: Ručno startovanje pending-a direktno povećava target u Start akciji, ovde samo detektujemo nove torrente
    if previous_active > 0 && current_active > previous_active {
        // Proveri da li se pending COUNT smanjio
        let pending_decreased = current_pending < previous_pending;

        if !pending_decreased {
            // Pending count nije opao → znači NOVI torrent dodat (ne pending→active)
            let increase = current_active - previous_active;
            println!("🆕 Detected {} new active torrent(s) added. Increasing all pending targets by {}", increase, increase);

            // Povećaj target SVIM pending torrentima
            if let Ok(mut client) = get_transmission_client(url) {
                for pending_torrent in &pending_torrents {
                    if let Some(old_target) = super::types::extract_pending_target(&pending_torrent.labels) {
                        if let Some(queue_pos) = super::types::extract_pending_queue_position(&pending_torrent.labels) {
                            let new_target = old_target + increase;
                            let new_label = super::types::create_pending_label(new_target, queue_pos);

                            if let Err(e) = client.set_torrent_labels(pending_torrent.id, vec![new_label]).await {
                                eprintln!("Failed to update target for pending torrent {}: {}", pending_torrent.id, e);
                            } else {
                                println!("   Updated pending torrent {} target: {} → {}", pending_torrent.id, old_target, new_target);
                            }
                        }
                    }
                }

                // Update session ID if changed
                if let Some(session_id) = &client.session_id {
                    update_client_session_id(url, session_id.clone());
                }
            }
        } else {
            println!("📊 Pending→Active transition detected (active: {} → {}, pending: {} → {})",
                     previous_active, current_active, previous_pending, current_pending);
        }
    }

    // Ažuriraj previous counts
    PREVIOUS_ACTIVE_COUNT.store(current_active, AtomicOrdering::SeqCst);
    PREVIOUS_PENDING_COUNT.store(current_pending, AtomicOrdering::SeqCst);

    // Sort by queue_position (first in queue = queue_position 0)
    pending_torrents.sort_by_key(|t| {
        super::types::extract_pending_queue_position(&t.labels).unwrap_or(999)
    });

    // Get FIRST torrent in queue (queue_position = 0)
    if let Some(first_pending) = pending_torrents.first() {
        let queue_pos = super::types::extract_pending_queue_position(&first_pending.labels).unwrap_or(-1);

        // Only check if it's truly first in queue
        if queue_pos == 0 {
            let target = super::types::extract_pending_target(&first_pending.labels).unwrap_or(-1);



            // Check if it's time to activate this torrent
            if current_active <= target {
                println!("✅ Activating first pending torrent: {} (ID: {}) - target met ({} <= {})",
                         first_pending.name, first_pending.id, current_active, target);

                // Activate the torrent
                if let Ok(mut client) = get_transmission_client(url) {
                    // Remove pending label
                    if let Err(e) = client.set_torrent_labels(first_pending.id, vec![]).await {
                        eprintln!("Failed to remove pending label from torrent {}: {}", first_pending.id, e);
                        return;
                    }

                    // Start torrent
                    if let Err(e) = client.set_torrent_action(first_pending.id, "torrent-start").await {
                        eprintln!("Failed to start pending torrent {}: {}", first_pending.id, e);
                        return;
                    }

                    // Decrement queue_position for ALL OTHER pending torrents
                    for other_pending in pending_torrents.iter().skip(1) {
                        if let Some(old_target) = super::types::extract_pending_target(&other_pending.labels) {
                            if let Some(old_queue_pos) = super::types::extract_pending_queue_position(&other_pending.labels) {
                                let new_queue_pos = old_queue_pos - 1;
                                let new_label = super::types::create_pending_label(old_target, new_queue_pos);

                                if let Err(e) = client.set_torrent_labels(other_pending.id, vec![new_label]).await {
                                    eprintln!("Failed to update queue position for torrent {}: {}", other_pending.id, e);
                                }
                            }
                        }
                    }

                    println!("✅ Pending torrent activated: {} (ID: {})", first_pending.name, first_pending.id);

                    // Update session ID if changed
                    if let Some(session_id) = &client.session_id {
                        update_client_session_id(url, session_id.clone());
                    }
                }
            }
        }
    }
}
