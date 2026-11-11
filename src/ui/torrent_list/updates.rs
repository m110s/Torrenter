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
use crate::ui::dialogs::torrent_properties::widgets::files::should_force_refresh;
use crate::ui::sidebar::SidebarWidgets;
use crate::utils::{ensure_daemon_running, format_size, format_speed};
use crate::{get_transmission_client, update_client_session_id, TOKIO_RUNTIME};

use super::types::*;

// Flag to prevent overlapping fetches
static FETCH_IN_PROGRESS: AtomicBool = AtomicBool::new(false);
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
use std::sync::mpsc::{channel, Sender};
use std::sync::Mutex;
use std::collections::HashMap;

lazy_static::lazy_static! {
    static ref REFRESH_TRIGGER: Mutex<Option<Sender<()>>> = Mutex::new(None);

    // Poruka greške ako daemon nije mogao da se pokrene
    static ref DAEMON_ERROR: Mutex<Option<String>> = Mutex::new(None);

    // Track initial downloaded_ever/uploaded_ever for each torrent when app starts
    // Key: torrent ID, Value: (initial_downloaded, initial_uploaded)
    static ref TORRENT_SESSION_BASELINE: Mutex<HashMap<i32, (i64, i64)>> = Mutex::new(HashMap::new());

    // Track app start time (for "Started" display - shows time from app start for active torrents)
    static ref APP_START_TIME: Mutex<Option<i64>> = Mutex::new(None);

    // Track initial seconds_downloading for each torrent (for session "Active" time)
    // Key: torrent ID, Value: initial_seconds_downloading
    static ref TORRENT_ACTIVE_TIME_BASELINE: Mutex<HashMap<i32, i64>> = Mutex::new(HashMap::new());
}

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

    // Create channel for immediate refresh triggers
    let (refresh_sender, refresh_receiver) = channel::<()>();
    if let Ok(mut trigger) = REFRESH_TRIGGER.lock() {
        *trigger = Some(refresh_sender);
    }

    // Fast check for immediate refresh triggers (every 50ms)
    let torrent_list_fast = torrent_list.clone();
    let config_fast = config.clone();
    let dl_speed_label_fast = dl_speed_label.clone();
    let ul_speed_label_fast = ul_speed_label.clone();
    let count_label_fast = count_label.clone();
    let search_entry_fast = search_entry.clone();
    let widget_cache_fast = widget_cache.clone();
    let sidebar_widgets_fast = sidebar_widgets.clone();

    // Okidač se pamti dok fetch ne bude slobodan (ranije se gubio ako je fetch bio u toku)
    let mut refresh_pending = false;
    gtk::glib::timeout_add_local(std::time::Duration::from_millis(50), move || {
        if DAEMON_STATE.load(Ordering::SeqCst) == DAEMON_STARTING {
            update_loading_description();
        }

        // Check for immediate refresh signals (isprazni kanal — više okidača = jedan refresh)
        while refresh_receiver.try_recv().is_ok() {
            refresh_pending = true;
        }
        if refresh_pending {
            // Wait while fetch is in progress, run as soon as it's free
            if !FETCH_IN_PROGRESS.load(Ordering::SeqCst) {
                refresh_pending = false;
                let torrent_list = torrent_list_fast.clone();
                let config = config_fast.clone();
                let dl_speed_label = dl_speed_label_fast.clone();
                let ul_speed_label = ul_speed_label_fast.clone();
                let count_label = count_label_fast.clone();
                let search_entry = search_entry_fast.clone();
                let widget_cache = widget_cache_fast.clone();
                let sidebar_widgets = sidebar_widgets_fast.clone();

                gtk::glib::spawn_future_local(async move {
                    update_torrent_list(
                        torrent_list,
                        config,
                        dl_speed_label,
                        ul_speed_label,
                        count_label,
                        search_entry,
                        widget_cache,
                        sidebar_widgets,
                    )
                    .await;
                });
            }
        }

        gtk::glib::ControlFlow::Continue
    });

    // Simple 2-second polling for background sync
    let torrent_list_clone = torrent_list.clone();
    let config_clone = config.clone();
    let dl_speed_label_clone = dl_speed_label.clone();
    let ul_speed_label_clone = ul_speed_label.clone();
    let count_label_clone = count_label.clone();
    let search_entry_clone = search_entry.clone();
    let widget_cache_clone = widget_cache.clone();
    let sidebar_widgets_clone = sidebar_widgets.clone();

    gtk::glib::timeout_add_local(std::time::Duration::from_secs(2), move || {
        // Skip if previous fetch still in progress
        if FETCH_IN_PROGRESS.load(Ordering::SeqCst) {
            return gtk::glib::ControlFlow::Continue;
        }

        // Don't fetch if context menu is open
        if let Ok(menu_open) = CONTEXT_MENU_OPEN.lock() {
            if *menu_open {
                return gtk::glib::ControlFlow::Continue;
            }
        }

        let torrent_list = torrent_list_clone.clone();
        let config = config_clone.clone();
        let dl_speed_label = dl_speed_label_clone.clone();
        let ul_speed_label = ul_speed_label_clone.clone();
        let count_label = count_label_clone.clone();
        let search_entry = search_entry_clone.clone();
        let widget_cache = widget_cache_clone.clone();
        let sidebar_widgets = sidebar_widgets_clone.clone();

        gtk::glib::spawn_future_local(async move {
            update_torrent_list(
                torrent_list,
                config,
                dl_speed_label,
                ul_speed_label,
                count_label,
                search_entry,
                widget_cache,
                sidebar_widgets,
            )
            .await;
        });

        gtk::glib::ControlFlow::Continue
    });

    // Initial update
    let widget_cache_for_return = widget_cache.clone();
    gtk::glib::spawn_future_local(async move {
        update_torrent_list(
            torrent_list,
            config,
            dl_speed_label,
            ul_speed_label,
            count_label,
            search_entry,
            widget_cache,
            sidebar_widgets,
        )
        .await;
    });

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
    // Mark fetch as in progress
    FETCH_IN_PROGRESS.store(true, Ordering::SeqCst);

    let config_borrow = config.borrow();
    let url = config_borrow.transmission_url.clone();

    // Get sort settings from config
    let sort_criteria = SortCriteria::from_string(&config_borrow.sort_criteria);
    let sort_direction = SortDirection::from_string(&config_borrow.sort_direction);
    drop(config_borrow);

    // Create oneshot channel for receiving results - NON-BLOCKING
    let (tx, rx) = tokio::sync::oneshot::channel::<
        Result<(Vec<TorrentInfo>, Option<crate::transmission::SessionStats>), String>,
    >();

    // Spawn async task on global runtime - does NOT block GTK main thread
    let url_clone = url.clone();
    TOKIO_RUNTIME.spawn(async move {
        let result = fetch_torrents_and_stats_async(&url_clone).await;
        let _ = tx.send(result);
    });

    // Wait for result using async/await - GTK main loop stays responsive
    let result = rx.await;

    // Mark fetch as complete
    FETCH_IN_PROGRESS.store(false, Ordering::SeqCst);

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

            // === PENDING LOGIC ===
            // Check if we should start any pending torrents
            check_and_start_auto_resume(&url, &torrents, session_stats.as_ref()).await;

            // Calculate total speeds and torrent count
            let mut total_download_speed = 0i64;
            let mut total_upload_speed = 0i64;
            let torrent_count = torrents.len();

            for torrent in &torrents {
                total_download_speed += torrent.rate_download;
                total_upload_speed += torrent.rate_upload;
            }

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

            // Get search query
            let search_query = search_entry.text().to_lowercase();

            // Filter torrents by search query if any
            let filtered_torrents: Vec<TorrentInfo> = if search_query.is_empty() {
                torrents
            } else {
                torrents
                    .into_iter()
                    .filter(|torrent| torrent.name.to_lowercase().contains(&search_query))
                    .collect()
            };

            // Filter by status (Select Options) - with labels support for pending
            let filtered_torrents: Vec<TorrentInfo> = filtered_torrents
                .into_iter()
                .filter(|torrent| super::types::torrent_matches_filter_with_labels(torrent.status, &torrent.labels))
                .collect();

            // Update torrent info cache (for keyboard Enter → properties)
            super::types::update_torrent_info_cache(&filtered_torrents);

            // Check for force refresh conditions
            let force_refresh = should_force_refresh()
                || crate::ui::dialogs::torrent_properties::widgets::files::should_sort_force_refresh(
                )
                || should_rebuild_for_progress_order_change(
                    &filtered_torrents,
                    &sort_criteria,
                    &sort_direction,
                );

            // Try in-place refresh first
            if !force_refresh
                && super::refresh::try_in_place_refresh(&filtered_torrents, &widget_cache)
            {
                // Still update piece map even on in-place refresh
                crate::ui::piece_map_panel::update_piece_map_from_cache();
                return;
            }

            // Full rebuild when necessary
            super::sections::full_rebuild_torrent_list(
                &torrent_list,
                filtered_torrents,
                widget_cache,
                &sort_criteria,
                &sort_direction,
            );

            // Update piece map panel with selected torrent data
            crate::ui::piece_map_panel::update_piece_map_from_cache();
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

    // Get all torrent details in a SINGLE batch request (optimized)
    let torrents = client
        .get_torrents_with_details()
        .await
        .map_err(|e| e.to_string())?;

    // Get session stats for sidebar
    let session_stats = client.get_session_stats().await.ok();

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

    widgets
        .torrent_size
        .set_subtitle(&format_size(torrent.total_size));
    widgets
        .torrent_progress
        .set_subtitle(&format!("{:.1}%", torrent.percent_done * 100.0));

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
