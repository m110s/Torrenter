use gtk::gio;
use gtk::prelude::*;

/// GNOME obaveštenje kad se preuzimanje završi (`gio::Notification` — radi i u Flatpak-u
/// preko portala). Ranije je postojao i `notify-send` fallback koji se nikad nije izvršavao.
pub fn send_download_completed_notification(app: &libadwaita::Application, torrent_name: &str) {
    let notification = gio::Notification::new("Download Completed");
    // Skraćivanje po znakovima (ranije `&name[..47]` → pad na ćirilici / emoji)
    notification.set_body(Some(&format!("✅ {}", crate::utils::truncate_chars(torrent_name, 50))));
    if let Ok(icon) = gio::Icon::for_string("folder-download-symbolic") {
        notification.set_icon(&icon);
    }
    notification.set_priority(gio::NotificationPriority::Normal);
    app.send_notification(Some("download-completed"), &notification);
    println!("📢 Notification sent: download completed for '{}'", torrent_name);
}
