//! Why a torrent is slow or does not download, in one line, with the action that helps.
//! Also the numbers about its swarm (Info) and the seeding goal (Limits).

use crate::details::{problem, trackers};
use crate::live::StatusBadge;
use crate::speed_limit;
use crate::transmission::{AltSpeed, TorrentInfo};

/// At this share of a limit the limit is what holds the speed
const AT_LIMIT: f64 = 0.9;
/// Below this speed (B/s) the text says how few peers are sending
const SLOW: i64 = 100_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Error,
    Warning,
    /// Nothing is broken: a queue, a limit, too few peers
    Note,
}

/// What the button next to the reason does
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fix {
    /// Start without waiting in the queue (`torrent-start-now`)
    StartNow,
    /// Start a torrent that stopped because of an error
    TryAgain,
    /// Ask the trackers for more peers (`torrent-reannounce`)
    AskAgain,
    /// Opens the torrent's own limits
    TorrentLimits,
    /// Opens the speed menu
    SpeedMenu,
    TurtleOff,
}

impl Fix {
    pub fn label(self) -> &'static str {
        match self {
            Fix::StartNow => "Start Now",
            Fix::TryAgain => "Try Again",
            Fix::AskAgain => "Ask Again",
            Fix::TorrentLimits | Fix::SpeedMenu => "Change",
            Fix::TurtleOff => "Turn Off",
        }
    }

    pub fn tooltip(self) -> &'static str {
        match self {
            Fix::StartNow => "Download now, without waiting in the queue",
            Fix::TryAgain => "Start the torrent again",
            Fix::AskAgain => "Ask the trackers for more peers",
            Fix::TorrentLimits => "Show the limits of this torrent",
            Fix::SpeedMenu => "Show the speed limits for all torrents",
            Fix::TurtleOff => "Turn off the slower limits for all torrents",
        }
    }

    /// The RPC method, for those that are one call for this torrent
    pub fn method(self) -> Option<&'static str> {
        match self {
            Fix::StartNow => Some("torrent-start-now"),
            Fix::TryAgain => Some("torrent-start"),
            Fix::AskAgain => Some("torrent-reannounce"),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Reason {
    /// One line under the torrent's name
    pub text: String,
    /// The whole explanation, for the tooltip
    pub detail: String,
    pub level: Level,
    pub fix: Option<Fix>,
}

impl Reason {
    fn new(level: Level, text: impl Into<String>, detail: impl Into<String>, fix: impl Into<Option<Fix>>) -> Option<Self> {
        Some(Self { level, text: text.into(), detail: detail.into(), fix: fix.into() })
    }
}

/// What applies to all torrents together
#[derive(Clone, Debug, Default)]
pub struct Session {
    /// Download speed of all torrents (B/s)
    pub download: i64,
    /// Queue positions of the torrents that wait for their turn
    pub waiting: Vec<i64>,
    /// Limits from Preferences, KB/s: (download, upload)
    pub limits: (Option<u32>, Option<u32>),
    pub turtle: Option<AltSpeed>,
}

impl Session {
    pub fn new(torrents: &[TorrentInfo], limits: (Option<u32>, Option<u32>), turtle: Option<AltSpeed>) -> Self {
        Self {
            download: torrents.iter().map(|t| t.rate_download).sum(),
            waiting: torrents.iter().filter(|t| t.status == 3).map(|t| t.queue_position).collect(),
            limits,
            turtle,
        }
    }

    /// `queuePosition` also counts the torrents that already download
    fn place(&self, t: &TorrentInfo) -> usize {
        self.waiting.iter().filter(|p| **p < t.queue_position).count() + 1
    }
}

/// `None` = there is nothing to explain
pub fn why(t: &TorrentInfo, session: &Session) -> Option<Reason> {
    if let Some(badge) = StatusBadge::of(t) {
        let known = |level, fix: Option<Fix>| Reason::new(level, format!("{}: {}", badge.label(), badge.tooltip()), badge.tooltip(), fix);
        match badge {
            StatusBadge::Error(_) => {
                let fix = if t.error == 3 { Some(Fix::TryAgain).filter(|_| t.status == 0) } else { Some(Fix::AskAgain) };
                return known(Level::Error, fix);
            }
            StatusBadge::Verifying => return known(Level::Note, None),
            StatusBadge::Metadata(_) => return known(Level::Note, Fix::AskAgain.into()),
            StatusBadge::Stalled => {}
        }
    }
    match t.status {
        3 => Reason::new(
            Level::Note,
            match session.place(t) {
                1 => "Next in the queue".to_string(),
                place => format!("Number {place} in the queue"),
            },
            "Transmission downloads only a few torrents at the same time. This one starts when a place is free.",
            Fix::StartNow,
        ),
        5 => Reason::new(Level::Note, "In the queue for seeding", "This torrent starts seeding when a place is free.", Fix::StartNow),
        4 => limit(t, session).or_else(|| few_peers(t)).or_else(|| warning(t)),
        _ => warning(t),
    }
}

/// A tracker warning: the torrent works
fn warning(t: &TorrentInfo) -> Option<Reason> {
    let (title, text, _) = problem(t)?;
    Reason::new(Level::Warning, format!("{title}: {text}"), text, Fix::AskAgain)
}

fn limit(t: &TorrentInfo, session: &Session) -> Option<Reason> {
    // Transmission: 1 KB = 1000 B
    let reached = |speed: i64, limit: u32| speed as f64 >= limit as f64 * 1000. * AT_LIMIT;
    let own = t.download_limit_enabled.then_some(t.download_limit);
    if let Some(limit) = own.filter(|l| reached(t.rate_download, *l)) {
        let limit = speed_limit::text(limit);
        return Reason::new(
            Level::Note,
            format!("At its own limit of {limit}"),
            format!("This torrent may download at most {limit}."),
            Fix::TorrentLimits,
        );
    }
    if let Some(turtle) = session.turtle.filter(|t| t.enabled) {
        let limit = speed_limit::text(turtle.down);
        return reached(session.download, turtle.down)
            .then(|| {
                Reason::new(
                    Level::Note,
                    format!("Turtle mode: at most {limit}"),
                    format!("Turtle mode is on: all torrents together may download at most {limit}."),
                    Fix::TurtleOff,
                )
            })
            .flatten();
    }
    let global = session.limits.0.filter(|l| reached(session.download, *l))?;
    let limit = speed_limit::text(global);
    Reason::new(
        Level::Note,
        format!("At the limit of {limit} for all"),
        format!("All torrents together may download at most {limit}."),
        Fix::SpeedMenu,
    )
}

fn few_peers(t: &TorrentInfo) -> Option<Reason> {
    let trackers = trackers(t);
    let answers = trackers.iter().any(|t| t.working);
    let asked = trackers.iter().any(|t| t.last_announce_time > 0);
    let peers = t.peers_connected;
    if t.rate_download > 0 {
        let sending = t.peers_sending_to_us;
        return (t.rate_download < SLOW && peers > 0)
            .then(|| {
                Reason::new(
                    Level::Note,
                    format!("Slow: {sending} of {peers} peers are sending"),
                    "Only a few of the connected peers are sending data. More peers can help.",
                    Fix::AskAgain,
                )
            })
            .flatten();
    }
    if peers == 0 {
        if asked && !answers {
            return Reason::new(
                Level::Warning,
                "No tracker answers",
                "None of the trackers of this torrent answers, so there is nobody to download from. Peers can still be found in other ways, but it takes longer.",
                Fix::AskAgain,
            );
        }
        if answers && trackers.iter().all(|t| t.seeders <= 0) {
            return Reason::new(
                Level::Warning,
                "Nobody has the whole torrent",
                "The trackers do not know anyone who has the whole torrent right now. It continues when somebody comes back.",
                Fix::AskAgain,
            );
        }
        return Reason::new(Level::Note, "Looking for peers…", "The torrent is not connected to anyone yet.", Fix::AskAgain);
    }
    if let Some(found) = found(t).filter(|f| *f < 1.) {
        return Reason::new(
            Level::Warning,
            format!("Parts are missing: {} found", percent(found)),
            format!("The {peers} connected peers have only {} of what this torrent still needs. The rest arrives when somebody who has it connects.", percent(found)),
            Fix::AskAgain,
        );
    }
    Reason::new(
        Level::Note,
        if peers == 1 { "The connected peer is not sending".to_string() } else { format!("None of {peers} peers is sending") },
        "The connected peers are not sending data right now. They choose whom to serve, and the turn may come soon.",
        Fix::AskAgain,
    )
}

// ── Swarm ───────────────────────────────────────────────────────────────────

/// Seeders and leechers of the whole swarm, as the best informed tracker counts them (trackers
/// count the same people, so the numbers are not added). `None` = no tracker has answered.
pub fn swarm(t: &TorrentInfo) -> Option<(i64, i64)> {
    let trackers = trackers(t);
    let told = || trackers.iter().filter(|t| t.working && t.seeders >= 0);
    Some((told().map(|t| t.seeders).max()?, told().map(|t| t.leechers.max(0)).max()?))
}

/// Half of the sidebar is narrow: "1.2k seed • 340 leech"; the title has the exact sum
fn people_text(seeders: i64, leechers: i64) -> String {
    let short = |n: i64| match n {
        ..1000 => n.to_string(),
        1000..10_000 => format!("{:.1}k", (n / 100) as f64 / 10.0),
        _ => format!("{}k", n / 1000),
    };
    format!("{} seed • {} leech", short(seeders), short(leechers))
}

/// Title and text of the Swarm tile: "Swarm: 52", "50 seed • 2 leech"
pub fn swarm_tile(t: &TorrentInfo) -> (String, String) {
    swarm(t).map_or_else(
        || ("Swarm".to_string(), "Unknown".to_string()),
        |(seeders, leechers)| (format!("Swarm: {}", seeders + leechers), people_text(seeders, leechers)),
    )
}

/// Title and text of the Connected tile, the same way: how many of them we are connected to
pub fn connected_tile(t: &TorrentInfo) -> (String, String) {
    let total = i64::from(t.peers_connected);
    if total == 0 {
        return ("Connected".to_string(), "No peers".to_string());
    }
    let text = crate::wanted::peer_counts(t).map_or_else(
        || "—".to_string(),
        |(seeders, _)| people_text(seeders as i64, (total - seeders as i64).max(0)),
    );
    (format!("Connected: {total}"), text)
}

/// Share (0–1) of what is still needed that the connected peers have
fn found(t: &TorrentInfo) -> Option<f64> {
    (t.left_until_done > 0).then(|| (t.desired_available as f64 / t.left_until_done as f64).clamp(0., 1.))
}

/// 0.997 is not "100 %" while something is missing
fn percent(share: f64) -> String {
    format!("{:.0}%", if share < 1. { (share * 100.).floor() } else { 100. })
}

/// How many copies of the rest of the torrent the connected peers have; below one, which part
pub fn availability_text(t: &TorrentInfo) -> String {
    if t.left_until_done == 0 && t.size_when_done > 0 {
        return "Complete".to_string();
    }
    if t.peers_connected == 0 {
        return if t.status == 4 { "0% found".to_string() } else { "Unknown".to_string() };
    }
    if let Some(found) = found(t).filter(|f| *f < 1.) {
        return format!("{} found", percent(found));
    }
    // -1 = we have the piece
    let missing: Vec<i32> = t.availability.iter().flatten().copied().filter(|n| *n >= 0).collect();
    let Some(least) = missing.iter().min() else { return "Unknown".to_string() };
    let above = missing.iter().filter(|n| *n > least).count();
    format!("{:.1} copies", *least as f64 + above as f64 / missing.len() as f64)
}

pub const CONNECTED_TIP: &str = "Peers this torrent is connected to right now";
pub const SWARM_TIP: &str = "Everybody who shares this torrent, as the trackers count them:\nseeders have all of it, leechers are still downloading";
pub const AVAILABILITY_TIP: &str = "How many copies of the rest of this torrent the connected peers have.\nBelow 100%, some parts cannot be downloaded right now";

/// "2h 5m • 18:42": how long, and when that is
pub fn eta_text(eta: i64) -> String {
    let text = crate::wanted::format_eta(eta);
    if (1..crate::wanted::LONG_ETA).contains(&eta) { format!("{} • {}", text, crate::clock::finish(crate::clock::now(), eta)) } else { text }
}

// ── Seeding goal ────────────────────────────────────────────────────────────

/// Up to which ratio a torrent seeds (Transmission stops it there)
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SeedGoal {
    /// As set in Preferences
    Default,
    Ratio(f64),
    Forever,
}

impl SeedGoal {
    /// Choices for one torrent; Preferences offers those without `Default`
    pub const ALL: [SeedGoal; 5] =
        [SeedGoal::Default, SeedGoal::Ratio(1.), SeedGoal::Ratio(2.), SeedGoal::Ratio(3.), SeedGoal::Forever];

    pub fn of(t: &TorrentInfo) -> Self {
        match t.seed_ratio_mode {
            1 => SeedGoal::Ratio(t.seed_ratio_limit),
            2 => SeedGoal::Forever,
            _ => SeedGoal::Default,
        }
    }

    pub fn from_session(limited: bool, ratio: f64) -> Self {
        if limited { SeedGoal::Ratio(ratio) } else { SeedGoal::Forever }
    }

    /// Position in `ALL`; `None` = a ratio set in some other client
    pub fn index(self) -> Option<usize> {
        Self::ALL.iter().position(|g| *g == self)
    }

    pub fn label(self) -> String {
        match self {
            SeedGoal::Default => "Default".to_string(),
            SeedGoal::Ratio(ratio) => format!("{ratio}×"),
            SeedGoal::Forever => "∞".to_string(),
        }
    }

    pub fn tooltip(self) -> String {
        match self {
            SeedGoal::Default => if cfg!(windows) { "As set in Settings › Downloads" } else { "As set in Preferences › Downloads" }.to_string(),
            SeedGoal::Ratio(ratio) => format!("Stop when {ratio}× of the torrent's size is uploaded"),
            SeedGoal::Forever => "Seed until you stop it".to_string(),
        }
    }

    /// Arguments of `torrent-set`, without `ids`
    pub fn torrent_arguments(self) -> serde_json::Value {
        match self {
            SeedGoal::Default => serde_json::json!({ "seedRatioMode": 0 }),
            SeedGoal::Ratio(ratio) => serde_json::json!({ "seedRatioMode": 1, "seedRatioLimit": ratio }),
            SeedGoal::Forever => serde_json::json!({ "seedRatioMode": 2 }),
        }
    }

    /// Arguments of `session-set`
    pub fn session_arguments(self) -> serde_json::Value {
        match self {
            SeedGoal::Ratio(ratio) => serde_json::json!({ "seedRatioLimited": true, "seedRatioLimit": ratio }),
            _ => serde_json::json!({ "seedRatioLimited": false }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_date_for_a_download_that_almost_stands_still() {
        assert_eq!(eta_text(4_083_004_800), "Over a year");
        assert!(eta_text(200 * 86_400).starts_with("200d 0h • "));
        assert_eq!(eta_text(0), "Complete");
        assert_eq!(eta_text(-1), "Unknown");
    }

    fn torrent(extra: serde_json::Value) -> TorrentInfo {
        let mut json = serde_json::json!({
            "id": 1, "name": "t", "status": 4, "percentDone": 0.5, "rateDownload": 0, "rateUpload": 0,
            "totalSize": 1000, "sizeWhenDone": 1000, "leftUntilDone": 500, "desiredAvailable": 500,
            "downloadedEver": 0, "uploadedEver": 0, "metadataPercentComplete": 1.0, "peersConnected": 3
        });
        json.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        serde_json::from_value(json).unwrap()
    }

    fn tracker(works: bool, seeders: i64) -> serde_json::Value {
        serde_json::json!({ "id": 0, "announce": "udp://t.example.org/announce", "lastAnnounceSucceeded": works,
            "lastAnnounceTime": 5, "seederCount": seeders, "leecherCount": 4 })
    }

    fn fix(extra: serde_json::Value, session: Session) -> Option<Fix> {
        why(&torrent(extra), &session).and_then(|r| r.fix)
    }

    #[test]
    fn a_fast_or_finished_torrent_needs_no_explanation() {
        let none = Session::default();
        assert_eq!(why(&torrent(serde_json::json!({ "rateDownload": 900_000 })), &none), None);
        assert_eq!(why(&torrent(serde_json::json!({ "status": 6 })), &none), None);
        assert_eq!(why(&torrent(serde_json::json!({ "status": 0 })), &none), None);
    }

    #[test]
    fn the_nearest_limit_is_the_reason() {
        let session = Session { download: 960_000, limits: (Some(1000), None), ..Default::default() };
        let fast = serde_json::json!({ "rateDownload": 480_000 });
        assert_eq!(fix(fast.clone(), session.clone()), Some(Fix::SpeedMenu));
        assert_eq!(fix(fast.clone(), Session { download: 500_000, ..session.clone() }), None);
        let turtle = Some(AltSpeed { enabled: true, down: 1000, up: 40 });
        assert_eq!(fix(fast.clone(), Session { turtle, ..session.clone() }), Some(Fix::TurtleOff));
        // The turtle replaces the limit from Preferences
        let turtle = Some(AltSpeed { enabled: true, down: 5000, up: 40 });
        assert_eq!(fix(fast, Session { turtle, ..session.clone() }), None);
        let own = serde_json::json!({ "rateDownload": 480_000, "downloadLimited": true, "downloadLimit": 500 });
        assert_eq!(fix(own, session), Some(Fix::TorrentLimits));
    }

    #[test]
    fn no_speed_at_all() {
        let text = |extra| why(&torrent(extra), &Session::default()).unwrap().text;
        let alone = |t| serde_json::json!({ "peersConnected": 0, "trackerStats": [t] });
        assert_eq!(text(alone(tracker(false, -1))), "No tracker answers");
        assert_eq!(text(alone(tracker(true, 0))), "Nobody has the whole torrent");
        assert_eq!(text(alone(tracker(true, 9))), "Looking for peers…");
        assert_eq!(text(serde_json::json!({ "desiredAvailable": 499 })), "Parts are missing: 99% found");
        assert_eq!(text(serde_json::json!({})), "None of 3 peers is sending");
        let queued = torrent(serde_json::json!({ "status": 3, "queuePosition": 7 }));
        let place = |waiting: &[i64]| why(&queued, &Session { waiting: waiting.to_vec(), ..Default::default() }).unwrap().text;
        assert_eq!(place(&[7, 9]), "Next in the queue");
        assert_eq!(place(&[4, 5, 7]), "Number 3 in the queue");
    }

    #[test]
    fn an_error_comes_before_everything() {
        let broken = serde_json::json!({ "status": 0, "error": 3, "errorString": "No data found" });
        let reason = why(&torrent(broken), &Session::default()).unwrap();
        assert_eq!((reason.level, reason.fix), (Level::Error, Some(Fix::TryAgain)));
        assert_eq!(reason.text, "Error: No data found");
        let warning = serde_json::json!({ "rateDownload": 900_000, "error": 1, "errorString": "slow down" });
        assert_eq!(why(&torrent(warning), &Session::default()).unwrap().text, "Tracker warning: slow down");
    }

    #[test]
    fn availability() {
        let text = |extra| availability_text(&torrent(extra));
        assert_eq!(text(serde_json::json!({ "availability": [-1, 2, 2, 3, 3] })), "2.5 copies");
        assert_eq!(text(serde_json::json!({ "desiredAvailable": 200 })), "40% found");
        assert_eq!(text(serde_json::json!({ "leftUntilDone": 0 })), "Complete");
        let two = torrent(serde_json::json!({ "trackerStats": [tracker(true, 9), tracker(false, -1), tracker(true, 12)] }));
        assert_eq!(swarm_tile(&two), ("Swarm: 16".to_string(), "12 seed • 4 leech".to_string()));
    }

    #[test]
    fn connected_peers() {
        assert_eq!(people_text(1290, 340), "1.2k seed • 340 leech");
        assert_eq!(people_text(12_900, 1000), "12k seed • 1.0k leech");
        let tile = |extra| connected_tile(&torrent(extra));
        let peers = serde_json::json!([{ "progress": 1.0 }, { "progress": 0.4 }, { "progress": 0.0 }]);
        assert_eq!(tile(serde_json::json!({ "peers": peers })), ("Connected: 3".to_string(), "1 seed • 2 leech".to_string()));
        assert_eq!(tile(serde_json::json!({ "peersConnected": 0, "peers": [] })), ("Connected".to_string(), "No peers".to_string()));
    }

    #[test]
    fn seed_goals() {
        for goal in SeedGoal::ALL {
            let t = torrent(goal.torrent_arguments());
            assert_eq!(SeedGoal::of(&t), goal);
            assert!(goal.index().is_some());
        }
        assert_eq!(SeedGoal::Ratio(1.5).index(), None);
        assert_eq!(SeedGoal::Ratio(2.).label(), "2×");
    }
}
