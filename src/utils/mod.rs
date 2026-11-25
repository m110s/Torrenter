pub mod daemon;
pub mod formatting;
pub mod notifications;
pub mod torrent_files;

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
    escape_markup(&cleaned.trim())
}
