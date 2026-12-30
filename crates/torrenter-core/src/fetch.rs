//! The periodic fetch (every 2 s): light fields for all torrents, all fields only for
//! the selected one, peers only where some are connected, wanted-file sizes for torrents
//! with skipped files. ~57 KB for 65 torrents instead of ~1.2 MB with every field.

use crate::client::{get_transmission_client, update_client_session_id};
use crate::transmission::{AltSpeed, SessionStats, TorrentInfo};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

/// File lengths per torrent (they never change → fetched once)
static FILE_LENGTHS_CACHE: LazyLock<Mutex<HashMap<i32, Vec<i64>>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// One refresh: torrents, session stats, alternative speed limits (turtle)
pub struct Snapshot {
    pub torrents: Vec<TorrentInfo>,
    pub stats: Option<SessionStats>,
    pub alt_speed: Option<AltSpeed>,
}

/// Run on a Tokio runtime (reqwest needs its reactor)
pub async fn fetch_snapshot(url: &str, selected: Option<i32>) -> Result<Snapshot, String> {
    let mut client = get_transmission_client(url).map_err(|e| e.to_string())?;

    // 1. Light fields for all torrents
    let mut torrents = client.get_torrents_light().await.map_err(|e| e.to_string())?;

    // Magnets that only wait for their file list in the Choose Files dialog
    crate::choose::take_probes(&mut client, &mut torrents).await;

    // The rest at once: while the disk is busy, every round trip waits for the disk again
    // 2. All fields only for the selected torrent (sidebar "Selected Torrent", piece map)
    let selected = selected.filter(|id| torrents.iter().any(|t| t.id == *id));
    let details_ids: Vec<i32> = selected.into_iter().collect();

    // 3. Peers list only for torrents with connected peers (∙seeders ∙leechers in the list)
    let peer_ids: Vec<i32> = torrents
        .iter()
        .filter(|t| t.peers_connected > 0 && Some(t.id) != selected)
        .map(|t| t.id)
        .collect();

    // 4. Wanted statistics for torrents with skipped files (✴️).
    //    `sizeWhenDone` does NOT help: when a torrent has every piece, Transmission returns
    //    the full size. It needs the sum of wanted file lengths:
    //    - file lengths never change → fetched ONCE per torrent and cached
    //    - per-file progress (`fileStats`: numbers only, no names) every cycle
    let partial_ids: Vec<i32> = torrents
        .iter()
        .filter(|t| Some(t.id) != selected)
        .filter(|t| t.wanted.as_ref().is_some_and(|w| w.contains(&0)))
        .map(|t| t.id)
        .collect();
    let missing: Vec<i32> = {
        let cache = FILE_LENGTHS_CACHE.lock().unwrap();
        partial_ids.iter().copied().filter(|id| !cache.contains_key(id)).collect()
    };

    // Copies of the client share its connections
    let play = crate::play::plan(&torrents, selected);
    let [mut c1, mut c2, mut c3, mut c4, mut c5, mut c6] = std::array::from_fn(|_| client.clone());
    let (details, peers, files, file_stats, stats, (), alt_speed) = tokio::join!(
        c1.get_torrents_details_by_ids(&details_ids),
        c2.get_torrents_array_field(&peer_ids, "peers"),
        c3.get_torrents_array_field(&missing, "files"),
        c4.get_torrents_array_field(&partial_ids, "fileStats"),
        c5.get_session_stats(),
        crate::play::load(&mut c6, play),
        client.get_alt_speed(),
    );

    if let Some(detail) = details.ok().and_then(|d| d.into_iter().next()) {
        if let Some(t) = torrents.iter_mut().find(|t| t.id == detail.id) {
            *t = detail;
        }
    }
    if let Ok(mut peers) = peers {
        for t in torrents.iter_mut() {
            if let Some(p) = peers.remove(&t.id) {
                t.peers = Some(p);
            }
        }
    }
    {
        let mut cache = FILE_LENGTHS_CACHE.lock().unwrap();
        for (id, list) in files.unwrap_or_default() {
            let lengths = list
                .iter()
                .map(|f| f.get("length").and_then(|l| l.as_i64()).unwrap_or(0))
                .collect();
            cache.insert(id, lengths);
        }
        let mut file_stats = file_stats.unwrap_or_default();
        for t in torrents.iter_mut() {
            let (Some(file_stats), Some(lengths)) = (file_stats.remove(&t.id), cache.get(&t.id)) else {
                continue;
            };
            // Synthetic files list (no names) — enough for calculate_wanted_files_stats
            let files: Vec<serde_json::Value> = lengths
                .iter()
                .zip(file_stats.iter())
                .map(|(len, fs)| {
                    serde_json::json!({
                        "length": len,
                        "bytesCompleted": fs.get("bytesCompleted").and_then(|b| b.as_i64()).unwrap_or(0),
                    })
                })
                .collect();
            t.files = Some(files);
        }
    }

    crate::play::attach(&mut torrents);

    let stats = stats.ok();
    if let Some(all_time) = stats.as_ref().and_then(|s| s.cumulative_stats.as_ref()) {
        crate::history::record(url, all_time.downloaded_bytes, all_time.uploaded_bytes);
    }
    let alt_speed = alt_speed.ok();
    crate::fixes::check_if_old(&mut client, url, &torrents).await;

    if let Some(session_id) = &client.session_id {
        update_client_session_id(url, session_id.clone());
    }

    Ok(Snapshot { torrents, stats, alt_speed })
}
