use gtk::prelude::*;
use libadwaita::prelude::*;
use std::collections::HashMap;

use crate::ui::dialogs::torrent_properties::helpers::{extract_filename, get_file_extension};
use crate::utils::format_size;

use super::bulk_controls::{count_checked_checkboxes, find_listbox_ancestor};
use super::file_operations::{perform_file_toggle, set_file_operation_in_progress};

// === FOLDER CHECKBOX HELPER FUNKCIJE ===

fn calculate_folder_checkbox_state(container: &gtk::ListBox, folder_path: &str) -> (bool, bool) {
    // (is_active, is_inconsistent)
    let mut checked_files = 0;
    let mut total_files = 0;

    let encoded_folder_path = folder_path.replace("&", "&amp;");

    let mut all_children = Vec::new();
    let mut child = container.first_child();

    while let Some(current_child) = child {
        all_children.push(current_child.clone());
        child = current_child.next_sibling();
    }

    let mut found_folder_index = None;

    // Prvo prolaz - pronađi index folder header-a
    for (index, current_child) in all_children.iter().enumerate() {
        if let Some(list_row) = current_child.downcast_ref::<gtk::ListBoxRow>() {
            if let Some(action_row) = list_row
                .child()
                .and_then(|c| c.downcast::<libadwaita::ActionRow>().ok())
            {
                let title = action_row.title();

                if title.starts_with("📁") {
                    let contains_original = title.contains(folder_path);
                    let contains_encoded = title.contains(&encoded_folder_path);

                    if contains_original || contains_encoded {
                        found_folder_index = Some(index);
                        break;
                    }
                }
            }
        }
    }

    if let Some(folder_index) = found_folder_index {
        // Drugi prolaz - analiziraj sve non-folder rows posle folder header-a
        for (index, current_child) in all_children.iter().enumerate() {
            if index <= folder_index {
                continue;
            }

            if let Some(list_row) = current_child.downcast_ref::<gtk::ListBoxRow>() {
                if let Some(action_row) = list_row
                    .child()
                    .and_then(|c| c.downcast::<libadwaita::ActionRow>().ok())
                {
                    let title = action_row.title();

                    if title.starts_with("📁") {
                        break;
                    }

                    if !title.starts_with("📁") && !title.is_empty() {
                        total_files += 1;

                        if let Some(checkbox) = find_checkbox_in_action_row(&action_row) {
                            if checkbox.is_active() {
                                checked_files += 1;
                            }
                        }
                    }
                }
            }
        }
    }

    if total_files == 0 {
        (false, false)
    } else if checked_files == 0 {
        (false, false)
    } else if checked_files == total_files {
        (true, false)
    } else {
        (false, true)
    }
}

fn find_checkbox_in_action_row(action_row: &libadwaita::ActionRow) -> Option<gtk::CheckButton> {
    let mut child = action_row.first_child();
    while let Some(current_child) = child {
        if let Some(checkbox) = current_child.downcast_ref::<gtk::CheckButton>() {
            return Some(checkbox.clone());
        } else {
            if let Some(found) = find_checkbox_recursive(&current_child) {
                return Some(found);
            }
        }
        child = current_child.next_sibling();
    }
    None
}

fn find_checkbox_recursive(widget: &gtk::Widget) -> Option<gtk::CheckButton> {
    if let Some(checkbox) = widget.downcast_ref::<gtk::CheckButton>() {
        return Some(checkbox.clone());
    }

    let mut child = widget.first_child();
    while let Some(current_child) = child {
        if let Some(found) = find_checkbox_recursive(&current_child) {
            return Some(found);
        }
        child = current_child.next_sibling();
    }
    None
}

fn trigger_folder_update_callback(container: gtk::ListBox, folder_path: String) {
    gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(200), move || {
        update_folder_checkbox_state(&container, &folder_path);
    });
}

