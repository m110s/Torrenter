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
use crate::TOKIO_RUNTIME;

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

/// Sort, filter ili pretraga su promenjeni: odmah ponovo filtriraj / sortiraj listu
/// (bez RPC poziva i bez čekanja na sledeći fetch)
pub fn apply_view_change() {
    super::list_view::apply_view_change();
}

/// Nova lista sa servera → keševi, ListView, obaveštenja o završetku, piece map
fn render_torrent_list(torrents: &[TorrentInfo]) {
    // Svi torrenti (ne samo vidljivi kroz filter): Enter → Properties, clipboard provera…
    super::types::update_torrent_info_cache(torrents);
    if let Ok(mut priority_cache) = super::types::TORRENT_PRIORITY_CACHE.lock() {
        for torrent in torrents {
            priority_cache.insert(torrent.id, torrent.bandwidth_priority);
        }
    }

    super::list_view::update_torrents(torrents);
    super::refresh::check_and_send_completion_notifications(torrents);
    crate::ui::piece_map_panel::update_piece_map_from_cache();
}

pub fn start_torrent_updates(
    config: Rc<RefCell<AppConfig>>,
    dl_speed_label: Rc<RefCell<gtk::Label>>,
    ul_speed_label: Rc<RefCell<gtk::Label>>,
    count_label: Rc<RefCell<gtk::Label>>,
    sidebar_widgets: Rc<RefCell<SidebarWidgets>>,
) {
    // Pokreni/proveri daemon u OS threadu (ne blokira GTK). Čim daemon odgovori na RPC,
    // odmah okini refresh — ne čekaj sledeći 2s tick.
    std::thread::spawn(|| {
        let result = ensure_daemon_running();
        if let Err(e) = &result {
            eprintln!("❌ {}", e);
        }
        mark_daemon_result(&result);
    });

    // Kanal za refresh okidače. Jedan consumer na GTK threadu izvršava fetch-ove
    // jedan za drugim — nema 50ms polling-a (GTK se budi samo kad stigne okidač),
    // nema preklapanja fetch-ova, a okidač poslat tokom fetch-a se ne gubi.
    let (refresh_sender, mut refresh_receiver) = tokio::sync::mpsc::unbounded_channel::<()>();
    if let Ok(mut trigger) = REFRESH_TRIGGER.lock() {
        *trigger = Some(refresh_sender);
    }

    gtk::glib::spawn_future_local(async move {
        while refresh_receiver.recv().await.is_some() {
            // Više okidača dok je prethodni fetch trajao = jedan refresh
            while refresh_receiver.try_recv().is_ok() {}

            update_torrent_list(
                config.clone(),
                dl_speed_label.clone(),
                ul_speed_label.clone(),
                count_label.clone(),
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
}

pub async fn update_torrent_list(
    config: Rc<RefCell<AppConfig>>,
    dl_speed_label: Rc<RefCell<gtk::Label>>,
    ul_speed_label: Rc<RefCell<gtk::Label>>,
    count_label: Rc<RefCell<gtk::Label>>,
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
                    torrenter_core::pending::check_and_start_auto_resume(&url, &torrents).await;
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
            crate::ui::speed_menu::show_current_speeds(total_download_speed, total_upload_speed);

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

            render_torrent_list(&torrents);

            // Istorija za grafikon izabranog torrenta teče i u izgledu Classic
            crate::ui::properties_panel::widgets::speed_chart::record_torrent_speeds(&torrents);
            // Posle liste: ona bira torrent na startu i kad izabrani nestane (autoselect)
            crate::ui::sidebar_layout::refresh_panel();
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

// Fetch na Tokio runtime-u (ne na GTK niti): torrenter_core::fetch (laki fetch za sve,
// detalji samo za izabrani, peers, wanted veličine)
async fn fetch_torrents_and_stats_async(
    url: &str,
) -> Result<(Vec<TorrentInfo>, Option<crate::transmission::SessionStats>), String> {
    let snapshot = torrenter_core::fetch::fetch_snapshot(url, super::types::get_selected_torrent_id()).await?;
    // Kornjača (alternativni limiti) — dugme u statusnoj traci prati daemon
    if let Some(alt) = snapshot.alt_speed {
        crate::ui::status_bar::store_alt_speed(alt);
    }
    Ok((snapshot.torrents, snapshot.stats))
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

    // === SESSION SPEED (oba izgleda) ===
    let (down, up) = (
        format!("↓ {}", format_speed(total_download_speed)),
        format!("↑ {}", format_speed(total_upload_speed)),
    );
    widgets.session_download_speed.set_subtitle(&down);
    widgets.session_upload_speed.set_subtitle(&up);
    widgets.tabs.session_download_speed.set_subtitle(&down);
    widgets.tabs.session_upload_speed.set_subtitle(&up);
    widgets.speed_chart.push(total_download_speed, total_upload_speed);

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

    // Dno izgleda Tabs: ova sesija i svi torrenti u listi (od dodavanja)
    widgets.tabs.session.set(session_downloaded, session_uploaded);
    widgets.tabs.total.set(
        torrents.iter().map(|t| t.downloaded_ever).sum(),
        torrents.iter().map(|t| t.uploaded_ever).sum(),
    );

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
    let eta_text = if let Some(eta) = torrent.eta {
        format_eta(eta)
    } else {
        "—".to_string()
    };
    // Status 6 = seeding, percent_done >= 1.0 = completed
    let finished = torrent.percent_done >= 1.0 || torrent.status == 6;
    crate::ui::set_eta(&widgets.torrent_eta, finished, &eta_text);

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
    crate::ui::set_eta(&widgets.torrent_eta, false, "—");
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
