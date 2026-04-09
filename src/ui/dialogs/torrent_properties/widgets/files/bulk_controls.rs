use gtk::prelude::*;
use libadwaita::prelude::*;

use super::file_operations::{set_file_operation_in_progress};

// === DINAMIČKO BROJANJE CHECKBOX-A ===

// Pronađi ListBox ancestor
pub fn find_listbox_ancestor(widget: &gtk::Widget) -> Option<gtk::ListBox> {
    let mut current = Some(widget.clone());
    while let Some(widget) = current {
        if let Ok(list_box) = widget.clone().downcast::<gtk::ListBox>() {
            return Some(list_box);
        }
        current = widget.parent();
    }
    None
}

// Prebroj checked checkbox-e u ListBox-u
pub fn count_checked_checkboxes(list_box: &gtk::ListBox) -> usize {
    let mut count = 0;
    let mut child = list_box.first_child();
    
    while let Some(current_child) = child {
        // Prođi kroz widget hijerarhiju i nađi CheckButton-e
        count += count_checkboxes_in_widget(&current_child);
        child = current_child.next_sibling();
    }
    
    count
}

// Rekurzivno prebroj AKTIVE checkbox-e u widget-u
pub fn count_checkboxes_in_widget(widget: &gtk::Widget) -> usize {
    let mut count = 0;
    
    // Ako je CheckButton i aktivan i sensitive
    if let Some(checkbox) = widget.downcast_ref::<gtk::CheckButton>() {
        if checkbox.is_active() && checkbox.is_sensitive() {
            count += 1;
        }
    }
    
    // Rekurzivno prođi kroz decu
    let mut child = widget.first_child();
    while let Some(current_child) = child {
        count += count_checkboxes_in_widget(&current_child);
        child = current_child.next_sibling();
    }
    
    count
}

// === BULK OPERATIONS SETUP ===

