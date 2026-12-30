// Widget reference struct-ovi za in-place refresh

#[derive(Clone)]
pub struct InfoWidgets {
    pub name: crate::ui::why_row::WhyRow,
    pub status: libadwaita::ActionRow,
    pub status_icon: gtk::Image,
    pub progress: libadwaita::ActionRow,
    pub connected: libadwaita::ActionRow,
    pub swarm: libadwaita::ActionRow,
    pub eta: libadwaita::ActionRow,
    pub availability: libadwaita::ActionRow,
    pub downloaded: libadwaita::ActionRow,
    pub uploaded: libadwaita::ActionRow,
    pub ratio: libadwaita::ActionRow,
    pub priority: libadwaita::ActionRow,
    pub added: libadwaita::ActionRow,
    /// "Started" ili "Completed"
    pub started: libadwaita::ActionRow,
    pub last_active: libadwaita::ActionRow,
    pub active_time: libadwaita::ActionRow,
    pub chart: super::speed_chart::TorrentSpeedChart,
}

#[derive(Clone)]
pub struct PeersWidgets {
    pub connected: gtk::Label,
    pub seeders: gtk::Label,
    pub leechers: gtk::Label,
    pub encrypted: gtk::Label,
    pub downloading: gtk::Label,
    pub choking: gtk::Label,
    pub via_dht: gtk::Label,
    pub via_pex: gtk::Label,
    /// Model GtkListView-a sa peer-ovima (stavke: DataObject<PeerData>)
    pub peer_list_store: gtk::gio::ListStore,
    /// "list" (ListView) ili "empty" ("No active peers")
    pub peer_list_stack: gtk::Stack,
}

#[derive(Clone)]
pub struct FilesWidgets {
    /// Zbir svih fajlova; napredak je linija ispod imena
    pub file_info_row: crate::ui::progress_row::ProgressRow,
    pub file_tree: std::rc::Rc<crate::ui::dialogs::torrent_properties::widgets::files::file_tree::FileTreeState>,
}
