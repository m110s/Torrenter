use gtk::prelude::*;

use crate::transmission::TorrentInfo;
use crate::ui::dialogs::remove_torrent::show_remove_dialog;
use crate::ui::dialogs::torrent_properties::open_torrent_properties;
use crate::{get_transmission_client, update_client_session_id};

use super::types::CONTEXT_MENU_OPEN;

// Context menu funkcija
pub fn show_torrent_context_menu(
    widget: &gtk::Widget,
    torrent_id: i32,
    torrent_status: i32,
    torrent_name: &str,
    torrent_info: &TorrentInfo,
    x: f64,
    y: f64,
) {
    // Set flag to prevent refresh while menu is open
    if let Ok(mut menu_open) = CONTEXT_MENU_OPEN.lock() {
        *menu_open = true;
    }

    // Meni u GNOME stilu: red ikonica gore (najčešće akcije), zatim stavke sa prečicama
    // desno, prioritet kao radio izbor, pa Properties / brisanje sa podacima
    let menu = gtk::gio::Menu::new();
    let is_downloading = torrent_status == 4;

    // === Red ikonica (display-hint horizontal-buttons; naziv je tooltip) ===
    let quick = gtk::gio::Menu::new();
    let icon_item = |label: &str, action: &str, icon: &str| {
        let item = gtk::gio::MenuItem::new(Some(label), Some(action));
        item.set_attribute_value("verb-icon", Some(&icon.to_variant()));
        item
    };
    if torrent_status == 0 {
        quick.append_item(&icon_item("Start", "torrent.start", "media-playback-start-symbolic"));
    } else {
        quick.append_item(&icon_item("Stop", "torrent.pause", "media-playback-pause-symbolic"));
    }
    quick.append_item(&icon_item("Open Folder", "torrent.open-folder", "folder-open-symbolic"));
    quick.append_item(&icon_item("Copy Magnet Link", "torrent.copy-magnet", "edit-copy-symbolic"));
    quick.append_item(&icon_item("Remove (Delete)", "torrent.remove", "user-trash-symbolic"));
    let quick_section = gtk::gio::MenuItem::new_section(None, &quick);
    quick_section.set_attribute_value("display-hint", Some(&"horizontal-buttons".to_variant()));
    menu.append_item(&quick_section);

    // Stavka sa prečicom prikazanom desno (prečice su na prozoru: Ctrl+M, Enter, Shift+Delete)
    let accel_item = |label: &str, action: &str, accel: &str| {
        let item = gtk::gio::MenuItem::new(Some(label), Some(action));
        item.set_attribute_value("accel", Some(&accel.to_variant()));
        item
    };

    // === Pending, piece map, tracker ===
    let tools = gtk::gio::Menu::new();
    if is_downloading {
        tools.append(Some("Send to Pending"), Some("torrent.pending"));
    }
    tools.append_item(&accel_item("Show Piece Map", "torrent.show-pieces", "<Control>m"));
    tools.append(Some("Update Tracker"), Some("torrent.reannounce"));
    menu.append_section(None, &tools);

    // === Prioritet: radio izbor (stanje akcije = trenutni prioritet) ===
    let current_priority = super::types::TORRENT_PRIORITY_CACHE
        .lock()
        .ok()
        .and_then(|cache| cache.get(&torrent_id).copied())
        .unwrap_or(0);
    let priority = gtk::gio::Menu::new();
    priority.append(Some("High Priority"), Some("torrent.priority::high"));
    priority.append(Some("Normal Priority"), Some("torrent.priority::normal"));
    priority.append(Some("Low Priority"), Some("torrent.priority::low"));
    menu.append_section(None, &priority);

    // === Properties + brisanje sa podacima ===
    let last = gtk::gio::Menu::new();
    last.append_item(&accel_item("Properties", "torrent.properties", "Return"));
    last.append_item(&accel_item("Remove with Data…", "torrent.delete", "<Shift>Delete"));
    menu.append_section(None, &last);

    // Kreiraj popover
    let popover = gtk::PopoverMenu::from_model(Some(&menu));

    // Sakrij sve tooltipe na ekranu dok je context menu otvoren
    crate::css::styles::hide_all_tooltips();

    // Connect to popover close event to reset flag i vraćanje tooltipa
    popover.connect_closed(move |popover| {
        if let Ok(mut menu_open) = CONTEXT_MENU_OPEN.lock() {
            *menu_open = false;
        }
        crate::css::styles::show_all_tooltips();
        // Skini popover sa reda (ranije je svaki desni klik ostavljao po jedan popover kao
        // dete reda). U idle-u — akcija izabrane stavke se izvršava posle "closed".
        let popover = popover.clone();
        gtk::glib::idle_add_local_once(move || popover.unparent());
    });

    // Setup actions
    let action_group = gtk::gio::SimpleActionGroup::new();

    // Check if torrent has pending label
    let has_auto_resume_label = super::types::has_pending_label(&torrent_info.labels);

    // Start action
    let start_action = gtk::gio::SimpleAction::new("start", None);
    start_action.connect_activate(move |_, _| {
        if let Ok(mut menu_open) = CONTEXT_MENU_OPEN.lock() {
            *menu_open = false;
        }

        let transmission_url = crate::config::transmission_url();

        crate::TOKIO_RUNTIME.spawn(async move {
            match get_transmission_client(&transmission_url) {
                Ok(mut client) => {
                    // If starting a torrent with pending label, handle it properly
                    if has_auto_resume_label {
                        // 1. Dobij sve torrente
                        let all_torrents = match client.get_torrents_light().await {
                            Ok(t) => t,
                            Err(e) => {
                                eprintln!("Failed to get torrents: {}", e);
                                return;
                            }
                        };

                        // 2. Prvo dobij queue_position torrenta koji se startuje (PRE nego što mu ukloniš label!)
                        let started_torrent_queue_pos = all_torrents.iter()
                            .find(|t| t.id == torrent_id)
                            .and_then(|t| super::types::extract_pending_queue_position(&t.labels));

                        // 3. Ukloni pending label sa ovog torrenta
                        if let Err(e) = client.set_torrent_labels(torrent_id, vec![]).await {
                            eprintln!("Failed to remove pending label from torrent {}: {}", torrent_id, e);
                        }

                        // 4. Ažuriraj ostale pending torrente
                        for other_torrent in all_torrents.iter() {
                            if other_torrent.id == torrent_id {
                                continue;
                            }

                            if super::types::has_pending_label(&other_torrent.labels) {
                                if let Some(old_target) = super::types::extract_pending_target(&other_torrent.labels) {
                                    if let Some(old_queue_pos) = super::types::extract_pending_queue_position(&other_torrent.labels) {
                                        // Povećaj target za +1 (više torrenta je aktivno) - UVEK
                                        let new_target = old_target + 1;

                                        // Smanji queue_position za -1 SAMO ako je ovaj torrent IZA torrenta koji se startuje
                                        let new_queue_pos = if let Some(started_pos) = started_torrent_queue_pos {
                                            if old_queue_pos > started_pos {
                                                old_queue_pos - 1
                                            } else {
                                                old_queue_pos
                                            }
                                        } else {
                                            old_queue_pos
                                        };

                                        let new_label = super::types::create_pending_label(new_target, new_queue_pos);

                                        if let Err(e) = client.set_torrent_labels(other_torrent.id, vec![new_label]).await {
                                            eprintln!("❌ Failed to update pending torrent {}: {}", other_torrent.id, e);
                                        }
                                    }
                                }
                            }
                        }
                    }

                    // Start torrent
                    if let Err(e) = client.set_torrent_action(torrent_id, "torrent-start").await {
                        eprintln!("Failed to start torrent {}: {}", torrent_id, e);
                    }
                    if let Some(session_id) = &client.session_id {
                        update_client_session_id(&transmission_url, session_id.clone());
                    }
                }
                Err(e) => eprintln!("Failed to create client: {}", e),
            }

            // Trigger UI refresh
            gtk::glib::idle_add_once(|| {
                crate::ui::torrent_list::trigger_immediate_refresh();
            });
        });
    });
    action_group.add_action(&start_action);

    // Pause action
    let pause_action = gtk::gio::SimpleAction::new("pause", None);
    pause_action.connect_activate(move |_, _| {
        if let Ok(mut menu_open) = CONTEXT_MENU_OPEN.lock() {
            *menu_open = false;
        }

        let transmission_url = crate::config::transmission_url();

        gtk::glib::spawn_future_local(async move {
            // RPC na TOKIO_RUNTIME (reqwest traži Tokio reactor), refresh na GTK threadu
            crate::run_on_tokio(async move {
                match get_transmission_client(&transmission_url) {
                    Ok(mut client) => {
                        if let Err(e) = client.set_torrent_action(torrent_id, "torrent-stop").await {
                            eprintln!("Failed to stop torrent {}: {}", torrent_id, e);
                        }
                        if let Some(session_id) = &client.session_id {
                            update_client_session_id(&transmission_url, session_id.clone());
                        }
                    }
                    Err(e) => eprintln!("Failed to create client: {}", e),
                }
            })
            .await;

            crate::ui::torrent_list::trigger_immediate_refresh();
        });
    });
    action_group.add_action(&pause_action);

    // Auto-resume action - send torrent to pending queue
    let auto_resume_action = gtk::gio::SimpleAction::new("pending", None);
    auto_resume_action.connect_activate(move |_, _| {
        if let Ok(mut menu_open) = CONTEXT_MENU_OPEN.lock() {
            *menu_open = false;
        }

        let transmission_url = crate::config::transmission_url();

        // Use TOKIO_RUNTIME instead of glib spawn
        crate::TOKIO_RUNTIME.spawn(async move {
            // PROVERA: Direktno dobij fresh state od Transmission daemon-a
            let mut client = match get_transmission_client(&transmission_url) {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("Failed to create client: {}", e);
                    return;
                }
            };

            // Dobij trenutnu listu torrenta
            let torrents = match client.get_torrents_light().await {
                Ok(t) => t,
                Err(e) => {
                    eprintln!("Failed to get torrents: {}", e);
                    return;
                }
            };

            // Broji UKUPNO DOWNLOADING torrente (status 4, bez pending)
            let total_active = torrents.iter()
                .filter(|t| t.status == 4 && !super::types::has_pending_label(&t.labels))
                .count() as i32;

            eprintln!("🔍 Pending check: total_active={}", total_active);

            // PROVERA: Mora biti bar 2 aktiva
            if total_active < 2 {
                eprintln!("⚠️ BLOCKED: need at least 2 active (current: {})", total_active);
                return;
            }

            eprintln!("✅ ALLOWED: sending to pending (current active: {})", total_active);

            // === NOVI QUEUE SISTEM ===
            match get_transmission_client(&transmission_url) {
                Ok(mut client) => {
                    // 1. Dobij sve torrente da bi brojali pending i ažurirali targetove
                    let all_torrents = match client.get_torrents_light().await {
                        Ok(t) => t,
                        Err(e) => {
                            eprintln!("Failed to get torrents: {}", e);
                            return;
                        }
                    };

                    // 2. Brojimo postojeće pending torrente
                    let existing_pending: Vec<&crate::transmission::TorrentInfo> = all_torrents.iter()
                        .filter(|t| super::types::has_pending_label(&t.labels))
                        .collect();

                    let queue_position = existing_pending.len() as i32;

                    // 3. SMANJI target SVIM postojećim pending torrentima za -1
                    for pending_torrent in &existing_pending {
                        if let Some(old_target) = super::types::extract_pending_target(&pending_torrent.labels) {
                            if let Some(old_queue_pos) = super::types::extract_pending_queue_position(&pending_torrent.labels) {
                                let new_target = old_target - 1;
                                let new_label = super::types::create_pending_label(new_target, old_queue_pos);

                                if let Err(e) = client.set_torrent_labels(pending_torrent.id, vec![new_label]).await {
                                    eprintln!("Failed to update pending label for torrent {}: {}", pending_torrent.id, e);
                                }
                            }
                        }
                    }

                    // 4. Stop ovaj torrent
                    if let Err(e) = client.set_torrent_action(torrent_id, "torrent-stop").await {
                        eprintln!("Failed to stop torrent {}: {}", torrent_id, e);
                        return;
                    }

                    // 5. Novi target za ovaj pending torrent = total_active - 2
                    // (-1 jer ovaj ide u pending, -1 jer treba da čeka dok ne ostane još manje)
                    let new_target = total_active - 2;

                    // 6. Kreiraj pending label za ovaj torrent: "pending:target:queue_position"
                    let pending_label = super::types::create_pending_label(new_target, queue_position);

                    if let Err(e) = client.set_torrent_labels(torrent_id, vec![pending_label.clone()]).await {
                        eprintln!("Failed to set pending label on torrent {}: {}", torrent_id, e);
                        return;
                    }

                    println!("✅ Torrent {} sent to pending queue (target={}, queue_position={})",
                             torrent_id, new_target, queue_position);

                    if let Some(session_id) = &client.session_id {
                        update_client_session_id(&transmission_url, session_id.clone());
                    }
                }
                Err(e) => eprintln!("Failed to create client: {}", e),
            }

            // Trigger immediate UI refresh - use glib::idle_add for GTK thread safety
            gtk::glib::idle_add_once(|| {
                crate::ui::torrent_list::trigger_immediate_refresh();
            });
        });
    });
    // Only enable "Send to Pending" for downloading torrents (status 4)
    auto_resume_action.set_enabled(is_downloading);
    action_group.add_action(&auto_resume_action);

    // Prioritet: jedna akcija sa stanjem ("high" / "normal" / "low") → radio stavke u meniju
    let state = match current_priority {
        1 => "high",
        -1 => "low",
        _ => "normal",
    };
    let priority_action = gtk::gio::SimpleAction::new_stateful(
        "priority",
        Some(gtk::glib::VariantTy::STRING),
        &state.to_variant(),
    );
    priority_action.connect_activate(move |action, parameter| {
        if let Ok(mut menu_open) = CONTEXT_MENU_OPEN.lock() {
            *menu_open = false;
        }
        let Some(level) = parameter.and_then(|p| p.get::<String>()) else { return };
        action.set_state(&level.to_variant());
        let transmission_url = crate::config::transmission_url();
        crate::TOKIO_RUNTIME.spawn(async move {
            match get_transmission_client(&transmission_url) {
                Ok(mut client) => {
                    if let Err(e) = client.set_torrent_priority(torrent_id, &level).await {
                        eprintln!("Failed to set {} priority for torrent {}: {}", level, torrent_id, e);
                    } else {
                        // Thread-safe (Mutex + mpsc) — NE MainContext::spawn_local sa ove niti
                        super::trigger_immediate_refresh();
                    }
                    if let Some(session_id) = &client.session_id {
                        update_client_session_id(&transmission_url, session_id.clone());
                    }
                }
                Err(e) => eprintln!("Failed to create client: {}", e),
            }
        });
    });
    action_group.add_action(&priority_action);

    // ISPRAVKA: Open folder action - koristi torrent download directory umesto hardkodovanog
    let open_folder_action = gtk::gio::SimpleAction::new("open-folder", None);
    let torrent_download_dir = torrent_info.download_dir.clone();
    open_folder_action.connect_activate(move |_, _| {
        if let Ok(mut menu_open) = CONTEXT_MENU_OPEN.lock() {
            *menu_open = false;
        }

        // ISPRAVKA: Koristi torrent download_dir umesto hardkodovanog Downloads folder-a
        let folder_to_open = if let Some(ref dir) = torrent_download_dir {
            std::path::PathBuf::from(dir)
        } else {
            // Fallback na Downloads folder ako nema download_dir
            if let Some(home) = dirs::home_dir() {
                home.join("Downloads")
            } else {
                std::path::PathBuf::from("/home")
            }
        };

        crate::utils::open_folder(None, &folder_to_open);
    });
    action_group.add_action(&open_folder_action);

    // Show piece map action — selektuj torrent i otvori piece map panel
    let show_pieces_action = gtk::gio::SimpleAction::new("show-pieces", None);
    show_pieces_action.connect_activate(move |_, _| {
        if let Ok(mut menu_open) = CONTEXT_MENU_OPEN.lock() {
            *menu_open = false;
        }

        // Izaberi ovaj torrent u listi da piece map prikaže njegove podatke
        super::list_view::select_torrent(torrent_id);
        super::types::set_selected_torrent_id(torrent_id);

        // Otvori panel i odmah popuni podatke (za slučaj da je već otvoren)
        crate::ui::piece_map_panel::show_piece_map_panel();
        crate::ui::piece_map_panel::update_piece_map_from_cache();
        crate::ui::piece_map_panel::fetch_pieces_now(
            crate::config::transmission_url(),
        );

        // Osveži listu da se odrazi selekcija
        crate::ui::torrent_list::trigger_immediate_refresh();
    });
    action_group.add_action(&show_pieces_action);

    // Copy magnet action
    let copy_magnet_action = gtk::gio::SimpleAction::new("copy-magnet", None);
    copy_magnet_action.connect_activate(move |_, _| {
        if let Ok(mut menu_open) = CONTEXT_MENU_OPEN.lock() {
            *menu_open = false;
        }
        copy_magnet_link(torrent_id, &crate::config::transmission_url());
    });
    action_group.add_action(&copy_magnet_action);

    // Reannounce action
    let reannounce_action = gtk::gio::SimpleAction::new("reannounce", None);
    reannounce_action.connect_activate(move |_, _| {
        if let Ok(mut menu_open) = CONTEXT_MENU_OPEN.lock() {
            *menu_open = false;
        }
        let transmission_url = crate::config::transmission_url();
        crate::TOKIO_RUNTIME.spawn(async move {
            match get_transmission_client(&transmission_url) {
                Ok(mut client) => {
                    if let Err(e) = client
                        .set_torrent_action(torrent_id, "torrent-reannounce")
                        .await
                    {
                        eprintln!("Failed to reannounce torrent {}: {}", torrent_id, e);
                    }
                    if let Some(session_id) = &client.session_id {
                        update_client_session_id(&transmission_url, session_id.clone());
                    }
                }
                Err(e) => eprintln!("Failed to create client: {}", e),
            }
        });
    });
    action_group.add_action(&reannounce_action);

    // Properties action - UPDATED TO CALL PROPERTIES DIALOG
    let properties_action = gtk::gio::SimpleAction::new("properties", None);
    let torrent_id_for_props = torrent_info.id;
    let widget_clone_props = widget.clone();
    properties_action.connect_activate(move |_, _| {
        if let Ok(mut menu_open) = CONTEXT_MENU_OPEN.lock() {
            *menu_open = false;
        }

        // Uvek sveži podaci iz cache-a
        if let Some(window) = widget_clone_props
            .root()
            .and_downcast::<libadwaita::ApplicationWindow>()
        {
            if let Some(torrent_info) = super::types::get_cached_torrent_info(torrent_id_for_props) {
                open_torrent_properties(&window, torrent_info.id);
            }
        }
    });
    action_group.add_action(&properties_action);

    // Remove action
    let remove_action = gtk::gio::SimpleAction::new("remove", None);
    let widget_clone = widget.clone();
    let torrent_name_clone = torrent_name.to_string();
    remove_action.connect_activate(move |_, _| {
        if let Ok(mut menu_open) = CONTEXT_MENU_OPEN.lock() {
            *menu_open = false;
        }
        if let Some(window) = widget_clone.root().and_downcast::<gtk::Window>() {
            show_remove_dialog(&window, torrent_id, &torrent_name_clone, false);
        }
    });
    action_group.add_action(&remove_action);

    // Delete action
    let delete_action = gtk::gio::SimpleAction::new("delete", None);
    let widget_clone_delete = widget.clone();
    let torrent_name_clone_delete = torrent_name.to_string();
    delete_action.connect_activate(move |_, _| {
        if let Ok(mut menu_open) = CONTEXT_MENU_OPEN.lock() {
            *menu_open = false;
        }
        if let Some(window) = widget_clone_delete.root().and_downcast::<gtk::Window>() {
            show_remove_dialog(&window, torrent_id, &torrent_name_clone_delete, true);
        }
    });
    action_group.add_action(&delete_action);

    // Dodeli action group
    popover.insert_action_group("torrent", Some(&action_group));

    // Pozicioniraj i prikaži
    popover.set_parent(widget);
    let rect = gtk::gdk::Rectangle::new(x as i32, y as i32, 1, 1);
    popover.set_pointing_to(Some(&rect));
    popover.popup();
}

