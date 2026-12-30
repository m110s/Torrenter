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

pub fn update_files_widgets(widgets: &FilesWidgets, torrent: &crate::transmission::TorrentInfo) {
    widgets.play.update(torrent);
    // Stablo i Content: napredak uvek, wanted samo prvi put (posle ga menja korisnik)
    crate::ui::dialogs::torrent_properties::widgets::files::file_tree::update_file_tree(&widgets.file_tree, torrent);
}
