// NOVA FUNKCIJA: Auto-announce posle brisanja trackera
async fn auto_announce_after_removal(
    torrent_id: i32,
    transmission_url: &str
) -> anyhow::Result<()> {
    let transmission_url = transmission_url.to_string();

    std::thread::spawn(move || -> anyhow::Result<()> {
        let rt = tokio::runtime::Runtime::new()?;
        rt.block_on(async {
            let mut client = get_transmission_client(&transmission_url)?;

            // Kratka pauza da se Transmission "smiri"
            tokio::time::sleep(tokio::time::Duration::from_secs(1)).await;

            // Pozovi reannounce
            client.set_torrent_action(torrent_id, "torrent-reannounce").await?;

            // Update session ID
            if let Some(session_id) = &client.session_id {
                update_client_session_id(&transmission_url, session_id.clone());
            }

            Ok(())
        })
    }).join().map_err(|_| anyhow::anyhow!("Thread panicked"))?
}

// NOVA FUNKCIJA: Remove tracker po ID-u (clean verzija)
async fn remove_tracker_by_id(
    torrent_id: i32,
    tracker_id: i32,
    transmission_url: &str
) -> anyhow::Result<()> {
    let transmission_url = transmission_url.to_string();

    std::thread::spawn(move || -> anyhow::Result<()> {
        let rt = tokio::runtime::Runtime::new()?;
        rt.block_on(async {
            let mut client = get_transmission_client(&transmission_url)?;

            // Direktno ukloni tracker po ID-u
            client.remove_tracker(torrent_id, tracker_id).await?;

            // Update session ID
            if let Some(session_id) = &client.session_id {
                update_client_session_id(&transmission_url, session_id.clone());
            }

            Ok(())
        })
    }).join().map_err(|_| anyhow::anyhow!("Thread panicked"))?
}// DIREKTAN REFRESH TRACKER LISTE - ID-BASED REMOVAL - ISPRAVKA BULK REMOVAL
use gtk::prelude::*;
use libadwaita::prelude::*;
use std::rc::Rc;
use std::cell::RefCell;
use std::collections::HashMap;

use crate::transmission::TorrentInfo;
use crate::{get_transmission_client, update_client_session_id};

use super::structs::TrackersWidgets;
use crate::ui::dialogs::torrent_properties::helpers::{format_time_ago, extract_tracker_domain};

// AŽURIRANO: Struktura koja drži tracker ID umesto indeksa
#[derive(Clone)]
pub(crate) struct CheckboxManager {
    state: Rc<RefCell<HashMap<i32, (bool, String)>>>, // tracker_id -> (selected, announce_url)
    remove_button: gtk::Button,
}

pub fn create_trackers_page_with_refs(torrent: &TorrentInfo, transmission_url: &str) -> (libadwaita::PreferencesPage, TrackersWidgets) {
    let (page, tracker_rows, tracker_list_container, scroll_row, add_button, remove_button, selected_tracker_index) = create_trackers_page_internal(torrent, transmission_url);

    let widgets = TrackersWidgets {
        tracker_list_title_row: scroll_row,
        tracker_rows,
        tracker_list_container,
        add_button,
        remove_button,
        selected_tracker_index,
    };

    (page, widgets)
}

