//! Glavna lista torrenta kao GtkListView.
//!
//! Model: `ListStore` (jedna `DataObject<TorrentInfo>` stavka po torrentu, ista stavka živi
//! dok torrent postoji) → `FilterListModel` (pretraga + status filter) → `SortListModel`
//! (section sorter = sekcija, sorter = izabrani kriterijum) → `SingleSelection` → `ListView`.
//! Zaglavlje sekcije je deo reda prvog torrenta u sekciji (`SECTION_STARTS`), ne header
//! ListView-a — vidi komentar u `TorrentRow::new`.
//!
//! Osvežavanje (na 2 s) samo zameni podatke postojećih stavki — vidljivi redovi osveže tekst,
//! nijedan red se ne pravi iznova. Sort / filter / pretraga = `changed()` na sorteru / filteru.
//! Selekcija je prava selekcija ListView-a; globalni `SELECTED_TORRENT_ID` je prati.

use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use crate::config::AppConfig;
use crate::transmission::TorrentInfo;
use crate::ui::data_object::{bind_list_item, DataObject};

use super::row::TorrentRow;
use super::sections::{compare_torrents, section_rank};
use super::types::*;

struct TorrentListView {
    store: gtk::gio::ListStore,
    /// Stavka po ID-u torrenta
    items: RefCell<HashMap<i32, DataObject>>,
    filter: gtk::CustomFilter,
    sorter: gtk::CustomSorter,
    section_sorter: gtk::CustomSorter,
    selection: gtk::SingleSelection,
    list_view: gtk::ListView,
    config: Rc<RefCell<AppConfig>>,
    search_entry: gtk::SearchEntry,
    sort: Rc<RefCell<(SortCriteria, SortDirection)>>,
    search: Rc<RefCell<String>>,
    /// Sklopljene sekcije (`section_rank`, čuva se u config-u)
    collapsed: Rc<RefCell<HashSet<u8>>>,
    /// Prvi torrent svake sklopljene sekcije — ostaje u listi da bi se videlo zaglavlje
    collapsed_reps: Rc<RefCell<HashSet<i32>>>,
    /// Skrol koji treba zadržati kroz sledeći layout (vrednost, generacija) — vidi `restore_scroll`
    pending_scroll: Rc<Cell<Option<(f64, u64)>>>,
    scroll_generation: Cell<u64>,
}

thread_local! {
    static VIEW: RefCell<Option<Rc<TorrentListView>>> = const { RefCell::new(None) };
    /// Torrenti koji počinju sekciju u trenutnom prikazu: ID → zaglavlje
    static SECTION_STARTS: RefCell<HashMap<i32, SectionHeader>> = RefCell::new(HashMap::new());
}

fn section_header(id: i32) -> Option<SectionHeader> {
    SECTION_STARTS.with(|s| s.borrow().get(&id).copied())
}

/// Pretraga + status filter (bez sklapanja sekcija)
fn matches_view(t: &TorrentInfo, query: &str) -> bool {
    (query.is_empty() || t.name.to_lowercase().contains(query))
        && torrent_matches_filter_with_labels(t.status, &t.labels)
}

fn view() -> Option<Rc<TorrentListView>> {
    VIEW.with(|v| v.borrow().clone())
}

