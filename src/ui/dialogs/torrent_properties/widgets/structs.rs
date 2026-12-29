// Widget reference struct-ovi za in-place refresh

#[derive(Clone)]
pub struct HealthWidgets {
    pub metadata_fetch_row: libadwaita::ActionRow,
    pub private_row: libadwaita::ActionRow,
    pub stalled_row: libadwaita::ActionRow,
    pub error_row: libadwaita::ActionRow,
    pub total_row: libadwaita::ActionRow,
    pub choking_row: libadwaita::ActionRow,
    pub downloading_row: libadwaita::ActionRow,
    pub encrypted_row: libadwaita::ActionRow,
    pub via_dht_row: libadwaita::ActionRow,
    pub via_pex_row: libadwaita::ActionRow,
}

#[derive(Clone)]
pub struct InfoWidgets {
    pub progress_bar: libadwaita::ActionRow,  // SADA JE ActionRow umesto ProgressBar!
    pub progress_row: libadwaita::ActionRow,
    pub status_label: libadwaita::ActionRow,
    pub download_speed_label: libadwaita::ActionRow,
    pub upload_speed_label: libadwaita::ActionRow,  // DODANO ZA UPLOAD SPEED!
    pub ratio_label: libadwaita::ActionRow,
    // Transfer section widgets
    pub size_label: libadwaita::ActionRow,
    pub downloaded_label: libadwaita::ActionRow,
    pub uploaded_label: libadwaita::ActionRow,
    // DODANA POLJA ZA SESSION DATA:
    pub session_downloaded_label: libadwaita::ActionRow,
    pub session_uploaded_label: libadwaita::ActionRow,
    // Timeline widgets
    pub eta_label: libadwaita::ActionRow,
    pub swarm: libadwaita::ActionRow,
    pub availability: libadwaita::ActionRow,
    pub added_label: libadwaita::ActionRow,
    pub started_label: libadwaita::ActionRow,
    pub session_time_label: libadwaita::ActionRow,
    pub active_time_label: libadwaita::ActionRow,
}

#[derive(Clone)]
pub struct PeersWidgets {
    pub summary_connected: libadwaita::ActionRow,
    pub summary_seeders: libadwaita::ActionRow,
    pub summary_leechers: libadwaita::ActionRow,
    /// Naslovni red iznad liste ("Peer List (N total)")
    pub peer_list_title_row: libadwaita::ActionRow,
    /// Model GtkListView-a sa peer-ovima (stavke: DataObject<PeerData>)
    pub peer_list_store: gtk::gio::ListStore,
    /// "list" (ListView) ili "empty" ("No active peers")
    pub peer_list_stack: gtk::Stack,
}

#[derive(Clone)]
pub struct TrackersWidgets {
    // DODANO: Reference za title row koji treba ažurirati
    pub tracker_list_title_row: libadwaita::ActionRow,
    // Individual tracker widget references za refresh
    #[allow(dead_code)]
    pub tracker_rows: Vec<libadwaita::ActionRow>,
    pub tracker_list_container: gtk::ListBox,
    // VRAĆENO: Polja koja se koriste u trackers.rs
    #[allow(dead_code)]
    pub add_button: gtk::Button,
    #[allow(dead_code)]
    pub remove_button: gtk::Button,
    #[allow(dead_code)]
    pub selected_tracker_index: std::rc::Rc<std::cell::RefCell<Option<usize>>>,
}

#[derive(Clone)]
pub struct FilesWidgets {
    pub file_info_row: libadwaita::ActionRow,
    pub file_info_progress_bar: gtk::ProgressBar,
    // Model stabla fajlova (wanted stanje + napredak po indeksu) i registar prikazanih redova
    pub file_tree: std::rc::Rc<super::files::file_tree::FileTreeState>,
    // Bulk control dugmad (povezana u page_layout)
    #[allow(dead_code)]
    pub select_all_btn: gtk::Button,
    #[allow(dead_code)]
    pub select_none_btn: gtk::Button,
    #[allow(dead_code)]
    pub invert_btn: gtk::Button,
}