fn create_trackers_page_internal(torrent: &TorrentInfo, transmission_url: &str) -> (libadwaita::PreferencesPage, Vec<libadwaita::ActionRow>, gtk::ListBox, libadwaita::ActionRow, gtk::Button, gtk::Button, Rc<RefCell<Option<usize>>>) {
    let page = libadwaita::PreferencesPage::new();
    page.set_title("Trackers");
    page.set_icon_name(Some("network-server-symbolic"));
    page.add_css_class("accent-tab");

    // Tracker Actions Group
    let actions_group = libadwaita::PreferencesGroup::new();
    actions_group.set_title("Tracker Actions");

    // Update tracker button
    let update_row = libadwaita::ActionRow::builder()
        .title("Update Tracker")
        .subtitle("Force announce to all trackers")
        .build();

    let update_button = gtk::Button::builder()
        .icon_name("view-refresh-symbolic")
        .valign(gtk::Align::Center)
        .tooltip_text("Update")
        .build();

    update_button.add_css_class("flat");
    update_button.add_css_class("circular");
    update_button.add_css_class("action-button");

    let torrent_id = torrent.id;
    let transmission_url_update = transmission_url.to_string();
    update_button.connect_clicked(move |_button| {
        let transmission_url = transmission_url_update.clone();
        std::thread::spawn(move || {
            let rt = tokio::runtime::Runtime::new().unwrap();
            rt.block_on(async {
                match get_transmission_client(&transmission_url) {
                    Ok(mut client) => {
                        if let Err(e) = client.set_torrent_action(torrent_id, "torrent-reannounce").await {
                            eprintln!("Failed to reannounce torrent: {}", e);
                        } else {
                            println!("✅ Successfully updated trackers for torrent {}", torrent_id);
                        }
                        if let Some(session_id) = &client.session_id {
                            update_client_session_id(&transmission_url, session_id.clone());
                        }
                    }
                    Err(e) => eprintln!("Failed to update trackers: {}", e),
                }
            });
        });
    });

    update_row.add_suffix(&update_button);
    actions_group.add(&update_row);
    page.add(&actions_group);

    // Tracker List Group
    let trackers_group = libadwaita::PreferencesGroup::new();
    trackers_group.set_title("Tracker List");
    trackers_group.set_description(Some("Announce URLs for this torrent"));

    // Create tracker list sa widget reference čuvanjem
    let mut tracker_rows = Vec::new();
    let tracker_list_container = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .build();
    tracker_list_container.add_css_class("boxed-list");

    let selected_tracker_index: Rc<RefCell<Option<usize>>> = Rc::new(RefCell::new(None));

    // === BUTTON CONTAINER (kreiran RANIJE da imamo remove_button reference) ===
    let button_container = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    button_container.set_margin_start(12);
    button_container.set_margin_end(12);
    button_container.set_margin_top(8);
    button_container.set_margin_bottom(8);

    // 🟢 Add Tracker (levo)
    let add_button = gtk::Button::builder()
        .label("Add Tracker")
        .width_request(150)
        .height_request(40)
        .build();
    add_button.add_css_class("suggested-action");

    // Spacer za right alignment
    let spacer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    spacer.set_hexpand(true);

    // 🔴 Remove Tracker (desno)
    let remove_button = gtk::Button::builder()
        .label("Remove Tracker")
        .width_request(150)
        .height_request(40)
        .sensitive(false)  // Initially disabled
        .build();
    remove_button.add_css_class("destructive-action");

    button_container.append(&add_button);
    button_container.append(&spacer);
    button_container.append(&remove_button);

    // AŽURIRANO: CheckboxManager sa tracker ID tracking
    let checkbox_manager = CheckboxManager {
        state: Rc::new(RefCell::new(HashMap::new())),
        remove_button: remove_button.clone(),
    };

    // Create tracker list sa checkbox-ima
    if let Some(tracker_stats) = &torrent.tracker_stats {
        if !tracker_stats.is_empty() {
            create_real_tracker_list_with_checkboxes(&tracker_list_container, tracker_stats, &mut tracker_rows, torrent.id, transmission_url, checkbox_manager.clone());
        }
    } else if let Some(trackers) = &torrent.trackers {
        if !trackers.is_empty() {
            create_basic_tracker_list_with_checkboxes(&tracker_list_container, trackers, &mut tracker_rows, torrent.id, transmission_url, checkbox_manager.clone());
        }
    }

    // Kreiraj scroll container za tracker listu
    let scrolled_window = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vscrollbar_policy(gtk::PolicyType::Automatic)
        .min_content_height(400)
        .max_content_height(600)
        .build();

    scrolled_window.add_css_class("card");
    scrolled_window.add_css_class("scrolled-list");
    scrolled_window.set_child(Some(&tracker_list_container));

    let tracker_count = if let Some(tracker_stats) = &torrent.tracker_stats {
        tracker_stats.len()
    } else if let Some(trackers) = &torrent.trackers {
        trackers.len()
    } else {
        0
    };

    // Kreiraj wrapper row za scroll container
    let scroll_row = libadwaita::ActionRow::builder()
        .title(&format!("Tracker List ({} total)", tracker_count))
        .subtitle("Real-time tracker status - auto-refreshing every 3 seconds")
        .build();

    // Kreiraj glavni container
    let main_container = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(12)
        .build();

    main_container.append(&crate::ui::inline_row_list(&scroll_row));
    main_container.append(&scrolled_window);
    main_container.append(&button_container);

    trackers_group.add(&main_container);
    page.add(&trackers_group);

    // === BUTTON CALLBACKS SA DIREKTNIM REFRESH-OM ===

    // Add Tracker Dialog - SA DIREKTNIM REFRESH-OM
    let add_button_clone = add_button.clone();
    let torrent_id_add = torrent.id;
    let transmission_url_add = transmission_url.to_string();
    let tracker_list_container_add = tracker_list_container.clone();
    let scroll_row_add = scroll_row.clone();
    let checkbox_manager_add = checkbox_manager.clone();

    add_button.connect_clicked(move |button| {
        if let Some(window) = button.root().and_downcast::<gtk::Window>() {
            show_add_tracker_dialog(&window, torrent_id_add, &transmission_url_add, tracker_list_container_add.clone(), scroll_row_add.clone(), checkbox_manager_add.clone());
        }
    });

    // AŽURIRANO: Remove Tracker - ISTO KAO ORIGINALNA BULK LOGIKA ALI SA REFRESH-OM KAO ADD TRACKER
    let checkbox_manager_clone = checkbox_manager.clone();
    let torrent_id_clone = torrent.id;
    let transmission_url_clone = transmission_url.to_string();
    let tracker_list_container_clone = tracker_list_container.clone();
    let scroll_row_clone = scroll_row.clone();
    let remove_button_ref = remove_button.clone();

    remove_button.connect_clicked(move |_| {
        let selected_tracker_ids: Vec<(i32, String)> = {
            let state = checkbox_manager_clone.state.borrow();
            let tracker_ids: Vec<(i32, String)> = state.iter()
                .filter_map(|(&tracker_id, &(selected, ref announce_url))| {
                    if selected {
                        Some((tracker_id, announce_url.clone()))
                    } else {
                        None
                    }
                })
                .collect();
            tracker_ids
        };

        if !selected_tracker_ids.is_empty() {
            let total_count = selected_tracker_ids.len();

            // Disabled dugme tokom operacije
            remove_button_ref.set_sensitive(false);
            remove_button_ref.set_label(&format!("Removing 1/{}", total_count));

            let transmission_url = transmission_url_clone.clone();
            let tracker_list_container = tracker_list_container_clone.clone();
            let scroll_row = scroll_row_clone.clone();
            let checkbox_manager = checkbox_manager_clone.clone();
            let remove_button_progress = remove_button_ref.clone();

            gtk::glib::spawn_future_local(async move {
                // ID-BASED SEKVENCIJALNO BRISANJE
                for (i, (tracker_id, _announce_url)) in selected_tracker_ids.iter().enumerate() {
                    // Ažuriraj progress indikator - SAMO BROJEVI
                    let progress_text = format!("Removing {}/{}", i + 1, total_count);
                    remove_button_progress.set_label(&progress_text);

                    // ID-based brisanje sa error handling
                    match remove_tracker_by_id(torrent_id_clone, *tracker_id, &transmission_url).await {
                        Ok(_) => {
                            println!("✅ Successfully removed tracker ID {}", tracker_id);
                        }
                        Err(e) => {
                            eprintln!("❌ Failed to remove tracker ID {}: {}", tracker_id, e);
                        }
                    }

                    // Kratka pauza između brisanja sa GTK timeout
                    if i < selected_tracker_ids.len() - 1 {
                        let remaining_trackers = selected_tracker_ids.clone();
                        let start_index = i + 1;
                        let transmission_url_continuation = transmission_url.clone();
                        let tracker_list_container_continuation = tracker_list_container.clone();
                        let scroll_row_continuation = scroll_row.clone();
                        let checkbox_manager_continuation = checkbox_manager.clone();
                        let remove_button_progress_continuation = remove_button_progress.clone();

                        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(500), move || {
                            gtk::glib::spawn_future_local(async move {
                                continue_removal_from_index(
                                    start_index,
                                    remaining_trackers,
                                    total_count,
                                    torrent_id_clone,
                                    transmission_url_continuation,
                                    tracker_list_container_continuation,
                                    scroll_row_continuation,
                                    checkbox_manager_continuation,
                                    remove_button_progress_continuation,
                                ).await;
                            });
                        });

                        return; // Izađi iz petlje i nastavi asinhrono
                    }
                }

                // SAMO ZA SLUČAJ DA IMAMO JEDAN TRACKER - refresh ovde
                if selected_tracker_ids.len() == 1 {
                    // Auto-announce i za single tracker
                    match auto_announce_after_removal(torrent_id_clone, &transmission_url).await {
                        Ok(_) => println!("✅ Auto-announce completed after single removal"),
                        Err(e) => eprintln!("⚠️ Auto-announce failed after single removal: {}", e),
                    }

                    refresh_tracker_list_async(torrent_id_clone, transmission_url, tracker_list_container, scroll_row, checkbox_manager).await;

                    // Re-enable dugme posle završetka
                    remove_button_progress.set_sensitive(false);
                    remove_button_progress.set_label("Remove Tracker");
                }
            });
        }
    });

    (page, tracker_rows, tracker_list_container, scroll_row, add_button_clone, remove_button, selected_tracker_index)
}