/// Pravi listu: ScrolledWindow sa ListView-om, a kad je lista prazna (nema torrenta, ili ih
/// filter / pretraga sve sakriju) prikazuje se `placeholder` (Connecting… / No torrents / greška)
pub fn create_torrent_list(
    config: Rc<RefCell<AppConfig>>,
    search_entry: gtk::SearchEntry,
    placeholder: &impl IsA<gtk::Widget>,
) -> gtk::Widget {
    let store = gtk::gio::ListStore::new::<DataObject>();

    let sort = Rc::new(RefCell::new(read_sort(&config)));
    let search: Rc<RefCell<String>> = Rc::new(RefCell::new(String::new()));

    let collapsed: Rc<RefCell<HashSet<u8>>> =
        Rc::new(RefCell::new(config.borrow().collapsed_sections.iter().copied().collect()));
    let collapsed_reps: Rc<RefCell<HashSet<i32>>> = Rc::default();

    let search_for_filter = search.clone();
    let collapsed_for_filter = collapsed.clone();
    let reps_for_filter = collapsed_reps.clone();
    let filter = gtk::CustomFilter::new(move |obj| {
        let Some(obj) = obj.downcast_ref::<DataObject>() else { return false };
        let query = search_for_filter.borrow();
        obj.with(|t: &TorrentInfo| {
            matches_view(t, &query)
                && (!collapsed_for_filter.borrow().contains(&section_rank(t))
                    || reps_for_filter.borrow().contains(&t.id))
        })
    });
    let filter_model = gtk::FilterListModel::new(Some(store.clone()), Some(filter.clone()));

    let section_sorter = gtk::CustomSorter::new(|a, b| {
        let rank = |o: &gtk::glib::Object| {
            o.downcast_ref::<DataObject>()
                .map(|o| o.with(section_rank))
                .unwrap_or(u8::MAX)
        };
        rank(a).cmp(&rank(b)).into()
    });

    let sort_for_sorter = sort.clone();
    let sorter = gtk::CustomSorter::new(move |a, b| {
        let (Some(a), Some(b)) = (a.downcast_ref::<DataObject>(), b.downcast_ref::<DataObject>())
        else {
            return gtk::Ordering::Equal;
        };
        let (criteria, direction) = &*sort_for_sorter.borrow();
        a.with(|ta: &TorrentInfo| {
            b.with(|tb: &TorrentInfo| {
                compare_torrents(ta, tb, criteria, direction)
                    // Isti ključ → stabilan redosled po ID-u (kao ranije redosled sa servera)
                    .then(ta.id.cmp(&tb.id))
            })
        })
        .into()
    });

    let sort_model = gtk::SortListModel::new(Some(filter_model), Some(sorter.clone()));
    sort_model.set_section_sorter(Some(&section_sorter));

    // Autoselect: uvek je izabran neki torrent (prvi u listi na startu; posle brisanja
    // izabranog — sledeći, ili prethodni ako je obrisan poslednji)
    let selection = gtk::SingleSelection::new(Some(sort_model));
    selection.set_autoselect(true);
    selection.set_can_unselect(false);

    let list_view = gtk::ListView::new(Some(selection.clone()), Some(row_factory()));
    list_view.add_css_class("background");
    list_view.add_css_class("torrent-list");

    // Dupli klik (i Enter dok je fokus u listi) → Properties (dijalog; u izgledu Tabs su već
    // u sidebar-u, pa samo prikaže sidebar ako je sklopljen)
    list_view.connect_activate(|list_view, position| {
        let Some(id) = torrent_id_at(list_view, position) else { return };
        if let Some(window) = list_view.root().and_downcast::<libadwaita::ApplicationWindow>() {
            crate::ui::sidebar_layout::open_properties(&window, id);
        }
    });

    // Globalna selekcija prati ListView (sidebar "Selected Torrent", piece map, Enter, Delete)
    selection.connect_selected_item_notify(|selection| {
        let id = selection
            .selected_item()
            .and_downcast::<DataObject>()
            .map(|o| o.with(|t: &TorrentInfo| t.id));
        if id != get_selected_torrent_id() {
            match id {
                Some(id) => set_selected_torrent_id(id),
                None => clear_selected_torrent_id(),
            }
            super::trigger_sidebar_refresh();
        }
    });

    let scrolled = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vscrollbar_policy(gtk::PolicyType::Automatic)
        .vexpand(true)
        .child(&list_view)
        .build();

    // Dok važi `pending_scroll`, svako pomeranje skrola iz layout-a se vraća (vidi `restore_scroll`)
    let pending_scroll: Rc<Cell<Option<(f64, u64)>>> = Rc::new(Cell::new(None));
    if let Some(adj) = list_view.vadjustment() {
        let pending = pending_scroll.clone();
        adj.connect_value_changed(move |adj| {
            if let Some((value, _)) = pending.get() {
                if (adj.value() - value).abs() > 0.5 {
                    adj.set_value(value);
                }
            }
        });
    }

    // Lista ili placeholder (prazan model)
    let stack = gtk::Stack::new();
    stack.add_named(&scrolled, Some("list"));
    stack.add_named(placeholder, Some("placeholder"));
    stack.set_visible_child_name("placeholder");
    let stack_for_items = stack.clone();
    selection.connect_items_changed(move |selection, _, _, _| {
        let page = if selection.n_items() > 0 { "list" } else { "placeholder" };
        if stack_for_items.visible_child_name().as_deref() != Some(page) {
            stack_for_items.set_visible_child_name(page);
        }
    });

    VIEW.with(|v| {
        *v.borrow_mut() = Some(Rc::new(TorrentListView {
            store,
            items: RefCell::new(HashMap::new()),
            filter,
            sorter,
            section_sorter,
            selection,
            list_view,
            config,
            search_entry,
            sort,
            search,
            collapsed,
            collapsed_reps,
            pending_scroll,
            scroll_generation: Cell::new(0),
        }))
    });

    stack.upcast()
}