// Funkcija za toggle svih fajlova u folderu
fn toggle_all_files_in_folder(
    container: &gtk::ListBox,
    folder_path: &str,
    target_state: bool,
    torrent_id: i32,
    transmission_url: &str,
) {
    let mut file_indices = Vec::new();
    let encoded_folder_path = folder_path.replace("&", "&amp;");

    let mut all_children = Vec::new();
    let mut child = container.first_child();

    while let Some(current_child) = child {
        all_children.push(current_child.clone());
        child = current_child.next_sibling();
    }

    let mut found_folder_index = None;

    // Pronađi folder index
    for (index, child) in all_children.iter().enumerate() {
        if let Some(list_row) = child.downcast_ref::<gtk::ListBoxRow>() {
            if let Some(action_row) = list_row
                .child()
                .and_then(|c| c.downcast::<libadwaita::ActionRow>().ok())
            {
                let title = action_row.title();

                if title.starts_with("📁") {
                    let contains_original = title.contains(folder_path);
                    let contains_encoded = title.contains(&encoded_folder_path);

                    if contains_original || contains_encoded {
                        found_folder_index = Some(index);
                        break;
                    }
                }
            }
        }
    }

    if let Some(folder_index) = found_folder_index {
        let mut global_file_index = 0;

        // Prvi prolaz - prebroj sve fajlove PRE našeg foldera
        for (index, child) in all_children.iter().enumerate() {
            if index < folder_index {
                if let Some(list_row) = child.downcast_ref::<gtk::ListBoxRow>() {
                    if let Some(action_row) = list_row
                        .child()
                        .and_then(|c| c.downcast::<libadwaita::ActionRow>().ok())
                    {
                        let title = action_row.title();

                        if !title.starts_with("📁") && !title.is_empty() {
                            global_file_index += 1;
                        }
                    }
                }
            }
        }

        // Drugi prolaz - kolektuj file indekse NAŠEG foldera
        for (index, child) in all_children.iter().enumerate() {
            if index <= folder_index {
                continue;
            }

            if let Some(list_row) = child.downcast_ref::<gtk::ListBoxRow>() {
                if let Some(action_row) = list_row
                    .child()
                    .and_then(|c| c.downcast::<libadwaita::ActionRow>().ok())
                {
                    let title = action_row.title();

                    if title.starts_with("📁") {
                        break;
                    } else if !title.is_empty() {
                        file_indices.push(global_file_index);
                        global_file_index += 1;
                    }
                }
            }
        }

        // Treći prolaz - ažuriraj UI checkbox-e
        for (index, child) in all_children.iter().enumerate() {
            if index <= folder_index {
                continue;
            }

            if let Some(list_row) = child.downcast_ref::<gtk::ListBoxRow>() {
                if let Some(action_row) = list_row
                    .child()
                    .and_then(|c| c.downcast::<libadwaita::ActionRow>().ok())
                {
                    let title = action_row.title();

                    if title.starts_with("📁") {
                        break;
                    } else if !title.is_empty() {
                        if let Some(checkbox) = find_checkbox_in_action_row(&action_row) {
                            checkbox.set_active(target_state);
                        }
                    }
                }
            }
        }
    }

    if file_indices.is_empty() {
        set_file_operation_in_progress(false);
        return;
    }

    let transmission_url = transmission_url.to_string();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async {
            match crate::get_transmission_client(&transmission_url) {
                Ok(mut client) => {
                    if let Err(e) = client
                        .set_files_wanted(torrent_id, file_indices, target_state)
                        .await
                    {
                        eprintln!("❌ Failed to toggle folder files: {}", e);
                    }
                    if let Some(session_id) = &client.session_id {
                        crate::update_client_session_id(&transmission_url, session_id.clone());
                    }
                }
                Err(e) => eprintln!("❌ Failed to get transmission client: {}", e),
            }

            set_file_operation_in_progress(false);
        });
    });
}

// Funkcija za ažuriranje folder checkbox stanja posle file promene
pub fn update_folder_checkbox_state(container: &gtk::ListBox, folder_path: &str) {
    let (is_active, is_inconsistent) = calculate_folder_checkbox_state(container, folder_path);

    let mut child = container.first_child();
    while let Some(current_child) = child {
        if let Some(list_row) = current_child.downcast_ref::<gtk::ListBoxRow>() {
            if let Some(action_row) = list_row
                .child()
                .and_then(|c| c.downcast::<libadwaita::ActionRow>().ok())
            {
                let title = action_row.title();

                if title.starts_with("📁") && title.contains(folder_path) {
                    if let Some(checkbox) = find_checkbox_in_action_row(&action_row) {
                        checkbox.set_inconsistent(is_inconsistent);
                        if !is_inconsistent {
                            checkbox.set_active(is_active);
                        }
                        break;
                    }
                }
            }
        }
        child = current_child.next_sibling();
    }
}

