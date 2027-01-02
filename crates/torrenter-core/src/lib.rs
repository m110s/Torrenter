//! Torrenter logic without UI, shared by the GTK version (Linux) and the GPUI version
//! (`windows/`): Transmission RPC client, settings, starting / stopping our own
//! transmission-daemon, the periodic fetch, list sections / sort / filter, wanted files.

pub mod choose;
pub mod client;
pub mod clock;
pub mod config;
pub mod content;
pub mod countries;
pub mod daemon;
pub mod details;
pub mod fetch;
pub mod file_tree;
pub mod filter;
pub mod fixes;
pub mod formatting;
pub mod health;
pub mod history;
pub mod layout;
pub mod link;
pub mod live;
pub mod magnet;
pub mod metadata;
pub mod overview;
pub mod pending;
pub mod play;
pub mod port;
pub mod sections;
pub mod sites;
pub mod speed_limit;
pub mod torrent_files;
pub mod transmission;
pub mod wanted;
pub mod why;

pub use client::{get_transmission_client, update_client_session_id};
pub use formatting::*;

/// Shortens text to at most `max` CHARACTERS (not bytes — `&s[..n]` panics on č / ш / emoji)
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
        // Cyrillic / diacritics / emoji at the cut
        assert_eq!(truncate_chars("Шта радиш овде", 5), "Шта …");
        assert_eq!(truncate_chars("čćžšđčćžšđ", 4), "čćž…");
        assert_eq!(truncate_chars("🎬🎬🎬🎬", 3), "🎬🎬…");
    }
}