fn read_sort(config: &Rc<RefCell<AppConfig>>) -> (SortCriteria, SortDirection) {
    let c = config.borrow();
    (
        SortCriteria::from_string(&c.sort_criteria),
        SortDirection::from_string(&c.sort_direction),
    )
}

fn torrent_id_at(list_view: &gtk::ListView, position: u32) -> Option<i32> {
    list_view
        .model()?
        .item(position)
        .and_downcast::<DataObject>()
        .map(|o| o.with(|t: &TorrentInfo| t.id))
}

/// Red torrenta: widgeti se prave u `setup`, podaci se pune kad red dobije stavku
fn row_factory() -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(|_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else { return };
        let row = TorrentRow::new(item);
        item.set_child(Some(&row.root));

        let row_for_selected = row.clone();
        item.connect_selected_notify(move |item| row_for_selected.set_selected(item.is_selected()));

        let item_weak = item.downgrade();
        bind_list_item(item, move |obj| {
            obj.with(|t: &TorrentInfo| {
                row.update(t);
                row.set_header(section_header(t.id));
            });
            if let Some(item) = item_weak.upgrade() {
                row.set_selected(item.is_selected());
            }
        });
    });
    factory
}

/// Nova lista sa servera: zameni podatke postojećih stavki, dodaj nove, ukloni nestale,
/// pa ponovo primeni filter i sortiranje (status / napredak su se možda promenili).
pub fn update_torrents(torrents: &[TorrentInfo]) {
    let Some(view) = view() else { return };
    super::types::update_waiting(torrents);

    // Skrol ostaje na istom mestu kad se redosled promeni (ListView inače prati "anchor" red —
    // npr. izabrani torrent koji pređe u drugu sekciju odvuče prikaz za sobom)
    let saved_scroll = view.list_view.vadjustment().map(|adj| adj.value());
    let order_before = visible_order(&view);

    let current_ids: HashSet<i32> = torrents.iter().map(|t| t.id).collect();
    let mut added = Vec::new();
    {
        let mut items = view.items.borrow_mut();

        // Nestali torrenti (obrisani)
        let removed: Vec<i32> = items.keys().filter(|id| !current_ids.contains(id)).copied().collect();
        if !removed.is_empty() {
            release_list_focus(&view.list_view);
            for id in &removed {
                if let Some(obj) = items.remove(id) {
                    if let Some(pos) = view.store.find(&obj) {
                        view.store.remove(pos);
                    }
                }
            }
        }

        for torrent in torrents {
            match items.get(&torrent.id) {
                Some(obj) => obj.set(torrent.clone()),
                None => {
                    let obj = DataObject::new(torrent.clone());
                    items.insert(torrent.id, obj.clone());
                    added.push(obj);
                }
            }
        }
    }

    if !added.is_empty() {
        view.store.splice(view.store.n_items(), 0, &added);
    }

    let counts = update_collapsed_reps(&view);
    view.filter.changed(gtk::FilterChange::Different);
    view.sorter.changed(gtk::SorterChange::Different);
    refresh_section_headers(&view, &counts);
    keep_selection_visible(&view);

    if visible_order(&view) != order_before {
        restore_scroll(&view, saved_scroll);
    }
}

