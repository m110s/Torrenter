use gtk::prelude::*;
use libadwaita::prelude::*;

use crate::transmission::TorrentInfo;
use crate::utils::format_speed;
use crate::utils::safe_peer_client_name;

use super::structs::PeersWidgets;
use crate::ui::dialogs::torrent_properties::helpers::get_country_flag;

// Funkcija za kreiranje status emoji-ja kao u main listi
#[allow(dead_code)]
pub fn get_peer_status_indicator(progress: f64) -> &'static str {
    if progress >= 1.0 {
        "🟢" // Zeleni krug za seeders (100% complete)
    } else if progress >= 0.5 {
        "🔵" // Plavi krug za leechers sa > 50%
    } else if progress > 0.0 {
        "🟡" // Žuti krug za leechers sa < 50%
    } else {
        "⚪" // Beli krug za 0% progress
    }
}

// Funkcija za kreiranje progress text kao u main listi
#[allow(dead_code)]
pub fn format_peer_status_text(progress: f64) -> String {
    if progress >= 1.0 {
        "Complete".to_string()
    } else {
        format!("{:.1}%", progress * 100.0)
    }
}

pub fn create_peers_page_with_refs(
    torrent: &TorrentInfo,
    _transmission_url: &str,
) -> (libadwaita::PreferencesPage, PeersWidgets) {
    let (
        page,
        summary_connected,
        summary_seeders,
        summary_leechers,
        peer_rows,
        peer_progress_bars,
        peer_list_container,
        scroll_row,
    ) = create_peers_page_internal(torrent);

    let widgets = PeersWidgets {
        summary_seeders,
        summary_leechers,
        summary_connected,
        peer_list_title_row: scroll_row, // DODANO: Title row reference!
        peer_rows,
        peer_progress_bars,
        peer_list_container,
    };

    (page, widgets)
}

fn create_peers_page_internal(
    torrent: &TorrentInfo,
) -> (
    libadwaita::PreferencesPage,
    libadwaita::ActionRow,
    libadwaita::ActionRow,
    libadwaita::ActionRow,
    Vec<libadwaita::ActionRow>,
    Vec<gtk::ProgressBar>,
    gtk::ListBox,
    libadwaita::ActionRow,
) {
    let page = libadwaita::PreferencesPage::new();
    page.set_title("Peers");
    page.set_icon_name(Some("network-workgroup-symbolic"));
    page.add_css_class("accent-tab");

    // Peers Summary Group
    let summary_group = libadwaita::PreferencesGroup::new();
    summary_group.set_title("Peer Summary");

    // Extract peer info if available
    let (connected_peers, seeders, leechers) = if let Some(peers_array) = &torrent.peers {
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

        (peers_array.len(), seeders, leechers)
    } else {
        (0, 0, 0)
    };

    let connected_row = libadwaita::ActionRow::builder()
        .title("Connected Peers")
        .subtitle(&connected_peers.to_string())
        .build();

    let peers_icon = gtk::Image::from_icon_name("network-transmit-symbolic");
    peers_icon.set_pixel_size(20);
    peers_icon.add_css_class("status-icon");
    connected_row.add_prefix(&peers_icon);
    summary_group.add(&connected_row);

    let seeders_row = libadwaita::ActionRow::builder()
        .title("Seeders")
        .subtitle(&seeders.to_string())
        .build();

    let seed_icon = gtk::Image::from_icon_name("network-transmit-symbolic");
    seed_icon.set_pixel_size(20);
    seed_icon.add_css_class("status-icon-upload");
    seeders_row.add_prefix(&seed_icon);
    summary_group.add(&seeders_row);

    let leechers_row = libadwaita::ActionRow::builder()
        .title("Leechers")
        .subtitle(&leechers.to_string())
        .build();

    let leech_icon = gtk::Image::from_icon_name("network-transmit-symbolic");
    leech_icon.set_pixel_size(20);
    leech_icon.add_css_class("status-icon-download");
    leechers_row.add_prefix(&leech_icon);
    summary_group.add(&leechers_row);

    page.add(&summary_group);

    // Peer Details Group
    let details_group = libadwaita::PreferencesGroup::new();
    details_group.set_title("Active Peers");
    details_group.set_description(Some(
        "List of currently connected peers (auto-refreshing every 2 seconds)",
    ));

    // Create peer list sa widget reference čuvanjem
    let peer_rows = Vec::new();
    let peer_progress_bars = Vec::new();
    let peer_list_container = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .build();
    peer_list_container.add_css_class("boxed-list");

    // Create peer list — tek kad se Peers tab prvi put prikaže (map). Pri otvaranju
    // dijaloga vidi se Information tab, a 50 redova košta ~9 ms baš u trenutku otvaranja.
    // Kasnije listu pravi refresh (update_peers_widgets), pa je ovde dovoljan prazan check.
    if connected_peers > 0 {
        if let Some(peers_array) = torrent.peers.clone() {
            peer_list_container.connect_map(move |list| {
                if list.first_child().is_none() {
                    let (mut rows, mut bars) = (Vec::new(), Vec::new());
                    create_real_peer_list_with_references(list, &peers_array, &mut rows, &mut bars);
                }
            });
        }
    } else {
        let no_peers_row = libadwaita::ActionRow::builder()
            .title("No active peers")
            .subtitle("This torrent is not currently connected to any peers")
            .build();

        let info_icon = gtk::Image::from_icon_name("dialog-information-symbolic");
        info_icon.set_pixel_size(20);
        info_icon.add_css_class("status-icon");
        no_peers_row.add_prefix(&info_icon);
        peer_list_container.append(&no_peers_row);
    }

    // Kreiraj scroll container za peer listu
    let scrolled_window = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vscrollbar_policy(gtk::PolicyType::Automatic)
        .min_content_height(375)
        .max_content_height(750)
        .build();

    scrolled_window.add_css_class("card");
    scrolled_window.add_css_class("scrolled-list");
    scrolled_window.set_child(Some(&peer_list_container));

    // Kreiraj wrapper row za scroll container - OVO JE TITLE ROW!
    let scroll_row = libadwaita::ActionRow::builder()
        .title(&format!("Peer List ({} total)", connected_peers))
        .subtitle("Sorted by completion: Seeders first, then by progress")
        .build();

    // Kreiraj glavni container
    let main_container = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(12)
        .build();

    main_container.append(&crate::ui::inline_row_list(&scroll_row));
    main_container.append(&scrolled_window);

    details_group.add(&main_container);
    page.add(&details_group);

    (
        page,
        connected_row,
        seeders_row,
        leechers_row,
        peer_rows,
        peer_progress_bars,
        peer_list_container,
        scroll_row,
    )
}