// AŽURIRANA FUNKCIJA: Kreiraj tracker listu sa checkbox-ima (za tracker_stats)
pub fn create_real_tracker_list_with_checkboxes(
    container: &gtk::ListBox,
    tracker_stats: &[serde_json::Value],
    _tracker_rows: &mut Vec<libadwaita::ActionRow>,
    _torrent_id: i32,
    _transmission_url: &str,
    checkbox_manager: CheckboxManager
) {
    for tracker in tracker_stats.iter() {
        let announce = tracker.get("announce").and_then(|a| a.as_str()).unwrap_or("Unknown");
        let tracker_id = tracker.get("id").and_then(|id| id.as_i64()).unwrap_or(-1) as i32;
        let last_announce_succeeded = tracker.get("lastAnnounceSucceeded").and_then(|s| s.as_bool()).unwrap_or(false);
        let last_announce_time = tracker.get("lastAnnounceTime").and_then(|t| t.as_i64()).unwrap_or(0);
        let seeder_count = tracker.get("seederCount").and_then(|s| s.as_i64()).unwrap_or(0);
        let leecher_count = tracker.get("leecherCount").and_then(|l| l.as_i64()).unwrap_or(0);

        let (status_emoji, status_text) = if last_announce_succeeded {
            ("✅", "Working")
        } else {
            ("❌", "Failed")
        };

        let last_announce_text = if last_announce_time > 0 {
            format_time_ago(last_announce_time)
        } else {
            "Never".to_string()
        };

        let tracker_row = libadwaita::ActionRow::builder()
            .title(&format!("{} {}", status_emoji, extract_tracker_domain(announce)))
            .subtitle(&format!(
                "Last announce: {} • {} • Seeders: {} • Leechers: {}",
                last_announce_text,
                status_text,
                seeder_count,
                leecher_count
            ))
            .build();

        let tracker_icon = if last_announce_succeeded {
            let icon = gtk::Image::from_icon_name("network-server-symbolic");
            icon.add_css_class("status-icon");
            icon
        } else {
            let icon = gtk::Image::from_icon_name("network-server-symbolic");
            icon.set_opacity(0.4);
            icon
        };
        tracker_icon.set_pixel_size(20);
        tracker_row.add_prefix(&tracker_icon);

        // Dodaj checkbox sa tracker_id
        let checkbox = create_tracker_checkbox_by_id(tracker_id, announce.to_string(), checkbox_manager.clone());
        tracker_row.add_suffix(&checkbox);

        container.append(&tracker_row);
    }
}

