//! Play: which file of a torrent is worth opening and how much of it can be watched already.
//!
//! "Download in order" is Transmission's `sequential_download`. It is not strict: Transmission
//! still prefers pieces that few peers have, and only then goes in order. So how much is ready
//! is counted from the pieces themselves, never from the percentage. The order begins at the file
//! that Play opens, not at the first file of the torrent (often a folder with extras).

use crate::content::Kind;
use crate::transmission::{TorrentInfo, TransmissionClient};
use base64::Engine;
use std::cmp::Ordering;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex};

/// The part of a film from the beginning that is enough to start: 2 %, within these limits
const START_PART: i64 = 50;
const START_MIN: i64 = 4_000_000;
const START_MAX: i64 = 64_000_000;
/// A file at least this large next to the largest one is an episode, not a trailer or a sample
const EPISODE_PART: i64 = 2;
/// File lists of new torrents read in one refresh (all torrents need theirs after the start)
const LISTS_AT_ONCE: usize = 20;

pub const ORDER_TITLE: &str = "Download in order";
pub const ORDER_ABOUT: &str = "Watch or listen before it is done";
pub const ORDER_TIP: &str =
    "Downloads the beginning first. About as fast as usual: pieces that few peers have still come first.";
/// Preferences: the choice for new torrents
pub const ORDER_ALL_ABOUT: &str = "New torrents can be watched before they are done. Each torrent has its own switch in Files.";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Media {
    Video,
    Audio,
}

/// The film (or the first episode, the first song) of a torrent
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Playable {
    /// Index in the torrent's file list
    pub index: usize,
    /// Path from the download folder
    pub path: String,
    pub media: Media,
    pub size: i64,
    /// Bytes from the beginning without a hole
    pub ready: i64,
    /// Not selected for download; what was downloaded before that can still be played
    pub skipped: bool,
}

impl Playable {
    pub fn name(&self) -> &str {
        crate::file_tree::file_name(&self.path)
    }

    pub fn done(&self) -> bool {
        self.ready >= self.size
    }

    pub fn can_start(&self) -> bool {
        self.ready >= (self.size / START_PART).clamp(START_MIN, START_MAX).min(self.size)
    }

    fn ready_percent(&self) -> i64 {
        if self.size > 0 { self.ready.min(self.size) * 100 / self.size } else { 100 }
    }

    fn verb(&self) -> &'static str {
        match self.media {
            Media::Video => "watch",
            Media::Audio => "listen",
        }
    }

    /// Under the file name in Files: "Ready to watch: first 31%"
    pub fn text(&self, torrent: &TorrentInfo) -> String {
        if self.done() {
            format!("Ready to {}", self.verb())
        } else if self.can_start() {
            format!("Ready to {}: first {}%", self.verb(), self.ready_percent().max(1))
        } else if self.skipped {
            "Not selected for download".to_string()
        } else if torrent.sequential_download == Some(true) {
            "Waiting for the beginning".to_string()
        } else {
            "Not downloaded yet".to_string()
        }
    }

    /// Tooltip of the Play buttons
    pub fn tooltip(&self) -> String {
        if self.can_start() && !self.done() {
            format!("Play (the first {}% is downloaded)", self.ready_percent().max(1))
        } else {
            "Play".to_string()
        }
    }
}

/// The torrent's list row and its menu have Play: the file is downloaded, or it downloads in
/// order and there is enough to begin with
pub fn in_list(torrent: &TorrentInfo) -> Option<&Playable> {
    torrent.play.as_ref().filter(|p| p.done() || (torrent.sequential_download == Some(true) && p.can_start()))
}

/// "Download in order" makes sense: there is a film or music, something is still to be downloaded,
/// Transmission knows how
pub fn can_order(torrent: &TorrentInfo) -> bool {
    torrent.sequential_download.is_some() && torrent.play.is_some() && torrent.left_until_done > 0
}

/// "E2" before "E10"
fn natural(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (a.peek().copied(), b.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let number = |chars: &mut std::iter::Peekable<std::str::Chars>| {
                    let mut n = 0u64;
                    while let Some(d) = chars.peek().and_then(|c| c.to_digit(10)) {
                        n = n.saturating_mul(10).saturating_add(d as u64);
                        chars.next();
                    }
                    n
                };
                match number(&mut a).cmp(&number(&mut b)) {
                    Ordering::Equal => {}
                    other => return other,
                }
            }
            (Some(x), Some(y)) => {
                match x.to_lowercase().cmp(y.to_lowercase()) {
                    Ordering::Equal => {}
                    other => return other,
                }
                a.next();
                b.next();
            }
        }
    }
}

