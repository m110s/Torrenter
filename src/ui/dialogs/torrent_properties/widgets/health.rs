use libadwaita::prelude::*;

use crate::transmission::TorrentInfo;
use crate::{get_transmission_client, update_client_session_id};
use super::structs::HealthWidgets;

pub fn metadata_subtitle(torrent: &TorrentInfo) -> String {
    // Transmission ne šalje metadataPercentComplete za gotove torrente (ostaje 0.0)
    // Ako je torrent 100% done, metadata je definitivo kompletna
    if torrent.percent_done >= 1.0 || torrent.metadata_percent_complete >= 1.0 {
        "Complete ✅".to_string()
    } else if torrent.metadata_percent_complete > 0.0 {
        format!("{:.0}% ⏳", torrent.metadata_percent_complete * 100.0)
    } else {
        "Fetching… ⏳".to_string()
    }
}

pub fn create_health_page(torrent: &TorrentInfo, transmission_url: &str) -> (libadwaita::PreferencesPage, HealthWidgets) {
    let page = libadwaita::PreferencesPage::new();
    page.set_title("Health");
    page.set_icon_name(Some("emote-love-symbolic"));

    // ── Metadata ─────────────────────────────────────────────────────────────
    let metadata_group = libadwaita::PreferencesGroup::new();
    metadata_group.set_title("Metadata");

    let meta_row = libadwaita::ActionRow::builder()
        .title("Metadata fetch")
        .subtitle(&metadata_subtitle(torrent))
        .build();

    let private_row = libadwaita::ActionRow::builder()
        .title("Private torrent")
        .subtitle(if torrent.is_private { "Yes 🔒" } else { "No" })
        .build();

    metadata_group.add(&make_row_pair(meta_row.clone(), private_row.clone()));

    let stalled_row = libadwaita::ActionRow::builder()
        .title("Stalled")
        .subtitle(if torrent.is_stalled { "Yes ⚠️" } else { "No ✅" })
        .build();

    let error_row = libadwaita::ActionRow::builder()
        .title("Error")
        .subtitle(if torrent.error_string.is_empty() { "None ✅" } else { &torrent.error_string })
        .build();

    metadata_group.add(&make_row_pair(stalled_row.clone(), error_row.clone()));
    page.add(&metadata_group);

    // ── Peer Analysis ─────────────────────────────────────────────────────────
    let peer_group = libadwaita::PreferencesGroup::new();
    peer_group.set_title("Peer Analysis");

    let (total, choking, downloading, via_dht, via_pex, encrypted) = analyze_peers(torrent);

    let total_row = libadwaita::ActionRow::builder()
        .title("Total connected")
        .subtitle(&total.to_string())
        .build();
    let choking_row = libadwaita::ActionRow::builder()
        .title("Choking us")
        .subtitle(&choking_subtitle(choking, total))
        .build();
    peer_group.add(&make_row_pair(total_row.clone(), choking_row.clone()));

    let downloading_row = libadwaita::ActionRow::builder()
        .title("Downloading from")
        .subtitle(&downloading.to_string())
        .build();
    let encrypted_row = libadwaita::ActionRow::builder()
        .title("Encrypted")
        .subtitle(&encrypted.to_string())
        .build();
    peer_group.add(&make_row_pair(downloading_row.clone(), encrypted_row.clone()));

    let via_dht_row = libadwaita::ActionRow::builder()
        .title("Via DHT")
        .subtitle(&via_dht.to_string())
        .build();
    let via_pex_row = libadwaita::ActionRow::builder()
        .title("Via PEX")
        .subtitle(&via_pex.to_string())
        .build();
    peer_group.add(&make_row_pair(via_dht_row.clone(), via_pex_row.clone()));

    page.add(&peer_group);

    // ── Session Config ────────────────────────────────────────────────────────
    let session_group = libadwaita::PreferencesGroup::new();
    session_group.set_title("Session Config");

    let dht_session_row = libadwaita::ActionRow::builder().title("DHT").subtitle("Loading…").build();
    let pex_session_row = libadwaita::ActionRow::builder().title("PEX").subtitle("Loading…").build();
    session_group.add(&make_row_pair(dht_session_row.clone(), pex_session_row.clone()));

    let port_row = libadwaita::ActionRow::builder().title("Port").subtitle("Loading…").build();
    let enc_session_row = libadwaita::ActionRow::builder().title("Encryption").subtitle("Loading…").build();
    session_group.add(&make_row_pair(port_row.clone(), enc_session_row.clone()));

    page.add(&session_group);

    // Async load session settings + port test (jednom pri otvaranju)
    load_session_config_async(transmission_url, dht_session_row, pex_session_row, port_row, enc_session_row);

    let widgets = HealthWidgets {
        metadata_fetch_row: meta_row,
        private_row,
        stalled_row,
        error_row,
        total_row,
        choking_row,
        downloading_row,
        encrypted_row,
        via_dht_row,
        via_pex_row,
    };

    (page, widgets)
}

