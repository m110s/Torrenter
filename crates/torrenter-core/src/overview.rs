//! Texts of the tiles above the list: all torrents together.

use crate::history::Day;
use crate::transmission::TorrentInfo;
use crate::wanted::format_eta;
use crate::{clock, format_size, format_size_short, format_speed};

/// A tile's big value, the small line under it and the tooltip
#[derive(Clone, Debug, PartialEq)]
pub struct Tile {
    pub value: String,
    pub detail: String,
    pub tooltip: String,
}

/// "0 B/s" instead of the bare "0" of the list
pub fn speed_text(speed: i64) -> String {
    if speed == 0 { "0 B/s".to_string() } else { format_speed(speed) }
}

/// When everything that downloads or waits in the queue is finished, at the present speed
pub fn all_done(torrents: &[TorrentInfo]) -> Tile {
    let active: Vec<&TorrentInfo> = torrents.iter().filter(|t| matches!(t.status, 3 | 4) && t.percent_done < 1.).collect();
    if active.is_empty() {
        return Tile {
            value: "—".into(),
            detail: "Nothing to download".into(),
            tooltip: "No torrent is downloading or waiting in the queue".into(),
        };
    }
    let left: i64 = active.iter().map(|t| t.left_until_done).sum();
    let speed: i64 = active.iter().map(|t| t.rate_download).sum();
    let count = active.len();
    let torrents = if count == 1 { "1 torrent".to_string() } else { format!("{count} torrents") };
    let detail = format!("{} left", format_size(left));
    if speed == 0 || left == 0 {
        return Tile { value: "—".into(), tooltip: format!("{torrents}, {detail}\nNobody is sending right now"), detail };
    }
    let seconds = left / speed + 1;
    Tile {
        value: format_eta(seconds),
        tooltip: format!("{torrents}, {detail}\nAt the present speed, everything is finished {}", at(seconds)),
        detail,
    }
}

fn at(seconds: i64) -> String {
    let end = clock::finish(clock::now(), seconds);
    if seconds < 24 * 3600 { format!("at {end}") } else { format!("on {end}") }
}

/// Downloaded and uploaded today, side by side; the tooltip lists the whole week
pub struct Today {
    pub downloaded: String,
    pub uploaded: String,
    pub tooltip: String,
}

pub fn today(week: &[Day; 7]) -> Today {
    let today = week[6];
    let lines: Vec<String> = week
        .iter()
        .rev()
        .map(|d| format!("{}: ↓ {}  ↑ {}", d.name(today.number), format_size(d.downloaded), format_size(d.uploaded)))
        .collect();
    Today {
        downloaded: format!("↓ {}", format_size_short(today.downloaded)),
        uploaded: format!("↑ {}", format_size_short(today.uploaded)),
        tooltip: lines.join("\n"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn torrent(status: i32, done: f64, left: i64, speed: i64) -> TorrentInfo {
        serde_json::from_value(serde_json::json!({
            "id": 1, "name": "t", "status": status, "percentDone": done, "rateDownload": speed, "rateUpload": 0,
            "totalSize": 0, "downloadedEver": 0, "uploadedEver": 0, "leftUntilDone": left
        }))
        .unwrap()
    }

    #[test]
    fn everything_that_downloads_or_waits_counts() {
        let list = [torrent(4, 0.5, 600_000, 1000), torrent(3, 0., 599_000, 0), torrent(0, 0.1, 900_000, 0), torrent(6, 1., 0, 0)];
        let tile = all_done(&list);
        assert_eq!(tile.value, "20m");
        assert_eq!(tile.detail, "1.1 MB left");
    }

    #[test]
    fn today_is_short_and_the_tooltip_exact() {
        let mut week = [Day::default(); 7];
        week[6] = Day { number: 9, downloaded: 35 << 30, uploaded: 1_288_490_189 };
        let tile = today(&week);
        assert_eq!((tile.downloaded.as_str(), tile.uploaded.as_str()), ("↓ 35 GB", "↑ 1.2 GB"));
        assert!(tile.tooltip.starts_with("Today: ↓ 35.0 GB  ↑ 1.2 GB\n"));
    }

    #[test]
    fn nothing_or_no_speed() {
        assert_eq!(all_done(&[torrent(6, 1., 0, 0)]).detail, "Nothing to download");
        let waiting = all_done(&[torrent(4, 0.5, 1024, 0)]);
        assert_eq!((waiting.value.as_str(), waiting.detail.as_str()), ("—", "1.0 KB left"));
        assert!(waiting.tooltip.starts_with("1 torrent, 1.0 KB left"));
    }
}
