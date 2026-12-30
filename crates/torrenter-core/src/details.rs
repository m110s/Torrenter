//! Properties texts and parsed lists without UI (Info status, Peers, Trackers, Health),
//! taken from the GTK Properties tabs. Used by the Windows version.

use crate::health::Dot;
use crate::config::AppConfig;
use crate::live::StatusBadge;
use crate::transmission::{AltSpeed, TorrentInfo};

/// Status as in Properties › Info
pub fn status_text(status: i32) -> &'static str {
    match status {
        0 => "Stopped",
        1 => "Verify waiting",
        2 => "Verifying",
        3 => "Download waiting",
        4 => "Downloading",
        5 => "Seed waiting",
        6 => "Seeding",
        _ => "Unknown",
    }
}

/// Row of a torrent whose data is being compared with the torrent file (Verify)
pub fn verify_text(t: &TorrentInfo) -> Option<String> {
    match t.status {
        1 => Some("waiting for its turn".into()),
        2 => Some(format!("{:.0}% checked", (t.recheck_progress * 100.0).floor())),
        _ => None,
    }
}

pub const VERIFY_ALL_TITLE: &str = "Verify All Torrents?";

/// Verify All reads every file again, so it asks first
pub fn verify_all_text(torrents: &[TorrentInfo]) -> String {
    let have: i64 = torrents.iter().map(|t| (t.total_size as f64 * t.percent_done) as i64).sum();
    format!(
        "Transmission will read {} from the disk, one torrent after another. This can take hours. \
         A torrent does not download or upload while it is being checked. Damaged parts are downloaded again.",
        crate::format_size(have)
    )
}

/// Row of a seed that sends nothing now: when somebody last took data from it. Until it sent
/// something after it finished, the last activity in Transmission is its own download.
pub fn last_upload(t: &TorrentInfo) -> String {
    let active = t.activity_date.unwrap_or(0);
    // The last piece and the end of the download are not written in the same second
    if active <= t.done_date.unwrap_or(0) + 60 {
        return if t.uploaded_ever > 0 { "no uploads since it finished" } else { "no uploads yet" }.to_string();
    }
    let ago = crate::formatting::format_time_ago(active);
    format!("last upload {}", if ago == "Just now" { "just now" } else { &ago })
}

/// When data last moved in either direction
pub fn last_active(t: &TorrentInfo) -> String {
    t.activity_date.filter(|d| *d > 0).map_or_else(|| "Never".to_string(), crate::formatting::format_time_ago)
}

/// Bandwidth priority (`bandwidthPriority`)
pub fn priority_text(priority: i32) -> &'static str {
    match priority {
        1 => "High",
        -1 => "Low",
        _ => "Normal",
    }
}

/// Uploaded / downloaded; there is no ratio before anything was downloaded
pub fn ratio_text(downloaded: i64, uploaded: i64) -> String {
    if downloaded > 0 { format!("Ratio {:.2}", uploaded as f64 / downloaded as f64) } else { "Ratio —".to_string() }
}

/// Header of the tracker list. Peers of a private torrent come only from its trackers.
pub fn tracker_summary(t: &TorrentInfo) -> String {
    let trackers = trackers(t);
    let private = if t.is_private { "Private • " } else { "" };
    if trackers.is_empty() {
        return format!("{private}No trackers");
    }
    format!("{private}{} of {} working", trackers.iter().filter(|t| t.working).count(), trackers.len())
}

/// Circle in front of the progress: 🟢 complete, 🟠 ≥ 50 %, 🟡 > 0, ⚪ 0
pub fn progress_circle(progress: f64) -> &'static str {
    if progress >= 1.0 {
        "🟢"
    } else if progress >= 0.5 {
        "🟠"
    } else if progress > 0.0 {
        "🟡"
    } else {
        "⚪"
    }
}

/// One peer for the Peers list
#[derive(Clone, Debug)]
pub struct Peer {
    pub address: String,
    pub client_name: String,
    pub progress: f64,
    pub rate_to_client: i64,
    pub rate_to_peer: i64,
}

impl Peer {
    pub fn is_seeder(&self) -> bool {
        self.progress >= 1.0
    }

    pub fn circle(&self) -> &'static str {
        progress_circle(self.progress)
    }
}

