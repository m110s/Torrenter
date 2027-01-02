// header.rs - Main area header bar (search, filter and sort)

use gtk::prelude::*;
use libadwaita::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

use crate::config::AppConfig;
use crate::ui::dialogs::add_torrent::show_add_dialog;
use crate::ui::sidebar::create_main_menu_button;

// Indikator dugmad (filter/search) — registruju se iz oba header-a (normalni i
// collapsed), a stiluju zajedno kada je filter aktivan / search polje popunjeno.
thread_local! {
    static FILTER_INDICATOR_BTNS: RefCell<Vec<gtk::MenuButton>> = const { RefCell::new(Vec::new()) };
    static SEARCH_INDICATOR_BTNS: RefCell<Vec<gtk::ToggleButton>> = const { RefCell::new(Vec::new()) };
}

fn register_filter_indicator(btn: &gtk::MenuButton) {
    FILTER_INDICATOR_BTNS.with(|v| v.borrow_mut().push(btn.clone()));
}

fn register_search_indicator(btn: &gtk::ToggleButton) {
    SEARCH_INDICATOR_BTNS.with(|v| v.borrow_mut().push(btn.clone()));
}

fn set_filter_indicator_active(active: bool) {
    FILTER_INDICATOR_BTNS.with(|v| {
        for b in v.borrow().iter() {
            if active {
                b.add_css_class("header-indicator-active");
            } else {
                b.remove_css_class("header-indicator-active");
            }
        }
    });
}

fn set_search_indicator_active(active: bool) {
    SEARCH_INDICATOR_BTNS.with(|v| {
        for b in v.borrow().iter() {
            if active {
                b.add_css_class("header-indicator-active");
            } else {
                b.remove_css_class("header-indicator-active");
            }
        }
    });
}

pub fn create_header_bar(
    _window: &libadwaita::ApplicationWindow,
    config: Rc<RefCell<AppConfig>>,
) -> (libadwaita::HeaderBar, gtk::SearchBar, gtk::SearchEntry) {
    // Header Bar (main area - only search, filter and sort, no add button or menu)
    let header_bar = libadwaita::HeaderBar::new();
    // Centralni naslov prazan — NavigationPage ima title samo da GTK ne upozorava
    header_bar.set_show_title(false);

    // Izgled bočne trake (Classic ↔ Tabs)
    // 12 + 6 (padding zaglavlja): leva ivica u ravni sa kornjačom u statusnoj traci
    let layout_button = crate::ui::sidebar_layout::switch_button();
    layout_button.set_margin_start(12);
    header_bar.pack_start(&layout_button);
    header_bar.pack_start(&crate::ui::site_panel::globe_button());

    // pack_end: Sort najdesnije, pa Filter, pa Search
    header_bar.pack_end(&sort_menu_button(config));
    header_bar.pack_end(&filter_menu_button());

    // Search toggle button - pack third (biće najlevlje)
    let search_button = gtk::ToggleButton::builder()
        .icon_name("edit-find-symbolic")
        .tooltip_text("Search torrents")
        .build();

    header_bar.pack_end(&search_button);
    register_search_indicator(&search_button);
    header_bar.pack_end(&crate::ui::fixes::fix_button());

    // Create search bar - sadrži SAMO search entry
    let search_bar = gtk::SearchBar::new();
    let search_entry = gtk::SearchEntry::builder()
        .placeholder_text("Search torrents...")
        .width_request(400)
        .halign(gtk::Align::Center)
        .margin_top(4)
        .build();

    search_bar.set_child(Some(&search_entry));
    search_bar.connect_entry(&search_entry);

    // Boldiraj search ikonu dok ima teksta u polju
    search_entry.connect_search_changed(|entry| {
        set_search_indicator_active(!entry.text().is_empty());
        crate::ui::torrent_list::apply_view_change();
    });

    // Connect search button to search bar
    search_bar
        .bind_property("search-mode-enabled", &search_button, "active")
        .flags(gtk::glib::BindingFlags::BIDIRECTIONAL | gtk::glib::BindingFlags::SYNC_CREATE)
        .build();

    // Sakrij tooltip dok je search bar otvoren
    search_bar.connect_notify_local(Some("search-mode-enabled"), {
        let search_button = search_button.clone();
        move |search_bar, _| {
            search_button.set_has_tooltip(!search_bar.is_search_mode());
        }
    });

    (header_bar, search_bar, search_entry)
}

