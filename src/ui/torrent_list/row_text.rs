//! Tekst reda torrenta: podnaslov (markup), veliki tooltip i akcentna boja.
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

// ISPRAVLJENA FUNKCIJA: Čitljiviji tooltip umesto kompaktnog
pub fn create_combined_tooltip(torrent: &TorrentInfo) -> String {
    let wanted_stats = calculate_wanted_files_stats(torrent);
    let show_wanted = should_show_wanted_size(torrent);
    let effective_progress = get_effective_progress(torrent);

    let progress = (effective_progress * 100.0) as u32;
    let dl_speed = format_speed(torrent.rate_download);
    let ul_speed = format_speed(torrent.rate_upload);

    let size_text = if show_wanted {
        format!(
            "{} ✴️ (wanted files only)",
            crate::utils::format_size(wanted_stats.wanted_total_size)
        )
    } else {
        crate::utils::format_size(torrent.total_size)
    };

    // Kreiraj kombinovani tooltip - IME PRVO, zatim detalji
    let mut tooltip_parts = Vec::new();

    // ===== IME TORRENTA NA VRHU =====
    tooltip_parts.push(format!("<b><big>{}</big></b>", gtk::glib::markup_escape_text(&torrent.name)));
    tooltip_parts.push("".to_string()); // Prazan red za razmak

    // ===== OSNOVNE INFORMACIJE =====
    let progress_text = if torrent.percent_done >= 1.0 || torrent.status == 6 {
        "Completed".to_string()
    } else {
        format!(
            "{} of {} ({}%)",
            crate::utils::format_size(torrent.downloaded_ever),
            crate::utils::format_size(torrent.total_size),
            progress
        )
    };
    tooltip_parts.push(format!("<b>Progress:</b> {}", progress_text));
    tooltip_parts.push(format!("<b>Size:</b> {}", size_text));

    // ===== BRZINE (samo ako su aktivne) =====
    if torrent.rate_download > 0 {
        tooltip_parts.push(format!("<b>Download Speed:</b> {}", dl_speed));
    }

    if torrent.rate_upload > 0 {
        tooltip_parts.push(format!("<b>Upload Speed:</b> {}", ul_speed));
    }

    // ===== PEER INFORMACIJE =====
    if let Some(peers_array) = &torrent.peers {
        if !peers_array.is_empty() {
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

            tooltip_parts.push(format!(
                "<b>Connected Peers:</b> {} total",
                peers_array.len()
            ));
            tooltip_parts.push(format!("  • <b>{} Seeders</b> (100% complete)", seeders));
            tooltip_parts.push(format!("  • <b>{} Leechers</b> (downloading)", leechers));
        }
    }

    // ===== ETA (samo za downloading) =====
    if torrent.status == 4 {
        let eta_info = get_eta_info_with_wanted_support(torrent);
        if eta_info != "Unknown" && eta_info != "Complete" {
            tooltip_parts.push(format!("<b>Estimated Time:</b> {}", eta_info));
        }
    }

    // ===== STATUS =====
    let status_text = if torrent.status == 0 && super::types::has_pending_label(&torrent.labels) {
        "Pending"
    } else {
        match torrent.status {
            0 => "Stopped",
            1 => "Check queued",
            2 => "Checking files",
            3 => "Download queued",
            4 => "Downloading",
            5 => "Seed queued",
            6 => "Seeding",
            _ => "Unknown status",
        }
    };
    tooltip_parts.push(format!("<b>Status:</b> {}", status_text));

    // ===== PRIORITY =====
    let priority_text = match torrent.bandwidth_priority {
        1 => "High",
        -1 => "Low",
        _ => "Normal",
    };
    tooltip_parts.push(format!("<b>Priority:</b> {}", priority_text));

    // ===== SPEED LIMIT =====
    {
        let config = crate::config::AppConfig::load().unwrap_or_default();

        let dl_text = if torrent.download_limit_enabled {
            format!("{} KB/s", torrent.download_limit)
        } else if config.download_speed_enabled {
            format!("{} KB/s", config.max_download_speed)
        } else {
            "Unlimited".to_string()
        };

        let ul_text = if torrent.upload_limit_enabled {
            format!("{} KB/s", torrent.upload_limit)
        } else if config.upload_speed_enabled {
            format!("{} KB/s", config.max_upload_speed)
        } else {
            "Unlimited".to_string()
        };

        tooltip_parts.push(format!("<b>Speed limit:</b> D: {}  U: {}", dl_text, ul_text));
    }

    // Joined sa nova linija
    tooltip_parts.join("\n")
}

/// Podnaslov reda (Pango markup): napredak, veličina, brzine, peer-ovi, ETA, prioritet, pending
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
    let circle = if effective_progress >= 1.0 {
        "🟢" // Zelena - 100%
    } else if effective_progress >= 0.5 {
        "🟠" // Narandžasta - 50-99%
    } else if effective_progress > 0.0 {
        "🟡" // Svetlo žuta - 1-49%
    } else {
        "⚪" // Bela/siva - 0%
    };

    let priority_label = match torrent.bandwidth_priority {
        1 => "H",
        -1 => "L",
        _ => "N",
    };

    // Auto-resume indicator - pending queue icon (accent color)
    let auto_resume_indicator = if super::types::has_pending_label(&torrent.labels) {
        let accent = theme_color("accent");
        format!("  •  <span foreground=\"{}\" size=\"large\" weight=\"bold\">⟳</span>", accent)
    } else {
        String::new()
    };

    let subtitle = if torrent.status == 4 && (torrent.rate_download > 0 || torrent.rate_upload > 0)
    {
        let peer_info = get_detailed_peer_info(torrent);
        let eta_info = get_eta_info_with_wanted_support(torrent);
        format!(
            "{} {}% of {}  •  ↓ {}  •  ↑ {}  •  {}  •  {}  •  {}{}",
            circle, progress, size_text, dl_speed, ul_speed, peer_info, eta_info, priority_label, auto_resume_indicator
        )
    } else if torrent.status == 6 && torrent.rate_upload > 0 {
        let peer_info = get_detailed_peer_info(torrent);
        format!(
            "{} {}% of {}  •  ↑ {}  •  {}  •  {}{}",
            circle, progress, size_text, ul_speed, peer_info, priority_label, auto_resume_indicator
        )
    } else if torrent.status == 0 {
        // Stopped - check if pending
        if super::types::has_pending_label(&torrent.labels) {
            // Pending: show like queued torrent
            format!(
                "{} {}% of {}  •  Waiting to resume  •  {}{}",
                circle, progress, size_text, priority_label, auto_resume_indicator
            )
        } else {
            // Regular stopped
            format!("{} {}% of {}  •  Stopped  •  {}{}",circle, progress, size_text, priority_label, auto_resume_indicator)
        }
    } else {
        let status_text = match torrent.status {
            1 => "Check queued".to_string(),
            2 => "Checking".to_string(),
            3 => "Download queued".to_string(),
            5 => "Seed queued".to_string(),
            // Seed bez saobraćaja: preuzimanje je gotovo
            6 => format!(
                "<span foreground=\"{}\" weight=\"bold\">{}</span>",
                theme_color("success"),
                crate::ui::FINISHED
            ),
            _ => "Unknown".to_string(),
        };
        format!(
            "{} {}% of {}  •  {}  •  {}{}",
            circle, progress, size_text, status_text, priority_label, auto_resume_indicator
        )
    };


    subtitle
}
