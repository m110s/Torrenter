use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk::prelude::*;
use libadwaita::prelude::*;

use crate::transmission::TorrentInfo;
use crate::ui::data_object::DataObject;
use crate::utils::format_speed;
use crate::utils::safe_peer_client_name;

use torrenter_core::details;

use super::facts::count_card;
use super::structs::{PeersWidgets, TrackersWidgets};
use super::trackers::create_trackers_group_with_refs;
use crate::ui::dialogs::torrent_properties::helpers::get_country_flag;

/// Lista peer-ova se ne smanjuje ispod četiri reda; u niskom prozoru skroluje ceo tab
const PEER_ROW_HEIGHT: i32 = 55;
const PEER_LIST_MIN_ROWS: usize = 4;

/// Brojevi, lista peer-ova (rasteže se) i ispod nje trackeri
pub fn create_peers_page_with_refs(
    torrent: &TorrentInfo,
    transmission_url: &str,
) -> (libadwaita::PreferencesPage, PeersWidgets, TrackersWidgets) {
    let page = libadwaita::PreferencesPage::new();

    // Brojevi: ko je povezan, i kako teče razmena
    let details_group = libadwaita::PreferencesGroup::new();
    details_group.set_title("Peers");
    // Port je za sve torrente isti, ali od njega zavisi ko može da se poveže
    details_group.set_header_suffix(Some(&crate::ui::port_status::port_button()));
    let (counts, labels) = count_card(&[
        &[
            ("Connected", "Peers this torrent is connected to"),
            ("Seeders", "Connected peers that have all the data"),
            ("Leechers", "Connected peers that are still downloading"),
            ("Encrypted", "Peers with an encrypted connection"),
        ],
        &[
            ("Downloading", "Peers we are downloading from"),
            ("Choking us", "Peers that refuse to send us data right now"),
            ("Via DHT", "Peers found through DHT"),
            ("Via PEX", "Peers found through peer exchange"),
        ],
    ]);

    // Lista peer-ova: GtkListView — widgeti postoje samo za vidljive redove i ponovo se
    // koriste pri skrolovanju i osvežavanju (ranije: do 50 AdwActionRow-ova u ListBox-u,
    // pravljenih iznova na svake 3 s)
    let store = gtk::gio::ListStore::new::<DataObject>();
    let factory = gtk::SignalListItemFactory::new();
    let items: LiveItems = Default::default();
    let items_setup = items.clone();
    factory.connect_setup(move |_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else { return };
        // Kao red u boxed-list-u: bez hover-a i selekcije
        item.set_activatable(false);
        item.set_selectable(false);
        let row = PeerRow::new();
        item.set_child(Some(&row.header));
        items_setup.borrow_mut().push(item.downgrade());
        crate::ui::data_object::bind_list_item(item, move |obj| {
            obj.with(|peer: &PeerData| row.update(peer))
        });
    });

    factory.connect_bind(|_, item| {
        if let Some(item) = item.downcast_ref::<gtk::ListItem>() {
            apply_row_fit(item);
        }
    });

    let list_view = gtk::ListView::new(
        Some(gtk::NoSelection::new(Some(store.clone()))),
        Some(factory),
    );
    list_view.add_css_class("peer-list");

    let list_scrolled = peer_list_scroller();
    list_scrolled.set_child(Some(&list_view));
    list_scrolled.vadjustment().connect_page_size_notify(move |adj| {
        // Usred raspoređivanja se visina ne sme menjati
        let (viewport, items) = (adj.page_size() as i32, items.clone());
        gtk::glib::idle_add_local_once(move || fit_peer_rows(viewport, &items));
    });

    // Nema peer-ova: ista kartica, poruka na sredini
    let empty = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(6)
        .valign(gtk::Align::Center)
        .vexpand(true)
        .margin_top(18)
        .margin_bottom(18)
        .build();
    let empty_icon = gtk::Image::from_icon_name("network-workgroup-symbolic");
    empty_icon.set_pixel_size(48);
    empty_icon.add_css_class("dim-label");
    let empty_title = gtk::Label::new(Some("No active peers"));
    empty_title.add_css_class("heading");
    let empty_text = gtk::Label::new(Some("This torrent is not connected to any peers"));
    empty_text.add_css_class("dim-label");
    empty.append(&empty_icon);
    empty.append(&empty_title);
    empty.append(&empty_text);
    let empty_card = gtk::Box::new(gtk::Orientation::Vertical, 0);
    empty_card.add_css_class("card");
    empty_card.append(&empty);

    let list_stack = gtk::Stack::new();
    list_stack.add_named(&list_scrolled, Some("list"));
    list_stack.add_named(&empty_card, Some("empty"));

    let main_container = gtk::Box::new(gtk::Orientation::Vertical, 12);
    main_container.append(&counts);
    main_container.append(&list_stack);

    details_group.add(&main_container);
    page.add(&details_group);

    let (trackers_group, trackers) = create_trackers_group_with_refs(torrent, transmission_url);
    page.add(&trackers_group);

    let [connected, seeders, leechers, encrypted, downloading, choking, via_dht, via_pex] =
        <[gtk::Label; 8]>::try_from(labels).expect("count_card: 8 tiles");
    let widgets = PeersWidgets {
        connected,
        seeders,
        leechers,
        encrypted,
        downloading,
        choking,
        via_dht,
        via_pex,
        peer_list_store: store,
        peer_list_stack: list_stack,
    };
    update_peers_widgets(&widgets, torrent);

    (page, widgets, trackers)
}