/// Dugme koje prikazuje / skriva sklopljenu bočnu traku prati split view
pub fn bind_sidebar_button(button: &gtk::ToggleButton, split_view: &libadwaita::OverlaySplitView) {
    split_view
        .bind_property("show-sidebar", button, "active")
        .flags(gtk::glib::BindingFlags::BIDIRECTIONAL | gtk::glib::BindingFlags::SYNC_CREATE)
        .build();
}

/// Creates collapsed header bar with Sidebar, Add, Search, Sort, and Hamburger menu.
/// Returns (header bar, sidebar button) — the button is bound once the split view exists
/// (`bind_sidebar_button`).
pub fn create_collapsed_header_bar(
    window: &libadwaita::ApplicationWindow,
    config: Rc<RefCell<AppConfig>>,
    search_bar: &gtk::SearchBar,
    piece_map_sv: libadwaita::OverlaySplitView,
) -> (libadwaita::HeaderBar, gtk::ToggleButton) {
    let header_bar = libadwaita::HeaderBar::new();

    // Set title for collapsed mode
    let title_label = libadwaita::WindowTitle::new("Torrenter", "");
    header_bar.set_title_widget(Some(&title_label));

    let sidebar_button = gtk::ToggleButton::builder()
        .icon_name("sidebar-show-symbolic")
        .tooltip_text("Show sidebar")
        .build();
    header_bar.pack_start(&sidebar_button);

    // Add button (levo)
    let add_button = gtk::Button::builder()
        .icon_name("list-add-symbolic")
        .tooltip_text("Add torrent")
        .build();

    add_button.connect_clicked({
        let window = window.clone();
        let config = config.clone();
        let add_button = add_button.clone();
        move |_| {
            add_button.set_has_tooltip(false);
            let dialog = show_add_dialog(&window, config.clone());
            dialog.connect_closed({
                let add_button = add_button.clone();
                move |_| {
                    add_button.set_has_tooltip(true);
                }
            });
        }
    });

    header_bar.pack_start(&add_button);

    // Piece map toggle button (lijevo, pored Add)
    let piece_map_btn = gtk::ToggleButton::builder()
        .icon_name("view-grid-symbolic")
        .tooltip_text("Show piece map")
        .build();

    piece_map_sv.bind_property("show-sidebar", &piece_map_btn, "active")
        .flags(gtk::glib::BindingFlags::BIDIRECTIONAL | gtk::glib::BindingFlags::SYNC_CREATE)
        .build();

    piece_map_sv.connect_notify_local(Some("show-sidebar"), {
        let piece_map_btn = piece_map_btn.clone();
        move |sv, _| {
            piece_map_btn.set_has_tooltip(!sv.shows_sidebar());
        }
    });

    header_bar.pack_start(&piece_map_btn);
    header_bar.pack_start(&crate::ui::sidebar_layout::switch_button());
    header_bar.pack_start(&crate::ui::site_panel::globe_button());

    // Hamburger menu button
    let menu_button = create_main_menu_button();

    header_bar.pack_end(&menu_button);

    // Sort i Filter (pack_end #2 i #3)
    header_bar.pack_end(&sort_menu_button(config.clone()));
    header_bar.pack_end(&filter_menu_button());

    // Search toggle button (pack_end #4 - najlevlje)
    let search_button = gtk::ToggleButton::builder()
        .icon_name("edit-find-symbolic")
        .tooltip_text("Search torrents")
        .build();

    // Connect search button to existing search bar
    search_bar
        .bind_property("search-mode-enabled", &search_button, "active")
        .flags(gtk::glib::BindingFlags::BIDIRECTIONAL | gtk::glib::BindingFlags::SYNC_CREATE)
        .build();

    // Sakrij tooltip dok je search bar otvoren
    search_bar.connect_notify_local(Some("search-mode-enabled"), {
        let search_button = search_button.clone();
        move |search_bar, _| {
            search_button.set_has_tooltip(!search_bar.is_search_mode());
        }
    });

    header_bar.pack_end(&search_button);
    register_search_indicator(&search_button);
    header_bar.pack_end(&crate::ui::fixes::fix_button());

    (header_bar, sidebar_button)
}