fn count_files_in_folder(container: &gtk::ListBox, folder_path: &str) -> usize {
    let mut count = 0;
    let mut in_target_folder = false;
    let mut child = container.first_child();

    while let Some(current_child) = child {
        if let Some(list_row) = current_child.downcast_ref::<gtk::ListBoxRow>() {
            if let Some(action_row) = list_row
                .child()
                .and_then(|c| c.downcast::<libadwaita::ActionRow>().ok())
            {
                let title = action_row.title();

                if title.starts_with("📁") && title.contains(folder_path) {
                    in_target_folder = true;
                } else if in_target_folder {
                    if title.starts_with("📁") {
                        break;
                    } else {
                        count += 1;
                    }
                }
            }
        }
        child = current_child.next_sibling();
    }

    count
}

// === STRUKTURE ZA FOLDER LOGIKU ===

#[derive(Debug, Clone)]
struct FolderInfo {
    path: String,
    file_indices: Vec<usize>,
    total_size: i64,
    completed_size: i64,
}

#[derive(Debug, Clone)]
struct FileInFolder {
    index: usize,
    folder_path: Option<String>,
    relative_path: String,
    indent_level: usize,
}

// === ENHANCED FILE LIST CREATION ===

pub fn create_real_file_list_with_references(
    container: &gtk::ListBox,
    files: &[serde_json::Value],
    file_rows: &mut Vec<libadwaita::ActionRow>,
    file_progress_bars: &mut Vec<gtk::ProgressBar>,
    file_checkboxes: &mut Vec<gtk::CheckButton>,
    torrent_id: i32,
    transmission_url: &str,
) {
    let transmission_url = transmission_url.to_string();

    // Analiziraj folder strukturu
    let (folder_map, file_structure) = analyze_file_structure(files);

    // Kreiraj hijerarhijski prikaz
    create_hierarchical_file_list(
        container,
        &folder_map,
        &file_structure,
        files,
        file_rows,
        file_progress_bars,
        file_checkboxes,
        torrent_id,
        &transmission_url,
    );
}

// === ANALIZA FOLDER STRUKTURE ===

fn analyze_file_structure(
    files: &[serde_json::Value],
) -> (HashMap<String, FolderInfo>, Vec<FileInFolder>) {
    let mut folder_map = HashMap::new();
    let mut file_structure = Vec::new();

    for (index, file) in files.iter().enumerate() {
        let name = file
            .get("name")
            .and_then(|n| n.as_str())
            .unwrap_or("Unknown");
        let length = file.get("length").and_then(|l| l.as_i64()).unwrap_or(0);
        let bytes_completed = file
            .get("bytesCompleted")
            .and_then(|b| b.as_i64())
            .unwrap_or(0);

        let path = std::path::Path::new(name);

        if let Some(parent) = path.parent() {
            let parent_str = parent.to_string_lossy().to_string();

            if !parent_str.is_empty() && parent_str != "." {
                // File u folderu
                let folder_entry = folder_map.entry(parent_str.clone()).or_insert(FolderInfo {
                    path: parent_str.clone(),
                    file_indices: Vec::new(),
                    total_size: 0,
                    completed_size: 0,
                });

                folder_entry.file_indices.push(index);
                folder_entry.total_size += length;
                folder_entry.completed_size += bytes_completed;

                file_structure.push(FileInFolder {
                    index,
                    folder_path: Some(parent_str.clone()),
                    relative_path: path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_string(),
                    indent_level: count_path_depth(&parent_str),
                });
            } else {
                // Root file
                file_structure.push(FileInFolder {
                    index,
                    folder_path: None,
                    relative_path: name.to_string(),
                    indent_level: 0,
                });
            }
        } else {
            // Root file
            file_structure.push(FileInFolder {
                index,
                folder_path: None,
                relative_path: name.to_string(),
                indent_level: 0,
            });
        }
    }

    (folder_map, file_structure)
}

fn count_path_depth(path: &str) -> usize {
    path.matches('/').count() + 1
}

// === HIJERARHIJSKI PRIKAZ ===