pub fn setup_bulk_operations(
    file_checkboxes: Vec<gtk::CheckButton>,
    select_all_btn: gtk::Button,
    _select_none_btn: gtk::Button,
    invert_btn: gtk::Button,
    torrent_id: i32,
    transmission_url: String,
) {
    let file_count = file_checkboxes.len();
    
    // Ne setup bulk operations za single file torrents
    if file_count <= 1 {
        return;
    }
    
    // Select All implementation
    let transmission_url_clone1 = transmission_url.clone();
    let file_checkboxes_clone1 = file_checkboxes.clone();
    select_all_btn.connect_clicked(move |button| {
        // ANTI-SPAM: Postavi flag
        set_file_operation_in_progress(true);
        
        // Dinamički ažuriraj sve checkbox-e u UI
        if let Some(parent) = button.parent() {
            if let Some(ancestor) = find_ancestor_with_checkbox_container(&parent) {
                update_all_checkboxes_in_ancestor(&ancestor, true);
            } else {
                // Fallback: direktan checkbox pristup
                for checkbox in file_checkboxes_clone1.iter() {
                    if checkbox.is_sensitive() {
                        checkbox.set_active(true);
                    }
                }
            }
        }
        
        // TRANSMISSION RPC batch poziv u background
        let transmission_url = transmission_url_clone1.clone();
        let file_indices: Vec<usize> = (0..file_count).collect();
        
        std::thread::spawn(move || {
            let rt = tokio::runtime::Runtime::new().unwrap();
            rt.block_on(async {
                match crate::get_transmission_client(&transmission_url) {
                    Ok(mut client) => {
                        if let Err(e) = client.set_files_wanted(torrent_id, file_indices, true).await {
                            eprintln!("❌ Failed to select all files: {}", e);
                        }
                        if let Some(session_id) = &client.session_id {
                            crate::update_client_session_id(&transmission_url, session_id.clone());
                        }
                    }
                    Err(e) => eprintln!("❌ Failed to get transmission client: {}", e),
                }
                
                // Reset flag direktno
                set_file_operation_in_progress(false);
            });
        });
    });

    // Invert Selection implementation
    let transmission_url_clone2 = transmission_url.clone();
    let file_checkboxes_clone2 = file_checkboxes.clone();
    invert_btn.connect_clicked(move |button| {
        // ANTI-SPAM: Postavi flag
        set_file_operation_in_progress(true);
        
        let mut wanted_indices = Vec::new();
        let mut unwanted_indices = Vec::new();
        
        // Dinamički invertuج sve checkbox-e u UI
        if let Some(parent) = button.parent() {
            if let Some(ancestor) = find_ancestor_with_checkbox_container(&parent) {
                // Proverav da li bi invert rezultovao sa 0 selektovanih
                let active_count = count_active_checkboxes_in_ancestor(&ancestor);
                let total_count = count_all_checkboxes_in_widget(&ancestor) - count_folder_checkboxes_in_ancestor(&ancestor);
                
                if active_count == total_count {
                    set_file_operation_in_progress(false);
                    return;
                }
                
                // Koristi jednostavnu logiku za invert
                invert_all_checkboxes_in_ancestor_simple(&ancestor, &mut wanted_indices, &mut unwanted_indices);
            } else {
                // Fallback: direktan invert
                for (i, checkbox) in file_checkboxes_clone2.iter().enumerate() {
                    if checkbox.is_sensitive() {
                        let current_state = checkbox.is_active();
                        let new_state = !current_state;
                        checkbox.set_active(new_state);
                        
                        if new_state {
                            wanted_indices.push(i);
                        } else {
                            unwanted_indices.push(i);
                        }
                    }
                }
            }
        }
        
        // TRANSMISSION RPC pozivови za invert
        let transmission_url = transmission_url_clone2.clone();
        std::thread::spawn(move || {
            let rt = tokio::runtime::Runtime::new().unwrap();
            rt.block_on(async {
                match crate::get_transmission_client(&transmission_url) {
                    Ok(mut client) => {
                        // Set wanted files
                        if !wanted_indices.is_empty() {
                            if let Err(e) = client.set_files_wanted(torrent_id, wanted_indices.clone(), true).await {
                                eprintln!("❌ Failed to set wanted files: {}", e);
                            }
                        }
                        
                        // Set unwanted files
                        if !unwanted_indices.is_empty() {
                            if let Err(e) = client.set_files_wanted(torrent_id, unwanted_indices.clone(), false).await {
                                eprintln!("❌ Failed to set unwanted files: {}", e);
                            }
                        }
                        
                        if let Some(session_id) = &client.session_id {
                            crate::update_client_session_id(&transmission_url, session_id.clone());
                        }
                    }
                    Err(e) => eprintln!("❌ Failed to get transmission client: {}", e),
                }
                
                // Reset flag direktno
                set_file_operation_in_progress(false);
            });
        });
    });
}

// === HELPER FUNKCIJE ===

// Pronađi ancestor koji sadrži checkbox container
pub fn find_ancestor_with_checkbox_container(widget: &gtk::Widget) -> Option<gtk::Widget> {
    let mut current = Some(widget.clone());
    let mut level = 0;
    
    while let Some(widget) = current {
        let checkbox_count = count_all_checkboxes_in_widget(&widget);
        
        if checkbox_count > 0 {
            return Some(widget);
        }
        
        current = widget.parent();
        level += 1;
        
        if level > 10 {
            break;
        }
    }
    
    None
}

// Rekurzivno prebroj SVE checkbox-e u widget-u
pub fn count_all_checkboxes_in_widget(widget: &gtk::Widget) -> usize {
    let mut count = 0;
    
    // Ako je CheckButton i sensitive
    if let Some(checkbox) = widget.downcast_ref::<gtk::CheckButton>() {
        if checkbox.is_sensitive() {
            count += 1;
        }
    }
    
    // Rekurzivno prođi kroz decu
    let mut child = widget.first_child();
    while let Some(current_child) = child {
        count += count_all_checkboxes_in_widget(&current_child);
        child = current_child.next_sibling();
    }
    
    count
}

// Prebroj aktivne checkbox-e u ancestor-u (samo file checkbox-e)
pub fn count_active_checkboxes_in_ancestor(ancestor: &gtk::Widget) -> usize {
    count_active_file_checkboxes_recursive(ancestor)
}

