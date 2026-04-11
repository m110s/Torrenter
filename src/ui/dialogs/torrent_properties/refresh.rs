use gtk::prelude::*;
use libadwaita::prelude::*;

use crate::utils::{format_size, format_speed};
use crate::{get_transmission_client, update_client_session_id};

use super::helpers::*;
use super::widgets::{FilesWidgets, HealthWidgets, InfoWidgets, PeersWidgets, TrackersWidgets};
use super::widgets::health::update_health_widgets;

// === WANTED FILES FUNKCIJE - LOKALNE VERZIJE ZA REFRESH ===

// Struktura za wanted files statistike - uklonjen wanted_remaining
#[derive(Debug, Clone)]
struct WantedFilesStats {
    wanted_total_size: i64,
    wanted_downloaded: i64,
    wanted_progress: f64,
}

// GLAVNA FUNKCIJA: Izračunaj wanted files statistike
fn calculate_wanted_files_stats_refresh(
    torrent: &crate::transmission::TorrentInfo,
) -> WantedFilesStats {
    if let Some(files) = &torrent.files {
        if let Some(wanted_array) = &torrent.wanted {
            let mut total_size = 0i64;
            let mut downloaded = 0i64;

            for (i, file) in files.iter().enumerate() {
                if i < wanted_array.len() && wanted_array[i] != 0 {
                    // 0 = unwanted
                    let length = file.get("length").and_then(|l| l.as_i64()).unwrap_or(0);
                    let bytes_completed = file
                        .get("bytesCompleted")
                        .and_then(|b| b.as_i64())
                        .unwrap_or(0);
                    total_size += length;
                    downloaded += bytes_completed;
                }
            }

            let progress = if total_size > 0 {
                downloaded as f64 / total_size as f64
            } else {
                0.0
            };

            WantedFilesStats {
                wanted_total_size: total_size,
                wanted_downloaded: downloaded,
                wanted_progress: progress,
            }
        } else {
            // Fallback: ako nema wanted array, tretirati sve kao wanted
            WantedFilesStats {
                wanted_total_size: torrent.total_size,
                wanted_downloaded: torrent.downloaded_ever,
                wanted_progress: torrent.percent_done,
            }
        }
    } else {
        // Fallback: ako nema files array, koristiti torrent statistike
        WantedFilesStats {
            wanted_total_size: torrent.total_size,
            wanted_downloaded: torrent.downloaded_ever,
            wanted_progress: torrent.percent_done,
        }
    }
}

// HELPER: Treba li prikazati wanted size umesto total size?
fn should_show_wanted_size_refresh(torrent: &crate::transmission::TorrentInfo) -> bool {
    if let Some(_files) = &torrent.files {
        if let Some(wanted_array) = &torrent.wanted {
            let all_wanted = wanted_array.iter().all(|&wanted| wanted != 0);
            let has_unwanted = !all_wanted;
            return has_unwanted;
        }
    }

    false
}

// PROGRESS HELPER: Dobij progress na osnovu wanted files
fn get_effective_progress_refresh(torrent: &crate::transmission::TorrentInfo) -> f64 {
    if should_show_wanted_size_refresh(torrent) {
        calculate_wanted_files_stats_refresh(torrent).wanted_progress
    } else {
        torrent.percent_done
    }
}