// AŽURIRANA FUNKCIJA: Kreiraj tracker listu sa checkbox-ima (za basic trackers)
pub fn create_basic_tracker_list_with_checkboxes(
    container: &gtk::ListBox,
    trackers: &[serde_json::Value],
    _tracker_rows: &mut Vec<libadwaita::ActionRow>,
    _torrent_id: i32,
    _transmission_url: &str,
    checkbox_manager: CheckboxManager
) {
    for (index, tracker) in trackers.iter().enumerate() {
        let announce = tracker.get("announce").and_then(|a| a.as_str()).unwrap_or("Unknown");
        // Za basic trackers koristimo index kao fallback ID
        let tracker_id = tracker.get("id").and_then(|id| id.as_i64()).unwrap_or(index as i64) as i32;

        let tracker_row = libadwaita::ActionRow::builder()
            .title(&extract_tracker_domain(announce))
            .subtitle(&format!("URL: {}", announce))
            .build();

        let tracker_icon = gtk::Image::from_icon_name("network-server-symbolic");
        tracker_icon.set_pixel_size(20);
        tracker_icon.add_css_class("status-icon");
        tracker_row.add_prefix(&tracker_icon);

        // Dodaj checkbox sa tracker_id
        let checkbox = create_tracker_checkbox_by_id(tracker_id, announce.to_string(), checkbox_manager.clone());
        tracker_row.add_suffix(&checkbox);

        container.append(&tracker_row);
    }
}