/// Peers sorted: seeders first, then by progress (descending)
pub fn peers(torrent: &TorrentInfo) -> Vec<Peer> {
    let mut list: Vec<Peer> = torrent
        .peers
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .map(|p| Peer {
            address: p.get("address").and_then(|a| a.as_str()).unwrap_or("Unknown").to_string(),
            client_name: p.get("clientName").and_then(|c| c.as_str()).filter(|c| !c.is_empty()).unwrap_or("Unknown Client").to_string(),
            progress: p.get("progress").and_then(|v| v.as_f64()).unwrap_or(0.0),
            rate_to_client: p.get("rateToClient").and_then(|v| v.as_i64()).unwrap_or(0),
            rate_to_peer: p.get("rateToPeer").and_then(|v| v.as_i64()).unwrap_or(0),
        })
        .collect();
    list.sort_by(|a, b| {
        b.is_seeder()
            .cmp(&a.is_seeder())
            .then(b.progress.partial_cmp(&a.progress).unwrap_or(std::cmp::Ordering::Equal))
    });
    list
}

/// IPv6 address shortened in the middle, so that the client name fits next to it
pub fn short_address(address: &str) -> String {
    let groups: Vec<&str> = address.split(':').collect();
    match groups[..] {
        [first, second, .., last] if address.len() > 20 => format!("{first}:{second}:…:{last}"),
        _ => address.to_string(),
    }
}

/// What is wrong with a torrent: (title, text, is it an error). The same as the badge in the
/// list, plus the tracker warning, which the list does not show.
pub fn problem(torrent: &TorrentInfo) -> Option<(&'static str, String, bool)> {
    if let Some(badge) = StatusBadge::of(torrent) {
        let is_error = matches!(badge, StatusBadge::Error(_));
        return Some((badge.label(), badge.tooltip(), is_error));
    }
    (!torrent.error_string.is_empty()).then(|| ("Tracker warning", torrent.error_string.clone(), false))
}

/// Tooltips of the legend in the Limits tab
pub const LEGEND_LIMIT: &str = "Shown in the list when a torrent has its own speed limit";
pub const LEGEND_TURTLE: &str = "Other limits for all torrents, turned on in the speed menu of the status bar";

/// Limits (KB/s) from Preferences: (download, upload)
pub fn global_limits(config: &AppConfig) -> (Option<u32>, Option<u32>) {
    (
        config.download_speed_enabled.then_some(config.max_download_speed),
        config.upload_speed_enabled.then_some(config.max_upload_speed),
    )
}

/// Limits (KB/s) that apply to the torrent now: the lower of its own and the global one
/// (or the turtle instead of the global one)
pub fn effective_limits(
    torrent: &TorrentInfo,
    global: (Option<u32>, Option<u32>),
    turtle: Option<AltSpeed>,
) -> (Option<u32>, Option<u32>) {
    let session = match turtle.filter(|t| t.enabled) {
        Some(turtle) => (Some(turtle.down), Some(turtle.up)),
        None => global,
    };
    let own_down = torrent.download_limit_enabled.then_some(torrent.download_limit);
    let own_up = torrent.upload_limit_enabled.then_some(torrent.upload_limit);
    let lowest = |a: Option<u32>, b: Option<u32>| a.into_iter().chain(b).min();
    (lowest(own_down, session.0), lowest(own_up, session.1))
}

/// One tracker for the Trackers list
#[derive(Clone, Debug)]
pub struct Tracker {
    pub id: i32,
    pub announce: String,
    pub working: bool,
    pub last_announce_time: i64,
    /// -1 = the tracker has not told
    pub seeders: i64,
    pub leechers: i64,
}

impl Tracker {
    /// The dot before its name
    pub fn dot(&self) -> Dot {
        (self.working || self.last_announce_time > 0).then_some(self.working).into()
    }

    /// Title and text of its row; `full` = the wide list of the Properties dialog
    pub fn texts(&self, full: bool) -> (String, String) {
        let count = |n: i64| if n < 0 { "–".to_string() } else { n.to_string() };
        let people = format!("Seeders: {} • Leechers: {}", count(self.seeders), count(self.leechers));
        let last = (self.last_announce_time > 0).then(|| crate::format_time_ago(self.last_announce_time));
        let announce = match last {
            Some(last) if full => format!("Last announce: {last} • {}", if self.working { "Working" } else { "Failed" }),
            Some(last) => last,
            None => "Not announced yet".to_string(),
        };
        (
            tracker_domain(&self.announce).to_string(),
            format!("{announce} • {people}"),
        )
    }
}