pub fn trigger_instant_refresh(
    torrent_id: i32,
    transmission_url: String,
    info_widgets: InfoWidgets,
    peers_widgets: PeersWidgets,
    trackers_widgets: TrackersWidgets,
    files_widgets: FilesWidgets,
    health_widgets: HealthWidgets,
) {
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    let result_slot: Arc<Mutex<Option<anyhow::Result<crate::transmission::TorrentInfo>>>> =
        Arc::new(Mutex::new(None));
    let slot_thread = result_slot.clone();
    let url = transmission_url.clone();

    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let result = rt.block_on(async {
            match get_transmission_client(&url) {
                Ok(mut client) => match client.get_torrent_details(torrent_id).await {
                    Ok(Some(t)) => {
                        if let Some(sid) = &client.session_id {
                            update_client_session_id(&url, sid.clone());
                        }
                        Ok(t)
                    }
                    Ok(None) => Err(anyhow::anyhow!("Torrent not found")),
                    Err(e) => Err(e),
                },
                Err(e) => Err(e),
            }
        });
        *slot_thread.lock().unwrap() = Some(result);
    });

    gtk::glib::timeout_add_local(Duration::from_millis(50), move || {
        match result_slot.lock().unwrap().take() {
            None => gtk::glib::ControlFlow::Continue,
            Some(Ok(torrent)) => {
                update_info_widgets(&info_widgets, &torrent);
                update_peers_widgets(&peers_widgets, &torrent);
                update_trackers_widgets(&trackers_widgets, &torrent);
                update_files_widgets(&files_widgets, &torrent);
                update_health_widgets(&health_widgets, &torrent);
                gtk::glib::ControlFlow::Break
            }
            Some(Err(e)) => {
                eprintln!("❌ Instant refresh failed: {}", e);
                gtk::glib::ControlFlow::Break
            }
        }
    });
}

// === KRAJ WANTED FILES FUNKCIJA ===

// Jednostavan refresh sistem
pub fn start_simple_refresh(
    dialog_weak: gtk::glib::WeakRef<libadwaita::PreferencesDialog>,
    torrent_id: i32,
    transmission_url: String,
    info_widgets: InfoWidgets,
    peers_widgets: PeersWidgets,
    trackers_widgets: TrackersWidgets,
    files_widgets: FilesWidgets,
    health_widgets: HealthWidgets,
) {
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    gtk::glib::timeout_add_seconds_local(3, move || {
        let url = transmission_url.clone();
        let dw = dialog_weak.clone();
        let iw = info_widgets.clone();
        let pw = peers_widgets.clone();
        let tw = trackers_widgets.clone();
        let fw = files_widgets.clone();
        let hw = health_widgets.clone();

        let result_slot: Arc<Mutex<Option<anyhow::Result<crate::transmission::TorrentInfo>>>> =
            Arc::new(Mutex::new(None));
        let slot_thread = result_slot.clone();

        std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
            let result = rt.block_on(async {
                match get_transmission_client(&url) {
                    Ok(mut client) => match client.get_torrent_details(torrent_id).await {
                        Ok(Some(t)) => {
                            if let Some(sid) = &client.session_id {
                                update_client_session_id(&url, sid.clone());
                            }
                            Ok(t)
                        }
                        Ok(None) => Err(anyhow::anyhow!("Torrent not found")),
                        Err(e) => Err(e),
                    },
                    Err(e) => Err(e),
                }
            });
            *slot_thread.lock().unwrap() = Some(result);
        });

        gtk::glib::timeout_add_local(Duration::from_millis(50), move || {
            match result_slot.lock().unwrap().take() {
                None => gtk::glib::ControlFlow::Continue,
                Some(result) => {
                    if dw.upgrade().is_some() {
                        if let Ok(torrent) = result {
                            update_info_widgets(&iw, &torrent);
                            update_peers_widgets(&pw, &torrent);
                            update_trackers_widgets(&tw, &torrent);
                            update_files_widgets(&fw, &torrent);
                            update_health_widgets(&hw, &torrent);
                        }
                    }
                    gtk::glib::ControlFlow::Break
                }
            }
        });

        gtk::glib::ControlFlow::Continue
    });
}