fn create_hierarchical_file_list(
    container: &gtk::ListBox,
    folder_map: &HashMap<String, FolderInfo>,
    file_structure: &[FileInFolder],
    files: &[serde_json::Value],
    file_rows: &mut Vec<libadwaita::ActionRow>,
    file_progress_bars: &mut Vec<gtk::ProgressBar>,
    file_checkboxes: &mut Vec<gtk::CheckButton>,
    torrent_id: i32,
    transmission_url: &str,
) {
    let mut created_folders = std::collections::HashSet::new();
    let mut _folder_rows_map: HashMap<String, (libadwaita::ActionRow, gtk::CheckButton)> =
        HashMap::new();

    for file_info in file_structure {
        // Ako je file u folderu, kreiraj folder header ako već nije kreiran
        if let Some(folder_path) = &file_info.folder_path {
            if !created_folders.contains(folder_path) {
                if let Some(folder_info) = folder_map.get(folder_path) {
                    let (folder_row, folder_checkbox) = create_folder_header_row(
                        folder_info,
                        container,
                        torrent_id,
                        transmission_url,
                    );

                    _folder_rows_map.insert(folder_path.clone(), (folder_row, folder_checkbox));
                    created_folders.insert(folder_path.clone());
                }
            }

            // Kreiraj file row sa indentacijom
            let (file_row, progress_bar, checkbox) =
                create_indented_file_row(file_info, files, torrent_id, transmission_url, container);

            let list_row = gtk::ListBoxRow::new();
            list_row.set_child(Some(&file_row));
            list_row.set_selectable(false);
            list_row.set_activatable(false);
            list_row.set_focusable(false);

            list_row.set_visible(false);

            container.append(&list_row);

            file_rows.push(file_row);
            file_progress_bars.push(progress_bar);
            file_checkboxes.push(checkbox);
        } else {
            // Root file
            let (file_row, progress_bar, checkbox) =
                create_root_file_row(file_info, files, torrent_id, transmission_url, container);

            let list_row = gtk::ListBoxRow::new();
            list_row.set_child(Some(&file_row));
            list_row.set_selectable(false);
            list_row.set_activatable(false);
            list_row.set_focusable(false);
            container.append(&list_row);

            file_rows.push(file_row);
            file_progress_bars.push(progress_bar);
            file_checkboxes.push(checkbox);
        }
    }
}

// === FOLDER HEADER ROW ===

