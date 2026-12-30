//! "What to fix": problems that need the user, each with buttons that help. Torrents with an
//! error, a full disk, trackers that stay silent and a closed port.
//!
//! The lists of trackers are heavy, so they are read once a minute (`check_if_old`, a part of
//! the periodic fetch); `current` turns the last answer into problems on every refresh.

use crate::port::PortStatus;
use crate::transmission::{TorrentInfo, TransmissionClient};
use crate::{clock, format_size};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::sync::{LazyLock, Mutex};

const CHECK_EVERY: i64 = 60;
/// Trackers often miss one announce, only a longer silence is a problem
const SILENT_FOR: i64 = 10 * 60;
/// More silent trackers than this are one problem together
const ONE_BY_ONE: usize = 3;
/// Folders whose free space differs less than this are on the same disk
const SAME_DISK: i64 = 100 << 20;

const HIDE_TIP: &str = if cfg!(windows) {
    "Do not report this again\nSettings › General can show it again"
} else {
    "Do not report this again\nPreferences › General can show it again"
};
const PORT_KEY: &str = "port";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Error,
    Disk,
    Tracker,
    Port,
}

impl Kind {
    /// Something has stopped, not only got worse
    pub fn is_serious(self) -> bool {
        matches!(self, Kind::Error | Kind::Disk)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// Calls in a row, then the text that says it is done
    Rpc(Vec<(&'static str, Value)>, Option<&'static str>),
    /// Turn on UPnP / NAT-PMP, then check the port again
    PortForwarding,
    CheckPort,
    ShowTorrent(i32),
    OpenFolder(String),
    /// Keys for `AppConfig::hidden_problems`
    Hide(Vec<String>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Action {
    pub label: String,
    pub tooltip: &'static str,
    pub step: Step,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Problem {
    pub kind: Kind,
    pub title: String,
    pub text: String,
    pub tooltip: String,
    /// "since 19:57"
    pub since: Option<String>,
    pub actions: Vec<Action>,
}

struct Tracker {
    id: i32,
    host: String,
    answers: bool,
    /// The last announce failed
    fails: bool,
    time: i64,
    result: String,
}

struct Disk {
    dir: String,
    free: i64,
    needed: i64,
    torrents: usize,
}

#[derive(Default)]
struct State {
    /// (torrent, its trackers)
    trackers: Vec<(i32, Vec<Tracker>)>,
    /// Folders without enough space
    full: Vec<Disk>,
    failing_since: HashMap<String, i64>,
    /// `None` before the first list of torrents: that one must not wait for the trackers
    next_check: Option<i64>,
}

static STATE: LazyLock<Mutex<State>> = LazyLock::new(Default::default);

/// Preferences › General: subtitle of the row that shows the hidden ones again
pub fn hidden_text(hidden: &[String]) -> String {
    format!("{} hidden in “What to fix”", count(hidden.len(), "problem"))
}

/// Read the trackers and the free space again with the next refresh of the list
pub fn check_soon() {
    STATE.lock().unwrap().next_check = Some(0);
}

pub(crate) async fn check_if_old(client: &mut TransmissionClient, url: &str, torrents: &[TorrentInfo]) {
    let now = clock::now();
    {
        let mut state = STATE.lock().unwrap();
        let next = *state.next_check.get_or_insert(now + 1);
        if next > now {
            return;
        }
    }
    let ids: Vec<i32> = torrents.iter().filter(|t| announces(t)).map(|t| t.id).collect();
    let trackers = client.get_torrents_array_field(&ids, "trackerStats").await;
    let full = full_disks(client, url, torrents).await;

    let mut state = STATE.lock().unwrap();
    state.next_check = Some(now + CHECK_EVERY);
    state.full = full;
    if let Ok(trackers) = trackers {
        state.trackers = trackers.into_iter().map(|(id, list)| (id, list.iter().filter_map(tracker).collect())).collect();
        remember_failing(&mut state, now);
    }
}

/// Only running torrents ask their trackers
fn announces(t: &TorrentInfo) -> bool {
    matches!(t.status, 4 | 6)
}

fn tracker(stats: &Value) -> Option<Tracker> {
    let announced = stats["hasAnnounced"].as_bool().unwrap_or(false);
    let answers = announced && stats["lastAnnounceSucceeded"].as_bool().unwrap_or(false);
    Some(Tracker {
        id: stats["id"].as_i64()? as i32,
        host: crate::details::tracker_domain(stats["announce"].as_str()?),
        answers,
        fails: announced && !answers,
        time: stats["lastAnnounceTime"].as_i64().unwrap_or(0),
        result: stats["lastAnnounceResult"].as_str().unwrap_or_default().to_string(),
    })
}

/// A tracker that answers any torrent works; the others keep the time they went silent
fn remember_failing(state: &mut State, now: i64) {
    let all = || state.trackers.iter().flat_map(|(_, list)| list);
    let mut failing: HashMap<String, i64> = HashMap::new();
    for t in all().filter(|t| t.fails) {
        let time = if t.time > 0 { t.time.min(now) } else { now };
        failing.entry(t.host.clone()).and_modify(|since| *since = time.min(*since)).or_insert(time);
    }
    for t in all().filter(|t| t.answers) {
        failing.remove(&t.host);
    }
    for (host, since) in failing.iter_mut() {
        if let Some(before) = state.failing_since.get(host) {
            *since = *before.min(since);
        }
    }
    state.failing_since = failing;
}

async fn full_disks(client: &mut TransmissionClient, url: &str, torrents: &[TorrentInfo]) -> Vec<Disk> {
    let mut dirs: BTreeMap<&str, Vec<&TorrentInfo>> = BTreeMap::new();
    for t in torrents.iter().filter(|t| matches!(t.status, 3 | 4) && t.left_until_done > 0) {
        if let Some(dir) = t.download_dir.as_deref() {
            dirs.entry(dir).or_default().push(t);
        }
    }
    let mut disks: Vec<(Disk, Vec<&TorrentInfo>)> = Vec::new();
    for (dir, list) in dirs {
        let Ok(free) = client.free_space(dir).await else { continue };
        match disks.iter_mut().find(|(d, _)| (d.free - free).abs() < SAME_DISK) {
            Some((_, torrents)) => torrents.extend(list),
            None => disks.push((Disk { dir: dir.to_string(), free, needed: 0, torrents: 0 }, list)),
        }
    }
    let local = crate::daemon::is_local_url(url);
    disks.retain_mut(|(disk, list)| {
        let left: i64 = list.iter().map(|t| t.left_until_done).sum();
        if disk.free < 0 || left <= disk.free {
            return false;
        }
        // Transmission reserves the space of a file when it starts to download it
        disk.needed = list.iter().map(|t| if local { not_reserved(t) } else { t.left_until_done }).sum();
        disk.torrents = list.len();
        disk.needed > disk.free
    });
    disks.into_iter().map(|(disk, _)| disk).collect()
}

/// What the torrent still has to take from the free space
#[cfg(unix)]
fn not_reserved(t: &TorrentInfo) -> i64 {
    use std::os::unix::fs::MetadataExt;
    fn taken(path: &std::path::Path) -> i64 {
        let Ok(meta) = std::fs::symlink_metadata(path) else { return 0 };
        if meta.is_dir() {
            std::fs::read_dir(path).map_or(0, |dir| dir.flatten().map(|e| taken(&e.path())).sum())
        } else {
            meta.blocks() as i64 * 512
        }
    }
    let Some(dir) = &t.download_dir else { return t.left_until_done };
    let dir = std::path::Path::new(dir);
    let taken = taken(&dir.join(&t.name)) + taken(&dir.join(format!("{}.part", t.name)));
    (t.size_when_done - taken).clamp(0, t.left_until_done)
}

/// Files are sparse on Windows, nothing is reserved
#[cfg(not(unix))]
fn not_reserved(t: &TorrentInfo) -> i64 {
    t.left_until_done
}

/// The problems now, the most serious first. `port` is the last known result of the port test.
pub fn current(torrents: &[TorrentInfo], port: Option<PortStatus>, hidden: &[String]) -> Vec<Problem> {
    find(torrents, &STATE.lock().unwrap(), port, hidden, clock::now())
}

fn find(torrents: &[TorrentInfo], state: &State, port: Option<PortStatus>, hidden: &[String], now: i64) -> Vec<Problem> {
    let mut problems = errors(torrents, state);
    problems.extend(state.full.iter().map(disk_problem));
    problems.extend(silent_trackers(torrents, state, hidden, now));
    if let Some(port) = port.filter(|p| p.open == Some(false) && !hidden.iter().any(|k| k == PORT_KEY)) {
        problems.push(port_problem(port));
    }
    problems
}

fn count(n: usize, what: &str) -> String {
    if n == 1 { format!("1 {what}") } else { format!("{n} {what}s") }
}

fn names<'a>(torrents: impl IntoIterator<Item = &'a TorrentInfo>) -> String {
    const MAX: usize = 12;
    let all: Vec<&str> = torrents.into_iter().map(|t| t.name.as_str()).collect();
    let mut lines: Vec<String> = all.iter().take(MAX).map(|n| crate::truncate_chars(n, 70)).collect();
    if all.len() > MAX {
        lines.push(format!("and {} more", all.len() - MAX));
    }
    lines.join("\n")
}

fn action(label: impl Into<String>, tooltip: &'static str, step: Step) -> Action {
    Action { label: label.into(), tooltip, step }
}

fn ask_again(ids: Vec<i32>) -> Action {
    let step = Step::Rpc(vec![("torrent-reannounce", json!({ "ids": ids }))], Some("Asked the trackers again"));
    action("Ask Again", "Ask the trackers for peers now", step)
}

/// Torrents with the same error are one problem
fn errors(torrents: &[TorrentInfo], state: &State) -> Vec<Problem> {
    let mut groups: BTreeMap<(bool, &str), Vec<&TorrentInfo>> = BTreeMap::new();
    for t in torrents {
        // 2 = a tracker refuses the torrent: no problem while another one answers
        let answered = || state.trackers.iter().any(|(id, list)| *id == t.id && list.iter().any(|t| t.answers));
        if t.error == 3 || (t.error == 2 && announces(t) && !answered()) {
            groups.entry((t.error == 2, &t.error_string)).or_default().push(t);
        }
    }
    let problem = |((from_tracker, error), list): ((bool, &str), Vec<&TorrentInfo>)| {
        let ids: Vec<i32> = list.iter().map(|t| t.id).collect();
        let mut actions = Vec::new();
        if from_tracker {
            actions.push(ask_again(ids.clone()));
        } else {
            let step = Step::Rpc(vec![("torrent-start", json!({ "ids": ids }))], None);
            actions.push(action("Try Again", "Start the download again", step));
        }
        if let [only] = ids[..] {
            actions.push(action("Show", "Select the torrent in the list", Step::ShowTorrent(only)));
        }
        Problem {
            kind: Kind::Error,
            title: match list[..] {
                [only] => only.name.clone(),
                _ => format!("{} have the same error", count(list.len(), "torrent")),
            },
            text: if error.is_empty() { "Transmission reported an error".into() } else { error.to_string() },
            tooltip: names(list),
            since: None,
            actions,
        }
    };
    groups.into_iter().map(problem).collect()
}

fn disk_problem(disk: &Disk) -> Problem {
    Problem {
        kind: Kind::Disk,
        title: "Not enough disk space".into(),
        text: format!(
            "{} still {} {}, only {} is free",
            count(disk.torrents, "download"),
            if disk.torrents == 1 { "needs" } else { "need" },
            format_size(disk.needed),
            format_size(disk.free)
        ),
        tooltip: disk.dir.clone(),
        since: None,
        actions: vec![action("Open Folder", "Open the download folder", Step::OpenFolder(disk.dir.clone()))],
    }
}

/// A silent tracker over all torrents that use it
#[derive(Default)]
struct Silent<'a> {
    host: &'a str,
    since: i64,
    result: &'a str,
    torrents: Vec<&'a TorrentInfo>,
    /// (torrent, tracker)
    entries: Vec<(i32, i32)>,
    /// Torrents without any tracker that answers
    alone: usize,
}

fn silent_trackers(torrents: &[TorrentInfo], state: &State, hidden: &[String], now: i64) -> Vec<Problem> {
    let mut silent: BTreeMap<&str, Silent> = BTreeMap::new();
    let mut anyone_answers = false;
    for (id, list) in &state.trackers {
        let Some(torrent) = torrents.iter().find(|t| t.id == *id && announces(t)) else { continue };
        let answered = list.iter().any(|t| t.answers);
        anyone_answers |= answered;
        for tracker in list.iter().filter(|t| t.fails) {
            let Some(since) = state.failing_since.get(&tracker.host).copied().filter(|s| now - s >= SILENT_FOR) else { continue };
            let entry = silent.entry(&tracker.host).or_insert_with(|| Silent { host: &tracker.host, since, ..Default::default() });
            entry.result = &tracker.result;
            entry.entries.push((*id, tracker.id));
            // The same tracker can be there twice (udp and http)
            if entry.torrents.last().is_none_or(|t| t.id != *id) {
                entry.torrents.push(torrent);
                entry.alone += !answered as usize;
            }
        }
    }
    silent.retain(|host, _| !hidden.contains(&tracker_key(host)));

    let (needed, spare): (Vec<Silent>, Vec<Silent>) = silent.into_values().partition(|s| s.alone > 0);
    if !anyone_answers && needed.len() > 1 {
        let mut problem = many(needed, false);
        problem.title = "No tracker answers".into();
        problem.text = "Maybe the internet connection is down, or it blocks the trackers".into();
        // Not the fault of these trackers, so there is nothing to hide
        problem.actions.retain(|a| !matches!(a.step, Step::Hide(_)));
        return vec![problem];
    }
    let mut problems = Vec::new();
    for (list, removable) in [(needed, false), (spare, true)] {
        if list.len() > ONE_BY_ONE {
            problems.push(many(list, removable));
        } else {
            problems.extend(list.into_iter().map(one));
        }
    }
    problems
}

fn tracker_key(host: &str) -> String {
    format!("tracker:{host}")
}

fn remove(entries: &[(i32, i32)]) -> Step {
    let mut by_torrent: BTreeMap<i32, Vec<i32>> = BTreeMap::new();
    for (torrent, tracker) in entries {
        by_torrent.entry(*torrent).or_default().push(*tracker);
    }
    let calls = by_torrent.into_iter().map(|(id, trackers)| ("torrent-set", json!({ "ids": [id], "trackerRemove": trackers })));
    Step::Rpc(calls.collect(), Some("Removed"))
}

fn hide(silent: &[Silent]) -> Action {
    let keys = silent.iter().map(|s| tracker_key(s.host)).collect();
    action("Hide", HIDE_TIP, Step::Hide(keys))
}

fn one(silent: Silent) -> Problem {
    let torrents = silent.torrents.len();
    let on = format!("On {}. ", count(torrents, "torrent"));
    let others = match (silent.alone, torrents) {
        (0, 1) => "Its other trackers answer".to_string(),
        (0, _) => "Their other trackers answer".to_string(),
        (_, 1) => "It has no other working tracker".to_string(),
        (alone, all) if alone == all => "They have no other working tracker".to_string(),
        (alone, _) => format!("{alone} of them {} no other working tracker", if alone == 1 { "has" } else { "have" }),
    };
    let mut actions = Vec::new();
    if silent.alone == 0 {
        let label = if torrents == 1 { "Remove".to_string() } else { format!("Remove from All {torrents}") };
        actions.push(action(label, "Remove this tracker from the torrents", remove(&silent.entries)));
    }
    actions.push(ask_again(silent.torrents.iter().map(|t| t.id).collect()));
    actions.push(hide(std::slice::from_ref(&silent)));
    let refuses = !["connect", "respond", "timed out", "Connection failed"].iter().any(|s| silent.result.contains(s));
    Problem {
        kind: Kind::Tracker,
        title: format!("{} {}", silent.host, if refuses && !silent.result.is_empty() { "reports an error" } else { "does not answer" }),
        text: on + &others,
        tooltip: format!("{}\n\n{}", silent.result, names(silent.torrents)).trim_start().to_string(),
        since: Some(since(silent.since)),
        actions,
    }
}

fn many(list: Vec<Silent>, removable: bool) -> Problem {
    let mut torrents: Vec<i32> = list.iter().flat_map(|s| s.torrents.iter().map(|t| t.id)).collect();
    torrents.sort_unstable();
    torrents.dedup();
    let entries: Vec<(i32, i32)> = list.iter().flat_map(|s| s.entries.iter().copied()).collect();
    let hosts: Vec<String> = list.iter().map(|s| format!("{} ({})", s.host, s.torrents.len())).collect();
    let on = format!("On {}. ", count(torrents.len(), "torrent"));
    let mut actions = Vec::new();
    if removable {
        actions.push(action("Remove All", "Remove these trackers from the torrents", remove(&entries)));
    }
    actions.push(ask_again(torrents));
    actions.push(hide(&list));
    Problem {
        kind: Kind::Tracker,
        title: format!("{} do not answer", count(list.len(), "tracker")),
        text: on + if removable { "Other trackers answer, these are not needed" } else { "Some have no other working tracker" },
        tooltip: hosts.join("\n"),
        since: None,
        actions,
    }
}

fn since(unix: i64) -> String {
    let (then, today) = (clock::local(unix), clock::local(clock::now()));
    if then.day_number() == today.day_number() { format!("since {}", then.time()) } else { format!("since {}", then.date()) }
}

fn port_problem(port: PortStatus) -> Problem {
    let mut actions = Vec::new();
    if !port.forwarding {
        actions.push(action("Open It", "Turn on port forwarding (UPnP / NAT-PMP), the router then opens the port", Step::PortForwarding));
    }
    actions.push(action("Check Again", "Test the port again", Step::CheckPort));
    actions.push(action("Hide", HIDE_TIP, Step::Hide(vec![PORT_KEY.into()])));
    Problem {
        kind: Kind::Port,
        title: format!("Port {} is closed", port.port),
        text: if port.forwarding {
            "Peers cannot connect to you. The router did not open it, open it there by hand".into()
        } else {
            "Peers cannot connect to you, so there are fewer of them".into()
        },
        tooltip: "Downloads still work: you connect to the peers whose port is open".into(),
        since: None,
        actions,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_798_500_000;

    fn torrent(id: i32, status: i32, error: i32) -> TorrentInfo {
        serde_json::from_value(json!({
            "id": id, "name": format!("t{id}"), "status": status, "percentDone": 0.5, "rateDownload": 0, "rateUpload": 0,
            "totalSize": 0, "downloadedEver": 0, "uploadedEver": 0, "error": error, "errorString": if error > 0 { "No data found" } else { "" }
        }))
        .unwrap()
    }

    /// (host, answers, last try before … s)
    fn state(torrents: &[(i32, &[(&str, bool, i64)])]) -> State {
        let stats = |(i, (host, answers, ago)): (usize, &(&str, bool, i64))| {
            tracker(&json!({
                "id": i, "announce": format!("udp://{host}:1337/announce"), "hasAnnounced": true, "lastAnnounceSucceeded": answers,
                "lastAnnounceTime": NOW - ago, "lastAnnounceResult": if *answers { "Success" } else { "Could not connect to tracker" }
            }))
            .unwrap()
        };
        let trackers = torrents.iter().map(|(id, list)| (*id, list.iter().enumerate().map(stats).collect())).collect();
        let mut state = State { trackers, ..Default::default() };
        remember_failing(&mut state, NOW);
        state
    }

    fn labels(p: &Problem) -> Vec<&str> {
        p.actions.iter().map(|a| a.label.as_str()).collect()
    }

    #[test]
    fn a_silent_tracker_can_go_only_when_others_answer() {
        let torrents = [torrent(1, 4, 0), torrent(2, 6, 0), torrent(3, 4, 0)];
        let s = state(&[
            (1, &[("good.org", true, 60), ("old.net", false, 3600)]),
            (2, &[("good.org", true, 60), ("old.net", false, 1800)]),
            (3, &[("lonely.net", false, 3600)]),
        ]);
        let found = find(&torrents, &s, None, &[], NOW);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].text, "On 1 torrent. It has no other working tracker");
        assert_eq!(labels(&found[0]), ["Ask Again", "Hide"]);
        assert_eq!(found[1].title, "old.net does not answer");
        assert_eq!(found[1].text, "On 2 torrents. Their other trackers answer");
        assert_eq!(labels(&found[1]), ["Remove from All 2", "Ask Again", "Hide"]);
        let Step::Rpc(calls, _) = &found[1].actions[0].step else { panic!() };
        assert_eq!(calls[1], ("torrent-set", json!({ "ids": [2], "trackerRemove": [1] })));

        let hidden = find(&torrents, &s, None, &["tracker:old.net".into()], NOW);
        assert_eq!(hidden.len(), 1);
    }

    #[test]
    fn a_short_silence_a_stopped_torrent_and_a_working_tracker_are_fine() {
        let torrents = [torrent(1, 4, 0), torrent(2, 0, 0), torrent(3, 4, 0)];
        let s = state(&[
            (1, &[("new.net", false, 60), ("flaky.org", false, 3600)]),
            (2, &[("old.net", false, 3600)]),
            (3, &[("flaky.org", true, 60)]),
        ]);
        assert_eq!(find(&torrents, &s, None, &[], NOW), []);
    }

    #[test]
    fn the_first_failure_is_remembered_until_an_answer() {
        let mut s = state(&[(1, &[("old.net", false, 3600)])]);
        s.trackers = state(&[(1, &[("old.net", false, 5)])]).trackers;
        remember_failing(&mut s, NOW);
        assert_eq!(s.failing_since["old.net"], NOW - 3600);
        s.trackers = state(&[(1, &[("old.net", true, 5)])]).trackers;
        remember_failing(&mut s, NOW);
        assert!(s.failing_since.is_empty());
    }

    #[test]
    fn many_dead_trackers_are_one_problem() {
        let torrents = [torrent(1, 4, 0)];
        let dead: &[(&str, bool, i64)] = &[("good.org", true, 9), ("a", false, 3600), ("b", false, 3600), ("c", false, 3600), ("d", false, 3600)];
        let found = find(&torrents, &state(&[(1, dead)]), None, &[], NOW);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].title, "4 trackers do not answer");
        let Step::Rpc(calls, _) = &found[0].actions[0].step else { panic!() };
        assert_eq!(calls[..], [("torrent-set", json!({ "ids": [1], "trackerRemove": [1, 2, 3, 4] }))]);

        let found = find(&torrents, &state(&[(1, &dead[1..])]), None, &[], NOW);
        assert_eq!((found.len(), found[0].title.as_str()), (1, "No tracker answers"));
        assert_eq!(labels(&found[0]), ["Ask Again"]);
    }

    #[test]
    fn errors_disk_and_port() {
        let torrents = [torrent(1, 0, 3), torrent(2, 0, 3), torrent(3, 4, 2)];
        let s = State { full: vec![Disk { dir: "/d".into(), free: 1 << 30, needed: 3 << 30, torrents: 2 }], ..Default::default() };
        let port = PortStatus { port: 51413, open: Some(false), forwarding: false };
        let found = find(&torrents, &s, Some(port), &[], NOW);
        assert_eq!(found.iter().map(|p| p.kind).collect::<Vec<_>>(), [Kind::Error, Kind::Error, Kind::Disk, Kind::Port]);
        assert_eq!(found[0].title, "2 torrents have the same error");
        assert_eq!(labels(&found[1]), ["Ask Again", "Show"]);
        assert_eq!(found[2].text, "2 downloads still need 3.0 GB, only 1.0 GB is free");
        assert_eq!(labels(&found[3]), ["Open It", "Check Again", "Hide"]);
        let hidden = find(&[], &State::default(), Some(port), &["port".into()], NOW);
        assert!(hidden.is_empty());
    }
}
