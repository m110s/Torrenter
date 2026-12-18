//! Small live indicators shared by both UIs: the session speed history (sidebar
//! chart) and the status badge next to a torrent's name.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use crate::transmission::TorrentInfo;

/// Samples in the speed chart (about a minute: one sample per refresh, at most one per 1.5 s)
pub const SPEED_SAMPLES: usize = 30;

/// Session download / upload speed for the last minute
#[derive(Default)]
pub struct SpeedHistory {
    samples: VecDeque<(i64, i64)>,
    last: Option<Instant>,
}

impl SpeedHistory {
    /// Adds a sample; refreshes closer than 1.5 s apart replace the last one
    /// (a user action triggers an extra refresh — the chart must keep its time scale)
    pub fn push(&mut self, down: i64, up: i64) {
        let now = Instant::now();
        if self.last.is_some_and(|t| now.duration_since(t) < Duration::from_millis(1500)) {
            if let Some(last) = self.samples.back_mut() {
                *last = (down, up);
            }
            return;
        }
        self.last = Some(now);
        if self.samples.len() == SPEED_SAMPLES {
            self.samples.pop_front();
        }
        self.samples.push_back((down, up));
    }

    /// Download (`upload == false`) or upload speeds, oldest first
    pub fn series(&self, upload: bool) -> Vec<i64> {
        self.samples.iter().map(|&(d, u)| if upload { u } else { d }).collect()
    }
}

/// Small label after the torrent's name for states the status text does not show well
pub enum StatusBadge {
    Error(String),
    Verifying,
    Metadata(f64),
    Stalled,
}

impl StatusBadge {
    pub fn of(t: &TorrentInfo) -> Option<StatusBadge> {
        if t.error > 1 {
            return Some(StatusBadge::Error(t.error_string.clone()));
        }
        match t.status {
            1 | 2 => Some(StatusBadge::Verifying),
            4 if t.metadata_percent_complete < 1.0 => Some(StatusBadge::Metadata(t.metadata_percent_complete)),
            4 if t.is_stalled => Some(StatusBadge::Stalled),
            _ => None,
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            StatusBadge::Error(_) => "Error",
            StatusBadge::Verifying => "Verifying",
            StatusBadge::Metadata(_) => "Fetching metadata",
            StatusBadge::Stalled => "Stalled",
        }
    }

    pub fn tooltip(&self) -> String {
        match self {
            StatusBadge::Error(e) if e.is_empty() => "Transmission reported an error".into(),
            StatusBadge::Error(e) => e.clone(),
            StatusBadge::Verifying => "Checking the downloaded data".into(),
            StatusBadge::Metadata(p) => format!("Getting the torrent's file list from peers ({:.0}%)", p * 100.0),
            StatusBadge::Stalled => "No data has arrived for a while".into(),
        }
    }
}