/// The largest video, or the first of several about as large (episodes); without video the first song
fn pick(names: &[String], lengths: &[i64], wanted: impl Fn(usize) -> bool) -> Option<(usize, Media)> {
    for (kind, media) in [(Kind::Video, Media::Video), (Kind::Audio, Media::Audio)] {
        let files: Vec<usize> = (0..names.len()).filter(|&i| wanted(i) && lengths[i] > 0 && Kind::of(&names[i]) == kind).collect();
        let largest = files.iter().map(|&i| lengths[i]).max().unwrap_or(0);
        let first = files
            .into_iter()
            .filter(|&i| media == Media::Audio || lengths[i] >= largest / EPISODE_PART)
            .min_by(|&a, &b| natural(&names[a], &names[b]));
        if let Some(index) = first {
            return Some((index, media));
        }
    }
    None
}

/// Bytes of a file (`offset` = where it begins in the torrent) from its beginning to the first
/// missing piece. `pieces`: one bit per piece, the highest bit first.
fn ready_bytes(pieces: &[u8], piece_size: i64, offset: i64, length: i64) -> i64 {
    if piece_size <= 0 {
        return 0;
    }
    let mut piece = offset / piece_size;
    let end = offset + length;
    while piece * piece_size < end {
        let have = pieces.get((piece / 8) as usize).is_some_and(|byte| byte >> (7 - piece % 8) & 1 == 1);
        if !have {
            break;
        }
        piece += 1;
    }
    (piece * piece_size - offset).clamp(0, length)
}

struct Files {
    names: Vec<String>,
    lengths: Vec<i64>,
    piece_size: i64,
    pieces: Vec<u8>,
    /// `left_until_done` that `pieces` belongs to
    left: i64,
    /// The piece Transmission was told to begin the order with
    first_piece: Option<i64>,
}

impl Files {
    fn offset(&self, index: usize) -> i64 {
        self.lengths[..index].iter().sum()
    }

    fn pick(&self, wanted: Option<&[i32]>) -> Option<(usize, Media)> {
        pick(&self.names, &self.lengths, |i| wanted.and_then(|w| w.get(i)).is_none_or(|w| *w != 0))
    }

    /// Piece in which the file for Play begins
    fn play_piece(&self, wanted: Option<&[i32]>) -> Option<i64> {
        let (index, _) = self.pick(wanted)?;
        (self.piece_size > 0).then(|| self.offset(index) / self.piece_size)
    }
}

/// By info hash: the ids are given anew every time the daemon starts
static FILES: LazyLock<Mutex<HashMap<String, Files>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// What the next refresh has to read
pub struct Plan {
    lists: Vec<i32>,
    pieces: Vec<i32>,
    /// Torrent, its hash, the piece to begin with
    starts: Vec<(i32, String, i64)>,
}

/// File lists only once per torrent; pieces only when something was downloaded since the last time
pub fn plan(torrents: &[TorrentInfo], selected: Option<i32>) -> Plan {
    let files = FILES.lock().unwrap();
    let mut plan = Plan { lists: Vec::new(), pieces: Vec::new(), starts: Vec::new() };
    for t in torrents {
        let Some(hash) = &t.hash_string else { continue };
        if t.metadata_percent_complete < 1.0 {
            continue;
        }
        let Some(f) = files.get(hash) else {
            plan.lists.push(t.id);
            continue;
        };
        if f.left != t.left_until_done {
            plan.pieces.push(t.id);
        }
        if t.sequential_download == Some(true) && t.left_until_done > 0 {
            let piece = f.play_piece(t.wanted.as_deref());
            plan.starts.extend(piece.filter(|p| f.first_piece != Some(*p)).map(|p| (t.id, hash.clone(), p)));
        }
    }
    // The selected torrent first, then in the order of the daemon, the rest in the next refreshes
    plan.lists.sort_by_key(|id| Some(*id) != selected);
    plan.lists.truncate(LISTS_AT_ONCE);
    plan
}