// AŽURIRANO: Kreiraj checkbox za tracker sa ID tracking
fn create_tracker_checkbox_by_id(tracker_id: i32, announce_url: String, checkbox_manager: CheckboxManager) -> gtk::CheckButton {
    let checkbox = gtk::CheckButton::new();
    checkbox.set_valign(gtk::Align::Center);
    checkbox.set_margin_end(8);

    // Tooltip
    checkbox.set_tooltip_text(Some("Select for removal"));

    // Connect toggle event sa tracker ID tracking
    checkbox.connect_toggled(move |cb| {
        let checked = cb.is_active();
        checkbox_manager.state.borrow_mut().insert(tracker_id, (checked, announce_url.clone()));

        // Ažuriraj Remove dugme sensitivity
        update_remove_button_sensitivity(&checkbox_manager);
    });

    checkbox
}

// Ažuriraj Remove dugme sensitivity na osnovu checkbox stanja
fn update_remove_button_sensitivity(checkbox_manager: &CheckboxManager) {
    let has_selection = {
        let state = checkbox_manager.state.borrow();
        state.values().any(|&(selected, _)| selected)
    };

    // Aktiviraj/deaktiviraj remove button
    checkbox_manager.remove_button.set_sensitive(has_selection);
}

// NOVA FUNKCIJA: Async verzija refresh tracker liste za spawn_future_local
async fn refresh_tracker_list_async(
    torrent_id: i32,
    transmission_url: String,
    tracker_list_container: gtk::ListBox,
    scroll_row: libadwaita::ActionRow,
    checkbox_manager: CheckboxManager
) {
    // Dobij nove tracker podatke u background thread
    let transmission_url_clone = transmission_url.clone();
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

    if let Ok(updated_torrent) = result {
        // Očisti postojeću listu
        while let Some(child) = tracker_list_container.first_child() {
            tracker_list_container.remove(&child);
        }

        // ISPRAVKA: Očisti checkbox state pre kreiranja novih checkbox-a
        checkbox_manager.state.borrow_mut().clear();
        checkbox_manager.remove_button.set_sensitive(false);

        // Dodaj nove trackere sa ORIGINALNIM checkbox_manager
        if let Some(tracker_stats) = &updated_torrent.tracker_stats {
            if !tracker_stats.is_empty() {
                let mut dummy_rows = Vec::new();
                create_real_tracker_list_with_checkboxes(
                    &tracker_list_container,
                    tracker_stats,
                    &mut dummy_rows,
                    torrent_id,
                    &transmission_url,
                    checkbox_manager.clone()
                );
            }
        } else if let Some(trackers) = &updated_torrent.trackers {
            if !trackers.is_empty() {
                let mut dummy_rows = Vec::new();
                create_basic_tracker_list_with_checkboxes(
                    &tracker_list_container,
                    trackers,
                    &mut dummy_rows,
                    torrent_id,
                    &transmission_url,
                    checkbox_manager.clone()
                );
            }
        }

        // Ažuriraj title
        let tracker_count = if let Some(tracker_stats) = &updated_torrent.tracker_stats {
            tracker_stats.len()
        } else if let Some(trackers) = &updated_torrent.trackers {
            trackers.len()
        } else {
            0
        };

        scroll_row.set_title(&format!("Tracker List ({} total)", tracker_count));

        println!("✅ Tracker list refreshed with {} trackers", tracker_count);
    } else {
        eprintln!("❌ Failed to refresh tracker list");
    }
}

