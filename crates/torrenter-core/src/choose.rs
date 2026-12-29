//! Choosing files before downloading, for both versions. The dialog only shows events and
//! sends one decision; everything that touches the daemon happens here, in ONE task, so a
//! click that comes while the file list arrives cannot leave a stray torrent behind.
//!
//! A `.torrent` file or URL is added stopped and has its file list at once.
//!
//! A magnet link has no file list until peers send it, and Transmission asks them only while
//! the torrent RUNS (added stopped, or limited to 0 KB/s, it never gets one). So:
//!   1. the magnet is added running, into a temporary folder (`probe_root`), hidden from the list;
//!   2. when the list arrives it is removed and the `.torrent` the daemon made of it is added
//!      stopped, into the real folder. From here on it is like any `.torrent`;
//!   3. Download before that moves the magnet to the real folder: the whole torrent starts when
//!      somebody answers.
//!
//! Data is deleted only in the temporary folder, never in the real one.

use crate::transmission::{AddSource, TorrentInfo, TransmissionClient};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use tokio::sync::{mpsc::UnboundedSender, oneshot};

const POLL: Duration = Duration::from_millis(250);
/// No answer for this long → the dialog says so (the search goes on)
const SLOW_AFTER: Duration = Duration::from_secs(60);

/// What the user chose
#[derive(Debug, Clone, PartialEq)]
pub enum Decision {
    /// Indices of the files not to download (none before the list is there)
    Download { skipped: Vec<usize> },
    /// Also closing the dialog: the torrent is removed as if never added
    Cancel,
}

#[derive(Debug)]
pub enum Event {
    /// Added: open the dialog
    Added { name: String },
    /// Already in the list, nothing was added
    Duplicate { name: String },
    /// Still no file list; `percent` 0–1 of it has arrived
    Waiting { percent: f64, slow: bool },
    /// The file list
    Files(Box<TorrentInfo>),
    /// Somebody else removed the torrent: close the dialog
    Gone,
    Failed(String),
    /// The list in the main window changed
    Changed,
}

/// Title and text shown while there is no file list
pub fn waiting_text(percent: f64, slow: bool) -> (&'static str, String) {
    if percent > 0.0 {
        ("Getting the File List", format!("{:.0}% received", percent * 100.0))
    } else if slow {
        (
            "Nobody Has Answered Yet",
            "Still asking. The torrent may have no active peers.\nYou can add it anyway: it downloads completely when somebody answers.".to_string(),
        )
    } else {
        ("Getting the File List", "Asking peers which files are in this torrent…".to_string())
    }
}

/// Label of the Download button
pub fn download_label(has_files: bool, slow: bool) -> &'static str {
    match (has_files, slow) {
        (true, _) => "Download",
        (false, false) => "Download All",
        (false, true) => "Download Anyway",
    }
}

// ── Temporary folder of magnets that wait for their file list ─────────────────

/// Choices in progress in this process
static ACTIVE: AtomicUsize = AtomicUsize::new(0);

struct ActiveGuard;
impl ActiveGuard {
    fn new() -> Self {
        ACTIVE.fetch_add(1, Ordering::SeqCst);
        Self
    }
}
impl Drop for ActiveGuard {
    fn drop(&mut self) {
        ACTIVE.fetch_sub(1, Ordering::SeqCst);
    }
}

fn probe_root() -> Option<PathBuf> {
    dirs::cache_dir().map(|d| d.join("torrenter").join("magnets"))
}

/// The daemon may write the path with other slashes (Windows)
fn is_inside(dir: &str, root: &str) -> bool {
    let norm = |s: &str| s.replace('\\', "/").trim_end_matches('/').to_string();
    let (dir, root) = (norm(dir), norm(root));
    dir.strip_prefix(&root).is_some_and(|rest| rest.starts_with('/'))
}

/// A magnet that only waits for its file list (hidden from the main list)
pub fn is_probe(torrent: &TorrentInfo) -> bool {
    let Some(root) = probe_root() else { return false };
    torrent.download_dir.as_deref().is_some_and(|dir| is_inside(dir, &root.to_string_lossy()))
}

