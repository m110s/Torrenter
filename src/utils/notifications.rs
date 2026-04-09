#![allow(dead_code)]
use gtk::gio;
use gtk::prelude::*;  // DODANO: Import za ApplicationExt trait

// NOVA FUNKCIJA: Pošalji GNOME notifikaciju kada je download završen
pub fn send_download_completed_notification(app: &libadwaita::Application, torrent_name: &str) {
    // PRISTUP 1: GNOME Application Notification (preporučeno)
    if send_gnome_notification(app, torrent_name) {
        return;
    }
    
    // PRISTUP 2: Fallback na notify-send command
    println!("📢 Fallback: Using notify-send for notification");
    send_desktop_notification_fallback(torrent_name);
}

// GNOME Application Notification
fn send_gnome_notification(app: &libadwaita::Application, torrent_name: &str) -> bool {
    // Pokušaj da pošalješ GNOME notifikaciju
    match create_gnome_notification(torrent_name) {
        Ok(notification) => {
            app.send_notification(Some("download-completed"), &notification);
            println!("📢 GNOME notification sent: Download completed for '{}'", torrent_name);
            true
        }
        Err(e) => {
            println!("⚠️ Failed to create GNOME notification: {}", e);
            false
        }
    }
}

// Kreiraj GNOME notifikaciju
fn create_gnome_notification(torrent_name: &str) -> Result<gio::Notification, Box<dyn std::error::Error>> {
    // Kreiraj notifikaciju
    let notification = gio::Notification::new("Download Completed");
    
    // Skrati ime ako je predugačko za notifikaciju
    let display_name = if torrent_name.len() > 50 {
        format!("{}...", &torrent_name[..47])
    } else {
        torrent_name.to_string()
    };
    
    notification.set_body(Some(&format!("✅ {}", display_name)));
    
    // Postavi ikonicu (pokušaj sa folder-download-symbolic)
    match gio::Icon::for_string("folder-download-symbolic") {
        Ok(icon) => notification.set_icon(&icon),
        Err(_) => {
            // Fallback na osnovnu ikonicu
            if let Ok(icon) = gio::Icon::for_string("dialog-information-symbolic") {
                notification.set_icon(&icon);
            }
        }
    }
    
    // Postavi prioritet
    notification.set_priority(gio::NotificationPriority::Normal);
    
    Ok(notification)
}

// Fallback na desktop notify-send
fn send_desktop_notification_fallback(torrent_name: &str) {
    // Skrati ime ako je predugačko
    let display_name = if torrent_name.len() > 50 {
        format!("{}...", &torrent_name[..47])
    } else {
        torrent_name.to_string()
    };
    
    // Pokušaj notify-send command
    let result = std::process::Command::new("notify-send")
        .arg("--app-name=Torrenter")
        .arg("--icon=folder-download")
        .arg("--urgency=normal")
        .arg("Download Completed")
        .arg(&format!("✅ {}", display_name))
        .output();
    
    match result {
        Ok(output) if output.status.success() => {
            println!("📢 Desktop notification sent via notify-send: '{}'", display_name);
        }
        Ok(_) => {
            println!("⚠️ notify-send failed, but download completed: '{}'", display_name);
        }
        Err(e) => {
            println!("⚠️ Could not send notification (notify-send not available): {}", e);
            println!("📢 Download completed: '{}'", display_name);
        }
    }
}