pub async fn load(client: &mut TransmissionClient, plan: Plan) {
    const PIECES: [&str; 3] = ["hashString", "leftUntilDone", "pieces"];
    let lists = client.get_raw(&plan.lists, &[&PIECES[..], &["files", "pieceSize"]].concat()).await;
    let pieces = client.get_raw(&plan.pieces, &PIECES).await;
    for (id, _, piece) in &plan.starts {
        if let Err(e) = client.set_first_piece(*id, *piece).await {
            eprintln!("⚠️ Could not begin torrent {} with piece {}: {}", id, piece, e);
        }
    }
    let mut files = FILES.lock().unwrap();
    for (_, hash, piece) in plan.starts {
        if let Some(f) = files.get_mut(&hash) {
            f.first_piece = Some(piece);
        }
    }
    for t in lists.unwrap_or_default().iter().chain(&pieces.unwrap_or_default()) {
        let Some(hash) = t["hashString"].as_str() else { continue };
        if let Some(list) = t["files"].as_array().filter(|l| !l.is_empty()) {
            let text = |f: &serde_json::Value| f["name"].as_str().unwrap_or_default().to_string();
            let names = list.iter().map(text).collect();
            let lengths = list.iter().map(|f| f["length"].as_i64().unwrap_or(0)).collect();
            let piece_size = t["pieceSize"].as_i64().unwrap_or(0);
            files.insert(hash.to_string(), Files { names, lengths, piece_size, pieces: Vec::new(), left: -1, first_piece: None });
        }
        if let Some(f) = files.get_mut(hash) {
            f.pieces = base64::engine::general_purpose::STANDARD.decode(t["pieces"].as_str().unwrap_or_default()).unwrap_or_default();
            f.left = t["leftUntilDone"].as_i64().unwrap_or(-1);
        }
    }
}

/// Fill in `TorrentInfo::play` from what `load` has read
pub fn attach(torrents: &mut [TorrentInfo]) {
    let files = FILES.lock().unwrap();
    for t in torrents {
        t.play = t.hash_string.as_ref().and_then(|hash| files.get(hash)).and_then(|f| playable(f, t.wanted.as_deref()));
    }
}

fn playable(f: &Files, wanted: Option<&[i32]>) -> Option<Playable> {
    let ready = |index| ready_bytes(&f.pieces, f.piece_size, f.offset(index), f.lengths[index]);
    let wanted = |index: usize| wanted.and_then(|w| w.get(index)).is_none_or(|w| *w != 0);
    // Whether a file can be played depends on what is downloaded, not on what is selected now
    let (index, media) =
        pick(&f.names, &f.lengths, |i| wanted(i) || ready(i) >= f.lengths[i]).or_else(|| pick(&f.names, &f.lengths, |_| true))?;
    Some(Playable {
        index,
        path: f.names[index].clone(),
        media,
        size: f.lengths[index],
        ready: ready(index),
        skipped: !wanted(index),
    })
}