fn create_folder_header_row(
    folder_info: &FolderInfo,
    container: &gtk::ListBox,
    torrent_id: i32,
    transmission_url: &str,
) -> (libadwaita::ActionRow, gtk::CheckButton) {
    let folder_progress = if folder_info.total_size > 0 {
        (folder_info.completed_size as f64 / folder_info.total_size as f64) * 100.0
    } else {
        100.0
    };

    // Postavi title BEZ &amp; encoding-a (potrebno za matching sa .contains())
    let folder_title = format!("📁 {}/", folder_info.path);

    let folder_row = libadwaita::ActionRow::builder()
        .title(&folder_title)
        .subtitle(&format!(
            "{} files • {} • {:.1}% complete",
            folder_info.file_indices.len(),
            format_size(folder_info.total_size),
            folder_progress
        ))
        .title_lines(1) // Force single line for title
        .build();

    // Dodaj tooltip sa punim folder imenom
    folder_row.set_tooltip_text(Some(&folder_title));

    // Expand/Collapse dugme
    let expand_btn = gtk::Button::builder()
        .icon_name("pan-end-symbolic")
        .valign(gtk::Align::Center)
        .tooltip_text("Expand/Collapse folder")
        .build();
    expand_btn.add_css_class("flat");
    expand_btn.add_css_class("circular");

    // Folder checkbox
    let folder_checkbox = gtk::CheckButton::new();
    folder_checkbox.set_valign(gtk::Align::Center);
    folder_checkbox.set_tooltip_text(Some("Select/deselect all files in this folder"));
    folder_checkbox.set_sensitive(true);

    // Flag koji blokira connect_toggled tokom inicijalizacije
    let initializing = std::rc::Rc::new(std::cell::Cell::new(true));
    let initializing_for_timer = initializing.clone();
    let initializing_for_handler = initializing.clone();

    // Izračunaj inicijalno stanje folder checkbox-a
    let container_clone_for_init = container.clone();
    let folder_path_for_init = folder_info.path.clone();
    let folder_checkbox_clone_for_init = folder_checkbox.clone();
    gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(100), move || {
        let (is_active, is_inconsistent) =
            calculate_folder_checkbox_state(&container_clone_for_init, &folder_path_for_init);
        folder_checkbox_clone_for_init.set_inconsistent(is_inconsistent);
        if !is_inconsistent {
            folder_checkbox_clone_for_init.set_active(is_active);
        }
        initializing_for_timer.set(false);
    });

    // Folder checkbox logika
    let container_clone = container.clone();
    let folder_path = folder_info.path.clone();
    let transmission_url = transmission_url.to_string();

    folder_checkbox.connect_toggled(move |cb| {
        // Blokiraj tokom inicijalizacije - sprečava lažne RPC pozive pri otvaranju
        if initializing_for_handler.get() {
            return;
        }

        if super::file_operations::is_file_operation_in_progress() {
            return;
        }

        if super::file_operations::is_refreshing_files() {
            return;
        }

        super::file_operations::set_file_operation_in_progress(true);

        let new_state = if cb.is_inconsistent() {
            cb.set_inconsistent(false);
            cb.set_active(true);
            true
        } else {
            cb.is_active()
        };

        // Zaštita - ako se folder deselektuje, proveri da li ostaju neki fajlovi selektovani
        if !new_state {
            let total_checked = super::bulk_controls::count_checked_checkboxes(&container_clone);
            let folder_files_count = count_files_in_folder(&container_clone, &folder_path);

            if total_checked <= folder_files_count {
                super::file_operations::set_file_operation_in_progress(false);
                return;
            }
        }

        // Kraći timeout reset
        gtk::glib::timeout_add_seconds_local_once(5, move || {
            super::file_operations::set_file_operation_in_progress(false);
        });

        toggle_all_files_in_folder(
            &container_clone,
            &folder_path,
            new_state,
            torrent_id,
            &transmission_url,
        );
    });

    // Expand/Collapse logika
    let container_clone_expand = container.clone();
    let folder_path_expand = folder_info.path.clone();
    let folder_checkbox_clone_expand = folder_checkbox.clone();
    expand_btn.connect_clicked(move |btn| {
        toggle_folder_expansion(&container_clone_expand, &folder_path_expand, btn);

        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(50), {
            let container = container_clone_expand.clone();
            let path = folder_path_expand.clone();
            let checkbox = folder_checkbox_clone_expand.clone();
            move || {
                let (is_active, is_inconsistent) =
                    calculate_folder_checkbox_state(&container, &path);
                checkbox.set_inconsistent(is_inconsistent);
                if !is_inconsistent {
                    checkbox.set_active(is_active);
                }
            }
        });
    });

    folder_row.add_prefix(&expand_btn);
    folder_row.add_suffix(&folder_checkbox);

    let list_row = gtk::ListBoxRow::new();
    list_row.set_child(Some(&folder_row));
    list_row.set_selectable(false);
    list_row.set_activatable(false);
    list_row.set_focusable(false);
    container.append(&list_row);

    (folder_row, folder_checkbox)
}

fn toggle_folder_expansion(container: &gtk::ListBox, folder_path: &str, btn: &gtk::Button) {
    let current_icon = btn.icon_name().unwrap_or_default();
    let was_collapsed = current_icon == "pan-end-symbolic";

    let encoded_folder_path = folder_path.replace("&", "&amp;");

    let mut all_children = Vec::new();
    let mut child = container.first_child();

    while let Some(current_child) = child {
        all_children.push(current_child.clone());
        child = current_child.next_sibling();
    }

    let mut found_folder_index = None;

    // Pronađi index folder header-a
    for (index, current_child) in all_children.iter().enumerate() {
        if let Some(list_row) = current_child.downcast_ref::<gtk::ListBoxRow>() {
            if let Some(action_row) = list_row
                .child()
                .and_then(|c| c.downcast::<libadwaita::ActionRow>().ok())
            {
                let title = action_row.title();

                if title.starts_with("📁") {
                    let contains_original = title.contains(folder_path);
                    let contains_encoded = title.contains(&encoded_folder_path);

                    if contains_original || contains_encoded {
                        found_folder_index = Some(index);
                        break;
                    }
                }
            }
        }
    }

    if let Some(folder_index) = found_folder_index {
        // Toggle sve non-folder rows posle folder header-a
        for (index, current_child) in all_children.iter().enumerate() {
            if index <= folder_index {
                continue;
            }

            if let Some(list_row) = current_child.downcast_ref::<gtk::ListBoxRow>() {
                if let Some(action_row) = list_row
                    .child()
                    .and_then(|c| c.downcast::<libadwaita::ActionRow>().ok())
                {
                    let title = action_row.title();

                    if title.starts_with("📁") {
                        break;
                    }

                    if !title.starts_with("📁") && !title.is_empty() {
                        if was_collapsed {
                            list_row.set_visible(true);
                        } else {
                            list_row.set_visible(false);
                        }
                    }
                }
            }
        }

        // Ažuriraj ikonu dugmeta
        if was_collapsed {
            btn.set_icon_name("pan-down-symbolic");
        } else {
            btn.set_icon_name("pan-end-symbolic");
        }
    }
}

