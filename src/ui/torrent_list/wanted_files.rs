use crate::transmission::TorrentInfo;
use super::types::WantedFilesStats;

// GLAVNA FUNKCIJA: Izračunaj wanted files statistike
pub fn calculate_wanted_files_stats(torrent: &TorrentInfo) -> WantedFilesStats {
    // Primarno: Transmission-ova polja (dostupna i u lakom fetch-u, bez files liste).
    // sizeWhenDone = bajtovi wanted delova, percentDone je već relativan na wanted deo.
    if torrent.size_when_done > 0 {
        return WantedFilesStats {
            wanted_total_size: torrent.size_when_done,
            wanted_downloaded: (torrent.size_when_done - torrent.left_until_done).max(0),
            wanted_progress: torrent.percent_done,
        };
    }

    // Fallback: zbir po files listi (stari podaci / torrent bez sizeWhenDone)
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
        return wanted_array.iter().any(|&wanted| wanted == 0);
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
pub fn format_eta(eta_seconds: i64) -> String {
    if eta_seconds < 0 {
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

// NOVA FUNKCIJA: Dobij detaljne peer informacije (seeders/leechers) sa markup-om
pub fn get_detailed_peer_info(torrent: &TorrentInfo) -> String {
    if let Some(peers_array) = &torrent.peers {
        if peers_array.is_empty() {
            return "no peers".to_string();
        }
        
        let mut seeders = 0;
        let mut leechers = 0;
        
        for peer in peers_array {
            if let Some(progress) = peer.get("progress").and_then(|p| p.as_f64()) {
                if progress >= 1.0 {
                    seeders += 1;
                } else {
                    leechers += 1;
                }
            }
        }
        
        // POVEĆAN KONTRAST - uspešna zelena + akcent plava (GTK stilovi)
        // Koristimo vrlo kontrastne boje i bold za bolje čitanje
        format!("<span color='#2d7d32' weight='bold'>∙{}</span> <span color='#1976d2' weight='bold'>∙{}</span>", seeders, leechers)
    } else {
        "no peers".to_string()
    }
}
