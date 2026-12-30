//! Tekst reda torrenta: podnaslov (markup) i boje iz teme.
//! Ranije isti kod u `row_creation.rs` (novi red) i `refresh.rs` (osvežavanje u mestu).

use gtk::prelude::*;

use crate::transmission::TorrentInfo;
use crate::utils::format_speed;

use super::wanted_files::*;

/// Trenutna boja iz teme (hex, za Pango markup): klasa "accent", "success"…
fn theme_color(css_class: &str) -> String {
    // Create a temporary widget with the class to query its color
    let temp_box = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    temp_box.add_css_class(css_class);

    // Get the color directly (GTK 4.10+)
    let color = temp_box.color();

    // Convert RGBA to hex string
    format!("#{:02x}{:02x}{:02x}",
        (color.red() * 255.0) as u8,
        (color.green() * 255.0) as u8,
        (color.blue() * 255.0) as u8)
}

/// Podnaslov reda (Pango markup): napredak, veličina, brzine, peer-ovi, ETA, prioritet, šta čeka
pub fn subtitle_markup(torrent: &TorrentInfo) -> String {
    let wanted_stats = calculate_wanted_files_stats(torrent);
    let show_wanted = should_show_wanted_size(torrent);
    let effective_progress = get_effective_progress(torrent);

    let progress = (effective_progress * 100.0) as u32;
    let dl_speed = format_speed(torrent.rate_download);
    let ul_speed = format_speed(torrent.rate_upload);

    let size_text = if show_wanted {
        format!(
            "{} ✴️",
            crate::utils::format_size(wanted_stats.wanted_total_size)
        )
    } else {
        crate::utils::format_size(torrent.total_size)
    };

    // Kružić sa bojom u zavisnosti od progresa (kao u peers)
    let circle = torrenter_core::details::progress_circle(effective_progress);

    let priority_label = match torrent.bandwidth_priority {
        1 => "H",
        -1 => "L",
        _ => "N",
    };

    let subtitle = if torrent.status == 4 && (torrent.rate_download > 0 || torrent.rate_upload > 0)
    {
        let peer_info = get_detailed_peer_info(torrent);
        let eta_info = get_eta_info_with_wanted_support(torrent);
        format!(
            "{} {}% of {}  •  ↓ {}  •  ↑ {}  •  {}  •  {}  •  {}",
            circle, progress, size_text, dl_speed, ul_speed, peer_info, eta_info, priority_label
        )
    } else if torrent.status == 6 && torrent.rate_upload > 0 {
        let peer_info = get_detailed_peer_info(torrent);
        format!(
            "{} {}% of {}  •  ↑ {}  •  {}  •  {}",
            circle, progress, size_text, ul_speed, peer_info, priority_label
        )
    } else if torrent.status == 0 {
        // Stopped - check if pending
        if super::types::has_pending_label(&torrent.labels) {
            format!(
                "{} {}% of {}  •  <span foreground=\"{}\" weight=\"bold\">{}</span>  •  {}",
                circle, progress, size_text, theme_color("accent"), super::types::waiting_text(torrent.id), priority_label
            )
        } else {
            // Regular stopped
            format!("{} {}% of {}  •  Stopped  •  {}", circle, progress, size_text, priority_label)
        }
    } else {
        let status_text = match torrent.status {
            1 | 2 => torrenter_core::details::verify_text(torrent).unwrap_or_default(),
            3 => "Download queued".to_string(),
            4 => "Downloading".to_string(),
            5 => "Seed queued".to_string(),
            // Seed bez saobraćaja: preuzimanje je gotovo
            6 => format!(
                "<span foreground=\"{}\" weight=\"bold\">{}</span>  •  {}",
                theme_color("success"),
                crate::ui::FINISHED,
                torrenter_core::details::last_upload(torrent)
            ),
            _ => "Unknown".to_string(),
        };
        format!(
            "{} {}% of {}  •  {}  •  {}",
            circle, progress, size_text, status_text, priority_label
        )
    };

    subtitle
}