// === FILE ROWS ===

fn create_indented_file_row(
    file_info: &FileInFolder,
    files: &[serde_json::Value],
    torrent_id: i32,
    transmission_url: &str,
    container: &gtk::ListBox,
) -> (libadwaita::ActionRow, gtk::ProgressBar, gtk::CheckButton) {
    let file = &files[file_info.index];
    let length = file.get("length").and_then(|l| l.as_i64()).unwrap_or(0);
    let bytes_completed = file
        .get("bytesCompleted")
        .and_then(|b| b.as_i64())
        .unwrap_or(0);
    let is_wanted = file.get("wanted").and_then(|w| w.as_bool()).unwrap_or(true);

    let progress = if length > 0 {
        (bytes_completed as f64 / length as f64) * 100.0
    } else {
        100.0
    };

    let indent = create_tree_indent(file_info.indent_level, true);

    let filename = extract_filename(&file_info.relative_path);
    let full_title = format!("{}{}", indent, filename);

    let file_row = libadwaita::ActionRow::builder()
        .title(&full_title)
        .subtitle(&format!(
            "{} • {:.1}% complete",
            format_size(length),
            progress
        ))
        .subtitle_selectable(true)
        .title_lines(1) // Automatsko skraćivanje
        .build();

    file_row.set_tooltip_text(Some(&full_title));

    let file_icon = create_file_icon(&file_info.relative_path);
    file_row.add_prefix(&file_icon);

    // SA:
    let file_progress = gtk::ProgressBar::new();
    file_progress.set_fraction(progress / 100.0);
    file_progress.set_valign(gtk::Align::Center);
    file_progress.set_width_request(60);
    file_progress.add_css_class("osd");

    apply_progress_css_class(&file_progress, progress);

    let checkbox = create_file_checkbox(
        is_wanted,
        files.len(),
        file_info.index,
        torrent_id,
        transmission_url.to_string(),
        container.clone(),
        file_info.folder_path.clone(),
    );

    file_row.add_suffix(&file_progress);
    file_row.add_suffix(&checkbox);

    (file_row, file_progress, checkbox)
}

fn create_root_file_row(
    file_info: &FileInFolder,
    files: &[serde_json::Value],
    torrent_id: i32,
    transmission_url: &str,
    container: &gtk::ListBox,
) -> (libadwaita::ActionRow, gtk::ProgressBar, gtk::CheckButton) {
    let file = &files[file_info.index];
    let length = file.get("length").and_then(|l| l.as_i64()).unwrap_or(0);
    let bytes_completed = file
        .get("bytesCompleted")
        .and_then(|b| b.as_i64())
        .unwrap_or(0);
    let is_wanted = file.get("wanted").and_then(|w| w.as_bool()).unwrap_or(true);

    let progress = if length > 0 {
        (bytes_completed as f64 / length as f64) * 100.0
    } else {
        100.0
    };

    let filename = extract_filename(&file_info.relative_path);
    let full_title = filename.clone();

    let file_row = libadwaita::ActionRow::builder()
        .title(&full_title)
        .subtitle(&format!(
            "{} • {:.1}% complete",
            format_size(length),
            progress
        ))
        .subtitle_selectable(true)
        .title_lines(1) // Automatsko skraćivanje
        .build();

    file_row.set_tooltip_text(Some(&full_title));

    let file_icon = create_file_icon(&file_info.relative_path);
    file_row.add_prefix(&file_icon);

    // SA:
    let file_progress = gtk::ProgressBar::new();
    file_progress.set_fraction(progress / 100.0);
    file_progress.set_valign(gtk::Align::Center);
    file_progress.set_width_request(60);
    file_progress.add_css_class("osd");

    apply_progress_css_class(&file_progress, progress);

    let checkbox = create_file_checkbox(
        is_wanted,
        files.len(),
        file_info.index,
        torrent_id,
        transmission_url.to_string(),
        container.clone(),
        file_info.folder_path.clone(),
    );

    file_row.add_suffix(&file_progress);
    file_row.add_suffix(&checkbox);

    (file_row, file_progress, checkbox)
}

