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
        .content_height(870)
        .build();

    // Kreiraj sve tabove odmah iz podataka koje već imamo
    let (info_page, info_widgets) = create_information_page_with_refs(torrent);
    let (peers_page, peers_widgets) = create_peers_page_with_refs(torrent, transmission_url);
    let (trackers_page, trackers_widgets) = create_trackers_page_with_refs(torrent, transmission_url);
    let (files_page, files_widgets) = create_files_page_with_refs(torrent, transmission_url);
    let (limits_page, _limits_widgets) = create_limits_page_with_refs(torrent, transmission_url);
    let (health_page, health_widgets) = create_health_page(torrent, transmission_url);

    dialog.add(&info_page);
    dialog.add(&peers_page);
    dialog.add(&trackers_page);
    dialog.add(&files_page);
    dialog.add(&limits_page);
    dialog.add(&health_page);

    // Keyboard navigacija
    let pages = vec![
        info_page.clone(),
        peers_page.clone(),
        trackers_page.clone(),
        files_page.clone(),
        limits_page.clone(),
        health_page.clone(),
    ];
    setup_tab_keyboard_navigation(window, dialog.downgrade(), pages);

    // Tab change instant refresh
    setup_tab_change_instant_refresh(
        &dialog,
        torrent.id,
        transmission_url.to_string(),
        info_widgets.clone(),
        peers_widgets.clone(),
        trackers_widgets.clone(),
        files_widgets.clone(),
        health_widgets.clone(),
    );

    // Prikaži odmah — nema čekanja
    dialog.present(Some(window));

    let torrent_id = torrent.id;
    let transmission_url = transmission_url.to_string();
    let dialog_weak = dialog.downgrade();
    let window_weak = window.downgrade();

    initial_load_and_setup_refresh(
        dialog_weak.clone(),
        window_weak,
        torrent_id,
        transmission_url.clone(),
        info_widgets,
        peers_widgets,
        trackers_widgets,
        files_widgets,
        health_widgets,
    );
}

// Glavna funkcija za inicijalno učitavanje i setup refresh-a
fn initial_load_and_setup_refresh(
    dialog_weak: gtk::glib::WeakRef<libadwaita::PreferencesDialog>,
    _window_weak: gtk::glib::WeakRef<libadwaita::ApplicationWindow>,
    torrent_id: i32,
    transmission_url: String,
    info_widgets: super::widgets::InfoWidgets,
    peers_widgets: super::widgets::PeersWidgets,
    trackers_widgets: super::widgets::TrackersWidgets,
    files_widgets: super::widgets::FilesWidgets,
    health_widgets: super::widgets::HealthWidgets,
) {
    let transmission_url_clone = transmission_url.clone();

    // Pokrni 3-sekundni refresh odmah
    start_simple_refresh(
        dialog_weak.clone(),
        torrent_id,
        transmission_url.clone(),
        info_widgets.clone(),
        peers_widgets.clone(),
        trackers_widgets.clone(),
        files_widgets.clone(),
        health_widgets.clone(),
    );

    // Async dohvati detalje i odmah osveži widgete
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

        if dialog_weak.upgrade().is_some() {
            match result {
                Ok(_) => {
                    // Detalji su stigli — osveži sve tabove
                    super::refresh::trigger_instant_refresh(
                        torrent_id,
                        transmission_url,
                        info_widgets,
                        peers_widgets,
                        trackers_widgets,
                        files_widgets,
                        health_widgets,
                    );
                }
                Err(e) => {
                    eprintln!("Failed to load torrent details: {}", e);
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
    health_widgets: super::widgets::HealthWidgets,
) {
    dialog.connect_notify_local(Some("visible-page"), move |_, _| {
        super::refresh::trigger_instant_refresh(
            torrent_id,
            transmission_url.clone(),
            info_widgets.clone(),
            peers_widgets.clone(),
            trackers_widgets.clone(),
            files_widgets.clone(),
            health_widgets.clone(),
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
