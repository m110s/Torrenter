//! Download Later: a stopped torrent with the label "pending:<target>:<queue position>" waits
//! (section "Waiting") and starts by itself when the number of downloading torrents drops to
//! its target. The label is stored in Transmission, so its name stays as it was.

use crate::client::{get_transmission_client, update_client_session_id};
use crate::transmission::TorrentInfo;
use std::collections::HashMap;
use std::sync::atomic::{AtomicI32, Ordering};
use std::time::{Duration, Instant};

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

/// Downloading now, not counting the torrents that wait
fn downloading_count(torrents: &[TorrentInfo]) -> i32 {
    torrents.iter().filter(|t| t.status == 4 && !has_pending_label(&t.labels)).count() as i32
}

/// Torrents that wait, in the order in which they will start
fn waiting_in_order(torrents: &[TorrentInfo]) -> Vec<&TorrentInfo> {
    let mut waiting: Vec<&TorrentInfo> = torrents.iter().filter(|t| t.status == 0 && has_pending_label(&t.labels)).collect();
    waiting.sort_by_key(|t| extract_pending_queue_position(&t.labels).unwrap_or(999));
    waiting
}

/// What the list shows about Download Later (computed once per refresh)
#[derive(Debug, Clone, Default)]
pub struct Waiting {
    downloading: i32,
    /// Torrent → how many downloads have to finish before it starts
    turns: HashMap<i32, i32>,
}

impl Waiting {
    pub fn of(torrents: &[TorrentInfo]) -> Self {
        let downloading = downloading_count(torrents);
        let mut active = downloading;
        let mut finished = 0;
        let mut turns = HashMap::new();
        for t in waiting_in_order(torrents) {
            let target = extract_pending_target(&t.labels).unwrap_or(active - 1);
            finished += (active - target).max(0);
            turns.insert(t.id, finished);
            // It starts when `target` are left, and then it is one of them
            active = active.min(target) + 1;
        }
        Self { downloading, turns }
    }

    /// Waiting makes sense only while something else is downloading too
    pub fn can_download_later(&self, t: &TorrentInfo) -> bool {
        t.status == 4 && self.downloading >= 2
    }

    /// Text of a row in the section "Waiting"
    pub fn text(&self, id: i32) -> String {
        match self.turns.get(&id).copied().unwrap_or(0) {
            0 => "About to start".to_string(),
            1 => "Waiting for 1 download to finish".to_string(),
            n => format!("Waiting for {n} downloads to finish"),
        }
    }
}

// Track previous active and pending counts to detect new torrents being added
static PREVIOUS_ACTIVE_COUNT: AtomicI32 = AtomicI32::new(0);
static PREVIOUS_PENDING_COUNT: AtomicI32 = AtomicI32::new(0);