/// Kriterijumi sortiranja: ime u config-u (`sort_criteria`) i natpis u meniju
const SORT_CRITERIA: [(&str, &str); 6] = [
    ("name", "Name"),
    ("progress", "Progress"),
    ("added_date", "Added Date"),
    ("finished_date", "Finished Date"),
    ("size", "Size"),
    ("upload_ratio", "Upload Ratio"),
];

/// Statusi u filteru (više izbora; nijedan = svi). Queued obuhvata i 5 i Pending.
const FILTER_STATUSES: [(&str, u8); 4] = [("Downloading", 4), ("Queued", 3), ("Seeding", 6), ("Stopped", 0)];

/// Red menija sa kvačicom bez okvira levo (kao meni u Windows 11 Explorer-u);
/// kad nije izabran, kvačica je providna da se natpisi poravnaju
struct CheckRow {
    button: gtk::Button,
    check: gtk::Image,
}

impl CheckRow {
    fn new(label: &str) -> Self {
        let check = gtk::Image::from_icon_name("object-select-symbolic");
        let text = gtk::Label::builder().label(label).xalign(0.0).hexpand(true).build();
        let content = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        content.append(&check);
        content.append(&text);
        let button = gtk::Button::builder().child(&content).build();
        button.add_css_class("flat");
        button.add_css_class("check-row");
        Self { button, check }
    }

    fn set_checked(&self, on: bool) {
        self.check.set_opacity(if on { 1.0 } else { 0.0 });
    }
}

/// Popover koji izgleda kao meni: redovi sa kvačicom (klasa .check-menu), sa
/// strelicom prema dugmetu (kao ostali GTK meniji)
fn check_menu_popover() -> (gtk::Popover, gtk::Box) {
    let popover = gtk::Popover::new();
    popover.add_css_class("check-menu");
    popover.set_has_arrow(true);
    let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
    popover.set_child(Some(&content));
    (popover, content)
}