// AŽURIRANA Widget update funkcija za Information tab - DIREKTAN ACTIONROW REFRESH
pub fn update_info_widgets(widgets: &InfoWidgets, torrent: &crate::transmission::TorrentInfo) {
    // === WANTED FILES CALCULATION ===
    let wanted_stats = calculate_wanted_files_stats_refresh(torrent);
    let show_wanted = should_show_wanted_size_refresh(torrent);
    let effective_progress = get_effective_progress_refresh(torrent);

    // === DIREKTAN ACTIONROW REFRESH - JEDNOSTAVAN PRISTUP ===

    // Status - direktno subtitle
    let status_text = match torrent.status {
        0 => "Stopped",
        1 => "Check waiting",
        2 => "Checking",
        3 => "Download waiting",
        4 => "Downloading",
        5 => "Seed waiting",
        6 => "Seeding",
        _ => "Unknown",
    };
    widgets.status_label.set_subtitle(status_text);

    // Size - KORISTI WANTED SIZE AKO JE RELEVANT SA ZVEZDICOM
    let size_text = if show_wanted {
        format!("{} ✴️", format_size(wanted_stats.wanted_total_size))
    } else {
        format_size(torrent.total_size)
    };
    widgets.size_label.set_subtitle(&size_text);

    // Progress - KORISTI WANTED PROGRESS - SADA SAMO TEKST!
    widgets
        .progress_row
        .set_subtitle(&format!("{:.1}% complete", effective_progress * 100.0));
    widgets
        .progress_bar
        .set_subtitle(&format!("{:.1}% complete", effective_progress * 100.0)); // Oba su isti ActionRow

    // NEMA VIŠE progress_bar.set_fraction() ili CSS klasa!

    // Download/Upload Speeds - DIREKTNO NA ACTIONROW!
    widgets
        .download_speed_label
        .set_subtitle(&format_speed(torrent.rate_download));
    widgets
        .upload_speed_label
        .set_subtitle(&format_speed(torrent.rate_upload)); // DODANO!

    // Ratio - KORISTI WANTED DOWNLOADED
    let ratio = if let Some(upload_ratio) = torrent.upload_ratio {
        upload_ratio
    } else if wanted_stats.wanted_downloaded > 0 {
        torrent.uploaded_ever as f64 / wanted_stats.wanted_downloaded as f64
    } else {
        0.0
    };
    widgets.ratio_label.set_subtitle(&format!("{:.2}", ratio));

    // Downloaded - KORISTI WANTED DOWNLOADED SA ZVEZDICOM
    let downloaded_text = if show_wanted {
        format!("{} ✴️", format_size(wanted_stats.wanted_downloaded))
    } else {
        format_size(torrent.downloaded_ever)
    };
    widgets.downloaded_label.set_subtitle(&downloaded_text);

    // Uploaded
    widgets
        .uploaded_label
        .set_subtitle(&format_size(torrent.uploaded_ever));

    // Session data - PRAVI SESSION CALCULATION
    let session_text = if let Some(start_date) = torrent.start_date {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;
        let session_duration = now - start_date;

        // Session downloaded estimation SA WANTED SUPPORT
        let session_downloaded_text = if let Some(seconds_downloading) = torrent.seconds_downloading
        {
            if seconds_downloading > 0 && torrent.rate_download > 0 {
                let avg_download_rate =
                    if wanted_stats.wanted_downloaded > 0 && seconds_downloading > 0 {
                        wanted_stats.wanted_downloaded / seconds_downloading
                    } else {
                        torrent.rate_download
                    };

                let session_downloaded = if session_duration > 0 {
                    let session_download_time =
                        std::cmp::min(session_duration, seconds_downloading);
                    avg_download_rate * session_download_time
                } else {
                    0
                };

                format_size(session_downloaded)
            } else {
                "0 B".to_string()
            }
        } else if torrent.rate_download > 0 && session_duration > 0 {
            let estimated_session_dl = torrent.rate_download * session_duration;
            format!("~{}", format_size(estimated_session_dl))
        } else {
            "0 B".to_string()
        };

        // Session uploaded estimation
        let session_uploaded_text = if torrent.rate_upload > 0 {
            if session_duration > 0 {
                let estimated_session_ul = torrent.rate_upload * session_duration;
                format_size(estimated_session_ul)
            } else {
                "0 B".to_string()
            }
        } else if let Some(seconds_seeding) = torrent.seconds_seeding {
            if seconds_seeding > 0 {
                let avg_upload_rate = if torrent.uploaded_ever > 0 && seconds_seeding > 0 {
                    torrent.uploaded_ever / seconds_seeding
                } else {
                    0
                };

                let session_upload_time = std::cmp::min(session_duration, seconds_seeding);
                let session_uploaded = if session_upload_time > 0 {
                    avg_upload_rate * session_upload_time
                } else {
                    0
                };

                format_size(session_uploaded)
            } else {
                "0 B".to_string()
            }
        } else {
            "0 B".to_string()
        };

        // Ažuriraj session labels
        widgets
            .session_downloaded_label
            .set_subtitle(&session_downloaded_text);
        widgets
            .session_uploaded_label
            .set_subtitle(&session_uploaded_text);

        format_duration(session_duration)
    } else {
        widgets.session_downloaded_label.set_subtitle("N/A");
        widgets.session_uploaded_label.set_subtitle("N/A");
        "Unknown".to_string()
    };

    // Session Time
    widgets.session_time_label.set_subtitle(&session_text);

    // ETA - KORISTI WANTED FILES CALCULATION
    let eta_text = if let Some(eta) = torrent.eta {
        format_eta(eta)
    } else {
        if torrent.rate_download > 0 && effective_progress < 1.0 {
            let remaining_bytes = wanted_stats.wanted_total_size - wanted_stats.wanted_downloaded;
            let eta_seconds = remaining_bytes / torrent.rate_download;
            format_eta(eta_seconds)
        } else if effective_progress >= 1.0 {
            "Complete".to_string()
        } else {
            "Unknown".to_string()
        }
    };
    widgets.eta_label.set_subtitle(&eta_text);

    // Added
    let added_text = if let Some(added_date) = torrent.added_date {
        format_time_ago(added_date)
    } else if let Some(date_created) = torrent.date_created {
        format_time_ago(date_created)
    } else {
        "Unknown".to_string()
    };
    widgets.added_label.set_subtitle(&added_text);

    // Started/Completed - AŽURIRANO SA WANTED SUPPORT I STATUS PROVEROM
    let started_text = if effective_progress >= 1.0 {
        if let Some(done_date) = torrent.done_date {
            if done_date > 0 {
                format!("Completed {}", format_time_ago(done_date))
            } else {
                "Completed recently".to_string()
            }
        } else {
            "Completed just now".to_string()
        }
    } else {
        if let Some(start_date) = torrent.start_date {
            // Proveri status torrenta - ako je pauziran, ne prikazuj stari timestamp
            if torrent.status == 0 {
                // Stopped/Paused
                "Not started".to_string()
            } else {
                format_time_ago(start_date)
            }
        } else {
            "Not started".to_string()
        }
    };
    widgets.started_label.set_subtitle(&started_text);

    // Active Time
    let active_text = if let Some(seconds_downloading) = torrent.seconds_downloading {
        format_duration(seconds_downloading)
    } else {
        "Unknown".to_string()
    };
    widgets.active_time_label.set_subtitle(&active_text);
}