/// After "Delete" on trackers, next to the Undo button
pub fn trackers_removed_text(count: usize) -> String {
    if count == 1 { "Tracker removed".to_string() } else { format!("{count} trackers removed") }
}

pub fn trackers(torrent: &TorrentInfo) -> Vec<Tracker> {
    if let Some(stats) = torrent.tracker_stats.as_deref().filter(|s| !s.is_empty()) {
        return stats
            .iter()
            .map(|t| Tracker {
                id: t.get("id").and_then(|v| v.as_i64()).unwrap_or(-1) as i32,
                announce: t.get("announce").and_then(|v| v.as_str()).unwrap_or("Unknown").to_string(),
                working: t.get("lastAnnounceSucceeded").and_then(|v| v.as_bool()).unwrap_or(false),
                last_announce_time: t.get("lastAnnounceTime").and_then(|v| v.as_i64()).unwrap_or(0),
                seeders: t.get("seederCount").and_then(|v| v.as_i64()).unwrap_or(-1),
                leechers: t.get("leecherCount").and_then(|v| v.as_i64()).unwrap_or(-1),
            })
            .collect();
    }
    torrent
        .trackers
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .map(|t| Tracker {
            id: t.get("id").and_then(|v| v.as_i64()).unwrap_or(-1) as i32,
            announce: t.get("announce").and_then(|v| v.as_str()).unwrap_or("Unknown").to_string(),
            working: false,
            last_announce_time: 0,
            seeders: -1,
            leechers: -1,
        })
        .collect()
}

/// Host of an announce URL (`udp://tracker.example.org:1337/announce` → `tracker.example.org`)
pub fn tracker_domain(url: &str) -> String {
    let rest = url.split_once("://").map(|(_, r)| r).unwrap_or(url);
    let host = rest.split('/').next().unwrap_or(rest);
    host.rsplit_once(':').filter(|(_, port)| port.chars().all(|c| c.is_ascii_digit())).map(|(h, _)| h).unwrap_or(host).to_string()
}

/// Health › Peer Analysis
#[derive(Default, Clone, Copy, Debug)]
pub struct PeerAnalysis {
    pub total: usize,
    pub choking: usize,
    pub downloading: usize,
    pub encrypted: usize,
    pub via_dht: usize,
    pub via_pex: usize,
}

