//! Connection to Transmission as the user sees it. Transmission answers from the same thread
//! that reads and writes the disk: while the disk is slow (copying, a bad sector, a weak
//! laptop) it is silent for seconds, or even minutes, but it still runs. That is NOT a lost
//! connection: the refresh waits for the answer, the list stays as it was, and only the status
//! bar says that Transmission is busy.

use crate::fetch::{fetch_snapshot, Snapshot};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};

/// Quiet for this long → the status bar says so
const STEP: Duration = Duration::from_secs(5);
/// Quiet for this long → the banner with Reconnect; the request is sent again
const GIVE_UP: Duration = Duration::from_secs(120);

/// When Transmission last answered
static ANSWERED: Mutex<Option<Instant>> = Mutex::new(None);

pub enum Update {
    /// No answer yet; how long Transmission has been quiet (every 5 s)
    Waiting(Duration),
    Done(Result<Snapshot, String>),
}

/// One refresh on a Tokio runtime. Any executor can read the channel; `Done` comes last.
pub fn refresh(runtime: &tokio::runtime::Handle, url: String, selected: Option<i32>) -> UnboundedReceiver<Update> {
    let (tx, rx) = unbounded_channel();
    runtime.spawn(async move {
        let result = match wait(&url, selected, &tx).await {
            // Our own daemon died: start it again instead of asking the user to do it
            Err(e) if crate::daemon::died() => {
                eprintln!("⚠️ transmission-daemon stopped ({e}), starting it again");
                match tokio::task::spawn_blocking(crate::daemon::ensure_daemon_running).await {
                    Ok(Ok(())) => wait(&url, selected, &tx).await,
                    Ok(Err(e)) => Err(e.to_string()),
                    Err(_) => Err(e),
                }
            }
            result => result,
        };
        if result.is_ok() {
            *ANSWERED.lock().unwrap() = Some(Instant::now());
        }
        let _ = tx.send(Update::Done(result));
    });
    rx
}

async fn wait(url: &str, selected: Option<i32>, tx: &UnboundedSender<Update>) -> Result<Snapshot, String> {
    let started = Instant::now();
    let quiet = || ANSWERED.lock().unwrap().unwrap_or(started).elapsed();
    let fetch = fetch_snapshot(url, selected);
    tokio::pin!(fetch);
    loop {
        tokio::select! {
            result = &mut fetch => return result,
            _ = tokio::time::sleep(STEP) => {}
        }
        if started.elapsed() >= GIVE_UP {
            return Err(format!("Transmission has not answered for {}", duration(quiet())));
        }
        let _ = tx.send(Update::Waiting(quiet()));
    }
}

fn duration(d: Duration) -> String {
    match d.as_secs() {
        s @ 0..=59 => format!("{s} s"),
        s => format!("{} min", s / 60),
    }
}

/// Status bar: „Transmission is busy (15 s)“
pub fn busy_text(quiet: Duration) -> String {
    format!("Transmission is busy ({})", duration(quiet))
}

pub const BUSY_TOOLTIP: &str = "Transmission is running, but has not answered yet. \
Usually it waits for a slow or busy disk.\nThe list shows the last known state.";

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    #[test]
    fn busy_texts() {
        assert_eq!(busy_text(Duration::from_secs(12)), "Transmission is busy (12 s)");
        assert_eq!(busy_text(Duration::from_secs(150)), "Transmission is busy (2 min)");
    }

    /// A daemon that is silent for a while is waited for, not reported as lost
    #[test]
    fn a_slow_answer_is_not_an_error() {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/transmission/rpc", server.local_addr().unwrap());
        std::thread::spawn(move || {
            let mut slow = true;
            for stream in server.incoming() {
                let mut stream = stream.unwrap();
                let pause = std::mem::take(&mut slow);
                std::thread::spawn(move || {
                    let mut buf = [0; 8192];
                    let _ = stream.read(&mut buf);
                    if pause {
                        std::thread::sleep(Duration::from_millis(5500));
                    }
                    let body = r#"{"result":"success","arguments":{"torrents":[]}}"#;
                    let _ = write!(stream, "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}", body.len());
                });
            }
        });
        let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
        let mut updates = refresh(runtime.handle(), url, None);
        assert!(matches!(updates.blocking_recv(), Some(Update::Waiting(d)) if d >= STEP));
        assert!(matches!(updates.blocking_recv(), Some(Update::Done(Ok(_)))));
        assert!(updates.blocking_recv().is_none());
    }
}
