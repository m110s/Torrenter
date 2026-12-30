//! Transfer per day for the "Today" tile: how much the daemon's all-time counters grow between
//! two refreshes, added to the current day. Kept in a small file, a month long.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::clock;

const KEEP_DAYS: i64 = 31;
const SAVE_EVERY: Duration = Duration::from_secs(60);

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct History {
    /// Day number → (downloaded, uploaded)
    days: BTreeMap<i64, (i64, i64)>,
    /// Daemon and its counters at the last refresh. Not saved: what was transferred while
    /// Torrenter was closed cannot be split into days.
    #[serde(skip)]
    last: Option<(String, i64, i64)>,
    #[serde(skip)]
    changed: bool,
    #[serde(skip)]
    saved: Option<Instant>,
}

/// One day of the week shown in the tile
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Day {
    pub number: i64,
    pub downloaded: i64,
    pub uploaded: i64,
}

impl Day {
    /// Both directions together
    pub fn total(&self) -> i64 {
        self.downloaded + self.uploaded
    }

    /// Height of the day's bar, 0–1 of the busiest day in the week
    pub fn share(&self, week: &[Day; 7]) -> f64 {
        let most = week.iter().map(Day::total).max().unwrap_or(0).max(1);
        self.total() as f64 / most as f64
    }

    /// "Today", "Yesterday", "Mon"
    pub fn name(&self, today: i64) -> &'static str {
        match today - self.number {
            0 => "Today",
            1 => "Yesterday",
            _ => clock::weekday(self.number),
        }
    }
}

impl History {
    fn record(&mut self, daemon: &str, downloaded: i64, uploaded: i64, today: i64) {
        let last = self.last.replace((daemon.to_string(), downloaded, uploaded));
        // Another daemon, or its statistics were reset: start counting from here
        let Some((_, down, up)) = last.filter(|(d, down, up)| d == daemon && *down <= downloaded && *up <= uploaded) else {
            return;
        };
        let (down, up) = (downloaded - down, uploaded - up);
        if down == 0 && up == 0 {
            return;
        }
        let day = self.days.entry(today).or_default();
        day.0 += down;
        day.1 += up;
        self.days.retain(|day, _| *day > today - KEEP_DAYS);
        self.changed = true;
    }

    fn week(&self, today: i64) -> [Day; 7] {
        std::array::from_fn(|i| {
            let number = today - 6 + i as i64;
            let (downloaded, uploaded) = self.days.get(&number).copied().unwrap_or_default();
            Day { number, downloaded, uploaded }
        })
    }

    fn save(&mut self) {
        self.saved = Some(Instant::now());
        if !std::mem::take(&mut self.changed) {
            return;
        }
        let Some(path) = path() else { return };
        let write = || -> std::io::Result<()> {
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            // A crash while writing must not leave half a file
            let new = path.with_extension("new");
            std::fs::write(&new, serde_json::to_vec(self)?)?;
            std::fs::rename(&new, &path)
        };
        if let Err(e) = write() {
            eprintln!("⚠️ Could not save the transfer history: {e}");
        }
    }
}

fn path() -> Option<PathBuf> {
    Some(dirs::data_local_dir()?.join("torrenter").join("history.json"))
}

static HISTORY: Mutex<Option<History>> = Mutex::new(None);

fn with<T>(action: impl FnOnce(&mut History) -> T) -> T {
    let mut history = HISTORY.lock().unwrap_or_else(|e| e.into_inner());
    action(history.get_or_insert_with(|| {
        path().and_then(|p| std::fs::read(p).ok()).and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
    }))
}

/// After every refresh: the daemon's address and its all-time counters
pub fn record(daemon: &str, downloaded: i64, uploaded: i64) {
    let today = clock::local(clock::now()).day_number();
    with(|h| {
        h.record(daemon, downloaded, uploaded, today);
        if h.saved.get_or_insert_with(Instant::now).elapsed() >= SAVE_EVERY {
            h.save();
        }
    });
}

/// On exit
pub fn save() {
    with(History::save);
}

/// The last seven days, today is the last one
pub fn week() -> [Day; 7] {
    let today = clock::local(clock::now()).day_number();
    with(|h| h.week(today))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn growth_goes_to_the_current_day() {
        let mut h = History::default();
        h.record("a", 1000, 100, 50);
        assert_eq!(h.week(50)[6], Day { number: 50, ..Default::default() });
        h.record("a", 1500, 130, 50);
        h.record("a", 1700, 130, 51);
        let week = h.week(51);
        assert_eq!(week[5], Day { number: 50, downloaded: 500, uploaded: 30 });
        assert_eq!(week[6], Day { number: 51, downloaded: 200, uploaded: 0 });
        assert_eq!((week[6].name(51), week[5].name(51)), ("Today", "Yesterday"));
    }

    #[test]
    fn another_daemon_or_a_reset_is_not_a_transfer() {
        let mut h = History::default();
        h.record("a", 1000, 100, 50);
        h.record("b", 9_000_000, 100, 50);
        h.record("b", 10, 0, 50);
        h.record("b", 30, 0, 50);
        assert_eq!(h.week(50)[6].downloaded, 20);
    }

    #[test]
    fn bars_add_up_both_directions() {
        let mut week = [Day::default(); 7];
        assert_eq!(week[6].share(&week), 0.);
        week[2] = Day { number: 2, downloaded: 10, uploaded: 90 };
        week[6] = Day { number: 6, downloaded: 40, uploaded: 10 };
        assert_eq!((week[2].share(&week), week[6].share(&week)), (1., 0.5));
    }

    #[test]
    fn old_days_are_dropped() {
        let mut h = History::default();
        for day in 0..100 {
            h.record("a", day * 10, 0, day);
        }
        assert_eq!(h.days.len() as i64, KEEP_DAYS);
        let saved = serde_json::to_string(&h).unwrap();
        let loaded: History = serde_json::from_str(&saved).unwrap();
        assert_eq!(loaded.week(99), h.week(99));
    }
}
