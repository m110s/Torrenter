//! Glavna lista torrenta kao GtkListView.
//!
//! Model: `ListStore` (jedna `DataObject<TorrentInfo>` stavka po torrentu, ista stavka živi
//! dok torrent postoji) → `FilterListModel` (pretraga + status filter) → `SortListModel`
//! (section sorter = sekcija, sorter = izabrani kriterijum) → `SingleSelection` → `ListView`
//! sa zaglavljima sekcija (header factory).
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
use super::sections::{compare_torrents, section_rank, section_title};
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
    /// Skrol koji treba zadržati kroz sledeći layout (vrednost, generacija) — vidi `restore_scroll`
    pending_scroll: Rc<Cell<Option<(f64, u64)>>>,
    scroll_generation: Cell<u64>,
}

thread_local! {
    static VIEW: RefCell<Option<Rc<TorrentListView>>> = const { RefCell::new(None) };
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

    let search_for_filter = search.clone();
    let filter = gtk::CustomFilter::new(move |obj| {
        let Some(obj) = obj.downcast_ref::<DataObject>() else { return false };
        let query = search_for_filter.borrow();
        obj.with(|t: &TorrentInfo| {
            (query.is_empty() || t.name.to_lowercase().contains(query.as_str()))
                && torrent_matches_filter_with_labels(t.status, &t.labels)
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
    list_view.set_header_factory(Some(&header_factory()));
    list_view.add_css_class("background");
    list_view.add_css_class("torrent-list");

    // Dupli klik (i Enter dok je fokus u listi) → Properties
    list_view.connect_activate(|list_view, position| {
        let Some(id) = torrent_id_at(list_view, position) else { return };
        if let Some(window) = list_view.root().and_downcast::<libadwaita::ApplicationWindow>() {
            crate::ui::dialogs::torrent_properties::open_torrent_properties(&window, id);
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
        item.set_child(Some(&row.group));

        let row_for_selected = row.clone();
        item.connect_selected_notify(move |item| row_for_selected.set_selected(item.is_selected()));

        let item_weak = item.downgrade();
        bind_list_item(item, move |obj| {
            obj.with(|t: &TorrentInfo| row.update(t));
            if let Some(item) = item_weak.upgrade() {
                row.set_selected(item.is_selected());
            }
        });
    });
    factory
}

/// Zaglavlje sekcije ("Downloading", "Seeding"…) — isti label kao ranije
fn header_factory() -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(|_, header| {
        let Some(header) = header.downcast_ref::<gtk::ListHeader>() else { return };
        let label = gtk::Label::builder()
            .halign(gtk::Align::Start)
            .margin_start(16)
            .margin_end(12)
            .margin_top(8)
            .margin_bottom(4)
            .build();
        label.add_css_class("section-header-text");
        header.set_child(Some(&label));
    });
    factory.connect_bind(|_, header| {
        let Some(header) = header.downcast_ref::<gtk::ListHeader>() else { return };
        let Some(label) = header.child().and_downcast::<gtk::Label>() else { return };
        let rank = header
            .item()
            .and_downcast::<DataObject>()
            .map(|o| o.with(section_rank))
            .unwrap_or(u8::MAX);
        label.set_label(section_title(rank));
    });
    factory
}

/// Nova lista sa servera: zameni podatke postojećih stavki, dodaj nove, ukloni nestale,
/// pa ponovo primeni filter i sortiranje (status / napredak su se možda promenili).
pub fn update_torrents(torrents: &[TorrentInfo]) {
    let Some(view) = view() else { return };

    // Skrol ostaje na istom mestu kad se redosled promeni (ListView inače prati "anchor" red —
    // npr. izabrani torrent koji pređe u drugu sekciju odvuče prikaz za sobom)
    let saved_scroll = view.list_view.vadjustment().map(|adj| adj.value());
    let order_before = visible_order(&view);

    let current_ids: HashSet<i32> = torrents.iter().map(|t| t.id).collect();
    let mut section_moved = Vec::new();
    let mut added = Vec::new();
    {
        let mut items = view.items.borrow_mut();

        // Nestali torrenti (obrisani)
        let removed: Vec<i32> = items.keys().filter(|id| !current_ids.contains(id)).copied().collect();
        if !removed.is_empty() {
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
                Some(obj) => {
                    if obj.with(section_rank) != section_rank(torrent) {
                        section_moved.push(obj.clone());
                    }
                    obj.set(torrent.clone());
                }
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

    // Torrent koji je prešao u drugu sekciju: "zameni" stavku samom sobom — ListView tako
    // ponovo proveri granice sekcija oko nje (zaglavlja), a selekcija ostaje na njoj
    for obj in &section_moved {
        if let Some(pos) = view.store.find(obj) {
            view.store.splice(pos, 1, std::slice::from_ref(obj));
        }
    }

    view.filter.changed(gtk::FilterChange::Different);
    view.sorter.changed(gtk::SorterChange::Different);

    if visible_order(&view) != order_before {
        restore_scroll(&view, saved_scroll);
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
    view.filter.changed(gtk::FilterChange::Different);
    view.section_sorter.changed(gtk::SorterChange::Different);
    view.sorter.changed(gtk::SorterChange::Different);

    restore_scroll(&view, saved_scroll);
}

/// Zadrži skrol na `value` i kroz sledeći layout. ListView pri layout-u pomera prikaz tako da
/// "anchor" red ostane na mestu: kad se prazna lista popuni, ili se iznad prvog reda pojavi nov
/// torrent / sekcija, prikaz ode naniže i zaglavlje prve sekcije ("Downloading") ostane skriveno.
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
    view.list_view.add_tick_callback(move |_, _| {
        frames.set(frames.get() + 1);
        if frames.get() < 2 {
            return gtk::glib::ControlFlow::Continue;
        }
        if pending.get().is_some_and(|(_, g)| g == generation) {
            pending.set(None);
        }
        gtk::glib::ControlFlow::Break
    });
}

/// Skroluj do reda; za prvi red skroz na vrh — `scroll_to` poravna sam red, pa bi zaglavlje
/// prve sekcije ostalo skriveno
fn scroll_to_position(view: &TorrentListView, pos: u32) {
    view.list_view.scroll_to(pos, gtk::ListScrollFlags::NONE, None);
    if pos == 0 {
        restore_scroll(view, Some(0.0));
    }
}

/// ↑ / ↓ iz tastature (bilo gde u prozoru): pomeri selekciju i skroluj do reda
pub fn move_selection(down: bool) -> bool {
    let Some(view) = view() else { return false };
    let n = view.selection.n_items();
    if n == 0 {
        return false;
    }
    let current = view.selection.selected();
    let new = if current == gtk::INVALID_LIST_POSITION {
        if down { 0 } else { n - 1 }
    } else if down {
        (current + 1).min(n - 1)
    } else {
        current.saturating_sub(1)
    };
    view.selection.set_selected(new);
    scroll_to_position(&view, new);
    true
}

/// Izaberi torrent po ID-u (npr. context meni › Show Piece Map)
pub fn select_torrent(id: i32) {
    let Some(view) = view() else { return };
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
