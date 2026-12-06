use gtk::prelude::*;
use libadwaita::prelude::*;

use crate::transmission::TorrentInfo;
use crate::ui::data_object::DataObject;
use crate::utils::format_speed;
use crate::utils::safe_peer_client_name;

use super::structs::PeersWidgets;
use crate::ui::dialogs::torrent_properties::helpers::get_country_flag;

pub fn create_peers_page_with_refs(
    torrent: &TorrentInfo,
    _transmission_url: &str,
) -> (libadwaita::PreferencesPage, PeersWidgets) {
    let page = libadwaita::PreferencesPage::new();
    page.set_title("Peers");
    page.set_icon_name(Some("network-workgroup-symbolic"));
    page.add_css_class("accent-tab");

    // Peers Summary Group
    let summary_group = libadwaita::PreferencesGroup::new();
    summary_group.set_title("Peer Summary");

    let (connected_peers, seeders, leechers) = peer_counts(torrent);

    let summary_row = |title: &str, value: usize, icon_class: &str| {
        let row = libadwaita::ActionRow::builder()
            .title(title)
            .subtitle(value.to_string())
            .build();
        let icon = gtk::Image::from_icon_name("network-transmit-symbolic");
        icon.set_pixel_size(20);
        icon.add_css_class(icon_class);
        row.add_prefix(&icon);
        summary_group.add(&row);
        row
    };
    let connected_row = summary_row("Connected Peers", connected_peers, "status-icon");
    let seeders_row = summary_row("Seeders", seeders, "status-icon-upload");
    let leechers_row = summary_row("Leechers", leechers, "status-icon-download");

    page.add(&summary_group);

    // Peer Details Group
    let details_group = libadwaita::PreferencesGroup::new();
    details_group.set_title("Active Peers");
    details_group.set_description(Some(
        "List of currently connected peers (auto-refreshing every 2 seconds)",
    ));

    // Lista peer-ova: GtkListView — widgeti postoje samo za vidljive redove i ponovo se
    // koriste pri skrolovanju i osvežavanju (ranije: do 50 AdwActionRow-ova u ListBox-u,
    // pravljenih iznova na svake 3 s)
    let store = gtk::gio::ListStore::new::<DataObject>();
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(|_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else { return };
        // Kao red u boxed-list-u: bez hover-a i selekcije
        item.set_activatable(false);
        item.set_selectable(false);
        let row = PeerRow::new();
        item.set_child(Some(&row.header));
        crate::ui::data_object::bind_list_item(item, move |obj| {
            obj.with(|peer: &PeerData| row.update(peer))
        });
    });

    let list_view = gtk::ListView::new(
        Some(gtk::NoSelection::new(Some(store.clone()))),
        Some(factory),
    );
    list_view.add_css_class("peer-list");

    let list_scrolled = peer_list_scroller();
    list_scrolled.set_child(Some(&list_view));

    // Nema peer-ova: isti izgled kao ranije (boxed-list sa jednim informativnim redom)
    let no_peers_row = libadwaita::ActionRow::builder()
        .title("No active peers")
        .subtitle("This torrent is not currently connected to any peers")
        .build();
    let info_icon = gtk::Image::from_icon_name("dialog-information-symbolic");
    info_icon.set_pixel_size(20);
    info_icon.add_css_class("status-icon");
    no_peers_row.add_prefix(&info_icon);
    let empty_list = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .build();
    empty_list.add_css_class("boxed-list");
    empty_list.append(&no_peers_row);
    let empty_scrolled = peer_list_scroller();
    empty_scrolled.set_child(Some(&empty_list));

    let list_stack = gtk::Stack::new();
    list_stack.add_named(&list_scrolled, Some("list"));
    list_stack.add_named(&empty_scrolled, Some("empty"));

    // Naslovni red iznad liste
    let scroll_row = libadwaita::ActionRow::builder()
        .title(format!("Peer List ({} total)", connected_peers))
        .subtitle("Sorted by completion: Seeders first, then by progress")
        .build();

    let main_container = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(12)
        .build();
    main_container.append(&crate::ui::inline_row_list(&scroll_row));
    main_container.append(&list_stack);

    details_group.add(&main_container);
    page.add(&details_group);

    let widgets = PeersWidgets {
        summary_seeders: seeders_row,
        summary_leechers: leechers_row,
        summary_connected: connected_row,
        peer_list_title_row: scroll_row,
        peer_list_store: store,
        peer_list_stack: list_stack,
    };
    set_peer_list(&widgets, torrent.peers.as_deref().unwrap_or(&[]));

    (page, widgets)
}

/// (povezani, seeders, leechers)
pub fn peer_counts(torrent: &TorrentInfo) -> (usize, usize, usize) {
    let Some(peers) = &torrent.peers else {
        return (0, 0, 0);
    };
    let mut seeders = 0;
    let mut leechers = 0;
    for peer in peers {
        if let Some(progress) = peer.get("progress").and_then(|p| p.as_f64()) {
            if progress >= 1.0 {
                seeders += 1;
            } else {
                leechers += 1;
            }
        }
    }
    (peers.len(), seeders, leechers)
}

fn peer_list_scroller() -> gtk::ScrolledWindow {
    let scrolled = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vscrollbar_policy(gtk::PolicyType::Automatic)
        .min_content_height(375)
        .max_content_height(750)
        .build();
    scrolled.add_css_class("card");
    scrolled.add_css_class("scrolled-list");
    scrolled
}

/// Podaci jednog peer-a za red liste
#[derive(Clone)]
pub struct PeerData {
    address: String,
    client_name: String,
    progress: f64,
    rate_to_client: i64,
    rate_to_peer: i64,
}

