use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Arc, Mutex};

// Global selected torrent ID (-1 means no selection)
static SELECTED_TORRENT_ID: AtomicI32 = AtomicI32::new(-1);

// Global flag — true while a Properties dialog is open (prevents opening duplicates)
static PROPERTIES_OPEN: AtomicBool = AtomicBool::new(false);

// Global flag — true if Properties opens on single click (default false = double click)
static SINGLE_CLICK_OPEN: AtomicBool = AtomicBool::new(false);

/// Returns true if Properties should open on a single click (else double click).
pub fn is_single_click_open() -> bool {
    SINGLE_CLICK_OPEN.load(Ordering::SeqCst)
}

/// Sets whether Properties opens on a single click.
pub fn set_single_click_open(enabled: bool) {
    SINGLE_CLICK_OPEN.store(enabled, Ordering::SeqCst);
}

/// Returns true if a Properties dialog is currently open.
pub fn is_properties_open() -> bool {
    PROPERTIES_OPEN.load(Ordering::SeqCst)
}

/// Sets whether a Properties dialog is currently open.
pub fn set_properties_open(open: bool) {
    PROPERTIES_OPEN.store(open, Ordering::SeqCst);
}

// Global flag to prevent refresh while context menu is open
pub static CONTEXT_MENU_OPEN: std::sync::LazyLock<Arc<Mutex<bool>>> =
    std::sync::LazyLock::new(|| Arc::new(Mutex::new(false)));

// Cache of TorrentInfo by ID — updated on every refresh, used for Enter key (properties)
pub static TORRENT_INFO_CACHE: std::sync::LazyLock<Arc<Mutex<HashMap<i32, crate::transmission::TorrentInfo>>>> =
    std::sync::LazyLock::new(|| Arc::new(Mutex::new(HashMap::new())));

// Filter state — empty set means show all
pub static FILTER_STATE: std::sync::LazyLock<Arc<Mutex<HashSet<u8>>>> =
    std::sync::LazyLock::new(|| Arc::new(Mutex::new(HashSet::new())));

/// Returns true if torrent passes current filter (with labels support for pending).
/// Empty filter = show all. Otherwise torrent status must match one of the selected groups.
pub fn torrent_matches_filter_with_labels(status: i32, labels: &[String]) -> bool {
    if let Ok(filter) = FILTER_STATE.lock() {
        if filter.is_empty() {
            return true;
        }

        // Check if torrent is pending (status 0 + pending label)
        let is_pending = status == 0 && has_pending_label(labels);

        // Queued filter (3) should also include pending torrents
        if filter.contains(&3)
            && (status == 3 || status == 5 || is_pending) {
                return true;
            }

        // Stopped filter (0) should EXCLUDE pending torrents
        if filter.contains(&0)
            && status == 0 && !is_pending {
                return true;
            }

        // Other filters match by status (but exclude status 0 since we handled it above)
        if status != 0 {
            return filter.contains(&(status as u8));
        }

        false
    } else {
        true
    }
}

pub fn set_filter_state(state: HashSet<u8>) {
    if let Ok(mut filter) = FILTER_STATE.lock() {
        *filter = state;
    }
}

// Funkcije za rad sa selekcijom
pub fn get_selected_torrent_id() -> Option<i32> {
    let id = SELECTED_TORRENT_ID.load(Ordering::SeqCst);
    if id >= 0 {
        Some(id)
    } else {
        None
    }
}

pub fn set_selected_torrent_id(id: i32) {
    SELECTED_TORRENT_ID.store(id, Ordering::SeqCst);
}

pub fn clear_selected_torrent_id() {
    SELECTED_TORRENT_ID.store(-1, Ordering::SeqCst);
}

pub fn get_cached_torrent_info(id: i32) -> Option<crate::transmission::TorrentInfo> {
    TORRENT_INFO_CACHE.lock().ok()?.get(&id).cloned()
}

pub fn update_torrent_info_cache(torrents: &[crate::transmission::TorrentInfo]) {
    if let Ok(mut cache) = TORRENT_INFO_CACHE.lock() {
        cache.clear();
        for t in torrents {
            cache.insert(t.id, t.clone());
        }
    }
}