/// Checks if any pending torrents should be started based on queue system
/// Each pending torrent has its own target (stored in label: "pending:target:queue_position")
/// Only the first torrent in queue (queue_position=0) checks its target
pub async fn check_and_start_auto_resume(url: &str, torrents: &[TorrentInfo]) {
    // Count CURRENTLY active DOWNLOADING torrents (status 4, NOT pending)
    let current_active = downloading_count(torrents);

    // Find all pending torrents
    let pending_torrents = waiting_in_order(torrents);

    if pending_torrents.is_empty() {
        // Reset previous counts ako nema pending torrenta
        PREVIOUS_ACTIVE_COUNT.store(current_active, Ordering::SeqCst);
        PREVIOUS_PENDING_COUNT.store(0, Ordering::SeqCst);
        return;
    }

    // Proveri da li je broj aktivnih PORASTAO (novi torrent dodat)
    let previous_active = PREVIOUS_ACTIVE_COUNT.load(Ordering::SeqCst);
    let previous_pending = PREVIOUS_PENDING_COUNT.load(Ordering::SeqCst);
    let current_pending = pending_torrents.len() as i32;

    // Razlikuj: pending→active vs novi torrent dodat
    // - Pending→Active: pending_count OPADA, active_count RASTE (ne povećavaj target - prirodan prelaz)
    // - Novi torrent ili RUČNO startovan pending: pending_count OSTAJE ISTI, active_count RASTE (povećaj target)
    // NAPOMENA: Ručno startovanje pending-a direktno povećava target u Start akciji, ovde samo detektujemo nove torrente
    if previous_active > 0 && current_active > previous_active {
        // Proveri da li se pending COUNT smanjio
        let pending_decreased = current_pending < previous_pending;

        if !pending_decreased {
            // Pending count nije opao → znači NOVI torrent dodat (ne pending→active)
            let increase = current_active - previous_active;
            println!("🆕 Detected {} new active torrent(s) added. Increasing all pending targets by {}", increase, increase);

            // Povećaj target SVIM pending torrentima
            if let Ok(mut client) = get_transmission_client(url) {
                for pending_torrent in &pending_torrents {
                    if let Some(old_target) = extract_pending_target(&pending_torrent.labels) {
                        if let Some(queue_pos) = extract_pending_queue_position(&pending_torrent.labels) {
                            let new_target = old_target + increase;
                            let new_label = create_pending_label(new_target, queue_pos);

                            if let Err(e) = client.set_torrent_labels(pending_torrent.id, vec![new_label]).await {
                                eprintln!("Failed to update target for pending torrent {}: {}", pending_torrent.id, e);
                            } else {
                                println!("   Updated pending torrent {} target: {} → {}", pending_torrent.id, old_target, new_target);
                            }
                        }
                    }
                }

                // Update session ID if changed
                if let Some(session_id) = &client.session_id {
                    update_client_session_id(url, session_id.clone());
                }
            }
        } else {
            println!("📊 Pending→Active transition detected (active: {} → {}, pending: {} → {})",
                     previous_active, current_active, previous_pending, current_pending);
        }
    }

    // Ažuriraj previous counts
    PREVIOUS_ACTIVE_COUNT.store(current_active, Ordering::SeqCst);
    PREVIOUS_PENDING_COUNT.store(current_pending, Ordering::SeqCst);

    // The first in order starts, whatever its position says: when the torrent before it was
    // removed, nobody has position 0 any more
    if let Some(first_pending) = pending_torrents.first() {
        let target = extract_pending_target(&first_pending.labels).unwrap_or(-1);

        // Check if it's time to activate this torrent
        if current_active <= target {
            println!("✅ Activating first pending torrent: {} (ID: {}) - target met ({} <= {})",
                     first_pending.name, first_pending.id, current_active, target);

            // Activate the torrent
            if let Ok(mut client) = get_transmission_client(url) {
                // Remove pending label
                if let Err(e) = client.set_torrent_labels(first_pending.id, vec![]).await {
                    eprintln!("Failed to remove pending label from torrent {}: {}", first_pending.id, e);
                    return;
                }

                // Start torrent
                if let Err(e) = client.set_torrent_action(first_pending.id, "torrent-start").await {
                    eprintln!("Failed to start pending torrent {}: {}", first_pending.id, e);
                    return;
                }

                // Decrement queue_position for ALL OTHER pending torrents
                for other_pending in pending_torrents.iter().skip(1) {
                    if let Some(old_target) = extract_pending_target(&other_pending.labels) {
                        if let Some(old_queue_pos) = extract_pending_queue_position(&other_pending.labels) {
                            let new_queue_pos = old_queue_pos - 1;
                            let new_label = create_pending_label(old_target, new_queue_pos);

                            if let Err(e) = client.set_torrent_labels(other_pending.id, vec![new_label]).await {
                                eprintln!("Failed to update queue position for torrent {}: {}", other_pending.id, e);
                            }
                        }
                    }
                }

                println!("✅ Pending torrent activated: {} (ID: {})", first_pending.name, first_pending.id);

                // Update session ID if changed
                if let Some(session_id) = &client.session_id {
                    update_client_session_id(url, session_id.clone());
                }
            }
        }
    }
}

/// Left click on ⏸ / ▶. Starting a pending torrent removes its label; every other pending
/// torrent gets target + 1 (one more is active) and moves up when it was behind this one.
pub async fn start_stop(url: &str, torrent_id: i32, start: bool, has_pending: bool) -> anyhow::Result<()> {
    let mut client = get_transmission_client(url)?;
    if start && has_pending {
        let all = client.get_torrents_light().await?;
        let started_pos = all
            .iter()
            .find(|t| t.id == torrent_id)
            .and_then(|t| extract_pending_queue_position(&t.labels));
        if let Err(e) = client.set_torrent_labels(torrent_id, vec![]).await {
            eprintln!("Failed to remove pending label from torrent {}: {}", torrent_id, e);
        }
        for other in all.iter().filter(|t| t.id != torrent_id && has_pending_label(&t.labels)) {
            let (Some(target), Some(pos)) =
                (extract_pending_target(&other.labels), extract_pending_queue_position(&other.labels))
            else {
                continue;
            };
            let pos = match started_pos {
                Some(started) if pos > started => pos - 1,
                _ => pos,
            };
            if let Err(e) = client.set_torrent_labels(other.id, vec![create_pending_label(target + 1, pos)]).await {
                eprintln!("❌ Failed to update pending torrent {}: {}", other.id, e);
            }
        }
    }
    let action = if start { "torrent-start" } else { "torrent-stop" };
    let result = client.set_torrent_action(torrent_id, action).await;
    if let Some(session_id) = &client.session_id {
        update_client_session_id(url, session_id.clone());
    }
    result
}

