use gtk::prelude::*;

use crate::transmission::TorrentInfo;
use crate::ui::dialogs::remove_torrent::show_remove_dialog;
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

    // === GRUPA 1: Start / Stop / Download Later ===
    let group1 = gtk::gio::Menu::new();

    if torrent_status == 0 {
        // Stopped - show only Start
        group1.append(Some("Start"), Some("torrent.start"));
    } else {
        group1.append(Some("Stop"), Some("torrent.pause"));
        if torrent_status == 4 {
            group1.append(Some("Download Later"), Some("torrent.later"));
        }
    }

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

    // Start / Stop / Download Later: isto što i dugmad u redu (row.rs, torrenter_core::pending)
    let has_pending = super::types::has_pending_label(&torrent_info.labels);
    let start_action = gtk::gio::SimpleAction::new("start", None);
    start_action.connect_activate(move |_, _| {
        if let Ok(mut menu_open) = CONTEXT_MENU_OPEN.lock() {
            *menu_open = false;
        }
        super::row::run_start_stop(torrent_id, true, has_pending);
    });
    action_group.add_action(&start_action);

    let pause_action = gtk::gio::SimpleAction::new("pause", None);
    pause_action.connect_activate(move |_, _| {
        if let Ok(mut menu_open) = CONTEXT_MENU_OPEN.lock() {
            *menu_open = false;
        }
        super::row::run_start_stop(torrent_id, false, has_pending);
    });
    action_group.add_action(&pause_action);

    let later_action = gtk::gio::SimpleAction::new("later", None);
    later_action.connect_activate(move |_, _| {
        if let Ok(mut menu_open) = CONTEXT_MENU_OPEN.lock() {
            *menu_open = false;
        }
        super::row::download_later(torrent_id);
    });
    later_action.set_enabled(super::types::can_download_later(torrent_info));
    action_group.add_action(&later_action);

    // ISPRAVKA: Priority actions - koristi pravu Transmission RPC metodu
    let priority_high_action = gtk::gio::SimpleAction::new("priority-high", None);
    priority_high_action.connect_activate(move |_, _| {
        if let Ok(mut menu_open) = CONTEXT_MENU_OPEN.lock() {
            *menu_open = false;
        }

        // ISPRAVKA: Koristi set_torrent_priority metodu
        let transmission_url = crate::config::transmission_url();
        crate::TOKIO_RUNTIME.spawn(async move {
            match get_transmission_client(&transmission_url) {
                Ok(mut client) => {
                    if let Err(e) = client.set_torrent_priority(torrent_id, "high").await {
                        eprintln!(
                            "Failed to set high priority for torrent {}: {}",
                            torrent_id, e
                        );
                    } else {
                        println!("✅ Set high priority for torrent {}", torrent_id);
                        // Trigger immediate UI refresh (thread-safe: Mutex + mpsc).
                        // NE MainContext::spawn_local — sa ovog threada panikuje.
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
    action_group.add_action(&priority_high_action);

    let priority_normal_action = gtk::gio::SimpleAction::new("priority-normal", None);
    priority_normal_action.connect_activate(move |_, _| {
        if let Ok(mut menu_open) = CONTEXT_MENU_OPEN.lock() {
            *menu_open = false;
        }

        let transmission_url = crate::config::transmission_url();
        crate::TOKIO_RUNTIME.spawn(async move {
            match get_transmission_client(&transmission_url) {
                Ok(mut client) => {
                    if let Err(e) = client.set_torrent_priority(torrent_id, "normal").await {
                        eprintln!(
                            "Failed to set normal priority for torrent {}: {}",
                            torrent_id, e
                        );
                    } else {
                        println!("✅ Set normal priority for torrent {}", torrent_id);
                        // Trigger immediate UI refresh (thread-safe: Mutex + mpsc).
                        // NE MainContext::spawn_local — sa ovog threada panikuje.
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
    action_group.add_action(&priority_normal_action);

    let priority_low_action = gtk::gio::SimpleAction::new("priority-low", None);
    priority_low_action.connect_activate(move |_, _| {
        if let Ok(mut menu_open) = CONTEXT_MENU_OPEN.lock() {
            *menu_open = false;
        }

        let transmission_url = crate::config::transmission_url();
        crate::TOKIO_RUNTIME.spawn(async move {
            match get_transmission_client(&transmission_url) {
                Ok(mut client) => {
                    if let Err(e) = client.set_torrent_priority(torrent_id, "low").await {
                        eprintln!(
                            "Failed to set low priority for torrent {}: {}",
                            torrent_id, e
                        );
                    } else {
                        println!("✅ Set low priority for torrent {}", torrent_id);
                        // Trigger immediate UI refresh (thread-safe: Mutex + mpsc).
                        // NE MainContext::spawn_local — sa ovog threada panikuje.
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

    // Properties: dijalog ili tabovi u sidebar-u (sidebar_layout)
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
                crate::ui::sidebar_layout::open_properties(&window, torrent_info.id);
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

/// Klik na ⏸ torrenta koji se preuzima, dok se preuzima bar još jedan: mali meni ispod
/// dugmeta sa Stop i Download Later. Inače ⏸ odmah stopira (row.rs).
pub fn show_stop_menu(button: &gtk::Button, torrent_id: i32) {
    if let Ok(mut menu_open) = CONTEXT_MENU_OPEN.lock() {
        *menu_open = true;
    }
    crate::css::styles::hide_all_tooltips();

    let popover = gtk::Popover::new();
    popover.add_css_class("check-menu");
    popover.add_css_class("stop-menu");
    let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
    popover.set_child(Some(&content));

    let stop = icon_row("media-playback-pause-symbolic", "Stop");
    let later = icon_row("torrenter-later-symbolic", "Download Later");
    later.set_tooltip_text(Some("Starts by itself when another download finishes"));
    let popover_stop = popover.clone();
    stop.connect_clicked(move |_| {
        popover_stop.popdown();
        super::row::run_start_stop(torrent_id, false, false);
    });
    let popover_later = popover.clone();
    later.connect_clicked(move |_| {
        popover_later.popdown();
        super::row::download_later(torrent_id);
    });
    content.append(&stop);
    content.append(&later);

    popover.connect_closed(|popover| {
        if let Ok(mut menu_open) = CONTEXT_MENU_OPEN.lock() {
            *menu_open = false;
        }
        crate::css::styles::show_all_tooltips();
        // `unparent` tek posle "closed"; uz dete odlaze i handleri koji drže popover
        let popover = popover.clone();
        gtk::glib::idle_add_local_once(move || {
            popover.set_child(gtk::Widget::NONE);
            popover.unparent();
        });
    });
    popover.set_parent(button);
    popover.popup();
}

/// Red menija sa ikonicom levo (kao redovi menija Sort / Filter)
fn icon_row(icon: &str, label: &str) -> gtk::Button {
    let content = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    content.append(&gtk::Image::from_icon_name(icon));
    content.append(&gtk::Label::builder().label(label).xalign(0.0).hexpand(true).build());
    let button = gtk::Button::builder().child(&content).build();
    button.add_css_class("flat");
    button.add_css_class("check-row");
    button
}
