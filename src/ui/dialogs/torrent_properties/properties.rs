use gtk::prelude::*;
use libadwaita::prelude::*;

use crate::transmission::TorrentInfo;
use crate::{get_transmission_client, update_client_session_id};

use super::{
    widgets::{
        create_information_page_with_refs,
        create_peers_page_with_refs,
        create_trackers_page_with_refs,
        create_files_page_with_refs,
        create_limits_page_with_refs,
        create_health_page,
    },
    refresh::start_simple_refresh,
    helpers::truncate_name,
};

pub fn show_torrent_properties(
    window: &libadwaita::ApplicationWindow,
    torrent: &TorrentInfo,
    transmission_url: &str
) {
    let dialog = libadwaita::PreferencesDialog::builder()
        .title(&format!("Properties - {}", truncate_name(&torrent.name, 40)))
        .content_width(650)
        .content_height(865)
        .build();

    // Prikaži loading spinner odmah
    let loading_page = libadwaita::PreferencesPage::new();
    loading_page.set_title("Loading...");
    loading_page.set_icon_name(Some("content-loading-symbolic"));

    let loading_group = libadwaita::PreferencesGroup::new();
    loading_group.set_title("Loading torrent details");

    let loading_row = libadwaita::ActionRow::builder()
        .title("Fetching detailed information...")
        .subtitle("Please wait while we load peer, tracker, and file data")
        .build();

    let spinner = gtk::Spinner::new();
    spinner.start();
    loading_row.add_suffix(&spinner);
    loading_group.add(&loading_row);
    loading_page.add(&loading_group);
    dialog.add(&loading_page);

    dialog.present(Some(window));

    let torrent_id = torrent.id;
    let transmission_url = transmission_url.to_string();
    let dialog_weak = dialog.downgrade();
    let window_weak = window.downgrade();

    initial_load_and_setup_refresh(
        dialog_weak.clone(),
        window_weak,
        loading_page,
        torrent_id,
        transmission_url.clone(),
    );
}

// Glavna funkcija za inicijalno učitavanje i setup refresh-a
fn initial_load_and_setup_refresh(
    dialog_weak: gtk::glib::WeakRef<libadwaita::PreferencesDialog>,
    window_weak: gtk::glib::WeakRef<libadwaita::ApplicationWindow>,
    loading_page: libadwaita::PreferencesPage,
    torrent_id: i32,
    transmission_url: String,
) {
    let transmission_url_clone = transmission_url.clone();

    gtk::glib::spawn_future_local(async move {
        let result = std::thread::spawn(move || -> anyhow::Result<crate::transmission::TorrentInfo> {
            let rt = tokio::runtime::Runtime::new()?;
            rt.block_on(async {
                match get_transmission_client(&transmission_url_clone) {
                    Ok(mut client) => {
                        match client.get_torrent_details(torrent_id).await {
                            Ok(Some(detailed_torrent)) => {
                                if let Some(session_id) = &client.session_id {
                                    update_client_session_id(&transmission_url_clone, session_id.clone());
                                }
                                Ok(detailed_torrent)
                            }
                            Ok(None) => Err(anyhow::anyhow!("Torrent not found")),
                            Err(e) => Err(e),
                        }
                    }
                    Err(e) => Err(e),
                }
            })
        }).join().unwrap_or_else(|_| Err(anyhow::anyhow!("Thread panicked")));

        if let Some(dialog) = dialog_weak.upgrade() {
            match result {
                Ok(detailed_torrent) => {
                    // Ukloni loading page, dodaj prave tabove
                    dialog.remove(&loading_page);

                    let (info_page, info_widgets) = create_information_page_with_refs(&detailed_torrent);
                    let (peers_page, peers_widgets) = create_peers_page_with_refs(&detailed_torrent, &transmission_url);
                    let (trackers_page, trackers_widgets) = create_trackers_page_with_refs(&detailed_torrent, &transmission_url);
                    let (files_page, files_widgets) = create_files_page_with_refs(&detailed_torrent, &transmission_url);
                    let (limits_page, _limits_widgets) = create_limits_page_with_refs(&detailed_torrent, &transmission_url);
                    let health_page = create_health_page(&detailed_torrent, &transmission_url);

                    dialog.add(&info_page);
                    dialog.add(&peers_page);
                    dialog.add(&trackers_page);
                    dialog.add(&files_page);
                    dialog.add(&limits_page);
                    dialog.add(&health_page);

                    // Ctrl+PageUp/PageDown — controller na window, uvek prima evente
                    let pages = vec![
                        info_page.clone(),
                        peers_page.clone(),
                        trackers_page.clone(),
                        files_page.clone(),
                        limits_page.clone(),
                        health_page.clone(),
                    ];
                    if let Some(window) = window_weak.upgrade() {
                        setup_tab_keyboard_navigation(&window, dialog_weak.clone(), pages);
                    }

                    // NOVO: Setup tab change instant refresh
                    setup_tab_change_instant_refresh(
                        &dialog,
                        torrent_id,
                        transmission_url.clone(),
                        info_widgets.clone(),
                        peers_widgets.clone(),
                        trackers_widgets.clone(),
                        files_widgets.clone(),
                    );

                    // Započni postojeći refresh sistem (3 sekunde)
                    start_simple_refresh(
                        dialog_weak.clone(),
                        torrent_id,
                        transmission_url.clone(),
                        info_widgets.clone(),
                        peers_widgets.clone(),
                        trackers_widgets.clone(),
                        files_widgets.clone(),
                    );

                    // NOVO: Pokreni instant refresh odmah
                    super::refresh::trigger_instant_refresh(
                        torrent_id,
                        transmission_url,
                        info_widgets,
                        peers_widgets,
                        trackers_widgets,
                        files_widgets,
                    );
                }
                Err(e) => {
                    eprintln!("Failed to load torrent details: {}", e);
                    // Možemo dodati error page
                }
            }
        }
    });
}