// === HELPER FUNCTIONS ===

fn create_tree_indent(level: usize, is_last: bool) -> String {
    if level == 0 {
        return String::new();
    }

    let mut indent = String::new();
    for i in 0..level {
        if i == level - 1 {
            if is_last {
                indent.push_str("  └── ");
            } else {
                indent.push_str("  ├── ");
            }
        } else {
            indent.push_str("  │   ");
        }
    }
    indent
}

fn create_file_icon(name: &str) -> gtk::Image {
    let file_icon = match get_file_extension(name) {
        "mkv" | "mp4" | "avi" | "mov" | "webm" => {
            let icon = gtk::Image::from_icon_name("video-x-generic-symbolic");
            icon.add_css_class("accent-color");
            icon
        }
        "mp3" | "flac" | "wav" | "ogg" | "m4a" => {
            let icon = gtk::Image::from_icon_name("audio-x-generic-symbolic");
            icon.add_css_class("accent-color");
            icon
        }
        "txt" | "nfo" | "srt" | "ass" | "vtt" => {
            let icon = gtk::Image::from_icon_name("text-x-generic-symbolic");
            icon.add_css_class("dim-label");
            icon
        }
        "jpg" | "png" | "jpeg" | "gif" | "bmp" | "webp" => {
            let icon = gtk::Image::from_icon_name("image-x-generic-symbolic");
            icon.add_css_class("accent-color");
            icon
        }
        "pdf" => {
            let icon = gtk::Image::from_icon_name("application-pdf-symbolic");
            icon.add_css_class("error-color");
            icon
        }
        "zip" | "rar" | "7z" | "tar" | "gz" => {
            let icon = gtk::Image::from_icon_name("package-x-generic-symbolic");
            icon.add_css_class("warning-color");
            icon
        }
        "iso" | "img" => {
            let icon = gtk::Image::from_icon_name("media-optical-symbolic");
            icon.add_css_class("accent-color");
            icon
        }
        _ => {
            let icon = gtk::Image::from_icon_name("text-x-generic-symbolic");
            icon.add_css_class("dim-label");
            icon
        }
    };
    file_icon.set_pixel_size(20);
    file_icon
}

fn apply_progress_css_class(progress_bar: &gtk::ProgressBar, progress: f64) {
    if progress >= 100.0 {
        progress_bar.add_css_class("seeding");
    } else if progress > 0.0 {
        progress_bar.add_css_class("downloading");
    } else {
        progress_bar.add_css_class("paused");
    }
}

fn create_file_checkbox(
    is_wanted: bool,
    file_count: usize,
    file_index: usize,
    torrent_id: i32,
    transmission_url: String,
    container: gtk::ListBox,
    folder_path: Option<String>,
) -> gtk::CheckButton {
    let checkbox = gtk::CheckButton::new();
    checkbox.set_active(is_wanted);
    checkbox.set_valign(gtk::Align::Center);

    if file_count == 1 {
        checkbox.set_sensitive(false);
        checkbox.set_tooltip_text(Some("Single file torrents cannot be unchecked"));
    } else {
        checkbox.set_tooltip_text(Some("Download this file"));

        let transmission_url_clone = transmission_url.clone();

        checkbox.connect_toggled(move |cb| {
            let selected = cb.is_active();

            if super::file_operations::is_refreshing_files() {
                return;
            }

            if super::file_operations::is_file_operation_in_progress() {
                return;
            }

            // Ako je checkbox dečekiran, proveravamo da li je ovo bio poslednji
            if !selected {
                if let Some(parent) = cb.parent() {
                    if let Some(list_box) = find_listbox_ancestor(&parent) {
                        let checked_count = count_checked_checkboxes(&list_box);

                        if checked_count == 0 {
                            cb.set_active(true);
                            return;
                        }
                    }
                }
            }

            set_file_operation_in_progress(true);

            if let Some(folder_path) = folder_path.clone() {
                trigger_folder_update_callback(container.clone(), folder_path);
            }

            let torrent_id = torrent_id;
            let transmission_url = transmission_url_clone.clone();

            std::thread::spawn(move || {
                let rt = tokio::runtime::Runtime::new().unwrap();
                rt.block_on(async {
                    perform_file_toggle(torrent_id, file_index, selected, transmission_url).await;
                    set_file_operation_in_progress(false);
                });
            });
        });
    }

    checkbox
}