pub fn update_health_widgets(widgets: &HealthWidgets, torrent: &TorrentInfo) {
    widgets.metadata_fetch_row.set_subtitle(&metadata_subtitle(torrent));
    widgets.private_row.set_subtitle(if torrent.is_private { "Yes 🔒" } else { "No" });
    widgets.stalled_row.set_subtitle(if torrent.is_stalled { "Yes ⚠️" } else { "No ✅" });
    widgets.error_row.set_subtitle(if torrent.error_string.is_empty() { "None ✅" } else { &torrent.error_string });

    let (total, choking, downloading, via_dht, via_pex, encrypted) = analyze_peers(torrent);
    widgets.total_row.set_subtitle(&total.to_string());
    widgets.choking_row.set_subtitle(&choking_subtitle(choking, total));
    widgets.downloading_row.set_subtitle(&downloading.to_string());
    widgets.encrypted_row.set_subtitle(&encrypted.to_string());
    widgets.via_dht_row.set_subtitle(&via_dht.to_string());
    widgets.via_pex_row.set_subtitle(&via_pex.to_string());
}

fn choking_subtitle(choking: usize, total: usize) -> String {
    if choking > 0 && choking == total && total > 0 {
        format!("{} ⚠️", choking)
    } else {
        choking.to_string()
    }
}

fn load_session_config_async(
    transmission_url: &str,
    dht_row: libadwaita::ActionRow,
    pex_row: libadwaita::ActionRow,
    port_row: libadwaita::ActionRow,
    enc_row: libadwaita::ActionRow,
) {
    use std::time::Duration;

    let url = transmission_url.to_string();

    // Na TOKIO_RUNTIME (bez OS threada, sopstvenog runtime-a i 50 ms polling-a).
    // port-test pita spoljni server — može da potraje, zato poseban timeout.
    gtk::glib::spawn_future_local(async move {
        let result: anyhow::Result<(crate::transmission::SessionSettings, bool)> =
            crate::run_on_tokio(async move {
                let mut client = get_transmission_client(&url)?;
                let settings = tokio::time::timeout(Duration::from_secs(5), client.get_session_settings())
                    .await
                    .map_err(|_| anyhow::anyhow!("Transmission did not respond within 5 s"))??;
                let port_open = tokio::time::timeout(Duration::from_secs(15), client.port_test())
                    .await
                    .ok()
                    .and_then(|r| r.ok())
                    .unwrap_or(false);
                if let Some(sid) = &client.session_id {
                    update_client_session_id(&url, sid.clone());
                }
                Ok((settings, port_open))
            })
            .await
            .unwrap_or_else(|| Err(anyhow::anyhow!("Tokio task failed")));

        match result {
            Ok((s, port_open)) => {
                dht_row.set_subtitle(if s.dht_enabled { "Enabled ✅" } else { "Disabled ❌" });
                pex_row.set_subtitle(if s.pex_enabled { "Enabled ✅" } else { "Disabled ❌" });
                port_row.set_subtitle(&format!("{}  {}", s.peer_port, if port_open { "✅ open" } else { "❌ closed" }));
                enc_row.set_subtitle(match s.encryption.as_str() {
                    "required"  => "Required 🔒",
                    "preferred" => "Preferred",
                    "tolerated" => "Tolerated",
                    other       => other,
                });
            }
            Err(_) => {
                dht_row.set_subtitle("Unavailable");
                pex_row.set_subtitle("Unavailable");
                port_row.set_subtitle("Unavailable");
                enc_row.set_subtitle("Unavailable");
            }
        }
    });
}

// Kreira par redova u horizontalnom Box-u — isti pattern kao Info tab
fn make_row_pair(left: libadwaita::ActionRow, right: libadwaita::ActionRow) -> libadwaita::ActionRow {
    let container = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    container.set_homogeneous(true);
    container.set_margin_start(12);
    container.set_margin_end(12);
    container.append(&crate::ui::inline_row_list(&left));
    container.append(&crate::ui::inline_row_list(&right));

    let wrapper = libadwaita::ActionRow::new();
    wrapper.set_child(Some(&container));
    wrapper
}

fn analyze_peers(torrent: &TorrentInfo) -> (usize, usize, usize, usize, usize, usize) {
    let peers = match &torrent.peers {
        Some(p) => p,
        None => return (0, 0, 0, 0, 0, 0),
    };

    let total = peers.len();
    let mut choking = 0usize;
    let mut downloading = 0usize;
    let mut via_dht = 0usize;
    let mut via_pex = 0usize;
    let mut encrypted = 0usize;

    for peer in peers {
        if peer.get("clientIsChoked").and_then(|v| v.as_bool()).unwrap_or(false) {
            choking += 1;
        }
        if peer.get("isDownloadingFrom").and_then(|v| v.as_bool()).unwrap_or(false) {
            downloading += 1;
        }
        if peer.get("isEncrypted").and_then(|v| v.as_bool()).unwrap_or(false) {
            encrypted += 1;
        }
        if let Some(flags) = peer.get("flagStr").and_then(|v| v.as_str()) {
            if flags.contains('H') { via_dht += 1; }
            if flags.contains('X') { via_pex += 1; }
        }
    }

    (total, choking, downloading, via_dht, via_pex, encrypted)
}
