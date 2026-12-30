use libadwaita::prelude::*;

use crate::ui::dialogs::torrent_properties::widgets::files::wanted_stats::{
    calculate_wanted_files_stats_initial, get_effective_progress_initial, should_show_wanted_size_initial,
};
use crate::utils::format_size;

use super::widgets::limits::update_limits_widgets;
use super::widgets::{
    update_info_widgets, update_peers_widgets, FilesWidgets, InfoWidgets, LimitsWidgets, PeersWidgets,
};
use crate::ui::tracker_list::TrackerList;

/// Widgeti svih tabova za torrent koji je prikazan u sidebar-u
pub struct PanelWidgets {
    pub info: InfoWidgets,
    pub peers: PeersWidgets,
    pub trackers: TrackerList,
    pub files: FilesWidgets,
    pub limits: LimitsWidgets,
}

/// Upiši sveže podatke u sve tabove. Poziva se posle svakog osvežavanja liste (properties.rs)
pub fn update_all_widgets(torrent: &crate::transmission::TorrentInfo, widgets: &PanelWidgets) {
    update_info_widgets(&widgets.info, torrent);
    update_peers_widgets(&widgets.peers, torrent);
    widgets.trackers.update(torrent);
    update_files_widgets(&widgets.files, torrent);
    update_limits_widgets(&widgets.limits, torrent);
}

// ENHANCED FILES REFRESH FUNKCIJA - Ažurira wanted stanje i recalculate progress
pub fn update_files_widgets(widgets: &FilesWidgets, torrent: &crate::transmission::TorrentInfo) {
    // Stablo fajlova: napredak po fajlu uvek, wanted samo prvi put (posle ga menja korisnik)
    crate::ui::dialogs::torrent_properties::widgets::files::file_tree::update_file_tree(&widgets.file_tree, torrent);

    // === IZRAČUNAJ PROGRESS NA OSNOVU WANTED FILES SA WANTED SUPPORT ===
    let wanted_stats = calculate_wanted_files_stats_initial(torrent);
    let show_wanted = should_show_wanted_size_initial(torrent);
    let effective_progress = get_effective_progress_initial(torrent);

    // Ažuriraj file info summary sa WANTED files progress
    let size_text = if show_wanted {
        format!("{} ✴️", format_size(wanted_stats.wanted_total_size))
    } else {
        format_size(torrent.total_size)
    };

    widgets.file_info_row.set_title(&format!(
        "Size: {} • {:.1}% complete",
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

    widgets.file_info_row.set_progress(effective_progress, false);
}
