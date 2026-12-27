use gtk::prelude::*;
use libadwaita::prelude::*;

use crate::ui::dialogs::torrent_properties::widgets::files::wanted_stats::{
    calculate_wanted_files_stats_initial, get_effective_progress_initial, should_show_wanted_size_initial,
};
use crate::utils::format_size;

use super::widgets::limits::update_limits_widgets;
use super::widgets::{
    is_removing_trackers, set_tracker_summary, tracker_texts, update_info_widgets, update_peers_widgets, FilesWidgets, InfoWidgets,
    LimitsWidgets, PeersWidgets, TrackersWidgets,
};

/// Widgeti svih tabova za torrent koji je prikazan u sidebar-u
pub struct PanelWidgets {
    pub info: InfoWidgets,
    pub peers: PeersWidgets,
    pub trackers: TrackersWidgets,
    pub files: FilesWidgets,
    pub limits: LimitsWidgets,
}

/// Upiši sveže podatke u sve tabove. Poziva se posle svakog osvežavanja liste (properties.rs)
pub fn update_all_widgets(torrent: &crate::transmission::TorrentInfo, widgets: &PanelWidgets) {
    update_info_widgets(&widgets.info, torrent);
    update_peers_widgets(&widgets.peers, torrent);
    update_trackers_widgets(&widgets.trackers, torrent);
    update_files_widgets(&widgets.files, torrent);
    update_limits_widgets(&widgets.limits, torrent);
}

// ISPRAVLJENA update_trackers_widgets funkcija - OWNERSHIP FIX!
pub fn update_trackers_widgets(
    widgets: &TrackersWidgets,
    torrent: &crate::transmission::TorrentInfo,
) {
    // Dok traje uklanjanje, redovi i napredak u zaglavlju miruju: redovi se osvežavaju po
    // rednom broju, pa bi se nazivi pomerili, a kvačice ostale na starim mestima
    if is_removing_trackers(&widgets.tracker_summary) {
        return;
    }
    set_tracker_summary(&widgets.tracker_summary, torrent);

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

                        let (title, subtitle) = tracker_texts(tracker);
                        row.set_title(&title);
                        row.set_subtitle(&subtitle);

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