/// Dugme ↑↓ sa menijem: kriterijum (jedan izbor), pa smer; kvačica na izabranom.
/// Izbor se upisuje u config i lista se odmah preslaže; meni se zatvara.
/// Stanje se čita iz config-a pri otvaranju (oba header-a imaju svoje dugme).
fn sort_menu_button(config: Rc<RefCell<AppConfig>>) -> gtk::MenuButton {
    let (popover, content) = check_menu_popover();
    let directions = [("asc", "Ascending"), ("desc", "Descending")];
    let criteria_rows: Vec<(CheckRow, &'static str)> =
        SORT_CRITERIA.iter().map(|(name, label)| (CheckRow::new(label), *name)).collect();
    let direction_rows: Vec<(CheckRow, &'static str)> =
        directions.iter().map(|(name, label)| (CheckRow::new(label), *name)).collect();
    for (row, _) in &criteria_rows {
        content.append(&row.button);
    }
    content.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    for (row, _) in &direction_rows {
        content.append(&row.button);
    }

    let criteria_rows = Rc::new(criteria_rows);
    let direction_rows = Rc::new(direction_rows);
    let sync = {
        let config = config.clone();
        let criteria_rows = criteria_rows.clone();
        let direction_rows = direction_rows.clone();
        move || {
            let c = config.borrow();
            for (row, name) in criteria_rows.iter() {
                row.set_checked(c.sort_criteria == *name);
            }
            for (row, name) in direction_rows.iter() {
                row.set_checked(c.sort_direction == *name);
            }
        }
    };
    sync();
    let sync = Rc::new(sync);
    popover.connect_show({
        let sync = sync.clone();
        move |_| sync()
    });

    for (rows, is_criteria) in [(criteria_rows.clone(), true), (direction_rows.clone(), false)] {
        for (row, name) in rows.iter() {
            let config = config.clone();
            let popover = popover.clone();
            let name = *name;
            row.button.connect_clicked(move |_| {
                popover.popdown();
                {
                    let mut c = config.borrow_mut();
                    let field = if is_criteria { &mut c.sort_criteria } else { &mut c.sort_direction };
                    if *field == name {
                        return;
                    }
                    *field = name.to_string();
                }
                println!("🔄 Sort {} → {}", if is_criteria { "criteria" } else { "direction" }, name);
                if let Err(e) = config.borrow().save() {
                    println!("❌ Failed to save config: {}", e);
                }
                // Odmah preslaži listu iz poslednjih podataka (bez čekanja na sledeći fetch)
                crate::ui::torrent_list::apply_view_change();
            });
        }
    }

    gtk::MenuButton::builder()
        .icon_name("torrenter-sort-symbolic")
        .popover(&popover)
        .tooltip_text("Sort torrents")
        .build()
}

/// Dugme sa menijem filtera: kvačica po statusu (više statusa odjednom); meni
/// ostaje otvoren dok se ne klikne van njega. „Show All“ ima kvačicu kad nijedan
/// status nije izabran; klik na njega skida sve kvačice i zatvara meni.
/// Stanje je u FILTER_STATE, pa oba header-a prikazuju isto (čita se pri otvaranju).
fn filter_menu_button() -> gtk::MenuButton {
    let (popover, content) = check_menu_popover();
    let rows: Vec<(CheckRow, u8)> = FILTER_STATUSES
        .iter()
        .map(|(label, code)| {
            let row = CheckRow::new(label);
            content.append(&row.button);
            (row, *code)
        })
        .collect();
    content.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    // „Show All“ ima kvačicu kad nijedan status nije izabran (podrazumevano)
    let show_all = CheckRow::new("Show All");
    content.append(&show_all.button);
    let rows = Rc::new(rows);

    // Kvačice i „Show All“ iz FILTER_STATE
    let show_all = Rc::new(show_all);
    let sync = {
        let rows = rows.clone();
        let show_all = show_all.clone();
        move || {
            let current = crate::ui::torrent_list::types::FILTER_STATE
                .lock()
                .map(|f| f.clone())
                .unwrap_or_default();
            for (row, code) in rows.iter() {
                row.set_checked(current.contains(code));
            }
            show_all.set_checked(current.is_empty());
            current
        }
    };
    let sync = Rc::new(sync);
    popover.connect_show({
        let sync = sync.clone();
        move |_| {
            sync();
        }
    });

    let apply = |new_filter: std::collections::HashSet<u8>| {
        // Ikona filtera u accent boji dok je filter aktivan
        set_filter_indicator_active(!new_filter.is_empty());
        crate::ui::torrent_list::set_filter_state(new_filter);
        // Odmah preslaži listu iz poslednjih podataka (bez čekanja na sledeći fetch)
        crate::ui::torrent_list::apply_view_change();
    };

    for (row, code) in rows.iter() {
        let sync = sync.clone();
        let code = *code;
        row.button.connect_clicked(move |_| {
            let mut filter = sync();
            if !filter.remove(&code) {
                filter.insert(code);
            }
            apply(filter);
            sync();
        });
    }
    show_all.button.connect_clicked({
        let popover = popover.clone();
        move |_| {
            apply(std::collections::HashSet::new());
            sync();
            popover.popdown();
        }
    });

    let button = gtk::MenuButton::builder()
        .icon_name("torrenter-filter-symbolic")
        .popover(&popover)
        .tooltip_text("Filter torrents")
        .build();
    register_filter_indicator(&button);
    button
}