fn count_active_file_checkboxes_recursive(widget: &gtk::Widget) -> usize {
    let mut count = 0;
    
    // Proveri da li je ovo folder ili file checkbox
    if let Some(checkbox) = widget.downcast_ref::<gtk::CheckButton>() {
        if checkbox.is_sensitive() && checkbox.is_active() {
            // Ako je u folder row-u (sadrži 📁), ignoriši
            if let Some(parent) = checkbox.parent() {
                if is_in_folder_row(&parent) {
                    // Folder checkbox - ignoriši
                } else {
                    // File checkbox
                    count += 1;
                }
            }
        }
    }
    
    // Rekurzivno prođi kroz decu
    let mut child = widget.first_child();
    while let Some(current_child) = child {
        count += count_active_file_checkboxes_recursive(&current_child);
        child = current_child.next_sibling();
    }
    
    count
}

// Prebroj folder checkbox-e u ancestor-u
pub fn count_folder_checkboxes_in_ancestor(ancestor: &gtk::Widget) -> usize {
    count_folder_checkboxes_recursive(ancestor)
}

fn count_folder_checkboxes_recursive(widget: &gtk::Widget) -> usize {
    let mut count = 0;
    
    if let Some(checkbox) = widget.downcast_ref::<gtk::CheckButton>() {
        if checkbox.is_sensitive() {
            // Ako je u folder row-u (sadrži 📁), broj ga
            if let Some(parent) = checkbox.parent() {
                if is_in_folder_row(&parent) {
                    count += 1;
                }
            }
        }
    }
    
    // Rekurzivno prođi kroz decu
    let mut child = widget.first_child();
    while let Some(current_child) = child {
        count += count_folder_checkboxes_recursive(&current_child);
        child = current_child.next_sibling();
    }
    
    count
}

// Helper funkcija - da li je widget u folder row-u
fn is_in_folder_row(widget: &gtk::Widget) -> bool {
    let mut current = Some(widget.clone());
    let mut level = 0;
    
    while let Some(widget) = current {
        if level >= 5 {
            break;
        }
        
        // Pronađi ActionRow parent
        if let Some(action_row) = widget.downcast_ref::<libadwaita::ActionRow>() {
            let title = action_row.title();
            return title.starts_with("📁");
        }
        
        current = widget.parent();
        level += 1;
    }
    
    false
}

// Ažuriraj sve checkbox-e u ancestor-u
pub fn update_all_checkboxes_in_ancestor(ancestor: &gtk::Widget, active: bool) {
    update_checkboxes_recursive(ancestor, active);
}

fn update_checkboxes_recursive(widget: &gtk::Widget, active: bool) -> usize {
    let mut count = 0;
    
    // Ako je CheckButton i sensitive
    if let Some(checkbox) = widget.downcast_ref::<gtk::CheckButton>() {
        if checkbox.is_sensitive() {
            checkbox.set_active(active);
            count += 1;
        }
    }
    
    // Rekurzivno prođi kroz decu
    let mut child = widget.first_child();
    while let Some(current_child) = child {
        count += update_checkboxes_recursive(&current_child, active);
        child = current_child.next_sibling();
    }
    
    count
}

// Jednostavna funkcija za invert
pub fn invert_all_checkboxes_in_ancestor_simple(ancestor: &gtk::Widget, wanted_indices: &mut Vec<usize>, unwanted_indices: &mut Vec<usize>) {
    let mut index = 0;
    invert_checkboxes_recursive_simple(ancestor, &mut index, wanted_indices, unwanted_indices);
}

fn invert_checkboxes_recursive_simple(widget: &gtk::Widget, index: &mut usize, wanted_indices: &mut Vec<usize>, unwanted_indices: &mut Vec<usize>) {
    // Ako je CheckButton i sensitive - jednostavno invertuج sve
    if let Some(checkbox) = widget.downcast_ref::<gtk::CheckButton>() {
        if checkbox.is_sensitive() {
            let current_state = checkbox.is_active();
            let new_state = !current_state;
            checkbox.set_active(new_state);
            
            if new_state {
                wanted_indices.push(*index);
            } else {
                unwanted_indices.push(*index);
            }
            *index += 1;
        }
    }
    
    // Rekurzivno prođi kroz decu
    let mut child = widget.first_child();
    while let Some(current_child) = child {
        invert_checkboxes_recursive_simple(&current_child, index, wanted_indices, unwanted_indices);
        child = current_child.next_sibling();
    }
}
