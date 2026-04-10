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
    },
    refresh::start_simple_refresh,
    helpers::truncate_name,
};

pub fn show_torrent_properties(
    window: &libadwaita::ApplicationWindow,
    torrent: &TorrentInfo,
    transmission_url: &str
) {
    let dialog = libadwaita::PreferencesWindow::builder()
        .title(&format!("Properties - {}", truncate_name(&torrent.name, 40)))
        .modal(true)
        .transient_for(window)
        .default_width(650)
        .default_height(865)
        .build();

    // Prikaži loading spinner dok se učitavaju podaci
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

    dialog.present();

    // Setup automatski refresh na svakih 3 sekunde
    let torrent_id = torrent.id;
    let transmission_url = transmission_url.to_string();
    let dialog_weak = dialog.downgrade();

    // Inicijalni load podataka
    initial_load_and_setup_refresh(
        dialog_weak.clone(),
        loading_page,
        torrent_id,
        transmission_url.clone(),
    );

    // Setup close handler
    dialog.connect_close_request(move |_| {
        gtk::glib::Propagation::Proceed
    });
}

// Glavna funkcija za inicijalno učitavanje i setup refresh-a
fn initial_load_and_setup_refresh(
    dialog_weak: gtk::glib::WeakRef<libadwaita::PreferencesWindow>,
    loading_page: libadwaita::PreferencesPage,
    torrent_id: i32,
    transmission_url: String,
) {
    let transmission_url_clone = transmission_url.clone();

    // Asinhrono učitavanje detaljnih podataka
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
                    // Ukloni loading page
                    dialog.remove(&loading_page);

                    // Kreiraj stranice sa widget reference-ima
                    let (info_page, info_widgets) = create_information_page_with_refs(&detailed_torrent);
                    let (peers_page, peers_widgets) = create_peers_page_with_refs(&detailed_torrent, &transmission_url);
                    let (trackers_page, trackers_widgets) = create_trackers_page_with_refs(&detailed_torrent, &transmission_url);
                    let (files_page, files_widgets) = create_files_page_with_refs(&detailed_torrent, &transmission_url);
                    let (limits_page, _limits_widgets) = create_limits_page_with_refs(&detailed_torrent, &transmission_url);

                    dialog.add(&info_page);
                    dialog.add(&peers_page);
                    dialog.add(&trackers_page);
                    dialog.add(&files_page);
                    dialog.add(&limits_page);

                    // Ctrl+PageUp/PageDown za navigaciju između tabova
                    setup_tab_keyboard_navigation(&dialog);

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

// NOVA FUNKCIJA: Setup tab change instant refresh
fn setup_tab_change_instant_refresh(
    dialog: &libadwaita::PreferencesWindow,
    torrent_id: i32,
    transmission_url: String,
    info_widgets: super::widgets::InfoWidgets,
    peers_widgets: super::widgets::PeersWidgets,
    trackers_widgets: super::widgets::TrackersWidgets,
    files_widgets: super::widgets::FilesWidgets,
) {
    // Pronađi ViewStack i povej ga sa tab change instant refresh
    find_viewstack_for_instant_refresh(
        dialog,
        torrent_id,
        transmission_url,
        info_widgets,
        peers_widgets,
        trackers_widgets,
        files_widgets,
    );
}

// NOVA FUNKCIJA: Pronađi ViewStack za instant refresh
fn setup_tab_keyboard_navigation(dialog: &libadwaita::PreferencesWindow) {
    let key_ctrl = gtk::EventControllerKey::new();
    key_ctrl.set_propagation_phase(gtk::PropagationPhase::Capture);
    let dialog_weak = dialog.downgrade();

    key_ctrl.connect_key_pressed(move |_, keyval, _, modifiers| {
        let ctrl = modifiers.contains(gtk::gdk::ModifierType::CONTROL_MASK);
        if !ctrl {
            return gtk::glib::Propagation::Proceed;
        }

        let delta: i32 = match keyval {
            gtk::gdk::Key::Page_Down | gtk::gdk::Key::KP_Page_Down => 1,
            gtk::gdk::Key::Page_Up | gtk::gdk::Key::KP_Page_Up => -1,
            _ => return gtk::glib::Propagation::Proceed,
        };

        if let Some(dialog) = dialog_weak.upgrade() {
            if let Some(viewstack) = find_viewstack(&dialog) {
                // Pokupi sve child widgete iz ViewStack-a
                let mut children: Vec<gtk::Widget> = Vec::new();
                let mut child = viewstack.first_child();
                while let Some(c) = child {
                    children.push(c.clone());
                    child = c.next_sibling();
                }

                let n = children.len();
                if n == 0 {
                    return gtk::glib::Propagation::Proceed;
                }

                // Nađi trenutni vidljivi child
                let visible = viewstack.visible_child();
                let current_idx = visible.as_ref()
                    .and_then(|v| children.iter().position(|c| c == v))
                    .unwrap_or(0) as i32;

                let new_idx = (current_idx + delta).rem_euclid(n as i32) as usize;
                viewstack.set_visible_child(&children[new_idx]);
            } else {
                println!("❌ ViewStack NOT found in dialog");
            }
        }

        gtk::glib::Propagation::Stop
    });

    dialog.add_controller(key_ctrl);
}

fn find_viewstack(widget: &impl IsA<gtk::Widget>) -> Option<libadwaita::ViewStack> {
    let widget = widget.as_ref();
    if let Some(vs) = widget.downcast_ref::<libadwaita::ViewStack>() {
        return Some(vs.clone());
    }
    let mut child = widget.first_child();
    while let Some(c) = child {
        if let Some(vs) = find_viewstack(&c) {
            return Some(vs);
        }
        child = c.next_sibling();
    }
    None
}

fn find_viewstack_for_instant_refresh(
    widget: &impl IsA<gtk::Widget>,
    torrent_id: i32,
    transmission_url: String,
    info_widgets: super::widgets::InfoWidgets,
    peers_widgets: super::widgets::PeersWidgets,
    trackers_widgets: super::widgets::TrackersWidgets,
    files_widgets: super::widgets::FilesWidgets,
) {
    let widget = widget.as_ref();

    // Ako je ViewStack, povej ga
    if let Some(viewstack) = widget.downcast_ref::<libadwaita::ViewStack>() {
        viewstack.connect_visible_child_name_notify(move |_| {
            // UKLONJENA: println!("📑 Tab changed - instant refresh");
            super::refresh::trigger_instant_refresh(
                torrent_id,
                transmission_url.clone(),
                info_widgets.clone(),
                peers_widgets.clone(),
                trackers_widgets.clone(),
                files_widgets.clone(),
            );
        });

        return; // Našli smo ViewStack
    }

    // Rekurzivno traži kroz decu
    let mut child = widget.first_child();
    while let Some(current_child) = child {
        find_viewstack_for_instant_refresh(
            &current_child,
            torrent_id,
            transmission_url.clone(),
            info_widgets.clone(),
            peers_widgets.clone(),
            trackers_widgets.clone(),
            files_widgets.clone(),
        );
        child = current_child.next_sibling();
    }
}
