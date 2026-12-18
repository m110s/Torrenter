//! Wanted files size / progress — in torrenter-core (shared with the Windows version)
pub use torrenter_core::wanted::*;

use crate::transmission::TorrentInfo;

/// Seeders / leechers for the row subtitle (Pango markup)
pub fn get_detailed_peer_info(torrent: &TorrentInfo) -> String {
    match peer_counts(torrent) {
        Some((seeders, leechers)) if seeders + leechers > 0 => format!(
            "<span color='#2d7d32' weight='bold'>∙{}</span> <span color='#1976d2' weight='bold'>∙{}</span>",
            seeders, leechers
        ),
        _ => "no peers".to_string(),
    }
}
