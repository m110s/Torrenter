pub mod notifications;

pub use torrenter_core::{daemon, formatting, truncate_chars};
pub use daemon::*;
pub use formatting::*;

// Escape markup za GTK labels
pub fn escape_markup(text: &str) -> String {
    gtk::glib::markup_escape_text(text).to_string()
}

// Safe peer client name - čisti nevalidne karaktere
pub fn safe_peer_client_name(name: &str) -> String {
    // Prvo očisti od nevalidnih karaktera
    let cleaned: String = name
        .chars()
        .filter(|c| c.is_ascii_graphic() || c.is_whitespace())
        .filter(|c| *c != '<' && *c != '>' && *c != '&')
        .collect();

    // Zatim escape za markup
    escape_markup(cleaned.trim())
}

/// Otvori folder u file manager-u preko `gtk::FileLauncher` (portal u Flatpak-u; ranije
/// `xdg-open` / `nautilus` procesi, koji u sandbox-u ne postoje).
pub fn open_folder(parent: Option<&gtk::Window>, path: &std::path::Path) {
    let file = gtk::gio::File::for_path(path);
    let launcher = gtk::FileLauncher::new(Some(&file));
    let shown = path.display().to_string();
    launcher.launch(parent, gtk::gio::Cancellable::NONE, move |result| {
        if let Err(e) = result {
            eprintln!("⚠️ Could not open folder {}: {}", shown, e);
        }
    });
}
