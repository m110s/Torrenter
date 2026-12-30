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

/// Zaglavlje sekcije u redu njenog prvog torrenta
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct SectionHeader {
    pub rank: u8,
    /// Torrenta u sekciji (posle pretrage i filtera)
    pub count: usize,
    pub collapsed: bool,
}

// Cache of TorrentInfo by ID — updated on every refresh, used for Enter key (properties)
pub static TORRENT_INFO_CACHE: std::sync::LazyLock<Arc<Mutex<HashMap<i32, crate::transmission::TorrentInfo>>>> =
    std::sync::LazyLock::new(|| Arc::new(Mutex::new(HashMap::new())));

// Filter state — empty set means show all
pub static FILTER_STATE: std::sync::LazyLock<Arc<Mutex<HashSet<u8>>>> =
    std::sync::LazyLock::new(|| Arc::new(Mutex::new(HashSet::new())));

/// Returns true if torrent passes current filter (with labels support for pending).
/// Empty filter = show all.
pub fn torrent_matches_filter_with_labels(status: i32, labels: &[String]) -> bool {
    FILTER_STATE
        .lock()
        .map(|filter| torrenter_core::filter::matches_filter(&filter, status, labels))
        .unwrap_or(true)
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

/// Svi torrenti iz poslednjeg osvežavanja (i oni koje filter sakriva)
pub fn cached_torrents() -> Vec<crate::transmission::TorrentInfo> {
    TORRENT_INFO_CACHE.lock().map(|c| c.values().cloned().collect()).unwrap_or_default()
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

// Sort, wanted stats and the pending queue live in torrenter-core (shared with Windows)
pub use torrenter_core::pending::*;
pub use torrenter_core::sections::{SortCriteria, SortDirection};

thread_local! {
    /// Download Later: ko čeka i koliko se torrenta preuzima (samo GTK thread)
    static WAITING: std::cell::RefCell<Waiting> = std::cell::RefCell::default();
}

/// Pre upisivanja liste (list_view.rs `update_torrents`): redovi čitaju odavde
pub fn update_waiting(torrents: &[crate::transmission::TorrentInfo]) {
    WAITING.set(Waiting::of(torrents));
}

/// Da li red ima dugme Download Later
pub fn can_download_later(torrent: &crate::transmission::TorrentInfo) -> bool {
    WAITING.with_borrow(|w| w.can_download_later(torrent))
}

/// "Waiting for 1 download to finish"
pub fn waiting_text(torrent_id: i32) -> String {
    WAITING.with_borrow(|w| w.text(torrent_id))
}