pub fn update_peers_widgets(widgets: &PeersWidgets, torrent: &crate::transmission::TorrentInfo) {
    // Ažuriraj peer statistike
    let (connected_peers, seeders, leechers) = if let Some(peers_array) = &torrent.peers {
        let mut seeders = 0;
        let mut leechers = 0;

        for peer in peers_array {
            if let Some(progress) = peer.get("progress").and_then(|p| p.as_f64()) {
                if progress >= 1.0 {
                    seeders += 1;
                } else {
                    leechers += 1;
                }
            }
        }

        (peers_array.len(), seeders, leechers)
    } else {
        (0, 0, 0)
    };

    widgets
        .summary_connected
        .set_subtitle(&connected_peers.to_string());
    widgets.summary_seeders.set_subtitle(&seeders.to_string());
    widgets.summary_leechers.set_subtitle(&leechers.to_string());

    // AŽURIRAJ POSTOJEĆI TITLE (pozicija 1)!
    let peer_list_title = format!("Peer List ({} total)", connected_peers);
    widgets.peer_list_title_row.set_title(&peer_list_title);

    // Pomeri fokus pre brisanja da se izbegne grab_focus na orphan row
    if let Some(root) = widgets.peer_list_container.root() {
        if let Some(window) = root.downcast_ref::<gtk::Window>() {
            gtk::prelude::GtkWindowExt::set_focus(window, gtk::Widget::NONE);
        }
    }

    // Očisti postojeće peer widget-e iz kontejnera
    while let Some(child) = widgets.peer_list_container.first_child() {
        widgets.peer_list_container.remove(&child);
    }

    // Ažuriraj peer listu sa novim podacima
    if let Some(peers_array) = &torrent.peers {
        if !peers_array.is_empty() {
            // Sortirati podatke - isto kao originalno
            let mut peer_data: Vec<_> = peers_array
                .iter()
                .map(|peer| {
                    let address = peer
                        .get("address")
                        .and_then(|a| a.as_str())
                        .unwrap_or("Unknown");
                    let client_name = peer
                        .get("clientName")
                        .and_then(|c| c.as_str())
                        .unwrap_or("Unknown Client");
                    let progress = peer.get("progress").and_then(|p| p.as_f64()).unwrap_or(0.0);
                    let rate_to_client = peer
                        .get("rateToClient")
                        .and_then(|r| r.as_i64())
                        .unwrap_or(0);
                    let rate_to_peer = peer.get("rateToPeer").and_then(|r| r.as_i64()).unwrap_or(0);

                    (address, client_name, progress, rate_to_client, rate_to_peer)
                })
                .collect();

            peer_data.sort_by(|a, b| {
                let progress_a = a.2;
                let progress_b = b.2;

                match (progress_a >= 1.0, progress_b >= 1.0) {
                    (true, false) => std::cmp::Ordering::Less,
                    (false, true) => std::cmp::Ordering::Greater,
                    (true, true) => progress_b
                        .partial_cmp(&progress_a)
                        .unwrap_or(std::cmp::Ordering::Equal),
                    (false, false) => progress_b
                        .partial_cmp(&progress_a)
                        .unwrap_or(std::cmp::Ordering::Equal),
                }
            });

            // Dodaj nove peer row-ove
            for (address, client_name, progress, rate_to_client, rate_to_peer) in
                peer_data.iter().take(50)
            {
                // Kružić sa bojom u zavisnosti od progresa
                let circle = if *progress >= 1.0 {
                    "🟢" // Zelena - 100%
                } else if *progress >= 0.5 {
                    "🟠" // Narandžasta - 50-99%
                } else if *progress > 0.0 {
                    "🟡" // Svetlo žuta - 1-49%
                } else {
                    "⚪" // Bela/siva - 0%
                };

                // Progress tekst sa kružićem (samo kružić u boji, tekst normalan)
                let progress_text = if *progress >= 1.0 {
                    format!("{} Complete", circle)
                } else {
                    format!(
                        "{} Progress: <span weight='bold'>{:.1}%</span>",
                        circle,
                        progress * 100.0
                    )
                };

                let peer_row = libadwaita::ActionRow::builder()
                    .title(&format!(
                        "{} {} {}",
                        get_country_flag(address),
                        address,
                        client_name
                    ))
                    .subtitle(&format!(
                        "{} • ↓ {} • ↑ {}",
                        progress_text,
                        format_speed(*rate_to_client),
                        format_speed(*rate_to_peer)
                    ))
                    .build();

                // Omogući markup za subtitle
                peer_row.set_use_markup(true);

                let peer_icon = if *progress >= 1.0 {
                    let icon = gtk::Image::from_icon_name("network-transmit-symbolic");
                    icon.add_css_class("status-icon-upload");
                    icon
                } else {
                    let icon = gtk::Image::from_icon_name("network-transmit-symbolic");
                    icon.add_css_class("status-icon-download");
                    icon
                };
                peer_icon.set_pixel_size(20);
                peer_row.add_prefix(&peer_icon);

                // Sa ovim (kao na glavnom):
                let peer_progress = gtk::ProgressBar::new();
                peer_progress.set_fraction(*progress);
                peer_progress.set_valign(gtk::Align::Center);
                peer_progress.set_width_request(60);
                peer_progress.add_css_class("osd");

                if *progress >= 1.0 {
                    peer_progress.add_css_class("seeding");
                } else {
                    peer_progress.add_css_class("downloading");
                }

                peer_row.add_suffix(&peer_progress);
                widgets.peer_list_container.append(&peer_row);
            }
        } else {
            // Nema peer-ova
            let no_peers_row = libadwaita::ActionRow::builder()
                .title("No active peers")
                .subtitle("This torrent is not currently connected to any peers")
                .build();

            let info_icon = gtk::Image::from_icon_name("dialog-information-symbolic");
            info_icon.set_pixel_size(20);
            info_icon.add_css_class("status-icon");
            no_peers_row.add_prefix(&info_icon);
            widgets.peer_list_container.append(&no_peers_row);
        }
    }
}