/// Za svaku sklopljenu sekciju izaberi torrent koji bi bio prvi u njoj (on nosi zaglavlje)
/// i prebroj torrente po sekcijama (posle pretrage i filtera, uključujući sklopljene)
fn update_collapsed_reps(view: &TorrentListView) -> HashMap<u8, usize> {
    let query = view.search.borrow().clone();
    let (criteria, direction) = &*view.sort.borrow();
    let collapsed = view.collapsed.borrow();
    let mut counts: HashMap<u8, usize> = HashMap::new();
    let mut reps: HashMap<u8, TorrentInfo> = HashMap::new();
    for obj in view.items.borrow().values() {
        obj.with(|t: &TorrentInfo| {
            if !matches_view(t, &query) {
                return;
            }
            let rank = section_rank(t);
            *counts.entry(rank).or_default() += 1;
            if collapsed.contains(&rank) {
                let first = reps.get(&rank).is_none_or(|r| {
                    compare_torrents(t, r, criteria, direction).then(t.id.cmp(&r.id)).is_lt()
                });
                if first {
                    reps.insert(rank, t.clone());
                }
            }
        });
    }
    *view.collapsed_reps.borrow_mut() = reps.values().map(|t| t.id).collect();
    counts
}

/// Red sklopljene sekcije (samo zaglavlje) se ne bira: pomeri izbor na najbliži pravi torrent
fn keep_selection_visible(view: &TorrentListView) {
    let n = view.selection.n_items();
    let current = view.selection.selected();
    if current == gtk::INVALID_LIST_POSITION || !is_header_only(view, current) {
        return;
    }
    let target = (current + 1..n).find(|&p| !is_header_only(view, p))
        .or_else(|| (0..current).rev().find(|&p| !is_header_only(view, p)));
    if let Some(pos) = target {
        view.selection.set_selected(pos);
    }
}

/// Da li je na poziciji red sklopljene sekcije (vidi se samo zaglavlje)
fn is_header_only(view: &TorrentListView, pos: u32) -> bool {
    view.selection
        .item(pos)
        .and_downcast::<DataObject>()
        .is_some_and(|o| view.collapsed_reps.borrow().contains(&o.with(|t: &TorrentInfo| t.id)))
}

/// Klik na zaglavlje sekcije: sklopi / otvori je (pamti se u config-u)
pub fn toggle_section(rank: u8) {
    let Some(view) = view() else { return };
    {
        let mut collapsed = view.collapsed.borrow_mut();
        if !collapsed.remove(&rank) {
            collapsed.insert(rank);
        }
        let mut sorted: Vec<u8> = collapsed.iter().copied().collect();
        sorted.sort_unstable();
        let mut config = view.config.borrow_mut();
        config.collapsed_sections = sorted;
        if let Err(e) = config.save() {
            eprintln!("Failed to save collapsed sections: {}", e);
        }
    }
    apply_view_change();
}

/// Pre uklanjanja stavki: skini fokus sa liste. Fokus je često u redu obrisanog torrenta
/// (Remove dijalog ga vrati na dugme za brisanje, ili je red kliknut pa pritisnut Delete);
/// kad taj red nestane, ListView skroluje na početak liste umesto da ostane na izabranom. Tastatura za listu je na prozoru (↑/↓, Enter, Delete), pa fokus ne treba.
fn release_list_focus(list_view: &gtk::ListView) {
    let Some(window) = list_view.root().and_downcast::<gtk::Window>() else { return };
    if gtk::prelude::GtkWindowExt::focus(&window).is_some_and(|f| f.is_ancestor(list_view)) {
        gtk::prelude::GtkWindowExt::set_focus(&window, None::<&gtk::Widget>);
    }
}

