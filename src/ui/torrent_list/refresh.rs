//! Obaveštenje "Download completed" kad torrent završi preuzimanje

use gtk::prelude::*;

use crate::transmission::TorrentInfo;

// NOVA FUNKCIJA: Detektuj completion i pošalji notifikaciju
pub fn check_and_send_completion_notifications(torrents: &[TorrentInfo]) {
    // STARTUP PROTECTION: Ne šalji notifikacije prvih 30 sekundi
    if is_startup_protection_active() {
        // Tokom startup protection-a, samo označi completed torrents kao "seen"
        for torrent in torrents {
            // ISPRAVKA: Koristi originalni percent_done umesto wanted files progress
            if torrent.percent_done >= 1.0 && torrent.status == 6 {
                // Označava da je torrent completed, ali ne šalje notifikaciju
                mark_completion_notification_sent(torrent.id);
            }
        }
        return;
    }

    for torrent in torrents {
        // ISPRAVKA: Koristi originalni percent_done umesto wanted files progress
        // Ovo sprečava false positive notifikacije kada se menjaju wanted files
        let original_progress = torrent.percent_done;

        // Provjeri da li je ORIGINALNI torrent završen (100% ukupno)
        if original_progress >= 1.0 && torrent.status == 6 {
            // Torrent je seeding (završen) - provjeri da li smo već poslali notifikaciju
            if !has_completion_notification_been_sent(torrent.id) {
                // Prvi put da je ovaj torrent završen - pošalji notifikaciju
                mark_completion_notification_sent(torrent.id);

                // Pošalji GNOME notifikaciju
                if let Some(app) = gtk::gio::Application::default() {
                    if let Ok(app) = app.downcast::<libadwaita::Application>() {
                        // Direktan poziv funkcije umesto import-a
                        crate::utils::notifications::send_download_completed_notification(
                            &app,
                            &torrent.name,
                        );
                        println!("🎉 Completion notification sent for: {}", torrent.name);
                    }
                }
            }
        } else if original_progress < 1.0 && !matches!(torrent.status, 1 | 2) {
            // (Tokom provere napredak privremeno pada: to nije novo preuzimanje)
            // ISPRAVKA: Samo ukloni flag ako je ORIGINALNI progress < 100%
            // Ovo sprečava resetovanje flag-a kada se menjaju wanted files
            clear_completion_notification_flag(torrent.id);
        }
    }
}

// Statična mapa za tracking completed torrents + startup protection
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

static COMPLETED_NOTIFICATIONS: std::sync::LazyLock<Arc<Mutex<HashMap<i32, bool>>>> =
    std::sync::LazyLock::new(|| Arc::new(Mutex::new(HashMap::new())));
static APP_START_TIME: std::sync::LazyLock<Arc<Mutex<u64>>> =
    std::sync::LazyLock::new(|| Arc::new(Mutex::new(0)));

// Inicijalizuj startup protection
pub fn initialize_notification_system() {
    if let Ok(mut start_time) = APP_START_TIME.lock() {
        *start_time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
    }
    println!("🔔 Notification system initialized with startup protection");
}

// Provjeri da li je prošlo dovoljno vremena od startup-a
fn is_startup_protection_active() -> bool {
    if let Ok(start_time) = APP_START_TIME.lock() {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();

        // Startup protection je aktivan prvih 30 sekundi
        now - *start_time < 30
    } else {
        true // Ako ne možemo da odredimo, ostani siguran
    }
}

fn has_completion_notification_been_sent(torrent_id: i32) -> bool {
    if let Ok(completed) = COMPLETED_NOTIFICATIONS.lock() {
        completed.contains_key(&torrent_id)
    } else {
        false
    }
}

fn mark_completion_notification_sent(torrent_id: i32) {
    if let Ok(mut completed) = COMPLETED_NOTIFICATIONS.lock() {
        completed.insert(torrent_id, true);
    }
}

fn clear_completion_notification_flag(torrent_id: i32) {
    if let Ok(mut completed) = COMPLETED_NOTIFICATIONS.lock() {
        completed.remove(&torrent_id);
    }
}
