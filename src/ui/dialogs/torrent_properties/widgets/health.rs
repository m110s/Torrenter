use libadwaita::prelude::*;

use crate::transmission::TorrentInfo;
use crate::{get_transmission_client, update_client_session_id};

pub fn create_health_page(torrent: &TorrentInfo, transmission_url: &str) -> libadwaita::PreferencesPage {
    let page = libadwaita::PreferencesPage::new();
    page.set_title("Health");
    page.set_icon_name(Some("emote-love-symbolic"));

    // ── Metadata ─────────────────────────────────────────────
    let metadata_group = libadwaita::PreferencesGroup::new();
    metadata_group.set_title("Metadata");

    let meta_pct = torrent.metadata_percent_complete;
    let meta_row = libadwaita::ActionRow::builder()
        .title("Metadata fetch")
        .build();
    if meta_pct >= 1.0 {
        meta_row.set_subtitle("Complete ✅");
    } else {
        meta_row.set_subtitle(&format!("{:.0}% ⏳", meta_pct * 100.0));
    }
    metadata_group.add(&meta_row);

    let private_row = libadwaita::ActionRow::builder()
        .title("Private torrent")
        .subtitle(if torrent.is_private { "Yes 🔒" } else { "No" })
        .build();
    metadata_group.add(&private_row);

    let stalled_row = libadwaita::ActionRow::builder()
        .title("Stalled")
        .subtitle(if torrent.is_stalled { "Yes ⚠️" } else { "No ✅" })
        .build();
    metadata_group.add(&stalled_row);

    if !torrent.error_string.is_empty() {
        let error_row = libadwaita::ActionRow::builder()
            .title("Error")
            .subtitle(&torrent.error_string)
            .build();
        metadata_group.add(&error_row);
    }

    page.add(&metadata_group);

    // ── Peer Analysis ────────────────────────────────────────
    let peer_group = libadwaita::PreferencesGroup::new();
    peer_group.set_title("Peer Analysis");

    let (total, choking, downloading, via_dht, via_pex, encrypted) = analyze_peers(torrent);

    let total_row = libadwaita::ActionRow::builder()
        .title("Total connected")
        .subtitle(&total.to_string())
        .build();
    peer_group.add(&total_row);

    let choking_row = libadwaita::ActionRow::builder()
        .title("Choking us")
        .subtitle(&format!("{}{}", choking, if choking > 0 && choking == total { "  ⚠️" } else { "" }))
        .build();
    peer_group.add(&choking_row);

    let dl_from_row = libadwaita::ActionRow::builder()
        .title("Downloading from")
        .subtitle(&downloading.to_string())
        .build();
    peer_group.add(&dl_from_row);

    let dht_row = libadwaita::ActionRow::builder()
        .title("Via DHT")
        .subtitle(&via_dht.to_string())
        .build();
    peer_group.add(&dht_row);

    let pex_row = libadwaita::ActionRow::builder()
        .title("Via PEX")
        .subtitle(&via_pex.to_string())
        .build();
    peer_group.add(&pex_row);

    let enc_row = libadwaita::ActionRow::builder()
        .title("Encrypted")
        .subtitle(&encrypted.to_string())
        .build();
    peer_group.add(&enc_row);

    page.add(&peer_group);

    // ── Session Config ───────────────────────────────────────
    // Placeholder redovi koji se popune async
    let session_group = libadwaita::PreferencesGroup::new();
    session_group.set_title("Session Config");

    let dht_session_row = libadwaita::ActionRow::builder()
        .title("DHT")
        .subtitle("Loading…")
        .build();
    session_group.add(&dht_session_row);

    let pex_session_row = libadwaita::ActionRow::builder()
        .title("PEX")
        .subtitle("Loading…")
        .build();
    session_group.add(&pex_session_row);

    let port_row = libadwaita::ActionRow::builder()
        .title("Port")
        .subtitle("Loading…")
        .build();
    session_group.add(&port_row);

    let enc_session_row = libadwaita::ActionRow::builder()
        .title("Encryption")
        .subtitle("Loading…")
        .build();
    session_group.add(&enc_session_row);

    page.add(&session_group);

    // Async load session settings + port test
    let url = transmission_url.to_string();
    gtk::glib::spawn_future_local(async move {
        let result = std::thread::spawn(move || -> anyhow::Result<(crate::transmission::SessionSettings, bool)> {
            let rt = tokio::runtime::Runtime::new()?;
            rt.block_on(async {
                let mut client = get_transmission_client(&url)?;
                let settings = client.get_session_settings().await?;
                let port_open = client.port_test().await.unwrap_or(false);
                if let Some(sid) = &client.session_id {
                    update_client_session_id(&url, sid.clone());
                }
                Ok((settings, port_open))
            })
        }).join().unwrap_or_else(|_| Err(anyhow::anyhow!("Thread panicked")));

        if let Ok((s, port_open)) = result {
            dht_session_row.set_subtitle(if s.dht_enabled { "Enabled ✅" } else { "Disabled ❌" });
            pex_session_row.set_subtitle(if s.pex_enabled { "Enabled ✅" } else { "Disabled ❌" });

            let port_text = if port_open {
                format!("{}  ✅ open", s.peer_port)
            } else {
                format!("{}  ❌ closed", s.peer_port)
            };
            port_row.set_subtitle(&port_text);

            let enc_text = match s.encryption.as_str() {
                "required"  => "Required 🔒",
                "preferred" => "Preferred",
                "tolerated" => "Tolerated (plain allowed)",
                other       => other,
            };
            enc_session_row.set_subtitle(enc_text);
        } else {
            dht_session_row.set_subtitle("Unavailable");
            pex_session_row.set_subtitle("Unavailable");
            port_row.set_subtitle("Unavailable");
            enc_session_row.set_subtitle("Unavailable");
        }
    });

    page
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
        // clientIsChoked = they are choking us (we can't download from them)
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
