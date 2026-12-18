//! Pending queue: a stopped torrent with the label "pending:<target>:<queue position>"
//! starts by itself when the number of downloading torrents drops to its target.

use crate::client::{get_transmission_client, update_client_session_id};
use crate::transmission::TorrentInfo;
use std::sync::atomic::{AtomicI32, Ordering};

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

// Track previous active and pending counts to detect new torrents being added
static PREVIOUS_ACTIVE_COUNT: AtomicI32 = AtomicI32::new(0);
static PREVIOUS_PENDING_COUNT: AtomicI32 = AtomicI32::new(0);

/// Checks if any pending torrents should be started based on queue system
/// Each pending torrent has its own target (stored in label: "pending:target:queue_position")
/// Only the first torrent in queue (queue_position=0) checks its target
pub async fn check_and_start_auto_resume(url: &str, torrents: &[TorrentInfo]) {
    // Count CURRENTLY active DOWNLOADING torrents (status 4, NOT pending)
    let current_active = torrents
        .iter()
        .filter(|t| {
            // Count only downloading torrents (not pending)
            t.status == 4 && !has_pending_label(&t.labels)
        })
        .count() as i32;

    // Find all pending torrents
    let mut pending_torrents: Vec<&TorrentInfo> = torrents
        .iter()
        .filter(|t| t.status == 0 && has_pending_label(&t.labels))
        .collect();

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

    // Sort by queue_position (first in queue = queue_position 0)
    pending_torrents.sort_by_key(|t| {
        extract_pending_queue_position(&t.labels).unwrap_or(999)
    });

    // Get FIRST torrent in queue (queue_position = 0)
    if let Some(first_pending) = pending_torrents.first() {
        let queue_pos = extract_pending_queue_position(&first_pending.labels).unwrap_or(-1);

        // Only check if it's truly first in queue
        if queue_pos == 0 {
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
}