// ISPRAVKA: Funkcija za kopiranje magnet linka - koristi idle_add_once umesto MainContext::invoke
pub fn copy_magnet_link(torrent_id: i32, transmission_url: &str) {
    let transmission_url = transmission_url.to_string();
    crate::TOKIO_RUNTIME.spawn(async move {
        let mut client = match get_transmission_client(&transmission_url) {
            Ok(client) => client,
            Err(e) => return eprintln!("❌ Failed to create client: {}", e),
        };
        // Samo polje magnetLink za ovaj torrent (ranije: peers / trackers / files SVIH torrenta
        // + ručno sklapanje linka sa nepotpunim enkodovanjem imena)
        match client.get_magnet_link(torrent_id).await {
            Ok(Some(magnet_link)) => {
                gtk::glib::idle_add_once(move || {
                    if let Some(display) = gtk::gdk::Display::default() {
                        display.clipboard().set_text(&magnet_link);
                        println!("✓ Magnet link copied to clipboard (torrent {})", torrent_id);
                    }
                });
            }
            Ok(None) => eprintln!("❌ No magnet link for torrent {}", torrent_id),
            Err(e) => eprintln!("❌ Failed to get magnet link: {}", e),
        }
        if let Some(session_id) = &client.session_id {
            update_client_session_id(&transmission_url, session_id.clone());
        }
    });
}
