//! Size and progress of only the wanted (checked) files of a torrent.

use crate::transmission::TorrentInfo;

/// Wanted files statistics
#[derive(Debug, Clone)]
pub struct WantedFilesStats {
    pub wanted_total_size: i64,
    pub wanted_downloaded: i64,
    pub wanted_progress: f64,
}

// GLAVNA FUNKCIJA: Izračunaj wanted files statistike
pub fn calculate_wanted_files_stats(torrent: &TorrentInfo) -> WantedFilesStats {
    // Tačno: zbir veličina wanted fajlova (files = puna lista za selektovani torrent ili
    // sintetička lista length/bytesCompleted za torrente sa preskočenim fajlovima).
    // NE koristiti `sizeWhenDone` kao veličinu — za kompletan torrent Transmission vraća punu veličinu.
    if let Some(files) = &torrent.files {
        if let Some(wanted_array) = &torrent.wanted {
            let mut total_size = 0i64;
            let mut downloaded = 0i64;
            
            for (i, file) in files.iter().enumerate() {
                if i < wanted_array.len() && wanted_array[i] != 0 {  // 0 = unwanted
                    let length = file.get("length").and_then(|l| l.as_i64()).unwrap_or(0);
                    let bytes_completed = file.get("bytesCompleted").and_then(|b| b.as_i64()).unwrap_or(0);
                    total_size += length;
                    downloaded += bytes_completed;
                }
            }
            
            let progress = if total_size > 0 {
                downloaded as f64 / total_size as f64
            } else {
                0.0
            };
            
            WantedFilesStats {
                wanted_total_size: total_size,
                wanted_downloaded: downloaded,
                wanted_progress: progress,
            }
        } else {
            // Fallback: ako nema wanted array, tretirati sve kao wanted
            WantedFilesStats {
                wanted_total_size: torrent.total_size,
                wanted_downloaded: torrent.downloaded_ever,
                wanted_progress: torrent.percent_done,
            }
        }
    } else {
        // Fallback: ako nema files array, koristiti torrent statistike
        WantedFilesStats {
            wanted_total_size: torrent.total_size,
            wanted_downloaded: torrent.downloaded_ever,
            wanted_progress: torrent.percent_done,
        }
    }
}

// HELPER: Treba li prikazati wanted size umesto total size?
pub fn should_show_wanted_size(torrent: &TorrentInfo) -> bool {
    // `wanted` (0/1 po fajlu) stiže i u lakom fetch-u — files lista nije potrebna
    if let Some(wanted_array) = &torrent.wanted {
        return wanted_array.contains(&0);
    }

    false
}

// PROGRESS HELPER: Dobij progress na osnovu wanted files
pub fn get_effective_progress(torrent: &TorrentInfo) -> f64 {
    if should_show_wanted_size(torrent) {
        calculate_wanted_files_stats(torrent).wanted_progress
    } else {
        torrent.percent_done
    }
}

/// 99.96 % is not yet 100
pub fn percent(progress: f64) -> String {
    if progress >= 1.0 { "100%".to_string() } else { format!("{:.1}%", (progress * 1000.0).floor() / 10.0) }
}

/// What ✴️ means, when the torrent has it (tooltip in Info and Files)
pub fn star_tip(torrent: &TorrentInfo) -> Option<String> {
    let wanted = torrent.wanted.as_ref().filter(|w| w.contains(&0))?;
    Some(star_text(wanted.iter().filter(|w| **w != 0).count(), wanted.len()))
}

pub fn star_text(selected: usize, files: usize) -> String {
    if selected == 0 {
        return "✴️ No files selected: nothing more is downloaded.".to_string();
    }
    format!("✴️ {selected} of {files} files selected.\nSize and progress count only those.")
}

/// "12.1% of 24.0 GB" (✴️ = of the wanted files only)
pub fn progress_text(torrent: &TorrentInfo) -> String {
    let wanted = should_show_wanted_size(torrent);
    let size = if wanted { calculate_wanted_files_stats(torrent).wanted_total_size } else { torrent.total_size };
    let percent = percent(get_effective_progress(torrent));
    if size <= 0 {
        return percent;
    }
    format!("{percent} of {}{}", crate::format_size(size), if wanted { " ✴️" } else { "" })
}

/// ETA of a completed download (shown in green); Transmission reports -1 for it
pub const FINISHED: &str = "Finished";

// ETA HELPER: ETA sa wanted files support
pub fn get_eta_info_with_wanted_support(torrent: &TorrentInfo) -> String {
    let wanted_stats = calculate_wanted_files_stats(torrent);
    let effective_progress = get_effective_progress(torrent);
    
    if let Some(eta) = torrent.eta {
        format_eta(eta)
    } else {
        // WANTED FILES ETA CALCULATION
        if torrent.rate_download > 0 && effective_progress < 1.0 {
            let remaining_bytes = wanted_stats.wanted_total_size - wanted_stats.wanted_downloaded;
            let eta_seconds = remaining_bytes / torrent.rate_download;
            format_eta(eta_seconds)
        } else if effective_progress >= 1.0 {
            "Complete".to_string()
        } else {
            "Unknown".to_string()
        }
    }
}

// HELPER: Format ETA
/// A longer time means that almost nothing arrives; the number of days would say nothing
pub const LONG_ETA: i64 = 365 * 86_400;

pub fn format_eta(eta_seconds: i64) -> String {
    if eta_seconds >= LONG_ETA {
        "Over a year".to_string()
    } else if eta_seconds < 0 {
        "Unknown".to_string()
    } else if eta_seconds == 0 {
        "Complete".to_string()
    } else if eta_seconds < 60 {
        format!("{}s", eta_seconds)
    } else if eta_seconds < 3600 {
        format!("{}m", eta_seconds / 60)
    } else if eta_seconds < 86400 {
        format!("{}h {}m", eta_seconds / 3600, (eta_seconds % 3600) / 60)
    } else {
        format!("{}d {}h", eta_seconds / 86400, (eta_seconds % 86400) / 3600)
    }
}

/// Connected peers as (seeders, leechers); None when the peers list was not fetched
pub fn peer_counts(torrent: &TorrentInfo) -> Option<(usize, usize)> {
    let peers = torrent.peers.as_ref()?;
    let seeders = peers
        .iter()
        .filter(|p| p.get("progress").and_then(|v| v.as_f64()).is_some_and(|v| v >= 1.0))
        .count();
    let leechers = peers
        .iter()
        .filter(|p| p.get("progress").and_then(|v| v.as_f64()).is_some_and(|v| v < 1.0))
        .count();
    Some((seeders, leechers))
}
