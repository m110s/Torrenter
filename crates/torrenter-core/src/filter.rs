//! Status filter of the main list (multi-select: Downloading / Queued / Seeding / Stopped).

use crate::pending::has_pending_label;
use std::collections::HashSet;

/// Filter values = Transmission status codes: 4 Downloading, 3 Queued, 6 Seeding, 0 Stopped
pub const FILTER_DOWNLOADING: u8 = 4;
pub const FILTER_QUEUED: u8 = 3;
pub const FILTER_SEEDING: u8 = 6;
pub const FILTER_STOPPED: u8 = 0;

/// Does a torrent pass the filter? Empty filter = all. Pending (stopped + pending label)
/// counts as Queued, not Stopped; Queued also covers seed queued (5).
pub fn matches_filter(filter: &HashSet<u8>, status: i32, labels: &[String]) -> bool {
    if filter.is_empty() {
        return true;
    }
    let is_pending = status == 0 && has_pending_label(labels);
    if filter.contains(&FILTER_QUEUED) && (status == 3 || status == 5 || is_pending) {
        return true;
    }
    if filter.contains(&FILTER_STOPPED) && status == 0 && !is_pending {
        return true;
    }
    if status != 0 {
        return filter.contains(&(status as u8));
    }
    false
}

/// Search: the query appears in the name (case-insensitive)
pub fn matches_search(name: &str, query: &str) -> bool {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return true;
    }
    name.to_lowercase().contains(&query)
}
