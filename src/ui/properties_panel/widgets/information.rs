//! Properties › Info: grafikon brzine (popunjava ostatak visine), ime i folder ili problem,
//! stanje, prenos i vremena.
//! Sve vrednosti upisuje `update_info_widgets` — i pri pravljenju i pri osvežavanju.

use gtk::prelude::*;
use libadwaita::prelude::*;
use torrenter_core::details::{problem, status_text};

use crate::transmission::TorrentInfo;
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

    // Ime + folder; ime i greška nisu markup (mogu da sadrže & i <)
    let name_group = libadwaita::PreferencesGroup::builder().title("General").build();
    // Uvek po jedan red (…): duže ime ne sme da promeni visinu kartice i pomeri ostalo
    let name_row = libadwaita::ActionRow::builder()
        .use_markup(false)
        .title_lines(1)
        .subtitle_lines(1)
        .build();
    name_row.set_title(&torrent.name); // tek kad je markup isključen
    let name_icon = prefix_icon(&name_row, "folder-symbolic", "status-icon");
    name_group.add(&name_row);

    let status = libadwaita::ActionRow::builder().title("Status").build();
    let status_icon = prefix_icon(&status, "network-offline-symbolic", "status-icon");
    let progress = tile("Progress", "view-continuous-symbolic");
    let size = tile("Size", "drive-harddisk-symbolic");
    let eta = tile("ETA", "alarm-symbolic");
    name_group.add(&pair(&status, &progress));
    name_group.add(&pair(&size, &eta));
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
        name: name_row,
        name_icon,
        status,
        status_icon,
        progress,
        size,
        eta,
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

    // Problem se ispisuje umesto foldera (on je i u Files tabu), pa raspored ostaje isti
    let location = torrent.download_dir.as_deref().unwrap_or("Unknown");
    let (icon, icon_class, row_class, text) = match problem(torrent) {
        Some((title, text, true)) => {
            ("dialog-error-symbolic", "error", Some("problem-error"), format!("{}: {}", title, text))
        }
        Some((title, text, false)) => {
            ("dialog-warning-symbolic", "warning", Some("problem-warning"), format!("{}: {}", title, text))
        }
        None => ("folder-symbolic", "status-icon", None, location.to_string()),
    };
    for class in ["problem-error", "problem-warning"] {
        if row_class == Some(class) {
            widgets.name.add_css_class(class);
        } else {
            widgets.name.remove_css_class(class);
        }
    }
    widgets.name_icon.set_icon_name(Some(icon));
    widgets.name_icon.set_css_classes(&[icon_class]);
    let has_problem = row_class.is_some();
    widgets.name.set_subtitle(&text);
    widgets.name.set_tooltip_text(Some(&if has_problem {
        format!("{}\n{}\n\n{}", torrent.name, location, text)
    } else {
        format!("{}\n{}", torrent.name, location)
    }));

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
        None if progress >= 1.0 => "Complete".to_string(),
        None if torrent.rate_download > 0 => format_eta(
            (wanted.wanted_total_size - wanted.wanted_downloaded) / torrent.rate_download,
        ),
        None => "Unknown".to_string(),
    };
    widgets.eta.set_subtitle(&eta);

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
