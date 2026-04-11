// use gtk::prelude::*;  // Not needed currently
use std::sync::{Arc, Mutex};

// === GLOBAL FLAGS AND FILE OPERATIONS ===

lazy_static::lazy_static! {
    static ref FORCE_MAIN_REFRESH: Arc<Mutex<bool>> = Arc::new(Mutex::new(false));
    static ref FILE_OPERATION_IN_PROGRESS: Arc<Mutex<bool>> = Arc::new(Mutex::new(false));
    static ref SORT_CHANGE_REFRESH: Arc<Mutex<bool>> = Arc::new(Mutex::new(false));
    static ref REFRESHING_FILES: Arc<Mutex<bool>> = Arc::new(Mutex::new(false));
}

// === ANTI-SPAM FUNKCIJE ===
pub fn set_file_operation_in_progress(in_progress: bool) {
    if let Ok(mut flag) = FILE_OPERATION_IN_PROGRESS.lock() {
        *flag = in_progress;
    }
}

// Proveri da li je file operacija u toku
pub fn is_file_operation_in_progress() -> bool {
    if let Ok(flag) = FILE_OPERATION_IN_PROGRESS.lock() {
        *flag
    } else {
        false
    }
}

// Postavi/proveri flag za refresh (blokira checkbox handlere tokom UI refresh-a)
pub fn set_refreshing_files(val: bool) {
    if let Ok(mut flag) = REFRESHING_FILES.lock() {
        *flag = val;
    }
}

pub fn is_refreshing_files() -> bool {
    if let Ok(flag) = REFRESHING_FILES.lock() {
        *flag
    } else {
        false
    }
}

// Izvršava file toggle sa refresh signalom
pub async fn perform_file_toggle(torrent_id: i32, file_index: usize, selected: bool, transmission_url: String) {
    match crate::get_transmission_client(&transmission_url) {
        Ok(mut client) => {
            if let Err(e) = client.set_file_control(torrent_id, file_index, selected, Some("normal")).await {
                eprintln!("Failed to set file {} wanted status: {}", file_index, e);
            }
            if let Some(session_id) = &client.session_id {
                crate::update_client_session_id(&transmission_url, session_id.clone());
            }
        }
        Err(e) => eprintln!("Failed to get transmission client: {}", e),
    }
}

// PUBLIC FUNKCIJA: Proveri da li treba force refresh (za torrent_list.rs)
pub fn should_force_refresh() -> bool {
    if let Ok(mut force_refresh) = FORCE_MAIN_REFRESH.lock() {
        let should_refresh = *force_refresh;
        if should_refresh {
            *force_refresh = false; // Reset flag
        }
        should_refresh
    } else {
        false
    }
}
    
// PUBLIC FUNKCIJA: Trigger main window refresh za sort promene
pub fn trigger_sort_refresh() {
    if let Ok(mut sort_refresh) = SORT_CHANGE_REFRESH.lock() {
        *sort_refresh = true;
    }
}

// PUBLIC FUNKCIJA: Proveri da li treba sort refresh
pub fn should_sort_force_refresh() -> bool {
    if let Ok(mut sort_refresh) = SORT_CHANGE_REFRESH.lock() {
        let should_refresh = *sort_refresh;
        if should_refresh {
            *sort_refresh = false; // Reset flag
        }
        should_refresh
    } else {
        false
    }
}