// Global cache for bandwidth priority - updated on refresh
pub static TORRENT_PRIORITY_CACHE: std::sync::LazyLock<std::sync::Mutex<HashMap<i32, i32>>> =
    std::sync::LazyLock::new(|| std::sync::Mutex::new(HashMap::new()));

/// Ikonica za torrent sa sopstvenim limitom brzine (ugrađena, resources/)
pub const LIMIT_ICON_NAME: &str = "torrenter-speed-limit-symbolic";

/// Da li torrent ima uključen sopstveni limit (preuzimanje ili slanje)
pub fn has_speed_limit(torrent: &crate::transmission::TorrentInfo) -> bool {
    torrent.download_limit_enabled || torrent.upload_limit_enabled
}

/// Tooltip ikonice limita: "Speed limit: ↓ 4200 KB/s · ↑ unlimited\nClick to change"
pub fn speed_limit_tooltip(torrent: &crate::transmission::TorrentInfo) -> String {
    let side = |enabled: bool, value: u32| {
        if enabled { format!("{} KB/s", value) } else { "unlimited".to_string() }
    };
    format!(
        "Speed limit: ↓ {} · ↑ {}\nClick to change",
        side(torrent.download_limit_enabled, torrent.download_limit),
        side(torrent.upload_limit_enabled, torrent.upload_limit),
    )
}

// Struktura za wanted files statistike
#[derive(Debug, Clone)]
pub struct WantedFilesStats {
    pub wanted_total_size: i64,
    pub wanted_downloaded: i64,
    pub wanted_progress: f64,
}

// AŽURIRANI SORT ENUMS - Novi redosled sa Finished Date i Upload Ratio
#[derive(Debug, Clone, PartialEq)]
pub enum SortCriteria {
    Name,         // A → Z
    Progress,     // High → Low
    AddedDate,    // Newest First
    FinishedDate, // Newest First
    Size,         // Large → Small
    UploadRatio,  // High → Low
}

#[derive(Debug, Clone, PartialEq)]
pub enum SortDirection {
    Ascending,
    Descending,
}

impl SortCriteria {
    pub fn from_string(s: &str) -> Self {
        match s {
            "progress" => SortCriteria::Progress,
            "added_date" => SortCriteria::AddedDate,
            "finished_date" => SortCriteria::FinishedDate,
            "size" => SortCriteria::Size,
            "upload_ratio" => SortCriteria::UploadRatio,
            _ => SortCriteria::Name, // Default
        }
    }
}

impl SortDirection {
    pub fn from_string(s: &str) -> Self {
        match s {
            "desc" => SortDirection::Descending,
            _ => SortDirection::Ascending,
        }
    }
}

// ===== PENDING QUEUE HELPER FUNCTIONS =====

// Pending label format: "pending:target:queue_position"
// Example: "pending:1:0" = target 1, queue position 0 (first in queue)

/// Checks if torrent has pending label
pub fn has_pending_label(labels: &[String]) -> bool {
    labels.iter().any(|l| l.starts_with("pending:"))
}

/// Extracts target from pending label
/// Returns None if no pending label found
pub fn extract_pending_target(labels: &[String]) -> Option<i32> {
    for label in labels {
        if let Some(stripped) = label.strip_prefix("pending:") {
            let parts: Vec<&str> = stripped.split(':').collect();
            if let Some(target_str) = parts.first() {
                if let Ok(target) = target_str.parse::<i32>() {
                    return Some(target);
                }
            }
        }
    }
    None
}

/// Extracts queue position from pending label
/// Returns None if no pending label found
pub fn extract_pending_queue_position(labels: &[String]) -> Option<i32> {
    for label in labels {
        if let Some(stripped) = label.strip_prefix("pending:") {
            let parts: Vec<&str> = stripped.split(':').collect();
            if parts.len() >= 2 {
                if let Ok(queue_pos) = parts[1].parse::<i32>() {
                    return Some(queue_pos);
                }
            }
        }
    }
    None
}

/// Creates pending label with target and queue position
pub fn create_pending_label(target: i32, queue_position: i32) -> String {
    format!("pending:{}:{}", target, queue_position)
}