/// ID-jevi vidljivih torrenta redom kojim su u listi
fn visible_order(view: &TorrentListView) -> Vec<i32> {
    (0..view.selection.n_items())
        .filter_map(|pos| view.selection.item(pos).and_downcast::<DataObject>())
        .map(|o| o.with(|t: &TorrentInfo| t.id))
        .collect()
}

/// Sort, filter ili pretraga su promenjeni (header): odmah ponovo filtriraj / sortiraj
pub fn apply_view_change() {
    let Some(view) = view() else { return };
    let saved_scroll = view.list_view.vadjustment().map(|adj| adj.value());

    *view.sort.borrow_mut() = read_sort(&view.config);
    *view.search.borrow_mut() = view.search_entry.text().to_lowercase();
    let counts = update_collapsed_reps(&view);
    view.filter.changed(gtk::FilterChange::Different);
    view.section_sorter.changed(gtk::SorterChange::Different);
    view.sorter.changed(gtk::SorterChange::Different);
    refresh_section_headers(&view, &counts);
    keep_selection_visible(&view);

    restore_scroll(&view, saved_scroll);
}

/// Ko počinje koju sekciju posle filtriranja / sortiranja; redovi čije se zaglavlje
/// promenilo (pojavilo, nestalo, drugi naslov) se ponovo prikažu
fn refresh_section_headers(view: &TorrentListView, counts: &HashMap<u8, usize>) {
    let mut starts = HashMap::new();
    let mut previous = None;
    let collapsed = view.collapsed.borrow();
    for pos in 0..view.selection.n_items() {
        let Some(obj) = view.selection.item(pos).and_downcast::<DataObject>() else { continue };
        let (id, rank) = obj.with(|t: &TorrentInfo| (t.id, section_rank(t)));
        if previous != Some(rank) {
            starts.insert(
                id,
                SectionHeader {
                    rank,
                    count: counts.get(&rank).copied().unwrap_or(0),
                    collapsed: collapsed.contains(&rank),
                },
            );
        }
        previous = Some(rank);
    }
    let old = SECTION_STARTS.with(|s| s.replace(starts.clone()));
    let changed: HashSet<i32> = old
        .keys()
        .chain(starts.keys())
        .filter(|id| old.get(id) != starts.get(id))
        .copied()
        .collect();
    let items = view.items.borrow();
    for id in changed {
        if let Some(obj) = items.get(&id) {
            obj.notify_changed();
        }
    }
}

/// Zadrži skrol na `value` i kroz sledeći layout. ListView pri layout-u pomera prikaz tako da
/// "anchor" red ostane na mestu: kad se prazna lista popuni, ili se iznad prvog reda pojavi nov
/// torrent, prikaz ode naniže za taj red.
/// `idle` ne pomaže — izvrši se pre layout-a. Zato `value_changed` handler (iz
/// `create_torrent_list`) vraća svaku promenu dok ne prođu dva frame-a (layout je između).
fn restore_scroll(view: &TorrentListView, value: Option<f64>) {
    let (Some(adj), Some(value)) = (view.list_view.vadjustment(), value) else { return };
    let generation = view.scroll_generation.get().wrapping_add(1);
    view.scroll_generation.set(generation);
    view.pending_scroll.set(Some((value, generation)));
    if (adj.value() - value).abs() > 0.5 {
        adj.set_value(value);
    }

    // Tick callback-i rade samo dok je prozor prikazan (u tray-u čekaju) — tada se i layout čeka
    let pending = view.pending_scroll.clone();
    let frames = Cell::new(0u8);
    let adj = adj.clone();
    view.list_view.add_tick_callback(move |_, _| {
        frames.set(frames.get() + 1);
        if frames.get() < 2 {
            return gtk::glib::ControlFlow::Continue;
        }
        if pending.get().is_some_and(|(_, g)| g == generation) {
            pending.set(None);
            sync_anchor(&adj);
        }
        gtk::glib::ControlFlow::Break
    });
}