// ISPRAVLJENA update_trackers_widgets funkcija - OWNERSHIP FIX!
pub fn update_trackers_widgets(
    widgets: &TrackersWidgets,
    torrent: &crate::transmission::TorrentInfo,
) {
    // Izračunaj broj tracker-a
    let tracker_count = if let Some(tracker_stats) = &torrent.tracker_stats {
        tracker_stats.len()
    } else if let Some(trackers) = &torrent.trackers {
        trackers.len()
    } else {
        0
    };

    // AŽURIRAJ POSTOJEĆI TITLE!
    let tracker_list_title = format!("Tracker List ({} total)", tracker_count);
    widgets
        .tracker_list_title_row
        .set_title(&tracker_list_title);

    // NOVA LOGIKA: SAMO AŽURIRAJ POSTOJEĆE ROW-OVE (ne briši checkboxes!)
    // Isto kao u update_files_widgets - iteruj kroz postojeće widget-e

    if let Some(tracker_stats) = &torrent.tracker_stats {
        if !tracker_stats.is_empty() {
            // Iteruj kroz postojeće row-ove i ažuriraj ih
            let mut child = widgets.tracker_list_container.first_child();
            let mut tracker_index = 0;

            while let Some(current_child) = child {
                // ISPRAVKA: Clone pre downcast-a da sačuvamo referencu
                let next_child = current_child.next_sibling();

                if let Ok(row) = current_child.downcast::<libadwaita::ActionRow>() {
                    // Ažuriraj ovaj row sa novim tracker podacima
                    if tracker_index < tracker_stats.len() {
                        let tracker = &tracker_stats[tracker_index];

                        let announce = tracker
                            .get("announce")
                            .and_then(|a| a.as_str())
                            .unwrap_or("Unknown");
                        let last_announce_succeeded = tracker
                            .get("lastAnnounceSucceeded")
                            .and_then(|s| s.as_bool())
                            .unwrap_or(false);
                        let last_announce_time = tracker
                            .get("lastAnnounceTime")
                            .and_then(|t| t.as_i64())
                            .unwrap_or(0);
                        let seeder_count = tracker
                            .get("seederCount")
                            .and_then(|s| s.as_i64())
                            .unwrap_or(0);
                        let leecher_count = tracker
                            .get("leecherCount")
                            .and_then(|l| l.as_i64())
                            .unwrap_or(0);

                        let (status_emoji, status_text) = if last_announce_succeeded {
                            ("✅", "Working")
                        } else {
                            ("❌", "Failed")
                        };

                        let last_announce_text = if last_announce_time > 0 {
                            crate::ui::dialogs::torrent_properties::helpers::format_time_ago(
                                last_announce_time,
                            )
                        } else {
                            "Never".to_string()
                        };

                        // AŽURIRAJ POSTOJEĆI ROW (ne pravi novi!)
                        row.set_title(&format!(
                            "{} {}",
                            status_emoji,
                            crate::ui::dialogs::torrent_properties::helpers::extract_tracker_domain(
                                announce
                            )
                        ));
                        row.set_subtitle(&format!(
                            "Last announce: {} • {} • Seeders: {} • Leechers: {}",
                            last_announce_text, status_text, seeder_count, leecher_count
                        ));

                        // AŽURIRAJ IKONU (prefix) - ISPRAVKA: Bez downcast-a jer row je već ActionRow
                        if let Some(prefix_child) = row.first_child() {
                            if let Ok(icon) = prefix_child.clone().downcast::<gtk::Image>() {
                                if last_announce_succeeded {
                                    icon.set_opacity(1.0);
                                    icon.add_css_class("status-icon");
                                } else {
                                    icon.set_opacity(0.4);
                                    icon.remove_css_class("status-icon");
                                }
                            }
                        }

                        tracker_index += 1;
                    }
                }

                // ISPRAVKA: Koristi već sačuvanu referencu
                child = next_child;
            }
        }
    } else if let Some(trackers) = &torrent.trackers {
        // Slična logika za basic trackers
        if !trackers.is_empty() {
            let mut child = widgets.tracker_list_container.first_child();
            let mut tracker_index = 0;

            while let Some(current_child) = child {
                // ISPRAVKA: Clone pre downcast-a da sačuvamo referencu
                let next_child = current_child.next_sibling();

                if let Ok(row) = current_child.downcast::<libadwaita::ActionRow>() {
                    if tracker_index < trackers.len() {
                        let tracker = &trackers[tracker_index];
                        let announce = tracker
                            .get("announce")
                            .and_then(|a| a.as_str())
                            .unwrap_or("Unknown");

                        // Za basic trackers - samo URL, nema status informacije
                        row.set_title(&crate::ui::dialogs::torrent_properties::helpers::extract_tracker_domain(announce));
                        row.set_subtitle(&format!("URL: {}", announce));

                        tracker_index += 1;
                    }
                }

                // ISPRAVKA: Koristi već sačuvanu referencu
                child = next_child;
            }
        }
    }
}

