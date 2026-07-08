use gtk::prelude::*;

use crate::transmission::TorrentInfo;
use crate::ui::dialogs::remove_torrent::show_remove_dialog;
use crate::ui::dialogs::torrent_properties::show_torrent_properties;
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

    // Kreiraj menu model
    let menu = gtk::gio::Menu::new();

    // === GRUPA 1: Play/Pause/Pending ===
    let group1 = gtk::gio::Menu::new();

    if torrent_status == 0 {
        // Stopped - show only Start
        group1.append(Some("Start"), Some("torrent.start"));
    } else {
        // Active - show Pause and Send to Pending
        group1.append(Some("Pause"), Some("torrent.pause"));
        group1.append(Some("Send to Pending"), Some("torrent.pending"));
    }

    // Disable "Send to Pending" for non-downloading torrents (only available for status 4)
    let is_downloading = torrent_status == 4;

    menu.append_section(None, &group1);

    // === GRUPA 2: Open Folder + Set Priority ===
    let group2 = gtk::gio::Menu::new();

    // Open folder opcija
    group2.append(Some("Open Folder"), Some("torrent.open-folder"));

    // Show piece map opcija
    group2.append(Some("Show Piece Map"), Some("torrent.show-pieces"));

    // Priority submenu - show checkmark on currently active priority
    let priority_submenu = gtk::gio::Menu::new();

    // Read fresh priority from cache (updated on refresh)
    let current_priority = super::types::TORRENT_PRIORITY_CACHE
        .lock()
        .ok()
        .and_then(|cache| cache.get(&torrent_id).copied())
        .unwrap_or(0); // Default to normal if not found

    // Checkmark before text, text aligned at same position
    // Use em-space (U+2003) which is wider and matches checkmark width better
    let space = "\u{2003}";
    let indent = "    "; // Indent submenu items to align better with title
    let high_text = if current_priority == 1 {
        format!("{}✓{}High", indent, space)
    } else {
        format!("{}{}{}High", indent, space, space)
    };
    let normal_text = if current_priority == 0 {
        format!("{}✓{}Normal", indent, space)
    } else {
        format!("{}{}{}Normal", indent, space, space)
    };
    let low_text = if current_priority == -1 {
        format!("{}✓{}Low", indent, space)
    } else {
        format!("{}{}{}Low", indent, space, space)
    };

    priority_submenu.append(Some(&high_text), Some("torrent.priority-high"));
    priority_submenu.append(Some(&normal_text), Some("torrent.priority-normal"));
    priority_submenu.append(Some(&low_text), Some("torrent.priority-low"));
    group2.append_submenu(Some("Set Priority"), &priority_submenu);

    menu.append_section(None, &group2);

    // === GRUPA 3: Copy Magnet + Update Tracker ===
    let group3 = gtk::gio::Menu::new();
    group3.append(Some("Copy Magnet Link"), Some("torrent.copy-magnet"));
    group3.append(Some("Update Tracker"), Some("torrent.reannounce"));
    menu.append_section(None, &group3);

    // === GRUPA 4: Remove opcije ===
    let group4 = gtk::gio::Menu::new();
    group4.append(Some("Remove"), Some("torrent.remove"));
    group4.append(Some("Delete Files and Remove"), Some("torrent.delete"));
    menu.append_section(None, &group4);

    // === GRUPA 5: Properties - sama na dnu ===
    let group5 = gtk::gio::Menu::new();
    group5.append(Some("Properties"), Some("torrent.properties"));
    menu.append_section(None, &group5);

    // Kreiraj popover
    let popover = gtk::PopoverMenu::from_model(Some(&menu));

    // Sakrij sve tooltipe na ekranu dok je context menu otvoren
    crate::css::styles::hide_all_tooltips();

    // Connect to popover close event to reset flag i vraćanje tooltipa
    popover.connect_closed(move |_| {
        if let Ok(mut menu_open) = CONTEXT_MENU_OPEN.lock() {
            *menu_open = false;
        }
        crate::css::styles::show_all_tooltips();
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

        let transmission_url = "http://localhost:9091/transmission/rpc".to_string();

        crate::TOKIO_RUNTIME.spawn(async move {
            match get_transmission_client(&transmission_url) {
                Ok(mut client) => {
                    // If starting a torrent with pending label, handle it properly
                    if has_auto_resume_label {
                        // 1. Dobij sve torrente
                        let all_torrents = match client.get_torrents_with_details().await {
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

        let transmission_url = "http://localhost:9091/transmission/rpc".to_string();

        gtk::glib::spawn_future_local(async move {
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

        let transmission_url = "http://localhost:9091/transmission/rpc".to_string();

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
            let torrents = match client.get_torrents_with_details().await {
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
                    let all_torrents = match client.get_torrents_with_details().await {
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

    // ISPRAVKA: Priority actions - koristi pravu Transmission RPC metodu
    let priority_high_action = gtk::gio::SimpleAction::new("priority-high", None);
    priority_high_action.connect_activate(move |_, _| {
        if let Ok(mut menu_open) = CONTEXT_MENU_OPEN.lock() {
            *menu_open = false;
        }

        // ISPRAVKA: Koristi set_torrent_priority metodu
        let transmission_url = "http://localhost:9091/transmission/rpc".to_string();
        std::thread::spawn(move || {
            let rt = tokio::runtime::Runtime::new().unwrap();
            rt.block_on(async {
                match get_transmission_client(&transmission_url) {
                    Ok(mut client) => {
                        if let Err(e) = client.set_torrent_priority(torrent_id, "high").await {
                            eprintln!(
                                "Failed to set high priority for torrent {}: {}",
                                torrent_id, e
                            );
                        } else {
                            println!("✅ Set high priority for torrent {}", torrent_id);
                            // Trigger immediate UI refresh
                            gtk::glib::MainContext::default().spawn_local(async {
                                super::trigger_immediate_refresh();
                            });
                        }
                        if let Some(session_id) = &client.session_id {
                            update_client_session_id(&transmission_url, session_id.clone());
                        }
                    }
                    Err(e) => eprintln!("Failed to create client: {}", e),
                }
            });
        });
    });
    action_group.add_action(&priority_high_action);

    let priority_normal_action = gtk::gio::SimpleAction::new("priority-normal", None);
    priority_normal_action.connect_activate(move |_, _| {
        if let Ok(mut menu_open) = CONTEXT_MENU_OPEN.lock() {
            *menu_open = false;
        }

        let transmission_url = "http://localhost:9091/transmission/rpc".to_string();
        std::thread::spawn(move || {
            let rt = tokio::runtime::Runtime::new().unwrap();
            rt.block_on(async {
                match get_transmission_client(&transmission_url) {
                    Ok(mut client) => {
                        if let Err(e) = client.set_torrent_priority(torrent_id, "normal").await {
                            eprintln!(
                                "Failed to set normal priority for torrent {}: {}",
                                torrent_id, e
                            );
                        } else {
                            println!("✅ Set normal priority for torrent {}", torrent_id);
                            // Trigger immediate UI refresh
                            gtk::glib::MainContext::default().spawn_local(async {
                                super::trigger_immediate_refresh();
                            });
                        }
                        if let Some(session_id) = &client.session_id {
                            update_client_session_id(&transmission_url, session_id.clone());
                        }
                    }
                    Err(e) => eprintln!("Failed to create client: {}", e),
                }
            });
        });
    });
    action_group.add_action(&priority_normal_action);

    let priority_low_action = gtk::gio::SimpleAction::new("priority-low", None);
    priority_low_action.connect_activate(move |_, _| {
        if let Ok(mut menu_open) = CONTEXT_MENU_OPEN.lock() {
            *menu_open = false;
        }

        let transmission_url = "http://localhost:9091/transmission/rpc".to_string();
        std::thread::spawn(move || {
            let rt = tokio::runtime::Runtime::new().unwrap();
            rt.block_on(async {
                match get_transmission_client(&transmission_url) {
                    Ok(mut client) => {
                        if let Err(e) = client.set_torrent_priority(torrent_id, "low").await {
                            eprintln!(
                                "Failed to set low priority for torrent {}: {}",
                                torrent_id, e
                            );
                        } else {
                            println!("✅ Set low priority for torrent {}", torrent_id);
                            // Trigger immediate UI refresh
                            gtk::glib::MainContext::default().spawn_local(async {
                                super::trigger_immediate_refresh();
                            });
                        }
                        if let Some(session_id) = &client.session_id {
                            update_client_session_id(&transmission_url, session_id.clone());
                        }
                    }
                    Err(e) => eprintln!("Failed to create client: {}", e),
                }
            });
        });
    });
    action_group.add_action(&priority_low_action);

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

        // Pokušaj xdg-open pa nautilus kao fallback
        if let Err(_) = std::process::Command::new("xdg-open")
            .arg(&folder_to_open)
            .spawn()
        {
            let _ = std::process::Command::new("nautilus")
                .arg(&folder_to_open)
                .spawn();
        }
    });
    action_group.add_action(&open_folder_action);

    // Show piece map action — selektuj torrent i otvori piece map panel
    let show_pieces_action = gtk::gio::SimpleAction::new("show-pieces", None);
    show_pieces_action.connect_activate(move |_, _| {
        if let Ok(mut menu_open) = CONTEXT_MENU_OPEN.lock() {
            *menu_open = false;
        }

        // Selektuj ovaj torrent da piece map prikaže njegove podatke
        super::types::set_selected_torrent_id(torrent_id);

        // Otvori panel i odmah popuni podatke (za slučaj da je već otvoren)
        crate::ui::piece_map_panel::show_piece_map_panel();
        crate::ui::piece_map_panel::update_piece_map_from_cache();
        crate::ui::piece_map_panel::fetch_pieces_now(
            "http://localhost:9091/transmission/rpc".to_string(),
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
        copy_magnet_link(torrent_id, "http://localhost:9091/transmission/rpc");
    });
    action_group.add_action(&copy_magnet_action);

    // Reannounce action
    let reannounce_action = gtk::gio::SimpleAction::new("reannounce", None);
    reannounce_action.connect_activate(move |_, _| {
        if let Ok(mut menu_open) = CONTEXT_MENU_OPEN.lock() {
            *menu_open = false;
        }
        let transmission_url = "http://localhost:9091/transmission/rpc".to_string();
        std::thread::spawn(move || {
            let rt = tokio::runtime::Runtime::new().unwrap();
            rt.block_on(async {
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
                let transmission_url = "http://localhost:9091/transmission/rpc";
                show_torrent_properties(&window, &torrent_info, transmission_url);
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
    std::thread::spawn(move || {
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async {
            match get_transmission_client(&transmission_url) {
                Ok(mut client) => {
                    // Koristi postojeću get_torrents metodu i filtriraj po ID-u
                    match client.get_torrents().await {
                        Ok(torrents) => {
                            if let Some(torrent) = torrents.iter().find(|t| t.id == torrent_id) {
                                if let Some(hash) = &torrent.hash_string {
                                    if !hash.is_empty() {
                                        // Kreiraj magnet link - jednostavno enkodiranje
                                        let encoded_name = torrent
                                            .name
                                            .replace(" ", "%20")
                                            .replace("&", "%26")
                                            .replace("#", "%23")
                                            .replace("?", "%3F")
                                            .replace("=", "%3D")
                                            .replace("+", "%2B")
                                            .replace("[", "%5B")
                                            .replace("]", "%5D")
                                            .replace("(", "%28")
                                            .replace(")", "%29");

                                        let magnet_link = format!(
                                            "magnet:?xt=urn:btih:{}&dn={}",
                                            hash, encoded_name
                                        );

                                        let name_clone = torrent.name.clone();

                                        // ISPRAVKA: Koristi idle_add_once umesto MainContext::invoke
                                        gtk::glib::idle_add_once(move || {
                                            if let Some(display) = gtk::gdk::Display::default() {
                                                let clipboard = display.clipboard();
                                                clipboard.set_text(&magnet_link);
                                                println!(
                                                    "✓ Magnet link copied to clipboard for: {}",
                                                    name_clone
                                                );
                                            } else {
                                                println!("⚠️ GTK clipboard not available");
                                                println!(
                                                    "🧲 Magnet link for '{}': {}",
                                                    name_clone, magnet_link
                                                );
                                            }
                                        });
                                    } else {
                                        eprintln!(
                                            "❌ No hash available for torrent {}",
                                            torrent_id
                                        );
                                    }
                                } else {
                                    eprintln!(
                                        "❌ Hash string not available for torrent {}",
                                        torrent_id
                                    );
                                }
                            } else {
                                eprintln!("❌ Torrent {} not found", torrent_id);
                            }
                        }
                        Err(e) => eprintln!("❌ Failed to get torrents: {}", e),
                    }

                    if let Some(session_id) = &client.session_id {
                        update_client_session_id(&transmission_url, session_id.clone());
                    }
                }
                Err(e) => eprintln!("❌ Failed to create client: {}", e),
            }
        });
    });
}
