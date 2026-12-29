//! Properties › Info: grafikon brzine (popunjava ostatak visine), ime i folder ili problem,
//! stanje, prenos i vremena.
//! Sve vrednosti upisuje `update_info_widgets` — i pri pravljenju i pri osvežavanju.

use gtk::prelude::*;
use libadwaita::prelude::*;
use torrenter_core::details::status_text;
use torrenter_core::why::{availability_text, swarm_text, AVAILABILITY_TIP, SWARM_TIP};

use crate::transmission::TorrentInfo;
use crate::ui::why_row::WhyRow;
use crate::utils::{format_size, format_speed};

use crate::ui::dialogs::torrent_properties::helpers::{format_duration, format_eta, format_time_ago};
use crate::ui::dialogs::torrent_properties::widgets::files::wanted_stats::{
    calculate_wanted_files_stats_initial, get_effective_progress_initial, should_show_wanted_size_initial,
};
use super::facts::{pair, prefix_icon, tile};
use super::speed_chart::TorrentSpeedChart;
use super::structs::InfoWidgets;

/// Ikonica uz Status — panel ostaje prikazan i kad torrent promeni stanje, pa je poziva i refresh
fn set_status_icon(icon: &gtk::Image, status: i32) {
    let (name, class) = match status {
        0 => ("network-offline-symbolic", "status-icon"),
        1 | 2 => ("view-refresh-symbolic", "status-icon"),
        3 | 5 => ("content-loading-symbolic", "status-icon"),
        4 => ("network-transmit-symbolic", "status-icon-download"),
        6 => ("network-transmit-symbolic", "status-icon-upload"),
        _ => ("dialog-question-symbolic", "status-icon"),
    };
    icon.set_icon_name(Some(name));
    icon.set_css_classes(&[class]);
}

pub fn create_information_page_with_refs(
    torrent: &TorrentInfo,
) -> (libadwaita::PreferencesPage, InfoWidgets) {
    let page = libadwaita::PreferencesPage::new();

    // Rasteže se da popuni visinu taba
    let chart = TorrentSpeedChart::new(torrent.id);
    let chart_group = libadwaita::PreferencesGroup::builder().title("Torrent Speed").build();
    chart_group.add(&chart.root);
    page.add(&chart_group);

    // Ime i folder, ili razlog zašto torrent stoji
    let name_group = libadwaita::PreferencesGroup::builder().title("General").build();
    let name = WhyRow::new("folder-symbolic", false);
    name_group.add(&name.row);

    let status = libadwaita::ActionRow::builder().title("Status").build();
    let status_icon = prefix_icon(&status, "network-offline-symbolic", "status-icon");
    let progress = tile("Progress", "view-continuous-symbolic");
    let size = tile("Size", "drive-harddisk-symbolic");
    let eta = tile("ETA", "alarm-symbolic");
    name_group.add(&pair(&status, &progress));
    name_group.add(&pair(&size, &eta));
    let swarm = tile("Swarm", "system-users-symbolic");
    swarm.set_tooltip_text(Some(SWARM_TIP));
    let availability = tile("Availability", "view-grid-symbolic");
    availability.set_tooltip_text(Some(AVAILABILITY_TIP));
    name_group.add(&pair(&swarm, &availability));
    page.add(&name_group);

    let transfer_group = libadwaita::PreferencesGroup::builder().title("Transfer").build();
    let download_speed = libadwaita::ActionRow::builder().title("Download Speed").build();
    prefix_icon(&download_speed, "network-transmit-symbolic", "status-icon-download");
    let upload_speed = libadwaita::ActionRow::builder().title("Upload Speed").build();
    prefix_icon(&upload_speed, "network-transmit-symbolic", "status-icon-upload");
    let downloaded = tile("Downloaded", "go-down-symbolic");
    let uploaded = tile("Uploaded", "go-up-symbolic");
    let ratio = tile("Share Ratio", "view-dual-symbolic");
    let private = tile("Private", "channel-secure-symbolic");
    transfer_group.add(&pair(&download_speed, &upload_speed));
    transfer_group.add(&pair(&downloaded, &uploaded));
    transfer_group.add(&pair(&ratio, &private));
    page.add(&transfer_group);

    let timeline_group = libadwaita::PreferencesGroup::builder().title("Timeline").build();
    let added = tile("Added", "document-new-symbolic");
    let started = tile("Started", "media-playback-start-symbolic");
    let session_time = tile("Session Time", "preferences-system-time-symbolic");
    let active_time = tile("Active Time", "applications-system-symbolic");
    timeline_group.add(&pair(&added, &started));
    timeline_group.add(&pair(&session_time, &active_time));
    page.add(&timeline_group);

    let widgets = InfoWidgets {
        name,
        status,
        status_icon,
        progress,
        size,
        eta,
        swarm,
        availability,
        download_speed,
        upload_speed,
        downloaded,
        uploaded,
        ratio,
        private,
        added,
        started,
        session_time,
        active_time,
        chart,
    };
    update_info_widgets(&widgets, torrent);
    (page, widgets)
}