/// The file on this computer, also while it is not finished: another folder (`incomplete-dir`),
/// `.part` at the end of its name
pub async fn locate(url: &str, download_dir: &str, path: &str) -> Result<PathBuf, String> {
    let name = crate::file_tree::file_name(path);
    let find = |dir: &str| {
        let full = PathBuf::from(dir).join(path);
        let part = PathBuf::from(format!("{}.part", full.display()));
        [full, part].into_iter().find(|p| p.is_file())
    };
    if let Some(file) = find(download_dir) {
        return Ok(file);
    }
    let mut client = crate::get_transmission_client(url).map_err(|e| e.to_string())?;
    if let Ok(session) = client.get_session_fields(&["incomplete-dir"]).await {
        if let Some(file) = session["incomplete-dir"].as_str().and_then(find) {
            return Ok(file);
        }
    }
    Err(if crate::daemon::is_local_url(url) { format!("{name} is not on the disk") } else { format!("{name} is on another computer") })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picked(files: &[(&str, i64)]) -> Option<(usize, Media)> {
        let names: Vec<String> = files.iter().map(|f| f.0.to_string()).collect();
        let lengths: Vec<i64> = files.iter().map(|f| f.1).collect();
        pick(&names, &lengths, |_| true)
    }

    #[test]
    fn film_and_not_its_sample() {
        assert_eq!(picked(&[("F/Sample/a.mkv", 40), ("F/film.mkv", 9000), ("F/film.srt", 1)]), Some((1, Media::Video)));
    }

    #[test]
    fn first_episode_and_first_song() {
        assert_eq!(picked(&[("S/e10.mkv", 900), ("S/e2.mkv", 800), ("S/e1.mkv", 850), ("S/trailer.mkv", 50)]), Some((2, Media::Video)));
        assert_eq!(picked(&[("A/10 b.flac", 90), ("A/2 a.flac", 10), ("A/cover.jpg", 1)]), Some((1, Media::Audio)));
        assert_eq!(picked(&[("x.iso", 5)]), None);
    }

    #[test]
    fn ready_until_the_first_hole() {
        // Pieces of 10 bytes: 0, 1, 2 and 4
        let pieces = [0b1110_1000];
        assert_eq!(ready_bytes(&pieces, 10, 0, 45), 30);
        // A file that begins inside piece 1
        assert_eq!(ready_bytes(&pieces, 10, 15, 100), 15);
        assert_eq!(ready_bytes(&pieces, 10, 15, 10), 10);
        assert_eq!(ready_bytes(&pieces, 10, 30, 10), 0);
        assert_eq!(ready_bytes(&[], 10, 0, 10), 0);
    }

    #[test]
    fn order_begins_at_the_film() {
        let f = Files {
            names: ["F/Extras/a.mkv", "F/film.mkv", "F/film.srt"].map(String::from).to_vec(),
            lengths: vec![95, 900, 5],
            piece_size: 10,
            pieces: Vec::new(),
            left: 0,
            first_piece: None,
        };
        assert_eq!(f.play_piece(None), Some(9));
        assert_eq!(f.play_piece(Some(&[1, 0, 1])), Some(0));
        assert_eq!(f.play_piece(Some(&[0, 0, 1])), None);
    }

    #[test]
    fn downloaded_files_can_be_played_when_not_selected() {
        // Pieces of 10 bytes: e1 is downloaded, e2 is not
        let f = Files {
            names: vec!["S/e1.mkv".into(), "S/e2.mkv".into()],
            lengths: vec![40, 40],
            piece_size: 10,
            pieces: vec![0b1111_0000],
            left: 0,
            first_piece: None,
        };
        let picked = |wanted: &[i32]| playable(&f, Some(wanted)).map(|p| (p.index, p.done(), p.skipped)).unwrap();
        assert_eq!(picked(&[1, 1]), (0, true, false));
        assert_eq!(picked(&[0, 1]), (0, true, true));
        assert_eq!(picked(&[0, 0]), (0, true, true));
        let empty = Files { pieces: Vec::new(), ..f };
        let p = playable(&empty, Some(&[0, 0])).unwrap();
        assert!(!p.can_start() && p.skipped);
        assert_eq!(playable(&empty, Some(&[0, 1])).unwrap().index, 1);
    }

    #[test]
    fn list_has_play_for_what_is_downloaded() {
        let shown = |ready: i64, in_order: bool| {
            let mut t: TorrentInfo = serde_json::from_value(serde_json::json!({
                "id": 1, "name": "a", "status": 6, "percentDone": 1.0, "rateDownload": 0, "rateUpload": 0, "eta": -1, "totalSize": 1,
                "downloadedEver": 0, "uploadedEver": 0,
            }))
            .unwrap();
            t.sequential_download = Some(in_order);
            t.play = Some(Playable { index: 0, path: "a.mkv".into(), media: Media::Video, size: 1_000_000_000, ready, skipped: false });
            in_list(&t).is_some()
        };
        assert!(shown(1_000_000_000, false) && shown(1_000_000_000, true));
        assert!(shown(500_000_000, true) && !shown(500_000_000, false));
        assert!(!shown(0, true));
    }

    #[test]
    fn small_files_and_long_films() {
        let p = |size, ready| Playable { index: 0, path: "a/b.mkv".into(), media: Media::Video, size, ready, skipped: false };
        assert!(!p(1_000_000, 999_999).can_start());
        assert!(p(1_000_000, 1_000_000).can_start());
        assert!(!p(1_000_000_000, 19_000_000).can_start());
        assert!(p(1_000_000_000, 20_000_000).can_start());
        assert!(p(60_000_000_000, START_MAX).can_start());
        assert_eq!(p(1, 0).name(), "b.mkv");
    }
}
