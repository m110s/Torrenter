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

/// Sveži detalji jednog torrenta (sva polja) na TOKIO_RUNTIME, sa timeout-om —
/// GTK thread samo čeka rezultat (bez OS threada, sopstvenog runtime-a i 50 ms polling-a)
async fn fetch_torrent_details(
    torrent_id: i32,
    transmission_url: String,
) -> anyhow::Result<crate::transmission::TorrentInfo> {
    crate::run_on_tokio(async move {
        let mut client = get_transmission_client(&transmission_url)?;
        let details = tokio::time::timeout(
            std::time::Duration::from_secs(5),
            client.get_torrent_details(torrent_id),
        )
        .await
        .map_err(|_| anyhow::anyhow!("Transmission did not respond within 5 s"))??;
        if let Some(sid) = &client.session_id {
            update_client_session_id(&transmission_url, sid.clone());
        }
        details.ok_or_else(|| anyhow::anyhow!("Torrent not found"))
    })
    .await
    .unwrap_or_else(|| Err(anyhow::anyhow!("Tokio task failed")))
}

fn update_all_widgets(
    torrent: &crate::transmission::TorrentInfo,
    info_widgets: &InfoWidgets,
    peers_widgets: &PeersWidgets,
    trackers_widgets: &TrackersWidgets,
    files_widgets: &FilesWidgets,
    health_widgets: &HealthWidgets,
) {
    update_info_widgets(info_widgets, torrent);
    update_peers_widgets(peers_widgets, torrent);
    update_trackers_widgets(trackers_widgets, torrent);
    update_files_widgets(files_widgets, torrent);
    update_health_widgets(health_widgets, torrent);
}

/// Odmah osveži sve tabove (promena taba)
pub fn trigger_instant_refresh(
    torrent_id: i32,
    transmission_url: String,
    info_widgets: InfoWidgets,
    peers_widgets: PeersWidgets,
    trackers_widgets: TrackersWidgets,
    files_widgets: FilesWidgets,
    health_widgets: HealthWidgets,
) {
    gtk::glib::spawn_future_local(async move {
        match fetch_torrent_details(torrent_id, transmission_url).await {
            Ok(torrent) => update_all_widgets(
                &torrent,
                &info_widgets,
                &peers_widgets,
                &trackers_widgets,
                &files_widgets,
                &health_widgets,
            ),
            Err(e) => eprintln!("❌ Instant refresh failed: {}", e),
        }
    });
}

// === KRAJ WANTED FILES FUNKCIJA ===

/// Osvežavanje otvorenog Properties dijaloga na 3 s. Tajmer se gasi kad se dijalog
/// zatvori (ranije je nastavljao zauvek — svako otvaranje Properties-a ostavljalo je
/// trajni fetch svih detalja), a novi fetch ne kreće dok prethodni nije završen.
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
    use std::cell::Cell;
    use std::rc::Rc;

    let in_progress = Rc::new(Cell::new(false));

    gtk::glib::timeout_add_seconds_local(3, move || {
        if dialog_weak.upgrade().is_none() {
            return gtk::glib::ControlFlow::Break;
        }
        if in_progress.replace(true) {
            return gtk::glib::ControlFlow::Continue;
        }

        let url = transmission_url.clone();
        let dw = dialog_weak.clone();
        let in_progress = in_progress.clone();
        let (iw, pw, tw, fw, hw) = (
            info_widgets.clone(),
            peers_widgets.clone(),
            trackers_widgets.clone(),
            files_widgets.clone(),
            health_widgets.clone(),
        );

        gtk::glib::spawn_future_local(async move {
            let result = fetch_torrent_details(torrent_id, url).await;
            in_progress.set(false);
            // Dijalog je možda zatvoren dok je fetch trajao
            if dw.upgrade().is_none() {
                return;
            }
            match result {
                Ok(torrent) => update_all_widgets(&torrent, &iw, &pw, &tw, &fw, &hw),
                Err(e) => eprintln!("⚠️ Properties refresh failed: {}", e),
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
    let session_text = if let Some(start_date) = torrent.start_date.filter(|&d| d > 0) {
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

    // Lista peer-ova (do 50 redova) pravi se iznova — samo dok je Peers tab vidljiv.
    // Na drugim tabovima to bi bio uzaludan posao na svake 3 s; pri prelasku na Peers
    // tab instant refresh (promena taba) odmah popuni listu svežim podacima.
    if !widgets.peer_list_container.is_mapped() {
        return;
    }
    let Some(peers_array) = &torrent.peers else {
        return;
    };

    // Fokus se dira SAMO ako je na redu koji se sada uklanja: skloni ga pre brisanja (da GTK
    // ne fokusira uklonjeni red), a posle ga vrati u novu listu. Ranije je fokus skidan
    // bezuslovno (set_focus(None) na celom prozoru) — tasteri su tada išli prozoru, mimo
    // dijaloga, pa Esc i Ctrl+PageUp/Down nisu radili posle refresh-a.
    let root = widgets.peer_list_container.root();
    let focus_in_list = root
        .as_ref()
        .and_then(|r| r.focus())
        .is_some_and(|f| f.is_ancestor(&widgets.peer_list_container));
    if focus_in_list {
        if let Some(root) = root.as_ref() {
            root.set_focus(None::<&gtk::Widget>);
        }
    }

    // Očisti postojeće peer widget-e iz kontejnera
    while let Some(child) = widgets.peer_list_container.first_child() {
        widgets.peer_list_container.remove(&child);
    }

    if !peers_array.is_empty() {
        // Isti kod kao pri otvaranju dijaloga (sortiranje, escape imena klijenta, izgled)
        let (mut rows, mut bars) = (Vec::new(), Vec::new());
        super::widgets::create_real_peer_list_with_references(
            &widgets.peer_list_container,
            peers_array,
            &mut rows,
            &mut bars,
        );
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

    if focus_in_list {
        widgets.peer_list_container.child_focus(gtk::DirectionType::TabForward);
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
    // Stablo fajlova: napredak po fajlu uvek, wanted samo prvi put (posle ga menja korisnik)
    crate::ui::dialogs::torrent_properties::widgets::files::file_tree::update_file_tree(&widgets.file_tree, torrent);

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

}