/// Puni listu peer-ova (sortirano: seeders pa po napretku). Stavke se ne prave iznova:
/// i-ta stavka dobija i-tog peer-a (red na ekranu samo osveži tekst), a dodaju se ili
/// uklanjaju samo stavke na kraju — skrol i fokus ostaju gde su bili.
pub fn set_peer_list(widgets: &PeersWidgets, peers: &[serde_json::Value]) {
    let mut data: Vec<PeerData> = peers
        .iter()
        .map(|peer| PeerData {
            address: peer.get("address").and_then(|a| a.as_str()).unwrap_or("Unknown").to_string(),
            client_name: peer
                .get("clientName")
                .and_then(|c| c.as_str())
                .unwrap_or("Unknown Client")
                .to_string(),
            progress: peer.get("progress").and_then(|p| p.as_f64()).unwrap_or(0.0),
            rate_to_client: peer.get("rateToClient").and_then(|r| r.as_i64()).unwrap_or(0),
            rate_to_peer: peer.get("rateToPeer").and_then(|r| r.as_i64()).unwrap_or(0),
        })
        .collect();

    // Seeders prvo, zatim po napretku (opadajuće)
    data.sort_by(|a, b| {
        (b.progress >= 1.0)
            .cmp(&(a.progress >= 1.0))
            .then(b.progress.partial_cmp(&a.progress).unwrap_or(std::cmp::Ordering::Equal))
    });

    let store = &widgets.peer_list_store;
    let existing = store.n_items() as usize;
    for (i, peer) in data.iter().enumerate().take(existing) {
        if let Some(obj) = store.item(i as u32).and_downcast::<DataObject>() {
            obj.set(peer.clone());
        }
    }
    if data.len() > existing {
        let new: Vec<DataObject> = data[existing..].iter().cloned().map(DataObject::new).collect();
        store.splice(existing as u32, 0, &new);
    } else if data.len() < existing {
        store.splice(data.len() as u32, (existing - data.len()) as u32, &[] as &[DataObject]);
    }

    let page = if data.is_empty() { "empty" } else { "list" };
    if widgets.peer_list_stack.visible_child_name().as_deref() != Some(page) {
        widgets.peer_list_stack.set_visible_child_name(page);
    }
}

/// Red peer-a — iste CSS klase kao AdwActionRow (row > box.header > box.title …), pa izgleda
/// isto kao ranije; AdwActionRow sam ne sme u ListView (samo u GtkListBox)
#[derive(Clone)]
struct PeerRow {
    header: gtk::Box,
    icon: gtk::Image,
    title: gtk::Label,
    subtitle: gtk::Label,
    progress: gtk::ProgressBar,
}

impl PeerRow {
    fn new() -> Self {
        let header = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .valign(gtk::Align::Center)
            .build();
        header.add_css_class("header");

        let prefixes = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        prefixes.add_css_class("prefixes");
        let icon = gtk::Image::from_icon_name("network-transmit-symbolic");
        icon.set_pixel_size(20);
        prefixes.append(&icon);
        header.append(&prefixes);

        let title_box = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .valign(gtk::Align::Center)
            .hexpand(true)
            .build();
        title_box.add_css_class("title");
        let label = |class: &str| {
            let l = gtk::Label::builder()
                .wrap(true)
                .wrap_mode(gtk::pango::WrapMode::WordChar)
                .xalign(0.0)
                .use_markup(true)
                .build();
            l.add_css_class(class);
            l
        };
        let title = label("title");
        let subtitle = label("subtitle");
        title_box.append(&title);
        title_box.append(&subtitle);
        header.append(&title_box);

        let suffixes = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        suffixes.add_css_class("suffixes");
        let progress = gtk::ProgressBar::builder()
            .valign(gtk::Align::Center)
            .width_request(80)
            .build();
        progress.add_css_class("osd");
        suffixes.append(&progress);
        header.append(&suffixes);

        Self { header, icon, title, subtitle, progress }
    }

    fn update(&self, peer: &PeerData) {
        let seeder = peer.progress >= 1.0;

        // Kružić sa bojom u zavisnosti od napretka (samo kružić u boji, tekst normalan)
        let circle = if seeder {
            "🟢"
        } else if peer.progress >= 0.5 {
            "🟠"
        } else if peer.progress > 0.0 {
            "🟡"
        } else {
            "⚪"
        };
        let progress_text = if seeder {
            format!("{} Complete", circle)
        } else {
            format!("{} Progress: <span weight='bold'>{:.1}%</span>", circle, peer.progress * 100.0)
        };

        self.title.set_label(&format!(
            "{} {} {}",
            get_country_flag(&peer.address),
            gtk::glib::markup_escape_text(&peer.address),
            safe_peer_client_name(&peer.client_name)
        ));
        self.subtitle.set_label(&format!(
            "{} • ↓ {} • ↑ {}",
            progress_text,
            format_speed(peer.rate_to_client),
            format_speed(peer.rate_to_peer)
        ));

        // Seeder: upload ikonica i puna traka; leecher: download ikonica
        let (icon_class, old_icon_class, bar_class, old_bar_class) = if seeder {
            ("status-icon-upload", "status-icon-download", "seeding", "downloading")
        } else {
            ("status-icon-download", "status-icon-upload", "downloading", "seeding")
        };
        self.icon.remove_css_class(old_icon_class);
        self.icon.add_css_class(icon_class);
        self.progress.remove_css_class(old_bar_class);
        self.progress.add_css_class(bar_class);
        self.progress.set_fraction(peer.progress);
    }
}