pub fn analyze_peers(torrent: &TorrentInfo) -> PeerAnalysis {
    let Some(peers) = &torrent.peers else { return PeerAnalysis::default() };
    let flag = |p: &serde_json::Value, key: &str| p.get(key).and_then(|v| v.as_bool()).unwrap_or(false);
    let mut a = PeerAnalysis { total: peers.len(), ..Default::default() };
    for p in peers {
        a.choking += flag(p, "clientIsChoked") as usize;
        a.downloading += flag(p, "isDownloadingFrom") as usize;
        a.encrypted += flag(p, "isEncrypted") as usize;
        if let Some(flags) = p.get("flagStr").and_then(|v| v.as_str()) {
            a.via_dht += flags.contains('H') as usize;
            a.via_pex += flags.contains('X') as usize;
        }
    }
    a
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn when_somebody_last_took_data() {
        let now = crate::clock::now();
        let text = |active: i64, done: i64, uploaded: i64| {
            last_upload(
                &serde_json::from_value(serde_json::json!({
                    "id": 1, "name": "Test", "status": 6, "percentDone": 1.0, "totalSize": 100,
                    "rateDownload": 0, "rateUpload": 0, "downloadedEver": 0, "hashString": "", "activityDate": active, "doneDate": done, "uploadedEver": uploaded,
                }))
                .unwrap(),
            )
        };
        assert_eq!(text(now - 3 * 86400, now - 9 * 86400, 50), "last upload 3 days ago");
        assert_eq!(text(now - 5, now - 9 * 86400, 50), "last upload just now");
        assert_eq!(text(now - 95 * 86400, 0, 50), "last upload 3 months ago");
        // The activity is its own download
        assert_eq!(text(now - 9 * 86400 + 2, now - 9 * 86400, 50), "no uploads since it finished");
        assert_eq!(text(0, 0, 0), "no uploads yet");
    }

    #[test]
    fn what_verify_says() {
        let torrent = |status: i32, checked: f64| -> TorrentInfo {
            serde_json::from_value(serde_json::json!({
                "id": 1, "name": "Test", "status": status, "percentDone": 0.5, "totalSize": 2_147_483_648i64, "recheckProgress": checked,
                "rateDownload": 0, "rateUpload": 0, "downloadedEver": 0, "uploadedEver": 0, "hashString": "",
            }))
            .unwrap()
        };
        assert_eq!(verify_text(&torrent(1, 0.0)).unwrap(), "waiting for its turn");
        assert_eq!(verify_text(&torrent(2, 0.999)).unwrap(), "99% checked");
        assert_eq!(verify_text(&torrent(6, 0.0)), None);
        // Only what is already on the disk is read
        assert!(verify_all_text(&[torrent(6, 0.0), torrent(0, 0.0)]).contains("2.0 GB"), "{}", verify_all_text(&[torrent(6, 0.0), torrent(0, 0.0)]));
    }

    #[test]
    fn ratio_needs_a_download() {
        assert_eq!(ratio_text(200, 640), "Ratio 3.20");
        assert_eq!(ratio_text(0, 640), "Ratio —");
    }

    #[test]
    fn private_is_written_next_to_the_trackers() {
        let text = |private: bool, stats: serde_json::Value| {
            tracker_summary(
                &serde_json::from_value(serde_json::json!({
                    "id": 1, "name": "Test", "status": 6, "percentDone": 1.0, "totalSize": 100, "rateDownload": 0,
                    "rateUpload": 0, "downloadedEver": 0, "uploadedEver": 0, "isPrivate": private, "trackerStats": stats,
                }))
                .unwrap(),
            )
        };
        let two = serde_json::json!([{ "id": 0, "lastAnnounceSucceeded": true }, { "id": 1, "lastAnnounceSucceeded": false }]);
        assert_eq!(text(false, two.clone()), "1 of 2 working");
        assert_eq!(text(true, two), "Private • 1 of 2 working");
        assert_eq!(text(false, serde_json::json!([])), "No trackers");
    }

    #[test]
    fn tracker_rows() {
        let mut tracker = Tracker {
            id: 1,
            announce: "udp://tracker.example.org:1337/announce".to_string(),
            working: true,
            last_announce_time: crate::clock::now(),
            seeders: 5,
            leechers: 0,
        };
        assert_eq!(
            tracker.texts(false),
            ("tracker.example.org".to_string(), "Just now • Seeders: 5 • Leechers: 0".to_string())
        );
        assert_eq!(tracker.texts(true).1, "Last announce: Just now • Working • Seeders: 5 • Leechers: 0");
        assert_eq!(tracker.dot(), Dot::Good);
        assert_eq!(Tracker { working: false, ..tracker.clone() }.dot(), Dot::Bad);
        tracker = Tracker { working: false, last_announce_time: 0, seeders: -1, leechers: -1, ..tracker };
        assert_eq!(tracker.texts(true).1, "Not announced yet • Seeders: – • Leechers: –");
        assert_eq!(tracker.dot(), Dot::Unknown);
    }

    #[test]
    fn domain() {
        assert_eq!(tracker_domain("udp://tracker.example.org:1337/announce"), "tracker.example.org");
        assert_eq!(tracker_domain("https://t.example.com/a/announce"), "t.example.com");
        assert_eq!(tracker_domain("http://[::1]:80/announce"), "[::1]");
        assert_eq!(tracker_domain("plain"), "plain");
    }

    #[test]
    fn long_ipv6_is_shortened_in_the_middle() {
        assert_eq!(short_address("45.145.165.65"), "45.145.165.65");
        assert_eq!(short_address("2001:db8::1"), "2001:db8::1");
        assert_eq!(short_address("2a02:8071:5b82:71c0:4c3d:9e1f:22aa:b317"), "2a02:8071:…:b317");
    }
}