/// Space stops and starts the selected torrent, so a key that is held down must count once
/// (the system repeats it, at first after up to a second).
#[derive(Default)]
pub struct KeyGuard(Option<Instant>);

impl KeyGuard {
    /// False while the key is held
    pub fn press(&mut self) -> bool {
        self.press_at(Instant::now())
    }

    pub fn release(&mut self) {
        self.0 = None;
    }

    /// The release can be lost (a dialog opened meanwhile): the key is free after a pause too
    fn press_at(&mut self, now: Instant) -> bool {
        let held = self.0.is_some_and(|last| now.duration_since(last) < Duration::from_millis(1100));
        self.0 = Some(now);
        !held
    }
}

/// Shown when [`download_later`] is blocked
pub const LATER_BLOCKED: &str = "Download Later needs at least two downloading torrents";

/// Download Later: stop a downloading torrent and put it at the end of the ones that wait.
/// Needs at least 2 downloading torrents — returns Ok(false) when blocked.
pub async fn download_later(url: &str, torrent_id: i32) -> anyhow::Result<bool> {
    let mut client = get_transmission_client(url)?;
    let all = client.get_torrents_light().await?;
    let total_active = downloading_count(&all);
    if total_active < 2 {
        eprintln!("⚠️ Pending blocked: needs at least 2 downloading (now {})", total_active);
        return Ok(false);
    }

    let existing: Vec<&TorrentInfo> = all.iter().filter(|t| has_pending_label(&t.labels)).collect();
    // Behind the last one; positions can have gaps (a waiting torrent was removed)
    let queue_position = existing.iter().filter_map(|t| extract_pending_queue_position(&t.labels)).max().map_or(0, |last| last + 1);
    // One more waits → every existing pending torrent waits for one less active
    for p in &existing {
        if let (Some(target), Some(pos)) =
            (extract_pending_target(&p.labels), extract_pending_queue_position(&p.labels))
        {
            if let Err(e) = client.set_torrent_labels(p.id, vec![create_pending_label(target - 1, pos)]).await {
                eprintln!("Failed to update pending label for torrent {}: {}", p.id, e);
            }
        }
    }

    client.set_torrent_action(torrent_id, "torrent-stop").await?;
    // -1: this one goes to pending, -1: it waits until one more finishes
    let target = total_active - 2;
    client.set_torrent_labels(torrent_id, vec![create_pending_label(target, queue_position)]).await?;
    println!("✅ Torrent {} sent to pending queue (target={}, queue_position={})", torrent_id, target, queue_position);

    if let Some(session_id) = &client.session_id {
        update_client_session_id(url, session_id.clone());
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn torrent(id: i32, status: i32, label: Option<&str>) -> TorrentInfo {
        serde_json::from_value(serde_json::json!({
            "id": id, "name": "Test", "status": status, "percentDone": 0.5, "totalSize": 100,
            "rateDownload": 0, "rateUpload": 0, "downloadedEver": 0, "uploadedEver": 0, "hashString": "", "labels": label.into_iter().collect::<Vec<_>>(),
        }))
        .unwrap()
    }

    #[test]
    fn how_many_downloads_have_to_finish() {
        // Two are downloading, two wait: each needs one more to finish
        let torrents = [torrent(1, 4, None), torrent(2, 4, None), torrent(3, 0, Some("pending:1:1")), torrent(4, 0, Some("pending:1:0"))];
        let waiting = Waiting::of(&torrents);
        assert_eq!(waiting.text(4), "Waiting for 1 download to finish");
        assert_eq!(waiting.text(3), "Waiting for 2 downloads to finish");
        assert!(waiting.can_download_later(&torrents[0]));
        assert!(!waiting.can_download_later(&torrents[3]));
    }

    #[test]
    fn a_held_key_counts_once() {
        let mut guard = KeyGuard::default();
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        assert!(guard.press_at(at(0)));
        assert!(!guard.press_at(at(1000)));
        assert!(!guard.press_at(at(1030)));
        guard.release();
        assert!(guard.press_at(at(1100)));
        // The release was lost
        assert!(guard.press_at(at(3000)));
    }

    #[test]
    fn a_gap_in_positions_and_the_last_download() {
        let torrents = [torrent(1, 4, None), torrent(3, 0, Some("pending:1:2")), torrent(5, 6, None)];
        assert_eq!(waiting_in_order(&torrents)[0].id, 3);
        let waiting = Waiting::of(&torrents);
        assert_eq!(waiting.text(3), "About to start");
        assert!(!waiting.can_download_later(&torrents[0]));
    }
}
