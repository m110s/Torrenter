use gtk::prelude::*;
use libadwaita::prelude::*;

use torrenter_core::why;

use crate::transmission::TorrentInfo;
use crate::ui::properties_panel::widgets::facts::tile;
use crate::utils::{format_size, format_speed};

use super::super::helpers::truncate_name;
use super::super::helpers::{format_duration, format_eta, format_time_ago};
use super::structs::InfoWidgets;

// === WANTED FILES FUNKCIJE - LOKALNE VERZIJE ===

// Struktura za wanted files statistike
#[derive(Debug, Clone)]
struct WantedFilesStats {
    wanted_total_size: i64,
    wanted_downloaded: i64,
    wanted_progress: f64,
}

// GLAVNA FUNKCIJA: Izračunaj wanted files statistike
fn calculate_wanted_files_stats_info(torrent: &TorrentInfo) -> WantedFilesStats {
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
fn should_show_wanted_size_info(torrent: &TorrentInfo) -> bool {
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
fn get_effective_progress_info(torrent: &TorrentInfo) -> f64 {
    if should_show_wanted_size_info(torrent) {
        calculate_wanted_files_stats_info(torrent).wanted_progress
    } else {
        torrent.percent_done
    }
}

// === KRAJ WANTED FILES FUNKCIJA ===

pub fn create_information_page_with_refs(
    torrent: &TorrentInfo,
) -> (libadwaita::PreferencesPage, InfoWidgets) {
    let page = libadwaita::PreferencesPage::new();
    page.set_title("Info");
    page.set_icon_name(Some("document-properties-symbolic"));
    page.add_css_class("accent-tab");

    // === WANTED FILES CALCULATION ===
    let wanted_stats = calculate_wanted_files_stats_info(torrent);
    let show_wanted = should_show_wanted_size_info(torrent);
    let effective_progress = get_effective_progress_info(torrent);

    // File Information Group - 1 red
    let file_group = libadwaita::PreferencesGroup::new();
    file_group.set_title("File Information");

    let display_name = truncate_name(&torrent.name, 70);

    let file_name_row = libadwaita::ActionRow::builder()
        .title(&display_name)
        .subtitle("Torrent file name")
        .build();

    file_name_row.set_tooltip_text(Some(&torrent.name));

    let file_icon = gtk::Image::from_icon_name("text-x-generic-symbolic");
    file_icon.set_pixel_size(20);
    file_icon.add_css_class("status-icon");
    file_name_row.add_prefix(&file_icon);

    file_group.add(&file_name_row);
    page.add(&file_group);

    // General Group - 2 reda (RADNA VERZIJA SA FIKSIRANOM ŠIRINOM)
    let general_group = libadwaita::PreferencesGroup::new();
    general_group.set_title("General");

    // RED 1: Download Location | Status - IDENTIČAN STIL KAO SESSION REDOVI!
    let location_status_container = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    location_status_container.set_homogeneous(true); // ISTO KAO SESSION REDOVI!
    location_status_container.set_margin_start(12);
    location_status_container.set_margin_end(12);

    let download_location = torrent.download_dir.as_deref().unwrap_or("Unknown");
    let display_location = truncate_name(download_location, 25);

    let location_row = libadwaita::ActionRow::builder()
        .title("Download Location")
        .subtitle(&display_location)
        .build();

    location_row.set_tooltip_text(Some(download_location));

    let location_icon = gtk::Image::from_icon_name("folder-symbolic");
    location_icon.set_pixel_size(20);
    location_icon.add_css_class("status-icon");
    location_row.add_prefix(&location_icon);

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

    let status_row = libadwaita::ActionRow::builder()
        .title("Status")
        .subtitle(status_text)
        .build();

    let status_icon = match torrent.status {
        0 => {
            let icon = gtk::Image::from_icon_name("network-offline-symbolic");
            icon.add_css_class("status-icon");
            icon
        }
        1 | 2 => {
            let icon = gtk::Image::from_icon_name("view-refresh-symbolic");
            icon.add_css_class("status-icon");
            icon
        }
        3 | 5 => {
            let icon = gtk::Image::from_icon_name("content-loading-symbolic");
            icon.add_css_class("status-icon");
            icon
        }
        4 => {
            let icon = gtk::Image::from_icon_name("network-transmit-symbolic");
            icon.add_css_class("status-icon-download");
            icon
        }
        6 => {
            let icon = gtk::Image::from_icon_name("network-transmit-symbolic");
            icon.add_css_class("status-icon-upload");
            icon
        }
        _ => {
            let icon = gtk::Image::from_icon_name("dialog-question-symbolic");
            icon.add_css_class("status-icon");
            icon
        }
    };
    status_icon.set_pixel_size(20);
    status_row.add_prefix(&status_icon);

    location_status_container.append(&crate::ui::inline_row_list(&location_row));
    location_status_container.append(&crate::ui::inline_row_list(&status_row));

    let location_status_main_row = libadwaita::ActionRow::new();
    location_status_main_row.set_child(Some(&location_status_container));
    general_group.add(&location_status_main_row);

    // RED 2: Total Size | Progress - IDENTIČAN STIL KAO SESSION REDOVI!
    let size_progress_container = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    size_progress_container.set_homogeneous(true); // ISTO KAO SESSION REDOVI - 50/50!
    size_progress_container.set_margin_start(12);
    size_progress_container.set_margin_end(12);

    // WANTED FILES SUPPORT ZA SIZE
    let size_text = if show_wanted {
        format!("{} ✴️", format_size(wanted_stats.wanted_total_size))
    } else {
        format_size(torrent.total_size)
    };

    let size_row = libadwaita::ActionRow::builder()
        .title("Total Size")
        .subtitle(&size_text)
        .build();

    let size_icon = gtk::Image::from_icon_name("drive-harddisk-symbolic");
    size_icon.set_pixel_size(20);
    size_icon.add_css_class("status-icon");
    size_row.add_prefix(&size_icon);

    let progress_row = libadwaita::ActionRow::builder()
        .title("Progress")
        .subtitle(format!("{:.1}% complete", effective_progress * 100.0))
        .build();

    let progress_icon = gtk::Image::from_icon_name("view-continuous-symbolic");
    progress_icon.set_pixel_size(20);
    progress_icon.add_css_class("status-icon");
    progress_row.add_prefix(&progress_icon);

    // NEMA PROGRESS BAR-A - samo numerička vrednost!

    // NE DODAJEMO CSS KLASE za progress bar jer nema bar-a

    size_progress_container.append(&crate::ui::inline_row_list(&size_row));
    size_progress_container.append(&crate::ui::inline_row_list(&progress_row));

    let size_progress_main_row = libadwaita::ActionRow::new();
    size_progress_main_row.set_child(Some(&size_progress_container));
    general_group.add(&size_progress_main_row);

    page.add(&general_group);

    // Transfer Statistics Group - 4 reda (RADNA VERZIJA SA FIKSIRANOM ŠIRINOM)
    let transfer_group = libadwaita::PreferencesGroup::new();
    transfer_group.set_title("Transfer Statistics");

    // RED 1: Download Speed | Upload Speed - IDENTIČAN STIL KAO SESSION REDOVI!
    let speeds_container = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    speeds_container.set_homogeneous(true); // ISTO KAO SESSION REDOVI!
    speeds_container.set_margin_start(12);
    speeds_container.set_margin_end(12);

    let download_speed_row = libadwaita::ActionRow::builder()
        .title("Download Speed")
        .subtitle(format_speed(torrent.rate_download))
        .build();

    let dl_icon = gtk::Image::from_icon_name("network-transmit-symbolic");
    dl_icon.set_pixel_size(20);
    dl_icon.add_css_class("status-icon-download");
    download_speed_row.add_prefix(&dl_icon);

    let upload_speed_row = libadwaita::ActionRow::builder()
        .title("Upload Speed")
        .subtitle(format_speed(torrent.rate_upload))
        .build();

    let ul_icon = gtk::Image::from_icon_name("network-transmit-symbolic");
    ul_icon.set_pixel_size(20);
    ul_icon.add_css_class("status-icon-upload");
    upload_speed_row.add_prefix(&ul_icon);

    speeds_container.append(&crate::ui::inline_row_list(&download_speed_row));
    speeds_container.append(&crate::ui::inline_row_list(&upload_speed_row));

    let speeds_main_row = libadwaita::ActionRow::new();
    speeds_main_row.set_child(Some(&speeds_container));
    transfer_group.add(&speeds_main_row);

    // RED 2: Session Downloaded | Total Downloaded - HOMOGENEOUS (RADI DOBRO)
    let downloaded_container = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    downloaded_container.set_homogeneous(true); // OK za ovo
    downloaded_container.set_margin_start(12);
    downloaded_container.set_margin_end(12);

    let session_downloaded_row = libadwaita::ActionRow::builder()
        .title("Session Downloaded")
        .subtitle("N/A")
        .build();

    let session_dl_icon = gtk::Image::from_icon_name("go-down-symbolic");
    session_dl_icon.set_pixel_size(20);
    session_dl_icon.add_css_class("status-icon");
    session_downloaded_row.add_prefix(&session_dl_icon);

    // WANTED FILES SUPPORT ZA DOWNLOADED
    let downloaded_text = if show_wanted {
        format!("{} ✴️", format_size(wanted_stats.wanted_downloaded))
    } else {
        format_size(torrent.downloaded_ever)
    };

    let total_downloaded_row = libadwaita::ActionRow::builder()
        .title("Total Downloaded")
        .subtitle(&downloaded_text)
        .build();

    let total_dl_icon = gtk::Image::from_icon_name("go-down-symbolic");
    total_dl_icon.set_pixel_size(20);
    total_dl_icon.add_css_class("status-icon");
    total_downloaded_row.add_prefix(&total_dl_icon);

    downloaded_container.append(&crate::ui::inline_row_list(&session_downloaded_row));
    downloaded_container.append(&crate::ui::inline_row_list(&total_downloaded_row));

    let downloaded_main_row = libadwaita::ActionRow::new();
    downloaded_main_row.set_child(Some(&downloaded_container));
    transfer_group.add(&downloaded_main_row);

    // RED 3: Session Uploaded | Total Uploaded - HOMOGENEOUS (RADI DOBRO)
    let uploaded_container = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    uploaded_container.set_homogeneous(true); // OK za ovo
    uploaded_container.set_margin_start(12);
    uploaded_container.set_margin_end(12);

    let session_uploaded_row = libadwaita::ActionRow::builder()
        .title("Session Uploaded")
        .subtitle("N/A")
        .build();

    let session_ul_icon = gtk::Image::from_icon_name("go-up-symbolic");
    session_ul_icon.set_pixel_size(20);
    session_ul_icon.add_css_class("status-icon");
    session_uploaded_row.add_prefix(&session_ul_icon);

    let total_uploaded_row = libadwaita::ActionRow::builder()
        .title("Total Uploaded")
        .subtitle(format_size(torrent.uploaded_ever))
        .build();

    let total_ul_icon = gtk::Image::from_icon_name("go-up-symbolic");
    total_ul_icon.set_pixel_size(20);
    total_ul_icon.add_css_class("status-icon");
    total_uploaded_row.add_prefix(&total_ul_icon);

    uploaded_container.append(&crate::ui::inline_row_list(&session_uploaded_row));
    uploaded_container.append(&crate::ui::inline_row_list(&total_uploaded_row));

    let uploaded_main_row = libadwaita::ActionRow::new();
    uploaded_main_row.set_child(Some(&uploaded_container));
    transfer_group.add(&uploaded_main_row);

    // RED 4: Session Time | Share Ratio - HOMOGENEOUS (RADI DOBRO)
    let session_ratio_container = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    session_ratio_container.set_homogeneous(true); // OK za ovo
    session_ratio_container.set_margin_start(12);
    session_ratio_container.set_margin_end(12);

    // Isto kao osvežavanje (refresh.rs): od start_date; 0 = torrent nije pokretan → "Unknown"
    // (ranije activity_date — 0 za torrent bez prenosa → "20790d", vreme od 1970)
    let session_time_text = if let Some(start_date) = torrent.start_date.filter(|&d| d > 0) {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;
        let session_duration = now - start_date;
        format_duration(session_duration)
    } else {
        "Unknown".to_string()
    };

    let session_time_row = libadwaita::ActionRow::builder()
        .title("Session Time")
        .subtitle(&session_time_text)
        .build();

    let session_time_icon = gtk::Image::from_icon_name("preferences-system-time-symbolic");
    session_time_icon.set_pixel_size(20);
    session_time_icon.add_css_class("status-icon");
    session_time_row.add_prefix(&session_time_icon);

    // WANTED FILES SUPPORT ZA RATIO
    let ratio = if let Some(upload_ratio) = torrent.upload_ratio {
        upload_ratio
    } else if wanted_stats.wanted_downloaded > 0 {
        torrent.uploaded_ever as f64 / wanted_stats.wanted_downloaded as f64
    } else {
        0.0
    };

    let ratio_row = libadwaita::ActionRow::builder()
        .title("Share Ratio")
        .subtitle(format!("{:.2}", ratio))
        .build();

    let ratio_icon = gtk::Image::from_icon_name("view-dual-symbolic");
    ratio_icon.set_pixel_size(20);
    ratio_icon.add_css_class("status-icon");
    ratio_row.add_prefix(&ratio_icon);

    session_ratio_container.append(&crate::ui::inline_row_list(&session_time_row));
    session_ratio_container.append(&crate::ui::inline_row_list(&ratio_row));

    let session_ratio_main_row = libadwaita::ActionRow::new();
    session_ratio_main_row.set_child(Some(&session_ratio_container));
    transfer_group.add(&session_ratio_main_row);

    // Koliko ljudi deli torrent i da li povezani peer-ovi imaju sve što fali
    let swarm = tile("Swarm", "system-users-symbolic");
    crate::ui::set_tile(&swarm, why::swarm_tile(torrent));
    swarm.set_tooltip_text(Some(why::SWARM_TIP));
    let availability = tile("Availability", "view-grid-symbolic");
    availability.set_subtitle(&why::availability_text(torrent));
    availability.set_tooltip_text(Some(why::AVAILABILITY_TIP));
    let swarm_container = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    swarm_container.set_homogeneous(true);
    swarm_container.set_margin_start(12);
    swarm_container.set_margin_end(12);
    swarm_container.append(&crate::ui::inline_row_list(&swarm));
    swarm_container.append(&crate::ui::inline_row_list(&availability));
    let swarm_row = libadwaita::ActionRow::new();
    swarm_row.set_child(Some(&swarm_container));
    transfer_group.add(&swarm_row);

    page.add(&transfer_group);

    // Timeline Group - 2 reda (HOMOGENEOUS - RADI DOBRO)
    let timeline_group = libadwaita::PreferencesGroup::new();
    timeline_group.set_title("Timeline");

    // RED 1: Added | Started - HOMOGENEOUS (RADI DOBRO)
    let added_started_container = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    added_started_container.set_homogeneous(true); // OK za ovo
    added_started_container.set_margin_start(12);
    added_started_container.set_margin_end(12);

    let added_text = if let Some(date_created) = torrent.date_created {
        format_time_ago(date_created)
    } else {
        "Unknown".to_string()
    };

    let added_row = libadwaita::ActionRow::builder()
        .title("Added")
        .subtitle(&added_text)
        .build();

    let added_icon = gtk::Image::from_icon_name("document-new-symbolic");
    added_icon.set_pixel_size(20);
    added_icon.add_css_class("status-icon");
    added_row.add_prefix(&added_icon);

    let started_text = if let Some(start_date) = torrent.start_date {
        // Proveri status torrenta - ako je pauziran, ne prikazuj stari timestamp
        if torrent.status == 0 {
            // Stopped/Paused
            "Not started".to_string()
        } else {
            format_time_ago(start_date)
        }
    } else {
        "Not started".to_string()
    };

    let started_row = libadwaita::ActionRow::builder()
        .title("Started")
        .subtitle(&started_text)
        .build();

    let started_icon = gtk::Image::from_icon_name("media-playback-start-symbolic");
    started_icon.set_pixel_size(20);
    started_icon.add_css_class("status-icon");
    started_row.add_prefix(&started_icon);

    added_started_container.append(&crate::ui::inline_row_list(&added_row));
    added_started_container.append(&crate::ui::inline_row_list(&started_row));

    let added_started_main_row = libadwaita::ActionRow::new();
    added_started_main_row.set_child(Some(&added_started_container));
    timeline_group.add(&added_started_main_row);

    // RED 2: ETA | Active Time - HOMOGENEOUS (RADI DOBRO)
    let eta_active_container = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    eta_active_container.set_homogeneous(true); // OK za ovo
    eta_active_container.set_margin_start(12);
    eta_active_container.set_margin_end(12);

    // WANTED FILES SUPPORT ZA ETA
    let eta_text = if let Some(eta) = torrent.eta {
        format_eta(eta)
    } else {
        if torrent.rate_download > 0 && effective_progress < 1.0 {
            let remaining_bytes = wanted_stats.wanted_total_size - wanted_stats.wanted_downloaded;
            let eta_seconds = remaining_bytes / torrent.rate_download;
            format_eta(eta_seconds)
        } else {
            "Unknown".to_string()
        }
    };

    let eta_row = libadwaita::ActionRow::builder()
        .title("ETA")
        .build();
    crate::ui::set_eta(&eta_row, effective_progress >= 1.0, &eta_text);

    let eta_icon = gtk::Image::from_icon_name("alarm-symbolic");
    eta_icon.set_pixel_size(20);
    eta_icon.add_css_class("status-icon");
    eta_row.add_prefix(&eta_icon);

    let active_text = if let Some(seconds_downloading) = torrent.seconds_downloading {
        format_duration(seconds_downloading)
    } else {
        "Unknown".to_string()
    };

    let active_time_row = libadwaita::ActionRow::builder()
        .title("Active Time")
        .subtitle(&active_text)
        .build();

    let active_icon = gtk::Image::from_icon_name("applications-system-symbolic");
    active_icon.set_pixel_size(20);
    active_icon.add_css_class("status-icon");
    active_time_row.add_prefix(&active_icon);

    eta_active_container.append(&crate::ui::inline_row_list(&eta_row));
    eta_active_container.append(&crate::ui::inline_row_list(&active_time_row));

    let eta_active_main_row = libadwaita::ActionRow::new();
    eta_active_main_row.set_child(Some(&eta_active_container));
    timeline_group.add(&eta_active_main_row);

    page.add(&timeline_group);

    // Widget reference za refresh - AŽURIRANE DIREKTNE REFERENCE
    let widgets = InfoWidgets {
        progress_bar: progress_row.clone(), // KORISTIMO progress_row umesto progress_bar!
        progress_row: progress_row.clone(), // DIREKTNA REFERENCA za progress!
        status_label: status_row.clone(),   // DIREKTNA REFERENCA za status!
        download_speed_label: download_speed_row.clone(), // DIREKTNA REFERENCA za download speed!
        upload_speed_label: upload_speed_row.clone(), // DODANO ZA UPLOAD SPEED!
        ratio_label: ratio_row.clone(),     // DIREKTNA REFERENCA za ratio!
        size_label: size_row.clone(),       // DIREKTNA REFERENCA za size!
        downloaded_label: total_downloaded_row.clone(), // DIREKTNA REFERENCA!
        uploaded_label: total_uploaded_row.clone(), // DIREKTNA REFERENCA!
        session_downloaded_label: session_downloaded_row.clone(), // DIREKTNA REFERENCA!
        session_uploaded_label: session_uploaded_row.clone(), // DIREKTNA REFERENCA!
        eta_label: eta_row.clone(),         // DIREKTNA REFERENCA!
        swarm,
        availability,
        added_label: added_row.clone(),     // DIREKTNA REFERENCA!
        started_label: started_row.clone(), // DIREKTNA REFERENCA!
        session_time_label: session_time_row.clone(), // DIREKTNA REFERENCA!
        active_time_label: active_time_row.clone(), // DIREKTNA REFERENCA!
    };

    (page, widgets)
}
