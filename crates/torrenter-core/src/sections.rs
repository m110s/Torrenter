//! Redosled glavne liste: sekcije (Downloading → Waiting → Queued → Stopped → Seeding → Verifying)
//! i sortiranje unutar sekcije po izabranom kriterijumu. Koristi ih SortListModel
//! (`list_view.rs`) — section sorter + sorter.

use crate::pending::has_pending_label;
use crate::transmission::TorrentInfo;
use crate::wanted::*;

/// Sort criteria (config values: name, progress, added_date, finished_date, size, upload_ratio)
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SortCriteria {
    Name,
    Progress,
    AddedDate,
    FinishedDate,
    Size,
    UploadRatio,
}

/// Sort direction (config values: asc, desc)
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SortDirection {
    Ascending,
    Descending,
}

impl SortCriteria {
    pub fn from_string(s: &str) -> Self {
        match s {
            "progress" => SortCriteria::Progress,
            "added_date" => SortCriteria::AddedDate,
            "finished_date" => SortCriteria::FinishedDate,
            "size" => SortCriteria::Size,
            "upload_ratio" => SortCriteria::UploadRatio,
            _ => SortCriteria::Name,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            SortCriteria::Name => "name",
            SortCriteria::Progress => "progress",
            SortCriteria::AddedDate => "added_date",
            SortCriteria::FinishedDate => "finished_date",
            SortCriteria::Size => "size",
            SortCriteria::UploadRatio => "upload_ratio",
        }
    }
}

impl SortDirection {
    pub fn from_string(s: &str) -> Self {
        match s {
            "desc" => SortDirection::Descending,
            _ => SortDirection::Ascending,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            SortDirection::Ascending => "asc",
            SortDirection::Descending => "desc",
        }
    }
}

/// Message when a torrent that should be shown is not in the list
pub const HIDDEN_TORRENT: &str = "The search or the filter hides this torrent";

/// Redni broj sekcije torrenta (manji = više u listi)
pub fn section_rank(torrent: &TorrentInfo) -> u8 {
    match torrent.status {
        4 => 0,                                            // Downloading
        0 if has_pending_label(&torrent.labels) => 1,      // Waiting (Download Later)
        3 | 5 => 2,                                        // Download / seed queued
        0 => 3,                                            // Stopped
        6 => 4,                                            // Seeding
        _ => 5,                                            // Verifying (i na redu za proveru)
    }
}

/// Naslov sekcije za `section_rank`
pub fn section_title(rank: u8) -> &'static str {
    match rank {
        0 => "Downloading",
        1 => "Waiting",
        2 => "Queued",
        3 => "Stopped",
        4 => "Seeding",
        _ => "Verifying",
    }
}

/// Poređenje dva torrenta po kriterijumu i smeru sortiranja
pub fn compare_torrents(
    a: &TorrentInfo,
    b: &TorrentInfo,
    criteria: &SortCriteria,
    direction: &SortDirection,
) -> std::cmp::Ordering {
    let comparison = match criteria {
        SortCriteria::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),

        SortCriteria::Progress => {
            let a_progress = get_effective_progress(a);
            let b_progress = get_effective_progress(b);

            // FALLBACK: Ako su oba na 100% (seeding), sortira po Finished Date
            if a_progress >= 1.0 && b_progress >= 1.0 {
                let a_finished = a.done_date.unwrap_or(0);
                let b_finished = b.done_date.unwrap_or(0);

                // Noviji na vrh (veći timestamp = noviji = ide napred)
                b_finished.cmp(&a_finished)
            } else {
                // Normalno progress sortiranje
                a_progress
                    .partial_cmp(&b_progress)
                    .unwrap_or(std::cmp::Ordering::Equal)
            }
        }

        SortCriteria::AddedDate => {
            let a_date = a.added_date.unwrap_or(0);
            let b_date = b.added_date.unwrap_or(0);
            a_date.cmp(&b_date)
        }

        // NOVA OPCIJA: Finished Date - koristi done_date field
        SortCriteria::FinishedDate => {
            let a_finished = a.done_date.unwrap_or(0);
            let b_finished = b.done_date.unwrap_or(0);

            // Torrenti koji nisu završeni (done_date = 0) idu na kraj
            match (a_finished, b_finished) {
                (0, 0) => std::cmp::Ordering::Equal,   // Oba nisu završena
                (0, _) => std::cmp::Ordering::Greater, // A nije završen, ide na kraj
                (_, 0) => std::cmp::Ordering::Less,    // B nije završen, A ide napred
                (a, b) => a.cmp(&b),                   // Oba završena, sortira po datumu
            }
        }

        SortCriteria::Size => {
            let a_stats = calculate_wanted_files_stats(a);
            let b_stats = calculate_wanted_files_stats(b);
            let a_size = if should_show_wanted_size(a) {
                a_stats.wanted_total_size
            } else {
                a.total_size
            };
            let b_size = if should_show_wanted_size(b) {
                b_stats.wanted_total_size
            } else {
                b.total_size
            };
            a_size.cmp(&b_size)
        }

        // NOVA OPCIJA: Upload Ratio
        SortCriteria::UploadRatio => {
            let a_ratio = calculate_upload_ratio(a);
            let b_ratio = calculate_upload_ratio(b);
            a_ratio
                .partial_cmp(&b_ratio)
                .unwrap_or(std::cmp::Ordering::Equal)
        }
    };

    match direction {
        SortDirection::Ascending => comparison,
        SortDirection::Descending => comparison.reverse(),
    }

}

// NOVA HELPER FUNKCIJA: Izračunaj upload ratio sa wanted files support
fn calculate_upload_ratio(torrent: &TorrentInfo) -> f64 {
    // Prvo pokušaj sa transmission-ovim upload_ratio field-om
    if let Some(ratio) = torrent.upload_ratio {
        return ratio;
    }

    // Fallback: izračunaj manual sa wanted files support
    let wanted_stats = calculate_wanted_files_stats(torrent);
    let downloaded = if should_show_wanted_size(torrent) {
        wanted_stats.wanted_downloaded
    } else {
        torrent.downloaded_ever
    };

    if downloaded > 0 {
        torrent.uploaded_ever as f64 / downloaded as f64
    } else {
        0.0
    }
}

/// Full list order: section first, then the sort criteria, then id (stable)
pub fn compare_in_list(
    a: &TorrentInfo,
    b: &TorrentInfo,
    criteria: &SortCriteria,
    direction: &SortDirection,
) -> std::cmp::Ordering {
    section_rank(a)
        .cmp(&section_rank(b))
        .then_with(|| compare_torrents(a, b, criteria, direction))
        .then_with(|| a.id.cmp(&b.id))
}
