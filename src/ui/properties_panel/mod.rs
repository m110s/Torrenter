//! Properties izabranog torrenta — stalan panel u sidebar-u, izgled Tabs (`sidebar_layout`).
//! U izgledu Classic iste podatke prikazuje dijalog (`dialogs/torrent_properties`), sa kojim
//! panel deli stablo fajlova i pomoćne funkcije.
//!
//! `InlineViewSwitcher` + `ViewStack` se prave jednom; svaki tab je `Bin` čiji se sadržaj zameni kad
//! se izabere drugi torrent, pa otvoren tab ostaje isti (npr. Peers dok se ↑/↓ prolazi kroz
//! listu). Panel zauzima sidebar od vrha do kartice Session Speed; skroluje samo otvoren tab.
//! Trackeri su u Peers tabu, a problem torrenta (greška, zastoj, metadata) u Info tabu.
//!
//! Podaci stižu iz glavnog osvežavanja liste (`updates.rs`, 2 s i posle svake promene izbora):
//! ono za izabrani torrent već preuzima sva polja, pa panel nema svoj tajmer ni svoj fetch.

pub mod refresh;
pub mod widgets;

use gtk::prelude::*;
use libadwaita::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

use crate::transmission::TorrentInfo;

use refresh::{update_all_widgets, PanelWidgets};
use widgets::{
    create_files_page_with_refs, create_information_page_with_refs, create_limits_page_with_refs,
    create_peers_page_with_refs,
};

/// Tabovi redom: (ime u stack-u, natpis, ikonica)
const TABS: [(&str, &str, &str); 4] = [
    ("info", "Info", "document-properties-symbolic"),
    ("peers", "Peers", "network-workgroup-symbolic"),
    ("files", "Files", "folder-open-symbolic"),
    ("limits", "Limits", "network-transmit-symbolic"),
];

struct PropertiesPanel {
    /// "empty" (nema izabranog torrenta) ili "properties"
    root: gtk::Stack,
    tabs: libadwaita::ViewStack,
    /// Sadržaj tabova, redom kao `TABS`
    bins: Vec<libadwaita::Bin>,
    shown: RefCell<Option<ShownTorrent>>,
    /// Glavni split view — da se sidebar prikaže kad je sklopljen (uzak prozor)
    split_view: RefCell<Option<libadwaita::OverlaySplitView>>,
}

struct ShownTorrent {
    key: ContentKey,
    widgets: PanelWidgets,
}

/// Ono što stranice upisuju samo pri pravljenju. Kad se promeni, prave se ponovo — npr. magnet
/// kome je stigla metadata (pravo ime i spisak fajlova) ili torrent premešten u drugi folder.
#[derive(PartialEq, Eq)]
struct ContentKey {
    id: i32,
    name: String,
    download_dir: Option<String>,
    file_count: usize,
}

impl ContentKey {
    fn of(torrent: &TorrentInfo) -> Self {
        Self {
            id: torrent.id,
            name: torrent.name.clone(),
            download_dir: torrent.download_dir.clone(),
            file_count: torrent.files.as_ref().map_or(0, |f| f.len()),
        }
    }
}

thread_local! {
    static PANEL: RefCell<Option<Rc<PropertiesPanel>>> = const { RefCell::new(None) };
}

fn panel() -> Option<Rc<PropertiesPanel>> {
    PANEL.with(|p| p.borrow().clone())
}

/// Napravi panel (jednom, iz sidebar.rs)
pub fn create_properties_panel() -> gtk::Widget {
    let tabs = libadwaita::ViewStack::new();
    // Meri se samo vidljivi tab (inače svako osvežavanje meri sve)
    tabs.set_hhomogeneous(false);
    tabs.set_vhomogeneous(false);
    tabs.set_vexpand(true);
    tabs.add_css_class("properties-pages");

    let bins: Vec<libadwaita::Bin> = TABS
        .iter()
        .map(|(name, title, icon)| {
            let bin = libadwaita::Bin::new();
            tabs.add_titled_with_icon(&bin, Some(name), title, icon);
            bin
        })
        .collect();

    // Isti tabovi kao u sidebar-u gsubtitler-a i mkv-processor-a (`.sidebar-switcher`, 40px)
    let switcher = libadwaita::InlineViewSwitcher::builder()
        .stack(&tabs)
        .display_mode(libadwaita::InlineViewSwitcherDisplayMode::Both)
        .homogeneous(false)
        .hexpand(true)
        .build();
    switcher.add_css_class("sidebar-switcher");

    let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
    content.append(&switcher);
    content.append(&tabs);

    let empty = libadwaita::StatusPage::builder()
        .title("No Selection")
        .description("Select a torrent to view its properties")
        .icon_name("document-properties-symbolic")
        .build();
    empty.add_css_class("compact");

    let root = gtk::Stack::new();
    root.set_vexpand(true);
    root.add_named(&empty, Some("empty"));
    root.add_named(&content, Some("properties"));

    PANEL.with(|p| {
        *p.borrow_mut() = Some(Rc::new(PropertiesPanel {
            root: root.clone(),
            tabs,
            bins,
            shown: RefCell::new(None),
            split_view: RefCell::new(None),
        }))
    });
    root.upcast()
}

