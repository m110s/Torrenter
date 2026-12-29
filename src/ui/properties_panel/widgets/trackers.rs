// NOVA FUNKCIJA: Auto-announce posle brisanja trackera
async fn auto_announce_after_removal(
    torrent_id: i32,
    transmission_url: &str
) -> anyhow::Result<()> {
    let transmission_url = transmission_url.to_string();

    // Na TOKIO_RUNTIME — čekanje (i pauza od 1 s) ne blokira GTK
    crate::run_on_tokio(async move {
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
    .await
    .unwrap_or_else(|| Err(anyhow::anyhow!("Tokio task failed")))
}

// NOVA FUNKCIJA: Remove tracker po ID-u (clean verzija)
async fn remove_tracker_by_id(
    torrent_id: i32,
    tracker_id: i32,
    transmission_url: &str
) -> anyhow::Result<()> {
    let transmission_url = transmission_url.to_string();

    crate::run_on_tokio(async move {
        let mut client = get_transmission_client(&transmission_url)?;

        // Direktno ukloni tracker po ID-u
        client.remove_tracker(torrent_id, tracker_id).await?;

        // Update session ID
        if let Some(session_id) = &client.session_id {
            update_client_session_id(&transmission_url, session_id.clone());
        }

        Ok(())
    })
    .await
    .unwrap_or_else(|| Err(anyhow::anyhow!("Tokio task failed")))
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
    // Weak: dugme preko svog handlera drži listu, lista checkbox-ove, a oni ovaj manager
    remove_button: gtk::glib::WeakRef<gtk::Button>,
}

/// Trackeri na dnu Peers taba: lista i dugmad su uvek vidljivi
pub fn create_trackers_group_with_refs(torrent: &TorrentInfo, transmission_url: &str) -> (libadwaita::PreferencesGroup, TrackersWidgets) {
    let (group, tracker_rows, tracker_list_container, summary, add_button, remove_button, selected_tracker_index) = create_trackers_group_internal(torrent, transmission_url);

    let widgets = TrackersWidgets {
        tracker_summary: summary,
        tracker_rows,
        tracker_list_container,
        add_button,
        remove_button,
        selected_tracker_index,
    };

    (group, widgets)
}

/// Naslov i opis reda trackera (pri pravljenju i pri osvežavanju)
pub fn tracker_texts(tracker: &serde_json::Value) -> (String, String) {
    let number = |key: &str| tracker.get(key).and_then(|v| v.as_i64());
    let announce = tracker.get("announce").and_then(|a| a.as_str()).unwrap_or("Unknown");
    let working = tracker.get("lastAnnounceSucceeded").and_then(|s| s.as_bool()).unwrap_or(false);
    let last_announce = match number("lastAnnounceTime") {
        Some(time) if time > 0 => format_time_ago(time),
        _ => "Not announced yet".to_string(),
    };
    // Transmission šalje -1 dok tracker ne javi broj
    let count = |key: &str| number(key).filter(|&n| n >= 0).map_or("–".to_string(), |n| n.to_string());
    (
        format!("{} {}", if working { "✅" } else { "❌" }, extract_tracker_domain(announce)),
        format!(
            "{} • Seeders: {} • Leechers: {}",
            last_announce,
            count("seederCount"),
            count("leecherCount")
        ),
    )
}

/// Do ovoliko trackera lista je visoka koliko treba; duža skroluje
const TRACKER_ROWS_VISIBLE: i32 = 5;

/// Visina liste prema broju trackera. Duža lista je visoka tačno TRACKER_ROWS_VISIBLE redova
/// (mereno, zavisi od fonta), pa se završava na liniji između redova.
fn fit_tracker_list(list: &gtk::ListBox) {
    let Some(scrolled) = list
        .ancestor(gtk::ScrolledWindow::static_type())
        .and_downcast::<gtk::ScrolledWindow>()
    else {
        return;
    };
    // Bez trackera nema ni prazne kartice; "No trackers" piše u zaglavlju
    if let Some(card) = scrolled.parent() {
        card.set_visible(list.row_at_index(0).is_some());
    }
    if list.row_at_index(TRACKER_ROWS_VISIBLE).is_none() {
        scrolled.set_vscrollbar_policy(gtk::PolicyType::Never);
        scrolled.set_min_content_height(-1);
        scrolled.set_max_content_height(-1);
    } else {
        let height = (0..TRACKER_ROWS_VISIBLE)
            .filter_map(|i| list.row_at_index(i))
            .map(|row| row.measure(gtk::Orientation::Vertical, -1).1)
            .sum();
        scrolled.set_vscrollbar_policy(gtk::PolicyType::Automatic);
        // Redosled: GTK traži da min nikad ne pređe max
        scrolled.set_min_content_height(-1);
        scrolled.set_max_content_height(height);
        scrolled.set_min_content_height(height);
    }
}

fn tracker_count(torrent: &TorrentInfo) -> usize {
    torrent.tracker_stats.as_ref().or(torrent.trackers.as_ref()).map_or(0, |t| t.len())
}

/// Klasa na labeli u zaglavlju dok traje uklanjanje trackera
const REMOVING_CLASS: &str = "removing";

/// "Removing 1 of 3" u zaglavlju; `None` = kraj uklanjanja
fn show_removal_progress(label: &gtk::Label, progress: Option<(usize, usize)>) {
    if let Some((current, total)) = progress {
        label.add_css_class(REMOVING_CLASS);
        label.set_label(&format!("Removing {} of {}", current, total));
    } else {
        label.remove_css_class(REMOVING_CLASS);
    }
}

pub fn is_removing_trackers(label: &gtk::Label) -> bool {
    label.has_css_class(REMOVING_CLASS)
}

/// "1 of 2 working" u zaglavlju grupe
pub fn set_tracker_summary(label: &gtk::Label, torrent: &TorrentInfo) {
    let text = match (&torrent.tracker_stats, &torrent.trackers) {
        (Some(stats), _) if stats.is_empty() => "No trackers".to_string(),
        (Some(stats), _) => {
            let working = stats
                .iter()
                .filter(|t| t.get("lastAnnounceSucceeded").and_then(|s| s.as_bool()).unwrap_or(false))
                .count();
            format!("{} of {} working", working, stats.len())
        }
        (None, Some(trackers)) => format!("{} total", trackers.len()),
        (None, None) => "No trackers".to_string(),
    };
    label.set_label(&text);
}

fn create_trackers_group_internal(torrent: &TorrentInfo, transmission_url: &str) -> (libadwaita::PreferencesGroup, Vec<libadwaita::ActionRow>, gtk::ListBox, gtk::Label, gtk::Button, gtk::Button, Rc<RefCell<Option<usize>>>) {
    let summary = gtk::Label::new(None);
    summary.add_css_class("dim-label");
    set_tracker_summary(&summary, torrent);

    // Add / Remove su ikonice u zaglavlju, pored ⟳
    let header_button = |icon: &str, color_class: &str, tooltip: &str| {
        let button = gtk::Button::builder()
            .icon_name(icon)
            .valign(gtk::Align::Center)
            .tooltip_text(tooltip)
            .build();
        button.add_css_class("flat");
        button.add_css_class("circular");
        button.add_css_class(color_class);
        button
    };
    let update_button = header_button("view-refresh-symbolic", "action-button", "Force announce to all trackers");
    let add_button = header_button("list-add-symbolic", "action-button", "Add tracker");
    let remove_button = header_button("user-trash-symbolic", "delete-button", "Remove selected trackers");
    remove_button.set_sensitive(false); // dok nijedan tracker nije označen

    let torrent_id = torrent.id;
    let transmission_url_update = transmission_url.to_string();
    update_button.connect_clicked(move |_button| {
        let transmission_url = transmission_url_update.clone();
        crate::TOKIO_RUNTIME.spawn(async move {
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


    // Create tracker list sa widget reference čuvanjem
    let mut tracker_rows = Vec::new();
    let tracker_list_container = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .build();
    tracker_list_container.add_css_class("inline-row-list");
    tracker_list_container.add_css_class("tracker-list");

    let selected_tracker_index: Rc<RefCell<Option<usize>>> = Rc::new(RefCell::new(None));

    // AŽURIRANO: CheckboxManager sa tracker ID tracking
    let checkbox_manager = CheckboxManager {
        state: Rc::new(RefCell::new(HashMap::new())),
        remove_button: remove_button.downgrade(),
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
        .propagate_natural_height(true)
        .build();
    scrolled_window.set_child(Some(&tracker_list_container));

    let list_box = gtk::Box::new(gtk::Orientation::Vertical, 0);
    list_box.append(&scrolled_window);
    list_box.add_css_class("card");
    fit_tracker_list(&tracker_list_container);
    // Prava visina reda se zna tek kad je lista u prozoru (CSS, font)
    tracker_list_container.connect_realize(fit_tracker_list);

    let header = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    header.append(&summary);
    header.append(&update_button);
    header.append(&add_button);
    header.append(&remove_button);
    let trackers_group = libadwaita::PreferencesGroup::builder()
        .title("Trackers")
        .header_suffix(&header)
        .build();
    trackers_group.add(&list_box);

    // === BUTTON CALLBACKS SA DIREKTNIM REFRESH-OM ===

    // Add Tracker Dialog - SA DIREKTNIM REFRESH-OM
    let add_button_clone = add_button.clone();
    let torrent_id_add = torrent.id;
    let transmission_url_add = transmission_url.to_string();
    let tracker_list_container_add = tracker_list_container.clone();
    let summary_add = summary.downgrade();
    let checkbox_manager_add = checkbox_manager.clone();

    add_button.connect_clicked(move |button| {
        let Some(summary) = summary_add.upgrade() else { return };
        if let Some(window) = button.root().and_downcast::<gtk::Window>() {
            show_add_tracker_dialog(&window, torrent_id_add, &transmission_url_add, tracker_list_container_add.clone(), summary, checkbox_manager_add.clone());
        }
    });

    // AŽURIRANO: Remove Tracker - ISTO KAO ORIGINALNA BULK LOGIKA ALI SA REFRESH-OM KAO ADD TRACKER
    let checkbox_manager_clone = checkbox_manager.clone();
    let torrent_id_clone = torrent.id;
    let transmission_url_clone = transmission_url.to_string();
    let tracker_list_container_clone = tracker_list_container.clone();
    let summary_clone = summary.downgrade();

    remove_button.connect_clicked(move |button| {
        let Some(summary) = summary_clone.upgrade() else { return };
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
            button.set_sensitive(false);
            show_removal_progress(&summary, Some((1, total_count)));

            let transmission_url = transmission_url_clone.clone();
            let tracker_list_container = tracker_list_container_clone.clone();
            let checkbox_manager = checkbox_manager_clone.clone();
            let remove_button_progress = button.clone();

            gtk::glib::spawn_future_local(async move {
                // ID-BASED SEKVENCIJALNO BRISANJE
                for (i, (tracker_id, _announce_url)) in selected_tracker_ids.iter().enumerate() {
                    // Ažuriraj progress indikator - SAMO BROJEVI
                    show_removal_progress(&summary, Some((i + 1, total_count)));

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
                        let summary_continuation = summary.clone();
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
                                    summary_continuation,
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

                    show_removal_progress(&summary, None);
                    refresh_tracker_list_async(torrent_id_clone, transmission_url, tracker_list_container, summary, checkbox_manager).await;

                    // Ništa više nije označeno
                    remove_button_progress.set_sensitive(false);
                }
            });
        }
    });

    (trackers_group, tracker_rows, tracker_list_container, summary, add_button_clone, remove_button, selected_tracker_index)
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
        let (title, subtitle) = tracker_texts(tracker);
        let tracker_row = libadwaita::ActionRow::builder()
            .title(title)
            .subtitle(subtitle)
            // Uvek isti broj linija: lista se završava na granici reda
            .title_lines(1)
            .subtitle_lines(1)
            .build();

        let tracker_icon = gtk::Image::from_icon_name("network-server-symbolic");
        tracker_icon.add_css_class("status-icon");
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
            .title(extract_tracker_domain(announce))
            .subtitle(format!("URL: {}", announce))
            // Uvek isti broj linija: lista se završava na granici reda
            .title_lines(1)
            .subtitle_lines(1)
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
    // Ista kolona kao checkbox-ovi u Files i kraj linije napretka (progress_row.rs)
    checkbox.set_margin_end(2);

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
    if let Some(button) = checkbox_manager.remove_button.upgrade() {
        button.set_sensitive(has_selection);
    }
}

// NOVA FUNKCIJA: Async verzija refresh tracker liste za spawn_future_local
async fn refresh_tracker_list_async(
    torrent_id: i32,
    transmission_url: String,
    tracker_list_container: gtk::ListBox,
    summary: gtk::Label,
    checkbox_manager: CheckboxManager
) {
    // Dobij nove tracker podatke na TOKIO_RUNTIME (ne blokira GTK)
    let transmission_url_clone = transmission_url.clone();
    let result: anyhow::Result<crate::transmission::TorrentInfo> = crate::run_on_tokio(async move {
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
    .await
    .unwrap_or_else(|| Err(anyhow::anyhow!("Tokio task failed")));

    if let Ok(updated_torrent) = result {
        // Očisti postojeću listu
        while let Some(child) = tracker_list_container.first_child() {
            tracker_list_container.remove(&child);
        }

        // ISPRAVKA: Očisti checkbox state pre kreiranja novih checkbox-a
        checkbox_manager.state.borrow_mut().clear();
        if let Some(button) = checkbox_manager.remove_button.upgrade() {
            button.set_sensitive(false);
        }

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

        let tracker_count = tracker_count(&updated_torrent);
        fit_tracker_list(&tracker_list_container);
        set_tracker_summary(&summary, &updated_torrent);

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
    summary: gtk::Label,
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
                let summary = summary.clone();
                let checkbox_manager = checkbox_manager.clone();

                gtk::glib::spawn_future_local(async move {
                    let transmission_url_for_refresh = transmission_url.clone();

                    // Add tracker na TOKIO_RUNTIME (ne blokira GTK)
                    let result: anyhow::Result<()> = crate::run_on_tokio(async move {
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
                    .await
                    .unwrap_or_else(|| Err(anyhow::anyhow!("Tokio task failed")));

                    // DIREKTAN REFRESH TRACKER LISTE na glavnom thread-u
                    if result.is_ok() {
                        refresh_tracker_list_async(torrent_id, transmission_url_for_refresh, tracker_list_container, summary, checkbox_manager).await;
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
    summary: gtk::Label,
    checkbox_manager: CheckboxManager,
    remove_button_progress: gtk::Button,
) {
    // Nastavi brisanje od start_index
    for (i, (tracker_id, _announce_url)) in selected_tracker_ids.iter().enumerate().skip(start_index) {
        // Ažuriraj progress indikator - SAMO BROJEVI
        show_removal_progress(&summary, Some((i + 1, total_count)));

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
            let summary_next = summary.clone();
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
                        summary_next,
                        checkbox_manager_next,
                        remove_button_progress_next,
                    ).await;
                });
            });

            return; // Izađi i čekaj GTK timeout
        }
    }

    // Završni korak - refresh lista
    show_removal_progress(&summary, None);
    refresh_tracker_list_async(torrent_id_clone, transmission_url, tracker_list_container, summary, checkbox_manager).await;

    // Ništa više nije označeno
    remove_button_progress.set_sensitive(false);
}