// Add tracker dialog SA spawn_future_local
fn show_add_tracker_dialog(
    window: &gtk::Window,
    torrent_id: i32,
    transmission_url: &str,
    tracker_list_container: gtk::ListBox,
    scroll_row: libadwaita::ActionRow,
    checkbox_manager: CheckboxManager
) {
    let dialog = libadwaita::AlertDialog::builder()
        .heading("Add Tracker")
        .build();

    let content_box = gtk::Box::new(gtk::Orientation::Vertical, 20);
    content_box.set_margin_top(32);
    content_box.set_margin_bottom(32);
    content_box.set_margin_start(32);
    content_box.set_margin_end(32);
    content_box.set_size_request(380, -1);

    let url_group = libadwaita::PreferencesGroup::new();
    url_group.set_title("Tracker URL");
    url_group.set_description(Some("Enter the announce URL for the new tracker"));

    let url_entry = libadwaita::EntryRow::builder()
        .title("Announce URL")
        .text("")
        .build();

    let url_icon = gtk::Image::from_icon_name("network-server-symbolic");
    url_entry.add_prefix(&url_icon);

    url_group.add(&url_entry);
    content_box.append(&url_group);

    dialog.set_extra_child(Some(&content_box));
    dialog.add_response("cancel", "Cancel");
    dialog.add_response("add", "Add");
    dialog.set_response_appearance("add", libadwaita::ResponseAppearance::Suggested);

    let transmission_url = transmission_url.to_string();
    dialog.connect_response(None, move |dialog, response| {
        if response == "add" {
            let url_text = url_entry.text();

            if !url_text.is_empty() {
                let transmission_url = transmission_url.clone();
                let announce_url = url_text.to_string();
                let tracker_list_container = tracker_list_container.clone();
                let scroll_row = scroll_row.clone();
                let checkbox_manager = checkbox_manager.clone();

                gtk::glib::spawn_future_local(async move {
                    let transmission_url_for_refresh = transmission_url.clone();

                    // Add tracker operation u background thread
                    let result = std::thread::spawn(move || -> anyhow::Result<()> {
                        let rt = tokio::runtime::Runtime::new()?;
                        rt.block_on(async {
                            match get_transmission_client(&transmission_url) {
                                Ok(mut client) => {
                                    match client.add_tracker(torrent_id, &announce_url).await {
                                        Ok(_) => {
                                            println!("✅ Successfully added tracker: {}", announce_url);

                                            if let Err(e) = client.set_torrent_action(torrent_id, "torrent-reannounce").await {
                                                eprintln!("Failed to auto-announce after adding tracker: {}", e);
                                            }
                                        }
                                        Err(e) => {
                                            eprintln!("❌ Failed to add tracker: {}", e);
                                        }
                                    }
                                    if let Some(session_id) = &client.session_id {
                                        update_client_session_id(&transmission_url, session_id.clone());
                                    }
                                }
                                Err(e) => return Err(anyhow::anyhow!("Failed to create transmission client: {}", e)),
                            }
                            Ok(())
                        })
                    }).join().unwrap_or_else(|_| Err(anyhow::anyhow!("Thread panicked")));

                    // DIREKTAN REFRESH TRACKER LISTE na glavnom thread-u
                    if result.is_ok() {
                        refresh_tracker_list_async(torrent_id, transmission_url_for_refresh, tracker_list_container, scroll_row, checkbox_manager).await;
                    }
                });
            }
        }
        dialog.close();
    });

    dialog.present(Some(window));
}