/// Takes the waiting magnets out of the fetched list. Those left by a run that was killed
/// while the dialog was open are removed from the daemon.
pub(crate) async fn take_probes(client: &mut TransmissionClient, torrents: &mut Vec<TorrentInfo>) {
    let probes: Vec<i32> = torrents.iter().filter(|t| is_probe(t)).map(|t| t.id).collect();
    if probes.is_empty() {
        return;
    }
    torrents.retain(|t| !probes.contains(&t.id));
    if ACTIVE.load(Ordering::SeqCst) == 0 {
        for id in probes {
            // Its data is in the temporary folder
            if let Err(e) = client.remove_torrent(id, true).await {
                eprintln!("❌ Failed to remove a leftover magnet {}: {}", id, e);
            }
        }
    }
}

// ── The choice ────────────────────────────────────────────────────────────────

struct Choice {
    client: TransmissionClient,
    id: i32,
    /// Temporary folder, while the torrent is in it
    probe: Option<PathBuf>,
}

/// Adds the torrent, reports what happens and carries out the decision. Run on a Tokio
/// runtime. A dropped `decision` sender counts as Cancel.
pub async fn run(url: String, source: AddSource, events: UnboundedSender<Event>, decision: oneshot::Receiver<Decision>) {
    let _active = ActiveGuard::new();
    if let Err(e) = run_inner(&url, source, &events, decision).await {
        let _ = events.send(Event::Failed(e.to_string()));
    }
    let _ = events.send(Event::Changed);
}

async fn run_inner(
    url: &str,
    source: AddSource,
    events: &UnboundedSender<Event>,
    mut decision: oneshot::Receiver<Decision>,
) -> anyhow::Result<()> {
    let mut client = crate::get_transmission_client(url)?;
    let is_magnet = source.is_magnet();
    // Another computer's daemon has no such folder: there the magnet waits in the real one
    let probe = match &source {
        AddSource::Link(link) if is_magnet && crate::daemon::is_local_url(url) => {
            let name = crate::magnet::magnet_info_hash(link).unwrap_or_else(|| "magnet".to_string());
            probe_root().map(|root| root.join(name))
        }
        _ => None,
    };
    let added = if is_magnet {
        let dir = probe.as_ref().map(|p| p.to_string_lossy().into_owned());
        client.add_torrent(&source, false, dir.as_deref()).await?
    } else {
        client.add_paused(&source).await?
    };
    if let Some(sid) = &client.session_id {
        crate::update_client_session_id(url, sid.clone());
    }
    let name = match &source {
        AddSource::Link(link) if is_magnet => crate::magnet::display_name(link),
        _ => added.name,
    };
    if added.duplicate {
        let _ = events.send(Event::Duplicate { name });
        return Ok(());
    }
    let _ = events.send(Event::Added { name });
    let _ = events.send(Event::Changed);

    let mut choice = Choice { client, id: added.id, probe };
    let started = Instant::now();
    let mut decided = None;
    // Wait for the file list or for the decision
    loop {
        match choice.client.get_file_list(choice.id).await {
            Ok(None) => {
                let _ = events.send(Event::Gone);
                return Ok(());
            }
            Ok(Some(t)) if t.files.as_ref().is_some_and(|f| !f.is_empty()) => {
                // Cancelled in the meantime: no need to add it again
                if decided != Some(Decision::Cancel) {
                    if is_magnet {
                        choice.make_ordinary().await?;
                    }
                    if decided.is_none() {
                        // The magnet has a new id now
                        let t = if is_magnet { choice.client.get_file_list(choice.id).await?.unwrap_or(t) } else { t };
                        let _ = events.send(Event::Files(Box::new(t)));
                        let _ = events.send(Event::Changed);
                    }
                }
                break;
            }
            Ok(Some(t)) => {
                let _ = events.send(Event::Waiting { percent: t.metadata_percent_complete, slow: started.elapsed() >= SLOW_AFTER });
            }
            // The daemon may be restarting: try again
            Err(e) => eprintln!("⚠️ File list of torrent {}: {}", choice.id, e),
        }
        if decided.is_some() {
            break;
        }
        if let Ok(d) = tokio::time::timeout(POLL, &mut decision).await {
            // One more look at the list: it may have arrived just now
            decided = Some(d.unwrap_or(Decision::Cancel));
        }
    }
    let decided = match decided {
        Some(d) => d,
        None => decision.await.unwrap_or(Decision::Cancel),
    };
    choice.finish(decided).await
}

