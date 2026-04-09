use crate::transmission::TorrentInfo;

// === WANTED FILES CALCULATION LOGIC ===

#[derive(Debug, Clone)]
pub struct WantedFilesStats {
    pub wanted_total_size: i64,
    pub wanted_downloaded: i64,
    pub wanted_progress: f64,
}

// GLAVNA FUNKCIJA: Izračunaj wanted files statistike
pub fn calculate_wanted_files_stats_initial(torrent: &TorrentInfo) -> WantedFilesStats {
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
pub fn should_show_wanted_size_initial(torrent: &TorrentInfo) -> bool {
    if let Some(_files) = &torrent.files {
        if let Some(wanted_array) = &torrent.wanted {
            let all_wanted = wanted_array.iter().all(|&wanted| wanted != 0);
            let has_unwanted = !all_wanted;
            return has_unwanted;
        }
    }
    
    false
}

// PROGRESS HELPER: Dobij progress na osnovu wanted files
pub fn get_effective_progress_initial(torrent: &TorrentInfo) -> f64 {
    if should_show_wanted_size_initial(torrent) {
        calculate_wanted_files_stats_initial(torrent).wanted_progress
    } else {
        torrent.percent_done
    }
}

// NOVA FUNKCIJA: Proveri da li je wanted torrent completed
pub fn is_wanted_torrent_completed(torrent: &TorrentInfo) -> bool {
    let effective_progress = get_effective_progress_initial(torrent);
    effective_progress >= 1.0
}