fn setup_tab_change_instant_refresh(
    dialog: &libadwaita::PreferencesDialog,
    torrent_id: i32,
    transmission_url: String,
    info_widgets: super::widgets::InfoWidgets,
    peers_widgets: super::widgets::PeersWidgets,
    trackers_widgets: super::widgets::TrackersWidgets,
    files_widgets: super::widgets::FilesWidgets,
) {
    dialog.connect_notify_local(Some("visible-page"), move |_, _| {
        super::refresh::trigger_instant_refresh(
            torrent_id,
            transmission_url.clone(),
            info_widgets.clone(),
            peers_widgets.clone(),
            trackers_widgets.clone(),
            files_widgets.clone(),
        );
    });
}

fn setup_tab_keyboard_navigation(
    window: &libadwaita::ApplicationWindow,
    dialog_weak: gtk::glib::WeakRef<libadwaita::PreferencesDialog>,
    pages: Vec<libadwaita::PreferencesPage>,
) {
    use std::cell::Cell;
    use std::rc::Rc;

    let current_idx = Rc::new(Cell::new(0usize));
    let n = pages.len();

    let key_ctrl = gtk::EventControllerKey::new();
    key_ctrl.set_propagation_phase(gtk::PropagationPhase::Capture);

    // Ukloni controller sa window-a kada se dijalog zatvori
    let key_ctrl_weak = key_ctrl.downgrade();
    let window_weak = window.downgrade();
    if let Some(dialog) = dialog_weak.upgrade() {
        dialog.connect_closed(move |_| {
            if let (Some(window), Some(key_ctrl)) = (window_weak.upgrade(), key_ctrl_weak.upgrade()) {
                window.remove_controller(&key_ctrl);
            }
        });
    }

    key_ctrl.connect_key_pressed(move |_, keyval, _, modifiers| {
        let Some(dialog) = dialog_weak.upgrade() else {
            return gtk::glib::Propagation::Proceed;
        };

        // ESC — zatvori dijalog
        if keyval == gtk::gdk::Key::Escape {
            dialog.close();
            return gtk::glib::Propagation::Stop;
        }

        let ctrl = modifiers.contains(gtk::gdk::ModifierType::CONTROL_MASK);
        if !ctrl {
            return gtk::glib::Propagation::Proceed;
        }

        let delta: i32 = match keyval {
            gtk::gdk::Key::Page_Down | gtk::gdk::Key::KP_Page_Down => 1,
            gtk::gdk::Key::Page_Up   | gtk::gdk::Key::KP_Page_Up   => -1,
            _ => return gtk::glib::Propagation::Proceed,
        };

        let idx = current_idx.get();
        let new_idx = (idx as i32 + delta).rem_euclid(n as i32) as usize;
        current_idx.set(new_idx);
        dialog.set_visible_page(&pages[new_idx]);

        gtk::glib::Propagation::Stop
    });

    window.add_controller(key_ctrl);
}
