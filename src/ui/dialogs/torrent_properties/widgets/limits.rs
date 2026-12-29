use gtk::prelude::*;
use libadwaita::prelude::*;

use crate::config::AppConfig;
use crate::transmission::TorrentInfo;
use crate::{get_transmission_client, update_client_session_id};

#[derive(Clone)]
pub struct LimitsWidgets {}

pub fn create_limits_page_with_refs(
    torrent: &TorrentInfo,
    transmission_url: &str,
) -> (libadwaita::PreferencesPage, LimitsWidgets) {
    let page = libadwaita::PreferencesPage::new();
    page.set_title("Limits");
    page.set_icon_name(Some("network-transmit-symbolic"));

    // --- Global Speed Limits (read-only) ---
    let global_group = libadwaita::PreferencesGroup::new();
    global_group.set_title("Global Speed Limits");
    global_group.set_description(Some("Current limits from Preferences apply to all torrents"));

    let config = AppConfig::load().unwrap_or_default();

    let dl_global_text = if config.download_speed_enabled {
        format!("{} KB/s", config.max_download_speed)
    } else {
        "Unlimited".to_string()
    };

    let ul_global_text = if config.upload_speed_enabled {
        format!("{} KB/s", config.max_upload_speed)
    } else {
        "Unlimited".to_string()
    };

    let dl_global_row = libadwaita::ActionRow::builder()
        .title("Download")
        .subtitle(&dl_global_text)
        .build();
    dl_global_row.set_activatable(false);
    global_group.add(&dl_global_row);

    let ul_global_row = libadwaita::ActionRow::builder()
        .title("Upload")
        .subtitle(&ul_global_text)
        .build();
    ul_global_row.set_activatable(false);
    global_group.add(&ul_global_row);

    page.add(&global_group);

    // --- Torrent Speed Limits ---
    let torrent_group = libadwaita::PreferencesGroup::new();
    torrent_group.set_title("Torrent Speed Limits");
    torrent_group.set_description(Some("Override global limits for this torrent only"));

    let torrent_id = torrent.id;
    let transmission_url = transmission_url.to_string();

    // Download limit switch + entry
    let dl_switch = libadwaita::SwitchRow::builder()
        .title("Limit download speed")
        .active(torrent.download_limit_enabled)
        .build();

    let dl_entry = libadwaita::EntryRow::builder()
        .title("Download speed limit (KB/s)")
        .text(torrent.download_limit.to_string())
        .sensitive(torrent.download_limit_enabled)
        .build();

    // Upload limit switch + entry
    let ul_switch = libadwaita::SwitchRow::builder()
        .title("Limit upload speed")
        .active(torrent.upload_limit_enabled)
        .build();

    let ul_entry = libadwaita::EntryRow::builder()
        .title("Upload speed limit (KB/s)")
        .text(torrent.upload_limit.to_string())
        .sensitive(torrent.upload_limit_enabled)
        .build();

    // Connect dl_switch to dl_entry sensitivity
    let dl_entry_clone = dl_entry.clone();
    dl_switch.connect_active_notify(move |switch| {
        dl_entry_clone.set_sensitive(switch.is_active());
    });

    // Connect ul_switch to ul_entry sensitivity
    let ul_entry_clone = ul_entry.clone();
    ul_switch.connect_active_notify(move |switch| {
        ul_entry_clone.set_sensitive(switch.is_active());
    });

    // Apply changes on any modification
    let apply = |dl_switch: &libadwaita::SwitchRow,
                 dl_entry: &libadwaita::EntryRow,
                 ul_switch: &libadwaita::SwitchRow,
                 ul_entry: &libadwaita::EntryRow,
                 transmission_url: &str,
                 torrent_id: i32| {
        let dl_limit = if dl_switch.is_active() {
            dl_entry.text().parse::<u32>().ok().filter(|&v| v >= 1)
        } else {
            None
        };

        let ul_limit = if ul_switch.is_active() {
            ul_entry.text().parse::<u32>().ok().filter(|&v| v >= 1)
        } else {
            None
        };

        let transmission_url = transmission_url.to_string();
        crate::TOKIO_RUNTIME.spawn(async move {
            if let Ok(mut client) = get_transmission_client(&transmission_url) {
                match client.set_torrent_speed_limits(torrent_id, dl_limit, ul_limit).await {
                    // Lista odmah prikaže / skloni ikonicu limita (bez čekanja ciklusa od 2 s)
                    Ok(_) => crate::ui::torrent_list::trigger_immediate_refresh(),
                    Err(e) => eprintln!("Failed to set torrent speed limits: {}", e),
                }
                if let Some(session_id) = &client.session_id {
                    update_client_session_id(&transmission_url, session_id.clone());
                }
            }
        });
    };

    // dl_switch clicked
    dl_switch.connect_active_notify({
        let dl_entry = dl_entry.clone();
        let ul_switch = ul_switch.clone();
        let ul_entry = ul_entry.clone();
        let transmission_url = transmission_url.clone();
        move |dl_switch| {
            apply(dl_switch, &dl_entry, &ul_switch, &ul_entry, &transmission_url, torrent_id);
        }
    });

    // dl_entry changed
    dl_entry.connect_changed({
        let dl_switch = dl_switch.clone();
        let ul_switch = ul_switch.clone();
        let ul_entry = ul_entry.clone();
        let transmission_url = transmission_url.clone();
        move |dl_entry| {
            let text = dl_entry.text();
            if text.is_empty() || text.parse::<u32>().is_ok() {
                dl_entry.remove_css_class("error");
                if dl_switch.is_active() {
                    apply(&dl_switch, dl_entry, &ul_switch, &ul_entry, &transmission_url, torrent_id);
                }
            } else {
                dl_entry.add_css_class("error");
            }
        }
    });

    // ul_switch clicked
    ul_switch.connect_active_notify({
        let dl_switch = dl_switch.clone();
        let dl_entry = dl_entry.clone();
        let ul_entry = ul_entry.clone();
        let transmission_url = transmission_url.clone();
        move |ul_switch| {
            apply(&dl_switch, &dl_entry, ul_switch, &ul_entry, &transmission_url, torrent_id);
        }
    });

    // ul_entry changed
    ul_entry.connect_changed({
        let dl_switch = dl_switch.clone();
        let dl_entry = dl_entry.clone();
        let ul_switch = ul_switch.clone();
        let transmission_url = transmission_url.clone();
        move |ul_entry| {
            let text = ul_entry.text();
            if text.is_empty() || text.parse::<u32>().is_ok() {
                ul_entry.remove_css_class("error");
                if ul_switch.is_active() {
                    apply(&dl_switch, &dl_entry, &ul_switch, ul_entry, &transmission_url, torrent_id);
                }
            } else {
                ul_entry.add_css_class("error");
            }
        }
    });

    torrent_group.add(&dl_switch);
    torrent_group.add(&dl_entry);
    torrent_group.add(&ul_switch);
    torrent_group.add(&ul_entry);
    page.add(&torrent_group);

    // --- Seeding ---
    let seeding_group = libadwaita::PreferencesGroup::builder()
        .title("Seeding")
        .description("How much of the torrent's size to upload before it stops")
        .build();
    seeding_group.add(&crate::ui::seed_goal::torrent_row(torrent).row);
    page.add(&seeding_group);

    // --- Legend ---
    let legend_group = libadwaita::PreferencesGroup::new();
    legend_group.set_title("Legend");

    let legend_row = libadwaita::ActionRow::builder()
        .title("Speed limit active")
        .subtitle("Shown next to the pause button when this torrent has its own limit")
        .build();
    legend_row.set_activatable(false);

    // Ista ikonica kao u listi torrenta
    let legend_icon = gtk::Image::from_icon_name(crate::ui::torrent_list::types::LIMIT_ICON_NAME);
    legend_icon.set_pixel_size(16);
    legend_icon.set_valign(gtk::Align::Center);
    legend_icon.set_margin_end(8);
    legend_icon.add_css_class("limit-indicator");
    legend_row.add_suffix(&legend_icon);

    legend_group.add(&legend_row);
    page.add(&legend_group);

    (page, LimitsWidgets {})
}