/// Upiši sveže podatke (properties.rs, posle svakog osvežavanja liste)
pub fn update_peers_widgets(widgets: &PeersWidgets, torrent: &TorrentInfo) {
    let (connected, seeders, leechers) = peer_counts(torrent);
    let analysis = details::analyze_peers(torrent);
    for (label, count) in [
        (&widgets.connected, connected),
        (&widgets.seeders, seeders),
        (&widgets.leechers, leechers),
        (&widgets.encrypted, analysis.encrypted),
        (&widgets.downloading, analysis.downloading),
        (&widgets.via_dht, analysis.via_dht),
        (&widgets.via_pex, analysis.via_pex),
    ] {
        label.set_label(&count.to_string());
    }
    widgets.choking.set_label(&details::choking_text(&analysis));

    // ListView: menjaju se samo podaci stavki (vidljivi redovi osveže tekst), bez
    // ponovnog pravljenja redova — pa i bez diranja fokusa i skrola
    set_peer_list(widgets, torrent.peers.as_deref().unwrap_or(&[]));
}

/// (povezani, seeders, leechers)
fn peer_counts(torrent: &TorrentInfo) -> (usize, usize, usize) {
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
        // Zauzima sve što ostane od brojeva i trackera
        .vexpand(true)
        .build();
    scrolled.add_css_class("card");
    scrolled.add_css_class("scrolled-list");
    scrolled
}

/// Redovi koji trenutno postoje (ListView ih pravi samo za vidljive peer-ove)
type LiveItems = Rc<RefCell<Vec<gtk::glib::WeakRef<gtk::ListItem>>>>;

/// Visina sadržaja reda; prvih `taller` redova je za piksel više (ostatak deljenja)
#[derive(Clone, Copy, Default)]
struct RowFit {
    height: i32,
    taller: u32,
}

thread_local! {
    /// Poslednja mera: nova stranica (drugi torrent) odmah kreće od nje, bez pomeranja
    static ROW_FIT: Cell<RowFit> = Cell::default();
}

fn apply_row_fit(item: &gtk::ListItem) {
    let fit = ROW_FIT.get();
    if let (Some(child), true) = (item.child(), fit.height > 0) {
        child.set_height_request(fit.height + i32::from(item.position() < fit.taller));
    }
}

/// Kartica zauzima preostali prostor, pa bi poslednji vidljivi peer bio presečen. Redovi se
/// rastegnu za po koji piksel, tako da je ceo broj redova visok tačno koliko i kartica.
fn fit_peer_rows(viewport: i32, items: &LiveItems) {
    items.borrow_mut().retain(|item| item.upgrade().is_some());
    let items: Vec<gtk::ListItem> = items.borrow().iter().filter_map(|item| item.upgrade()).collect();
    let Some((child, row)) = items.iter().find_map(|item| {
        let child = item.child()?;
        let row = child.parent()?;
        Some((child, row))
    }) else {
        return;
    };
    child.set_height_request(-1);
    let height = |widget: &gtk::Widget| widget.measure(gtk::Orientation::Vertical, -1).1;
    let (content, row) = (height(&child), height(&row));
    let count = if row > 0 { viewport / row } else { 0 };
    if count > 0 {
        let extra = viewport - count * row;
        ROW_FIT.set(RowFit { height: content + extra / count, taller: (extra % count) as u32 });
    }
    items.iter().for_each(apply_row_fit);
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
fn set_peer_list(widgets: &PeersWidgets, peers: &[serde_json::Value]) {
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

    if let Some(list) = widgets.peer_list_stack.child_by_name("list").and_downcast::<gtk::ScrolledWindow>() {
        list.set_min_content_height(data.len().min(PEER_LIST_MIN_ROWS) as i32 * PEER_ROW_HEIGHT);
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
                .ellipsize(gtk::pango::EllipsizeMode::End)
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
            gtk::glib::markup_escape_text(&details::short_address(&peer.address)),
            safe_peer_client_name(&peer.client_name)
        ));
        self.header.set_tooltip_text(Some(&format!("{}\n{}", peer.address, peer.client_name)));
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