// Helper funkcija za kreiranje peer liste SA WIDGET REFERENCE ČUVANJEM
pub fn create_real_peer_list_with_references(
    container: &gtk::ListBox,
    peers: &[serde_json::Value],
    peer_rows: &mut Vec<libadwaita::ActionRow>,
    peer_progress_bars: &mut Vec<gtk::ProgressBar>,
) {
    // Kreiraj podatke za sortiranje
    let mut peer_data: Vec<_> = peers
        .iter()
        .map(|peer| {
            let address = peer
                .get("address")
                .and_then(|a| a.as_str())
                .unwrap_or("Unknown");
            let client_name = peer
                .get("clientName")
                .and_then(|c| c.as_str())
                .unwrap_or("Unknown Client");
            let progress = peer.get("progress").and_then(|p| p.as_f64()).unwrap_or(0.0);
            let rate_to_client = peer
                .get("rateToClient")
                .and_then(|r| r.as_i64())
                .unwrap_or(0);
            let rate_to_peer = peer.get("rateToPeer").and_then(|r| r.as_i64()).unwrap_or(0);

            (address, client_name, progress, rate_to_client, rate_to_peer)
        })
        .collect();

    // Sortiraj po progress-u (seeders first, then by progress)
    peer_data.sort_by(|a, b| {
        let progress_a = a.2;
        let progress_b = b.2;

        match (progress_a >= 1.0, progress_b >= 1.0) {
            (true, false) => std::cmp::Ordering::Less, // Seeders first
            (false, true) => std::cmp::Ordering::Greater, // Leechers after
            (true, true) => progress_b
                .partial_cmp(&progress_a)
                .unwrap_or(std::cmp::Ordering::Equal), // Among seeders, sort by progress (descending)
            (false, false) => progress_b
                .partial_cmp(&progress_a)
                .unwrap_or(std::cmp::Ordering::Equal), // Among leechers, sort by progress (descending)
        }
    });

    // Dodaj peer-ove u listu (prikaži do 50 peer-ova)
    for (address, client_name, progress, rate_to_client, rate_to_peer) in peer_data.iter().take(50)
    {
        // Kružić sa bojom u zavisnosti od progresa
        let circle = if *progress >= 1.0 {
            "🟢" // Zelena - 100%
        } else if *progress >= 0.5 {
            "🟠" // Narandžasta - 50-99%
        } else if *progress > 0.0 {
            "🟡" // Svetlo žuta - 1-49%
        } else {
            "⚪" // Bela/siva - 0%
        };

        // Progress tekst sa kružićem (samo kružić u boji, tekst normalan)
        let progress_text = if *progress >= 1.0 {
            format!("{} Complete", circle)
        } else {
            format!(
                "{} Progress: <span weight='bold'>{:.1}%</span>",
                circle,
                progress * 100.0
            )
        };

        let peer_row = libadwaita::ActionRow::builder()
            .title(&format!(
                "{} {} {}",
                get_country_flag(address),
                address,
                safe_peer_client_name(client_name)
            ))
            .subtitle(&format!(
                "{} • ↓ {} • ↑ {}",
                progress_text,
                format_speed(*rate_to_client),
                format_speed(*rate_to_peer)
            ))
            .build();

        // Omogući markup za subtitle
        peer_row.set_use_markup(true);

        // Ikona u zavisnosti od statusa
        let peer_icon = if *progress >= 1.0 {
            let icon = gtk::Image::from_icon_name("network-transmit-symbolic");
            icon.add_css_class("status-icon-upload"); // Zelena/upload ikona za seedere
            icon
        } else {
            let icon = gtk::Image::from_icon_name("network-transmit-symbolic");
            icon.add_css_class("status-icon-download"); // Plava/download ikona za leechere
            icon
        };
        peer_icon.set_pixel_size(20);
        peer_row.add_prefix(&peer_icon);

        // ZADRŽAN PROGRESS BAR iz torrenter_sidebar
        let peer_progress = gtk::ProgressBar::new();
        peer_progress.set_fraction(*progress);
        peer_progress.set_valign(gtk::Align::Center);
        peer_progress.set_width_request(80); // Malo širi progress bar
        peer_progress.add_css_class("osd");

        if *progress >= 1.0 {
            peer_progress.add_css_class("seeding");
        } else {
            peer_progress.add_css_class("downloading");
        }

        peer_row.add_suffix(&peer_progress);

        // Sačuvaj reference za refresh
        peer_rows.push(peer_row.clone());
        peer_progress_bars.push(peer_progress);

        container.append(&peer_row);
    }
}
