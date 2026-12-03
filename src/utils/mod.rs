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

/// Skraćuje tekst na najviše `max` ZNAKOVA (ne bajtova — `&s[..n]` puca na č / ш / emoji)
pub fn truncate_chars(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_string()
    } else {
        let cut: String = text.chars().take(max.saturating_sub(1)).collect();
        format!("{}…", cut)
    }
}

#[cfg(test)]
mod tests {
    use super::truncate_chars;

    #[test]
    fn truncate_by_chars_not_bytes() {
        assert_eq!(truncate_chars("kratko", 10), "kratko");
        // 0 bajta problema: ćirilica / dijakritika / emoji na mestu reza
        assert_eq!(truncate_chars("Шта радиш овде", 5), "Шта …");
        assert_eq!(truncate_chars("čćžšđčćžšđ", 4), "čćž…");
        assert_eq!(truncate_chars("🎬🎬🎬🎬", 3), "🎬🎬…");
    }
}