/// Glavni split view (iz window.rs) — vidi `open_torrent_properties`
pub fn register_split_view(split_view: &libadwaita::OverlaySplitView) {
    if let Some(panel) = panel() {
        *panel.split_view.borrow_mut() = Some(split_view.clone());
    }
}

/// Posle svakog osvežavanja liste: prikaži / osveži izabrani torrent
pub fn update_properties_panel(selected: Option<&TorrentInfo>) {
    let Some(panel) = panel() else { return };

    let Some(torrent) = selected else {
        panel.root.set_visible_child_name("empty");
        panel.clear();
        return;
    };
    // `fileStats` ima samo torrent sa svim poljima. Nema ga kad je izbor promenjen dok je fetch
    // trajao — promena izbora je već naručila novi, pa detalji stižu odmah posle ovog.
    if torrent.file_stats.is_none() {
        return;
    }

    let key = ContentKey::of(torrent);
    if panel.shown.borrow().as_ref().map(|s| &s.key) != Some(&key) {
        panel.build(torrent, key);
    }
    if let Some(shown) = panel.shown.borrow().as_ref() {
        update_all_widgets(torrent, &shown.widgets);
    }
    panel.root.set_visible_child_name("properties");
}

impl PropertiesPanel {
    /// Napravi stranice za torrent i zameni sadržaj tabova (otvoren tab ostaje isti)
    fn build(&self, torrent: &TorrentInfo, key: ContentKey) {
        let url = crate::config::transmission_url();
        let (info_page, info) = create_information_page_with_refs(torrent);
        let (peers_page, peers, trackers) = create_peers_page_with_refs(torrent, &url);
        let (files_page, files) = create_files_page_with_refs(torrent, &url);
        let (limits_page, limits) = create_limits_page_with_refs(torrent, &url);

        // Senka na ivici kad ima još sadržaja (ScrolledWindow je unutar PreferencesPage)
        for page in [&info_page, &peers_page, &files_page, &limits_page] {
            if let Some(scrolled) = page.first_child() {
                scrolled.add_css_class("undershoot-top");
                scrolled.add_css_class("undershoot-bottom");
            }
        }

        // Folderi u Files tabu se otvaraju kao podstrane (file_tree.rs traži NavigationView)
        let files_nav = libadwaita::NavigationView::new();
        files_nav.add(&libadwaita::NavigationPage::new(&files_page, "Files"));

        self.clear();
        let pages: [gtk::Widget; 4] = [
            info_page.upcast(),
            peers_page.upcast(),
            files_nav.upcast(),
            limits_page.upcast(),
        ];
        for (bin, page) in self.bins.iter().zip(&pages) {
            bin.set_child(Some(page));
        }
        *self.shown.borrow_mut() = Some(ShownTorrent {
            key,
            widgets: PanelWidgets { info, peers, trackers, files, limits },
        });
    }

    fn clear(&self) {
        // Fokus iz sadržaja koji nestaje bi inače prešao na prvo sledeće dugme
        if self.tabs_have_focus() {
            if let Some(window) = self.root.root().and_downcast::<gtk::Window>() {
                gtk::prelude::GtkWindowExt::set_focus(&window, None::<&gtk::Widget>);
            }
        }
        for bin in &self.bins {
            bin.set_child(None::<&gtk::Widget>);
        }
        *self.shown.borrow_mut() = None;
    }

    fn tabs_have_focus(&self) -> bool {
        self.root
            .root()
            .and_then(|root| root.focus())
            .is_some_and(|focus| focus.is_ancestor(&self.tabs))
    }

    fn reveal(&self) {
        if let Some(split_view) = self.split_view.borrow().as_ref() {
            split_view.set_show_sidebar(true);
        }
    }
}

/// Dupli klik, Enter, context meni › Properties: izaberi torrent i, ako je sidebar sklopljen
/// (uzak prozor), prikaži ga
pub fn open_torrent_properties(torrent_id: i32) {
    crate::ui::torrent_list::select_torrent(torrent_id);
    if let Some(panel) = panel() {
        panel.reveal();
    }
}

/// Klik na ikonicu limita u listi: Properties › Limits
pub fn open_torrent_limits(torrent_id: i32) {
    if let Some(panel) = panel() {
        panel.tabs.set_visible_child_name("limits");
    }
    open_torrent_properties(torrent_id);
}

/// Da li je fokus u sadržaju Properties tabova (Enter tada pripada njima, ne listi)
pub fn properties_have_focus() -> bool {
    panel().is_some_and(|p| p.tabs_have_focus())
}

/// Ctrl+PageDown / Ctrl+PageUp — sledeći / prethodni tab (kružno)
pub fn switch_properties_tab(forward: bool) {
    let Some(panel) = panel() else { return };
    let current = panel.tabs.visible_child_name();
    let index = TABS
        .iter()
        .position(|(name, _, _)| current.as_deref() == Some(*name))
        .unwrap_or(0);
    let step = if forward { 1 } else { TABS.len() - 1 };
    panel.tabs.set_visible_child_name(TABS[(index + step) % TABS.len()].0);
    panel.reveal();
}
