// use gtk::prelude::*;  // Not needed currently
use std::sync::{Arc, Mutex};

// === GLOBAL FLAGS AND FILE OPERATIONS ===

lazy_static::lazy_static! {
    static ref FORCE_MAIN_REFRESH: Arc<Mutex<bool>> = Arc::new(Mutex::new(false));
    static ref SORT_CHANGE_REFRESH: Arc<Mutex<bool>> = Arc::new(Mutex::new(false));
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
