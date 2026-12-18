//! Small live indicators shared by both UIs: the session speed history (sidebar
//! chart), the piece map of a downloading torrent (progress bar) and the status
//! badge next to a torrent's name.

use std::collections::{HashMap, VecDeque};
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

/// Stretches in the piece map progress bar
pub const BAR_CELLS: usize = 120;
/// At most this many downloading torrents get a piece map bar (one small request)
pub const BAR_TORRENTS: usize = 20;

/// Piece map bars of the downloading torrents: id → share of pieces present per stretch (0–1)
pub async fn fetch_piece_bars(url: &str, torrents: &[TorrentInfo]) -> HashMap<i32, Vec<f32>> {
    use base64::Engine as _;
    let ids: Vec<i32> = torrents
        .iter()
        .filter(|t| t.status == 4 && t.percent_done < 1.0)
        .take(BAR_TORRENTS)
        .map(|t| t.id)
        .collect();
    if ids.is_empty() {
        return HashMap::new();
    }
    let Ok(mut client) = crate::client::get_transmission_client(url) else { return HashMap::new() };
    let Ok(raw) = client.get_pieces_of(&ids).await else { return HashMap::new() };
    raw.into_iter()
        .filter_map(|(id, (b64, count))| {
            let bits = base64::engine::general_purpose::STANDARD.decode(b64).ok()?;
            (count > 0).then(|| (id, piece_cells(&bits, count, BAR_CELLS)))
        })
        .collect()
}

/// Bitfield (MSB first) → `cells` stretches, each the share of its pieces that are present
pub fn piece_cells(bits: &[u8], count: usize, cells: usize) -> Vec<f32> {
    let cells = cells.min(count).max(1);
    let done = |i: usize| bits.get(i / 8).is_some_and(|b| (b >> (7 - i % 8)) & 1 == 1);
    (0..cells)
        .map(|c| {
            let (start, end) = (c * count / cells, ((c + 1) * count / cells).max(c * count / cells + 1));
            (start..end).filter(|&i| done(i)).count() as f32 / (end - start) as f32
        })
        .collect()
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

#[cfg(test)]
mod tests {
    use super::piece_cells;

    #[test]
    fn piece_cells_share_per_stretch() {
        // 16 delova: prvih 8 preuzeto, od drugih 8 samo poslednji
        let bits = [0xFF, 0x01];
        assert_eq!(piece_cells(&bits, 16, 4), vec![1.0, 1.0, 0.0, 0.25]);
        // manje delova nego ćelija → ćelija po delu
        assert_eq!(piece_cells(&[0b1010_0000], 3, 120), vec![1.0, 0.0, 1.0]);
    }
}