impl Choice {
    async fn finish(&mut self, decision: Decision) -> anyhow::Result<()> {
        match decision {
            Decision::Cancel => {
                // Delete data only in the temporary folder
                self.client.remove_torrent(self.id, self.probe.is_some()).await?;
                self.drop_probe_folder();
            }
            Decision::Download { skipped } => {
                if self.probe.is_some() {
                    self.leave_probe_folder().await?;
                }
                if !skipped.is_empty() {
                    self.client.set_files_wanted(self.id, skipped, false).await?;
                }
                self.client.set_torrent_action(self.id, "torrent-start").await?;
            }
        }
        Ok(())
    }

    /// The magnet has its file list: turn it into a stopped torrent in the real folder
    async fn make_ordinary(&mut self) -> anyhow::Result<()> {
        if self.probe.is_some() {
            if let Some(data) = self.torrent_file().await {
                self.client.remove_torrent(self.id, true).await?;
                self.drop_probe_folder();
                self.id = self.client.add_paused(&AddSource::Metainfo(data)).await?.id;
                return Ok(());
            }
            // The daemon's files cannot be read (it runs as another user)
            self.leave_probe_folder().await?;
        }
        self.stop().await
    }

    /// The `.torrent` that the daemon made of the magnet, base64
    async fn torrent_file(&mut self) -> Option<String> {
        use base64::Engine as _;
        let path = self.client.get_torrent_file_path(self.id).await.ok()??;
        // While there is no list the daemon keeps a `.magnet` file
        if !path.ends_with(".torrent") {
            return None;
        }
        let bytes = std::fs::read(path).ok()?;
        (bytes.first() == Some(&b'd')).then(|| base64::prelude::BASE64_STANDARD.encode(bytes))
    }

    /// Point the torrent to the real folder (nothing is moved: there is no data yet)
    async fn leave_probe_folder(&mut self) -> anyhow::Result<()> {
        let dir = self.client.get_download_dir().await?;
        self.client.set_location(self.id, &dir).await?;
        self.drop_probe_folder();
        Ok(())
    }

    /// Transmission checks a torrent that just got its list and may start it again after
    /// that: ask until it stays stopped
    async fn stop(&mut self) -> anyhow::Result<()> {
        let mut stopped = 0;
        for _ in 0..20 {
            match self.client.get_file_list(self.id).await? {
                Some(t) if t.status == 0 => stopped += 1,
                Some(_) => {
                    stopped = 0;
                    self.client.set_torrent_action(self.id, "torrent-stop").await?;
                }
                None => return Ok(()),
            }
            if stopped == 2 {
                break;
            }
            tokio::time::sleep(POLL).await;
        }
        Ok(())
    }

    /// Only if empty; Transmission deletes what it wrote there
    fn drop_probe_folder(&mut self) {
        if let Some(dir) = self.probe.take() {
            let _ = std::fs::remove_dir(&dir);
            if let Some(root) = dir.parent() {
                let _ = std::fs::remove_dir(root);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_paths_inside_the_temporary_folder() {
        assert!(is_inside("/home/u/.cache/torrenter/magnets/ab", "/home/u/.cache/torrenter/magnets"));
        assert!(!is_inside("/home/u/.cache/torrenter/magnets", "/home/u/.cache/torrenter/magnets"));
        assert!(!is_inside("/home/u/.cache/torrenter/magnets-2/ab", "/home/u/.cache/torrenter/magnets"));
        assert!(!is_inside("/home/u/Downloads", "/home/u/.cache/torrenter/magnets"));
        assert!(is_inside("C:/Users/u/AppData/Local/torrenter/magnets/ab", "C:\\Users\\u\\AppData\\Local\\torrenter\\magnets"));
    }

    #[test]
    fn labels_say_what_download_does() {
        assert_eq!(download_label(true, true), "Download");
        assert_eq!(download_label(false, false), "Download All");
        assert_eq!(download_label(false, true), "Download Anyway");
        assert_eq!(waiting_text(0.0, true).0, "Nobody Has Answered Yet");
        // Somebody answered after the minute: no longer "nobody"
        assert_eq!(waiting_text(0.4, true).1, "40% received");
    }
}