/// Uskladi ListView-ov "anchor" sa trenutnim skrolom. Dok je skrol vraćan iz `value_changed`
/// usred layout-a, ListView-ov handler je blokiran pa anchor ostaje stari red — npr. izabrani
/// torrent koji se spustio red niže. Pri sledećem layout-u (osvežavanje bez promene redosleda)
/// prikaz bi skočio za njim. Pomeranje za 1 px i nazad (van layout-a, u tick callback-u)
/// izazove ListView-ov handler, koji anchor postavi na red koji je sada na tom mestu.
fn sync_anchor(adj: &gtk::Adjustment) {
    let value = adj.value();
    let nudge = if value >= 1.0 { value - 1.0 } else { value + 1.0 };
    adj.set_value(nudge);
    adj.set_value(value);
}

/// Skroluj do reda (zaglavlje sekcije je deo reda, pa se vidi i ono)
fn scroll_to_position(view: &TorrentListView, pos: u32) {
    view.list_view.scroll_to(pos, gtk::ListScrollFlags::NONE, None);
}

/// ↑ / ↓ iz tastature (bilo gde u prozoru): pomeri selekciju i skroluj do reda
pub fn move_selection(down: bool) -> bool {
    let Some(view) = view() else { return false };
    let n = view.selection.n_items();
    if n == 0 {
        return false;
    }
    let current = view.selection.selected();
    // Redovi sklopljenih sekcija (samo zaglavlje) se preskaču
    let new = if current == gtk::INVALID_LIST_POSITION {
        if down {
            (0..n).find(|&p| !is_header_only(&view, p))
        } else {
            (0..n).rev().find(|&p| !is_header_only(&view, p))
        }
    } else if down {
        (current + 1..n).find(|&p| !is_header_only(&view, p))
    } else {
        (0..current).rev().find(|&p| !is_header_only(&view, p))
    };
    let Some(new) = new else { return true };
    view.selection.set_selected(new);
    scroll_to_position(&view, new);
    true
}

/// Shift+F10 / taster Menu: meni izabranog torrenta. Red se prvo doskroluje u prikaz, a meni
/// otvara posle layout-a.
pub fn open_selected_menu() {
    let Some(view) = view() else { return };
    let selected = view.selection.selected();
    if selected == gtk::INVALID_LIST_POSITION || is_header_only(&view, selected) {
        return;
    }
    scroll_to_position(&view, selected);
    let frames = Cell::new(0u8);
    view.list_view.add_tick_callback(move |_, _| {
        frames.set(frames.get() + 1);
        if frames.get() < 3 {
            return gtk::glib::ControlFlow::Continue;
        }
        if let Some(row) = super::row::selected_row() {
            row.open_menu();
        }
        gtk::glib::ControlFlow::Break
    });
}

/// Izaberi torrent po ID-u (npr. context meni › Show Piece Map). Sklopljena sekcija se otvori, a
/// pretraga i filter se ne diraju — tada samo kaže zašto se torrent ne vidi.
pub fn select_torrent(id: i32) {
    let Some(view) = view() else { return };
    let found = view.items.borrow().get(&id).map(|o| {
        o.with(|t: &TorrentInfo| (section_rank(t), matches_view(t, &view.search.borrow())))
    });
    let Some((rank, shown)) = found else { return };
    if !shown {
        crate::ui::window::show_app_toast(torrenter_core::sections::HIDDEN_TORRENT);
        return;
    }
    if view.collapsed.borrow().contains(&rank) {
        toggle_section(rank);
        // Skrol ide do torrenta, ne na mesto od pre otvaranja sekcije
        view.pending_scroll.set(None);
    }
    let n = view.selection.n_items();
    let position = (0..n).find(|&pos| {
        view.selection
            .item(pos)
            .and_downcast::<DataObject>()
            .is_some_and(|o| o.with(|t: &TorrentInfo| t.id) == id)
    });
    if let Some(pos) = position {
        view.selection.set_selected(pos);
        scroll_to_position(&view, pos);
    }
}