pub fn update_info_widgets(widgets: &InfoWidgets, torrent: &TorrentInfo) {
    // Kad neki fajlovi nisu izabrani, veličina i napredak važe samo za izabrane (✴️)
    let wanted = calculate_wanted_files_stats_initial(torrent);
    let show_wanted = should_show_wanted_size_initial(torrent);
    let progress = get_effective_progress_initial(torrent);

    widgets.name.show(torrent);
    widgets.status.set_subtitle(status_text(torrent.status));
    set_status_icon(&widgets.status_icon, torrent.status);
    widgets
        .progress
        .set_subtitle(&format!("{:.1}% complete", progress * 100.0));
    widgets
        .download_speed
        .set_subtitle(&format_speed(torrent.rate_download));
    widgets
        .upload_speed
        .set_subtitle(&format_speed(torrent.rate_upload));

    let size = |wanted_bytes: i64, all_bytes: i64| {
        if show_wanted {
            format!("{} ✴️", format_size(wanted_bytes))
        } else {
            format_size(all_bytes)
        }
    };
    widgets
        .size
        .set_subtitle(&size(wanted.wanted_total_size, torrent.total_size));
    widgets
        .downloaded
        .set_subtitle(&size(wanted.wanted_downloaded, torrent.downloaded_ever));
    widgets.uploaded.set_subtitle(&format_size(torrent.uploaded_ever));

    let ratio = match torrent.upload_ratio {
        Some(ratio) => ratio,
        None if wanted.wanted_downloaded > 0 => {
            torrent.uploaded_ever as f64 / wanted.wanted_downloaded as f64
        }
        None => 0.0,
    };
    widgets.ratio.set_subtitle(&format!("{:.2}", ratio));
    widgets
        .private
        .set_subtitle(if torrent.is_private { "Yes 🔒" } else { "No" });

    let eta = match torrent.eta {
        Some(eta) => format_eta(eta),
        None if torrent.rate_download > 0 => format_eta(
            (wanted.wanted_total_size - wanted.wanted_downloaded) / torrent.rate_download,
        ),
        None => "Unknown".to_string(),
    };
    crate::ui::set_eta(&widgets.eta, progress >= 1.0, &eta);
    widgets.swarm.set_subtitle(&swarm_text(torrent));
    widgets.availability.set_subtitle(&availability_text(torrent));

    let unknown = || "Unknown".to_string();
    widgets.added.set_subtitle(
        &torrent
            .added_date
            .or(torrent.date_created)
            .map_or_else(unknown, format_time_ago),
    );

    // Gotov torrent: kad je završen; inače kad je pokrenut
    let started_at = torrent.start_date.filter(|&d| d > 0);
    let (title, text) = if progress >= 1.0 {
        let done = torrent.done_date.filter(|&d| d > 0);
        ("Completed", done.map_or_else(|| "Recently".to_string(), format_time_ago))
    } else {
        let started = started_at.filter(|_| torrent.status != 0);
        ("Started", started.map_or_else(|| "Not started".to_string(), format_time_ago))
    };
    widgets.started.set_title(title);
    widgets.started.set_subtitle(&text);

    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;
    widgets
        .session_time
        .set_subtitle(&started_at.map_or_else(unknown, |start| format_duration(now - start)));
    widgets
        .active_time
        .set_subtitle(&torrent.seconds_downloading.map_or_else(unknown, format_duration));

    widgets.chart.update_peak();
}
