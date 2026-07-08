use gtk::prelude::*;
use libadwaita::prelude::*;

use crate::transmission::TorrentInfo;
use crate::ui::dialogs::remove_torrent::show_remove_dialog;
use crate::ui::dialogs::torrent_properties::show_torrent_properties;
use crate::utils::format_speed;
use crate::{get_transmission_client, update_client_session_id};

use super::types::*;
use super::wanted_files::*;

// Helper function to get current accent color from GTK theme
fn get_accent_color() -> String {


    // Create a temporary widget with accent class to query its color
    let temp_box = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    temp_box.add_css_class("accent");

    // Get the color directly (GTK 4.10+)
    let color = temp_box.color();

    // Convert RGBA to hex string
    format!("#{:02x}{:02x}{:02x}",
        (color.red() * 255.0) as u8,
        (color.green() * 255.0) as u8,
        (color.blue() * 255.0) as u8)
}

// ISPRAVLJENA FUNKCIJA: Čitljiviji tooltip umesto kompaktnog
fn create_combined_tooltip(torrent: &TorrentInfo) -> String {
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
    tooltip_parts.push(format!("<b><big>{}</big></b>", &torrent.name));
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

// NOVO: Motion controller za hover detection
fn setup_hover_tooltip(widget: &gtk::Box, torrent: &TorrentInfo) {
    let motion_controller = gtk::EventControllerMotion::new();
    let torrent_clone = torrent.clone();

    motion_controller.connect_enter(move |controller, _, _| {
        // Ne postavljaj tooltip ako je context menu otvoren
        if let Ok(menu_open) = super::types::CONTEXT_MENU_OPEN.lock() {
            if *menu_open {
                return;
            }
        }

        if let Some(widget) = controller.widget() {
            let tooltip_text = create_combined_tooltip(&torrent_clone);
            widget.set_tooltip_markup(Some(&tooltip_text));
        }
    });

    // Dodaj controller na widget
    widget.add_controller(motion_controller);
}

// AŽURIRANO: create_torrent_row SA ENHANCED TOOLTIP SYSTEM
pub fn create_torrent_row(torrent: &TorrentInfo, widget_cache: TorrentWidgetCache) -> gtk::Widget {
    // === WANTED FILES CALCULATION - DODAJ NA POČETAK ===
    let wanted_stats = calculate_wanted_files_stats(torrent);
    let show_wanted = should_show_wanted_size(torrent);
    let effective_progress = get_effective_progress(torrent);

    // Kreiraj glavni group container prvo
    let group = gtk::Box::new(gtk::Orientation::Vertical, 0);
    group.add_css_class("torrent-container");

    // Dodaj CSS klasu za stopiran torrent da bude bleđi (ali NE za pending)
    if torrent.status == 0 && !super::types::has_pending_label(&torrent.labels) {
        group.add_css_class("torrent-stopped");
    }

    // Glavni horizontalni Box umesto ActionRow
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    row.set_margin_top(2);
    row.set_margin_bottom(1);
    row.set_margin_start(8);
    row.set_margin_end(8);

    // Setup kombinovani tooltip (ime + detalji) na grupi
    setup_hover_tooltip(&group, torrent);

    // Icon based on status
    let is_auto_resume = super::types::has_pending_label(&torrent.labels);
    let icon_name = match torrent.status {
        0 => {
            if is_auto_resume {
                "content-loading-symbolic"  // Auto-resume - use same as queued
            } else {
                "network-offline-symbolic"  // Stopped - network disconnected
            }
        }
        1 | 2 => "view-refresh-symbolic", // Checking
        3 | 5 => "content-loading-symbolic", // Queued
        4 | 6 => "network-transmit-symbolic", // Downloading & Seeding - ista ikona, različite rotacije
        _ => "dialog-question-symbolic",      // Unknown
    };

    let status_icon = gtk::Image::builder()
        .icon_name(icon_name)
        .pixel_size(32)
        .halign(gtk::Align::Center)
        .valign(gtk::Align::Center)
        .margin_start(8)
        .margin_end(8)
        .build();

    // Dodeli odgovarajuću CSS klasu za rotaciju na osnovu statusa
    match torrent.status {
        4 => status_icon.add_css_class("status-icon-download"), // Downloading - rotiraj 90° desno
        6 => status_icon.add_css_class("status-icon-upload"),   // Seeding - rotiraj 90° levo
        _ => status_icon.add_css_class("status-icon"),          // Ostali - bez rotacije
    }
    row.append(&status_icon);

    // Vertikalni Box za text (naslov + podnaslov)
    let text_box = gtk::Box::new(gtk::Orientation::Vertical, 3);
    text_box.set_valign(gtk::Align::Center);
    text_box.set_hexpand(true);
    text_box.set_margin_top(4);
    text_box.set_margin_bottom(4);

    // Naslov (ime torrenta)
    let title_label = gtk::Label::builder()
        .label(&torrent.name)
        .halign(gtk::Align::Start)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .single_line_mode(true)
        .xalign(0.0)
        .build();
    title_label.add_css_class("heading");

    // === AŽURIRANO: Status and progress info SA WANTED SUPPORT ===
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

    let limit_indicator = if torrent.download_limit_enabled || torrent.upload_limit_enabled {
        "  •  <span color=\"#e01b24\">●</span>"
    } else {
        ""
    };

    // Auto-resume indicator - pending queue icon (accent color)
    let auto_resume_indicator = if super::types::has_pending_label(&torrent.labels) {
        let accent = get_accent_color();
        format!("  •  <span foreground=\"{}\" size=\"large\" weight=\"bold\">⟳</span>", accent)
    } else {
        String::new()
    };

    let subtitle_text =
        if torrent.status == 4 && (torrent.rate_download > 0 || torrent.rate_upload > 0) {
            // Downloading with activity - KORISTI WANTED ETA
            let peer_info = get_detailed_peer_info(torrent);
            let eta_info = get_eta_info_with_wanted_support(torrent);
            format!(
                "{} {}% of {}  •  ↓ {}  •  ↑ {}  •  {}  •  {}  •  {}{}{}",
                circle, progress, size_text, dl_speed, ul_speed, peer_info, eta_info, priority_label, limit_indicator, auto_resume_indicator
            )
        } else if torrent.status == 6 && torrent.rate_upload > 0 {
            // Seeding with activity
            let peer_info = get_detailed_peer_info(torrent);
            format!(
                "{} {}% of {}  •  ↑ {}  •  {}  •  {}{}{}",
                circle, progress, size_text, ul_speed, peer_info, priority_label, limit_indicator, auto_resume_indicator
            )
        } else if torrent.status == 0 {
            // Stopped - check if pending
            if super::types::has_pending_label(&torrent.labels) {
                // Pending: show like queued torrent
                format!(
                    "{} {}% of {}  •  Waiting to resume  •  {}{}{}",
                    circle, progress, size_text, priority_label, limit_indicator, auto_resume_indicator
                )
            } else {
                // Regular stopped
                format!("{} {}% of {}  •  Stopped  •  {}{}{}",circle, progress, size_text, priority_label, limit_indicator, auto_resume_indicator)
            }
        } else {
            // Other states
            let status_text = match torrent.status {
                1 => "Check queued",
                2 => "Checking",
                3 => "Download queued",
                5 => "Seed queued",
                _ => "Unknown",
            };
            format!(
                "{} {}% of {}  •  {}  •  {}{}{}",
                circle, progress, size_text, status_text, priority_label, limit_indicator, auto_resume_indicator
            )
        };

    // Podnaslov (status i progress)
    let subtitle_label = gtk::Label::builder()
        .label(&subtitle_text)
        .halign(gtk::Align::Start)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .single_line_mode(true)
        .xalign(0.0)
        .use_markup(true)
        .build();
    subtitle_label.add_css_class("subtitle");
    subtitle_label.add_css_class("numeric");

    text_box.append(&title_label);
    text_box.append(&subtitle_label);
    row.append(&text_box);

    // Button container
    let button_box = gtk::Box::new(gtk::Orientation::Horizontal, 8);

    // Action button (pause/play) - JEDNOSTAVAN pristup
    let action_button = if torrent.status == 0 {
        // Stopped or Auto-resume - show play button
        gtk::Button::builder()
            .icon_name("media-playback-start-symbolic")
            .tooltip_text("Start torrent")
            .valign(gtk::Align::Center)
            .width_request(32)
            .height_request(32)
            .build()
    } else if torrent.status == 4 {
        // Downloading - show pause button with pending option
        gtk::Button::builder()
            .icon_name("media-playback-pause-symbolic")
            .tooltip_text("Left-click to pause\nRight-click to pending")
            .valign(gtk::Align::Center)
            .width_request(32)
            .height_request(32)
            .build()
    } else {
        // Seeding/queued/other active - show pause button without pending option
        gtk::Button::builder()
            .icon_name("media-playback-pause-symbolic")
            .tooltip_text("Pause torrent")
            .valign(gtk::Align::Center)
            .width_request(32)
            .height_request(32)
            .build()
    };

    action_button.add_css_class("flat");
    action_button.add_css_class("circular");
    action_button.add_css_class("action-button"); // Dodaj accent boju

    // POVRATAK NA WORKING LOGIKU - određuj action na osnovu button ikone
    let torrent_id = torrent.id;
    let torrent_error = torrent.error;
    let torrent_error_string = torrent.error_string.clone();
    let has_auto_resume_label = super::types::has_pending_label(&torrent.labels);

    // Left-click handler - regular pause/resume
    action_button.connect_clicked(move |button| {
        // ISPRAVKA: Odredi action na osnovu trenutne ikone button-a
        let current_icon = button.icon_name().unwrap_or_default();
        let action = if current_icon == "media-playback-start-symbolic" {
            "torrent-start"
        } else {
            "torrent-stop"
        };

        // Ako je torrent-start i ima error, prikaži dijalog umesto pokretanja
        if action == "torrent-start" && torrent_error > 0 {
            let error_msg = if torrent_error_string.is_empty() {
                "Unknown error".to_string()
            } else {
                torrent_error_string.clone()
            };

            // Prikaži error dijalog
            if let Some(window) = button.root().and_then(|r| r.downcast::<gtk::Window>().ok()) {
                let dialog = libadwaita::AlertDialog::builder()
                    .heading("Cannot Start Torrent")
                    .body(&error_msg)
                    .build();
                dialog.add_response("ok", "OK");
                dialog.set_default_response(Some("ok"));
                dialog.present(Some(&window));
            }
            return;
        }

        println!(
            "🔘 Button clicked: action={} torrent_id={}",
            action, torrent_id
        );

        let transmission_url = "http://localhost:9091/transmission/rpc".to_string();

        // Koristi TOKIO_RUNTIME za async operacije
        crate::TOKIO_RUNTIME.spawn(async move {
            match get_transmission_client(&transmission_url) {
                Ok(mut client) => {
                    // If starting a torrent with pending label, handle properly
                    if action == "torrent-start" && has_auto_resume_label {
                        // 1. Dobij sve torrente
                        let all_torrents = match client.get_torrents_with_details().await {
                            Ok(t) => t,
                            Err(e) => {
                                eprintln!("Failed to get torrents: {}", e);
                                return;
                            }
                        };

                        // 2. Prvo dobij queue_position torrenta koji se startuje (PRE nego što mu ukloniš label!)
                        let started_torrent_queue_pos = all_torrents.iter()
                            .find(|t| t.id == torrent_id)
                            .and_then(|t| super::types::extract_pending_queue_position(&t.labels));

                        // 3. Ukloni pending label sa ovog torrenta
                        if let Err(e) = client.set_torrent_labels(torrent_id, vec![]).await {
                            eprintln!("Failed to remove pending label from torrent {}: {}", torrent_id, e);
                        }

                        // 4. Ažuriraj ostale pending torrente
                        for other_torrent in all_torrents.iter() {
                            if other_torrent.id == torrent_id {
                                continue;
                            }

                            if super::types::has_pending_label(&other_torrent.labels) {
                                if let Some(old_target) = super::types::extract_pending_target(&other_torrent.labels) {
                                    if let Some(old_queue_pos) = super::types::extract_pending_queue_position(&other_torrent.labels) {
                                        // Povećaj target za +1 (više torrenta je aktivno) - UVEK
                                        let new_target = old_target + 1;

                                        // Smanji queue_position za -1 SAMO ako je ovaj torrent IZA torrenta koji se startuje
                                        let new_queue_pos = if let Some(started_pos) = started_torrent_queue_pos {
                                            if old_queue_pos > started_pos {
                                                old_queue_pos - 1
                                            } else {
                                                old_queue_pos
                                            }
                                        } else {
                                            old_queue_pos
                                        };

                                        let new_label = super::types::create_pending_label(new_target, new_queue_pos);

                                        if let Err(e) = client.set_torrent_labels(other_torrent.id, vec![new_label.clone()]).await {
                                            eprintln!("❌ Failed to update pending torrent {}: {}", other_torrent.id, e);
                                        }
                                    }
                                }
                            }
                        }
                    }

                    // Execute action
                    if let Err(e) = client.set_torrent_action(torrent_id, action).await {
                        eprintln!("Failed to {} torrent {}: {}", action, torrent_id, e);
                    } else {
                        println!("Successfully {} torrent {}", action, torrent_id);
                    }
                    if let Some(session_id) = &client.session_id {
                        update_client_session_id(&transmission_url, session_id.clone());
                    }
                }
                Err(e) => eprintln!("Failed to create client: {}", e),
            }

            // Trigger immediate UI refresh
            gtk::glib::idle_add_once(|| {
                super::trigger_immediate_refresh();
            });
        });
    });

    // Right-click handler on pause button - send to pending (only for downloading torrents)
    let torrent_id_right = torrent.id;
    let torrent_status_right = torrent.status;
    let right_click_gesture = gtk::GestureClick::new();
    right_click_gesture.set_button(3); // Right-click only
    right_click_gesture.connect_pressed(move |gesture, _n_press, _x, _y| {
        // Only allow "send to pending" for downloading torrents (status 4)
        if torrent_status_right != 4 {
            return;
        }
        eprintln!("🔄 RIGHT-CLICK DETECTED on pause button: sending torrent {} to pending", torrent_id_right);

        // Stop event propagation to prevent context menu from opening
        gesture.set_state(gtk::EventSequenceState::Claimed);

        let transmission_url = "http://localhost:9091/transmission/rpc".to_string();

        // Use TOKIO_RUNTIME instead of glib spawn
        crate::TOKIO_RUNTIME.spawn(async move {
            // PROVERA: Direktno dobij fresh state od Transmission daemon-a
            let mut client = match get_transmission_client(&transmission_url) {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("Failed to create client: {}", e);
                    return;
                }
            };

            // Dobij trenutnu listu torrenta
            let torrents = match client.get_torrents_with_details().await {
                Ok(t) => t,
                Err(e) => {
                    eprintln!("Failed to get torrents: {}", e);
                    return;
                }
            };

            // Broji UKUPNO DOWNLOADING torrente (status 4, bez pending)
            let total_active = torrents.iter()
                .filter(|t| t.status == 4 && !super::types::has_pending_label(&t.labels))
                .count() as i32;

            eprintln!("🔍 Pending check: total_active={}", total_active);

            // PROVERA: Mora biti bar 2 aktiva
            if total_active < 2 {
                eprintln!("⚠️ BLOCKED: need at least 2 active (current: {})", total_active);
                return;
            }

            eprintln!("✅ ALLOWED: sending to pending (current active: {})", total_active);

            // === NOVI QUEUE SISTEM ===
            match get_transmission_client(&transmission_url) {
                Ok(mut client) => {
                    // 1. Dobij sve torrente da bi brojali pending i ažurirali targetove
                    let all_torrents = match client.get_torrents_with_details().await {
                        Ok(t) => t,
                        Err(e) => {
                            eprintln!("Failed to get torrents: {}", e);
                            return;
                        }
                    };

                    // 2. Brojimo postojeće pending torrente
                    let existing_pending: Vec<&crate::transmission::TorrentInfo> = all_torrents.iter()
                        .filter(|t| super::types::has_pending_label(&t.labels))
                        .collect();

                    let queue_position = existing_pending.len() as i32;

                    // 3. SMANJI target SVIM postojećim pending torrentima za -1
                    for pending_torrent in &existing_pending {
                        if let Some(old_target) = super::types::extract_pending_target(&pending_torrent.labels) {
                            if let Some(old_queue_pos) = super::types::extract_pending_queue_position(&pending_torrent.labels) {
                                let new_target = old_target - 1;
                                let new_label = super::types::create_pending_label(new_target, old_queue_pos);

                                if let Err(e) = client.set_torrent_labels(pending_torrent.id, vec![new_label]).await {
                                    eprintln!("Failed to update pending label for torrent {}: {}", pending_torrent.id, e);
                                }
                            }
                        }
                    }

                    // 4. Stop ovaj torrent
                    if let Err(e) = client.set_torrent_action(torrent_id_right, "torrent-stop").await {
                        eprintln!("Failed to stop torrent {}: {}", torrent_id_right, e);
                        return;
                    }

                    // 5. Novi target za ovaj pending torrent = total_active - 2
                    // (-1 jer ovaj ide u pending, -1 jer treba da čeka dok ne ostane još manje)
                    let new_target = total_active - 2;

                    // 6. Kreiraj pending label za ovaj torrent: "pending:target:queue_position"
                    let pending_label = super::types::create_pending_label(new_target, queue_position);

                    if let Err(e) = client.set_torrent_labels(torrent_id_right, vec![pending_label.clone()]).await {
                        eprintln!("Failed to set pending label on torrent {}: {}", torrent_id_right, e);
                        return;
                    }

                    println!("✅ Torrent {} sent to pending queue (target={}, queue_position={})",
                             torrent_id_right, new_target, queue_position);

                    if let Some(session_id) = &client.session_id {
                        update_client_session_id(&transmission_url, session_id.clone());
                    }
                }
                Err(e) => eprintln!("Failed to create client: {}", e),
            }

            // Trigger immediate UI refresh - use glib::idle_add for GTK thread safety
            gtk::glib::idle_add_once(|| {
                super::trigger_immediate_refresh();
            });
        });
    });
    action_button.add_controller(right_click_gesture);

    button_box.append(&action_button);

    // Delete button
    let delete_button = gtk::Button::builder()
        .icon_name("user-trash-symbolic")
        .tooltip_text("Remove torrent")
        .valign(gtk::Align::Center)
        .width_request(32) // Eksplicitna širina
        .height_request(32) // Eksplicitna visina
        .build();

    delete_button.add_css_class("flat");
    delete_button.add_css_class("circular");
    delete_button.add_css_class("delete-button");

    // Delete button functionality
    let torrent_id_delete = torrent.id;
    let torrent_name = torrent.name.clone();
    delete_button.connect_clicked(move |button| {
        if let Some(window) = button.root().and_downcast::<gtk::Window>() {
            show_remove_dialog(&window, torrent_id_delete, &torrent_name, false);
        }
    });

    button_box.append(&delete_button);
    button_box.set_valign(gtk::Align::Center);
    button_box.set_margin_end(8);
    row.append(&button_box);

    // IZMENJENO: Context menu (desni klik) - SAMO na prazan deo row-a
    let context_gesture = gtk::GestureClick::new();
    context_gesture.set_button(3); // Desni klik

    let context_torrent_info = torrent.clone();
    context_gesture.connect_pressed(move |gesture, _, x, y| {
        // NOVO: Proveri da li je klik na button-u
        if let Some(widget) = gesture.widget() {
            if let Some(pick) = widget.pick(x, y, gtk::PickFlags::DEFAULT) {
                // Ako je klik na button ili u button_box-u, ignoriši context menu
                if pick.ancestor(gtk::Button::static_type()).is_some() {
                    return;
                }
            }

            super::context_menu::show_torrent_context_menu(
                &widget,
                context_torrent_info.id,
                context_torrent_info.status,
                &context_torrent_info.name,
                &context_torrent_info,
                x,
                y,
            );
        }
    });

    row.add_controller(context_gesture);

    // Single click - selekcija, drugi klik na selektovani - otvara popup
    let left_click_gesture = gtk::GestureClick::new();
    left_click_gesture.set_button(1); // Levi klik

    let torrent_id_for_click = torrent.id;
    let group_for_click = group.clone();
    let widget_cache_for_click = widget_cache.clone();

    left_click_gesture.connect_pressed(move |gesture, n_press, x, y| {
        // Ignoriši drugi klik duplog klika — double_click_gesture to obrađuje
        if n_press > 1 {
            return;
        }
        // Proveri da li je klik na button-u
        if let Some(widget) = gesture.widget() {
            if let Some(pick) = widget.pick(x, y, gtk::PickFlags::DEFAULT) {
                // Ako je klik na button, ignoriši
                if pick.ancestor(gtk::Button::static_type()).is_some() {
                    return;
                }
            }

            let currently_selected = super::types::get_selected_torrent_id();

            if currently_selected == Some(torrent_id_for_click) {
                // Već selektovan. U single-click modu otvori properties (kao ranije),
                // inače ne radi ništa — properties se otvara na dupli klik.
                if super::types::is_single_click_open() {
                    if let Some(window) = widget
                        .root()
                        .and_downcast::<libadwaita::ApplicationWindow>()
                    {
                        if let Some(torrent_info) =
                            super::types::get_cached_torrent_info(torrent_id_for_click)
                        {
                            let transmission_url = "http://localhost:9091/transmission/rpc";
                            show_torrent_properties(&window, &torrent_info, transmission_url);
                        }
                    }
                }
                return;
            }

            // Nije selektovan - selektuj ga
            // Prvo ukloni CSS klasu sa prethodno selektovanog
            if let Some(prev_id) = currently_selected {
                if let Some(prev_refs) = widget_cache_for_click.borrow().get(&prev_id) {
                    prev_refs.group.remove_css_class("selected");
                    prev_refs.group.remove_css_class("accent");
                }
            }

            // Postavi novi selektovani
            super::types::set_selected_torrent_id(torrent_id_for_click);
            group_for_click.add_css_class("selected");
            group_for_click.add_css_class("accent");

            // Trigger instant sidebar refresh
            super::trigger_sidebar_refresh();
        }
    });

    row.add_controller(left_click_gesture);

    // Dupli klik - odmah otvara popup
    let double_click_gesture = gtk::GestureClick::new();
    double_click_gesture.set_button(1);

    let torrent_id_for_double = torrent.id;
    let group_for_double = group.clone();
    let widget_cache_for_double = widget_cache.clone();

    // Konzumiraj dupli klik na redu da ne "iscuri" do prozora (default akcija =
    // toggle-maximize/fullscreen). Bitno kada je properties već otvoren pa
    // released handler ne uradi ništa.
    double_click_gesture.connect_pressed(move |gesture, n_press, x, y| {
        if n_press < 2 {
            return;
        }
        if let Some(widget) = gesture.widget() {
            if let Some(pick) = widget.pick(x, y, gtk::PickFlags::DEFAULT) {
                if pick.ancestor(gtk::Button::static_type()).is_some() {
                    return; // ostavi klik dugmadima
                }
            }
        }
        gesture.set_state(gtk::EventSequenceState::Claimed);
    });

    double_click_gesture.connect_released(move |gesture, n_press, x, y| {
        if n_press != 2 {
            return; // Samo dupli klik
        }

        // Ako je properties već otvoren, ne radi ništa (klik je već konzumiran gore)
        if super::types::is_properties_open() {
            return;
        }

        if let Some(widget) = gesture.widget() {
            if let Some(pick) = widget.pick(x, y, gtk::PickFlags::DEFAULT) {
                if pick.ancestor(gtk::Button::static_type()).is_some() {
                    return;
                }
            }

            // Selektuj torrent ako nije već
            if super::types::get_selected_torrent_id() != Some(torrent_id_for_double) {
                if let Some(prev_id) = super::types::get_selected_torrent_id() {
                    if let Some(prev_refs) = widget_cache_for_double.borrow().get(&prev_id) {
                        prev_refs.group.remove_css_class("selected");
                        prev_refs.group.remove_css_class("accent");
                    }
                }
                super::types::set_selected_torrent_id(torrent_id_for_double);
                group_for_double.add_css_class("selected");
                group_for_double.add_css_class("accent");

                // Trigger instant sidebar refresh
                super::trigger_sidebar_refresh();
            }

            // Otvori popup sa svežim podacima iz cache-a
            if let Some(window) = widget
                .root()
                .and_downcast::<libadwaita::ApplicationWindow>()
            {
                if let Some(torrent_info) = super::types::get_cached_torrent_info(torrent_id_for_double) {
                    let transmission_url = "http://localhost:9091/transmission/rpc";
                    show_torrent_properties(&window, &torrent_info, transmission_url);
                }
            }
        }
    });

    row.add_controller(double_click_gesture);

    // === AŽURIRANO: Progress bar kao zaseban red SA WANTED PROGRESS ===
    let progress_bar = gtk::ProgressBar::new();
    progress_bar.set_fraction(effective_progress); // KORISTI WANTED PROGRESS
    progress_bar.set_margin_start(16); // Poravnaj sa sadržajem ActionRow-a
    progress_bar.set_margin_end(16);
    progress_bar.set_margin_bottom(5); // Smanjeno sa 8px
    progress_bar.set_margin_top(0); // Nema top margin

    // DODAJ OVO - OSD klasa čini progress bar tanjim!
    progress_bar.add_css_class("osd");

    // Dodaj CSS klase na osnovu statusa
    match torrent.status {
        4 => progress_bar.add_css_class("downloading"),
        6 => progress_bar.add_css_class("seeding"),
        3 | 5 => progress_bar.add_css_class("queued"),
        0 => progress_bar.add_css_class("paused"),
        _ => {}
    }

    // NOVO: Progress bar tooltip sa detaljnim informacijama
    let progress_tooltip = if show_wanted {
        format!(
            "Progress: {:.1}% of wanted files\nWanted: {} of {}\nSkipped: {}",
            effective_progress * 100.0,
            crate::utils::format_size(wanted_stats.wanted_downloaded),
            crate::utils::format_size(wanted_stats.wanted_total_size),
            crate::utils::format_size(torrent.total_size - wanted_stats.wanted_total_size)
        )
    } else {
        format!(
            "Progress: {:.1}% complete\nDownloaded: {} of {}",
            effective_progress * 100.0,
            crate::utils::format_size(torrent.downloaded_ever),
            crate::utils::format_size(torrent.total_size)
        )
    };
    progress_bar.set_tooltip_text(Some(&progress_tooltip));

    // Dodaj CSS klase na osnovu statusa
    match torrent.status {
        4 => progress_bar.add_css_class("downloading"),
        6 => progress_bar.add_css_class("seeding"),
        3 | 5 => progress_bar.add_css_class("queued"),
        0 => progress_bar.add_css_class("paused"),
        _ => {}
    }

    // Dodaj row (horizontalni box sa ikonom, text, dugmadi)
    group.append(&row);

    // Dodaj progress bar direktno (bez ActionRow wrappera)
    progress_bar.set_margin_start(8);
    progress_bar.set_margin_end(8);
    progress_bar.set_margin_bottom(4);
    group.append(&progress_bar);

    // Vrati selected klasu ako je ovaj torrent selektovan
    if super::types::get_selected_torrent_id() == Some(torrent.id) {
        group.add_css_class("selected");
        group.add_css_class("accent");
    }

    // Sačuvaj widget reference za in-place refresh
    let widget_refs = TorrentWidgetRefs {
        group: group.clone(),
        title_label: title_label.clone(),
        subtitle_label: subtitle_label.clone(),
        progress_bar,
        action_button,
    };

    widget_cache.borrow_mut().insert(torrent.id, widget_refs);

    group.upcast()
}