// HELPER FUNKCIJA: Nastavi brisanje od određenog indeksa (GTK-compatible)
async fn continue_removal_from_index(
    start_index: usize,
    selected_tracker_ids: Vec<(i32, String)>,
    total_count: usize,
    torrent_id_clone: i32,
    transmission_url: String,
    tracker_list_container: gtk::ListBox,
    scroll_row: libadwaita::ActionRow,
    checkbox_manager: CheckboxManager,
    remove_button_progress: gtk::Button,
) {
    // Nastavi brisanje od start_index
    for (i, (tracker_id, _announce_url)) in selected_tracker_ids.iter().enumerate().skip(start_index) {
        // Ažuriraj progress indikator - SAMO BROJEVI
        let progress_text = format!("Removing {}/{}", i + 1, total_count);
        remove_button_progress.set_label(&progress_text);

        // ID-based brisanje sa error handling
        match remove_tracker_by_id(torrent_id_clone, *tracker_id, &transmission_url).await {
            Ok(_) => {
                println!("✅ Successfully removed tracker ID {}", tracker_id);

                // Auto-announce posle brisanja
                match auto_announce_after_removal(torrent_id_clone, &transmission_url).await {
                    Ok(_) => println!("✅ Auto-announce completed after removal"),
                    Err(e) => eprintln!("⚠️ Auto-announce failed after removal: {}", e),
                }
            }
            Err(e) => {
                eprintln!("❌ Failed to remove tracker ID {}: {}", tracker_id, e);
            }
        }

        // Za poslednji element ili pauza sa GTK timeout-om
        if i < selected_tracker_ids.len() - 1 {
            // Rekurzivni poziv preko GTK timeout-a
            let remaining_trackers = selected_tracker_ids.clone();
            let next_index = i + 1;
            let transmission_url_next = transmission_url.clone();
            let tracker_list_container_next = tracker_list_container.clone();
            let scroll_row_next = scroll_row.clone();
            let checkbox_manager_next = checkbox_manager.clone();
            let remove_button_progress_next = remove_button_progress.clone();

            gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(500), move || {
                gtk::glib::spawn_future_local(async move {
                    continue_removal_from_index(
                        next_index,
                        remaining_trackers,
                        total_count,
                        torrent_id_clone,
                        transmission_url_next,
                        tracker_list_container_next,
                        scroll_row_next,
                        checkbox_manager_next,
                        remove_button_progress_next,
                    ).await;
                });
            });

            return; // Izađi i čekaj GTK timeout
        }
    }

    // Završni korak - refresh lista
    refresh_tracker_list_async(torrent_id_clone, transmission_url, tracker_list_container, scroll_row, checkbox_manager).await;

    // Re-enable dugme posle završetka
    remove_button_progress.set_sensitive(false);
    remove_button_progress.set_label("Remove Tracker");
}