// ENHANCED FILES REFRESH FUNKCIJA - Ažurira wanted stanje i recalculate progress
pub fn update_files_widgets(widgets: &FilesWidgets, torrent: &crate::transmission::TorrentInfo) {
    // ===  JEDNOKRATNO AŽURIRANJE CHECKBOX STANJA IZ SVEŽIH PODATAKA ===
    // Checkboxe inicijalizujemo samo jednom (iz prvih svežih podataka sa servera).
    // Posle toga, korisnik kontroliše checkboxe i mi ih ne diramo tokom refresh-a.
    if !widgets.checkboxes_initialized.get() {
        let mut any_data = false;
        for (i, checkbox) in widgets.file_checkboxes.iter().enumerate() {
            // file_stats.wanted je primarni izvor (boolean, uvek tačan)
            let is_wanted = torrent.file_stats.as_ref()
                .and_then(|fs| fs.get(i))
                .and_then(|fs| fs.get("wanted"))
                .and_then(|w| w.as_bool())
                .or_else(|| {
                    torrent.wanted.as_ref()
                        .and_then(|w| w.get(i))
                        .map(|&v| v != 0)
                });

            if let Some(wanted) = is_wanted {
                // Blokiraj handlere tokom ove inicijalizacije
                crate::ui::dialogs::torrent_properties::widgets::files::file_operations::set_refreshing_files(true);
                checkbox.set_active(wanted);
                crate::ui::dialogs::torrent_properties::widgets::files::file_operations::set_refreshing_files(false);
                any_data = true;
            }
        }
        if any_data {
            widgets.checkboxes_initialized.set(true);
        }
    }

    // === IZRAČUNAJ PROGRESS NA OSNOVU WANTED FILES SA WANTED SUPPORT ===
    let wanted_stats = calculate_wanted_files_stats_refresh(torrent);
    let show_wanted = should_show_wanted_size_refresh(torrent);
    let effective_progress = get_effective_progress_refresh(torrent);

    // Ažuriraj file info summary sa WANTED files progress
    let size_text = if show_wanted {
        format!("{} ✴️", format_size(wanted_stats.wanted_total_size))
    } else {
        format_size(torrent.total_size)
    };

    widgets.file_info_row.set_title(&format!(
        "Total Size: {} • {:.1}% complete",
        size_text,
        effective_progress * 100.0
    ));

    let downloaded_text = if show_wanted {
        format!(
            "Downloaded: {} of wanted files",
            format_size(wanted_stats.wanted_downloaded)
        )
    } else {
        format!("Downloaded: {}", format_size(torrent.downloaded_ever))
    };
    widgets.file_info_row.set_subtitle(&downloaded_text);

    // Ažuriraj total progress bar sa WANTED progress
    widgets
        .file_info_progress_bar
        .set_fraction(effective_progress);

    // Ažuriraj progress bar CSS klase na osnovu statusa
    widgets
        .file_info_progress_bar
        .remove_css_class("downloading");
    widgets.file_info_progress_bar.remove_css_class("seeding");
    widgets.file_info_progress_bar.remove_css_class("paused");

    // ISPRAVKA: Proveri da li je wanted torrent completed
    let is_wanted_complete = effective_progress >= 1.0;
    if is_wanted_complete {
        widgets.file_info_progress_bar.add_css_class("seeding");
    } else {
        match torrent.status {
            4 => widgets.file_info_progress_bar.add_css_class("downloading"),
            6 => widgets.file_info_progress_bar.add_css_class("seeding"),
            0 => widgets.file_info_progress_bar.add_css_class("paused"),
            _ => {}
        }
    }

    // Individual file progress refresh - DIREKTNE REFERENCE
    if let Some(files) = &torrent.files {
        for (i, file) in files.iter().take(15).enumerate() {
            if i < widgets.file_rows.len() && i < widgets.file_progress_bars.len() {
                let length = file.get("length").and_then(|l| l.as_i64()).unwrap_or(0);
                let bytes_completed = file
                    .get("bytesCompleted")
                    .and_then(|b| b.as_i64())
                    .unwrap_or(0);

                let progress = if length > 0 {
                    (bytes_completed as f64 / length as f64) * 100.0
                } else {
                    100.0
                };

                // Ažuriraj subtitle
                widgets.file_rows[i].set_subtitle(&format!(
                    "{} • {:.1}% complete",
                    format_size(length),
                    progress
                ));

                // Ažuriraj progress bar
                widgets.file_progress_bars[i].set_fraction(progress / 100.0);

                // Ažuriraj CSS klase
                widgets.file_progress_bars[i].remove_css_class("seeding");
                widgets.file_progress_bars[i].remove_css_class("downloading");
                widgets.file_progress_bars[i].remove_css_class("paused");

                if progress >= 100.0 {
                    widgets.file_progress_bars[i].add_css_class("seeding");
                } else if progress > 0.0 {
                    widgets.file_progress_bars[i].add_css_class("downloading");
                } else {
                    widgets.file_progress_bars[i].add_css_class("paused");
                }
            }
        }
    }
}
