//! Properties › Health: tekst i tačkica svakog reda su iz `torrenter_core::health`.

use libadwaita::prelude::*;
use std::time::Duration;
use torrenter_core::health::{self, Value};
use torrenter_core::port::PortStatus;

use super::structs::HealthWidgets;
use crate::transmission::TorrentInfo;
use crate::{get_transmission_client, update_client_session_id};

fn value_row(title: &str) -> libadwaita::ActionRow {
    let row = libadwaita::ActionRow::builder().title(title).build();
    row.add_css_class("dot-subtitle");
    row
}

fn set_value(row: &libadwaita::ActionRow, (text, dot): Value) {
    row.set_subtitle(&gtk::glib::markup_escape_text(&text));
    crate::ui::set_status_dot(row, dot);
}

fn group(title: &str, pairs: &[[&libadwaita::ActionRow; 2]]) -> libadwaita::PreferencesGroup {
    let group = libadwaita::PreferencesGroup::builder().title(title).build();
    for [left, right] in pairs {
        group.add(&make_row_pair(left, right));
    }
    group
}

pub fn create_health_page(torrent: &TorrentInfo, transmission_url: &str) -> (libadwaita::PreferencesPage, HealthWidgets) {
    let page = libadwaita::PreferencesPage::new();
    page.set_title("Health");
    page.set_icon_name(Some("emote-love-symbolic"));

    let widgets = HealthWidgets {
        metadata_fetch_row: value_row("Metadata fetch"),
        private_row: value_row("Private torrent"),
        stalled_row: value_row("Stalled"),
        error_row: value_row("Error"),
        total_row: value_row("Total connected"),
        choking_row: value_row("Choking us"),
        downloading_row: value_row("Downloading from"),
        encrypted_row: value_row("Encrypted"),
        via_dht_row: value_row("Via DHT"),
        via_pex_row: value_row("Via PEX"),
    };
    let w = &widgets;
    page.add(&group("Metadata", &[[&w.metadata_fetch_row, &w.private_row], [&w.stalled_row, &w.error_row]]));
    page.add(&group(
        "Peer Analysis",
        &[[&w.total_row, &w.choking_row], [&w.downloading_row, &w.encrypted_row], [&w.via_dht_row, &w.via_pex_row]],
    ));
    update_health_widgets(w, torrent);

    let session = ["DHT", "PEX", "Port", "Encryption"].map(value_row);
    let [dht, pex, port, encryption] = &session;
    page.add(&group("Session Config", &[[dht, pex], [port, encryption]]));
    load_session_config_async(transmission_url, session);

    (page, widgets)
}

pub fn update_health_widgets(widgets: &HealthWidgets, torrent: &TorrentInfo) {
    set_value(&widgets.metadata_fetch_row, health::metadata(torrent));
    set_value(&widgets.private_row, health::private(torrent));
    set_value(&widgets.stalled_row, health::stalled(torrent));
    set_value(&widgets.error_row, health::error(torrent));

    let a = torrenter_core::details::analyze_peers(torrent);
    set_value(&widgets.choking_row, health::choking(&a));
    for (row, count) in [
        (&widgets.total_row, a.total),
        (&widgets.downloading_row, a.downloading),
        (&widgets.encrypted_row, a.encrypted),
        (&widgets.via_dht_row, a.via_dht),
        (&widgets.via_pex_row, a.via_pex),
    ] {
        set_value(row, (count.to_string(), None));
    }
}

/// Podešavanja daemona i test porta, jednom pri otvaranju
fn load_session_config_async(transmission_url: &str, rows: [libadwaita::ActionRow; 4]) {
    for row in &rows {
        row.set_subtitle("Loading…");
    }
    let url = transmission_url.to_string();

    // Na TOKIO_RUNTIME (bez OS threada, sopstvenog runtime-a i 50 ms polling-a).
    // port-test pita spoljni server — može da potraje, zato poseban timeout.
    gtk::glib::spawn_future_local(async move {
        let result: anyhow::Result<[Value; 4]> = crate::run_on_tokio(async move {
            let mut client = get_transmission_client(&url)?;
            let settings = tokio::time::timeout(Duration::from_secs(5), client.get_session_settings())
                .await
                .map_err(|_| anyhow::anyhow!("Transmission did not respond within 5 s"))??;
            let port = PortStatus::test(&mut client, &settings).await;
            if let Some(sid) = &client.session_id {
                update_client_session_id(&url, sid.clone());
            }
            Ok(health::session(&settings, &port))
        })
        .await
        .unwrap_or_else(|| Err(anyhow::anyhow!("Tokio task failed")));

        match result {
            Ok(values) => rows.iter().zip(values).for_each(|(row, value)| set_value(row, value)),
            Err(_) => rows.iter().for_each(|row| row.set_subtitle("Unavailable")),
        }
    });
}

// Kreira par redova u horizontalnom Box-u — isti pattern kao Info tab
fn make_row_pair(left: &libadwaita::ActionRow, right: &libadwaita::ActionRow) -> libadwaita::ActionRow {
    let container = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    container.set_homogeneous(true);
    container.set_margin_start(12);
    container.set_margin_end(12);
    container.append(&crate::ui::inline_row_list(left));
    container.append(&crate::ui::inline_row_list(right));

    let wrapper = libadwaita::ActionRow::new();
    wrapper.set_child(Some(&container));
    wrapper
}
