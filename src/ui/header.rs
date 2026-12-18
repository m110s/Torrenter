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
    window: &libadwaita::ApplicationWindow,
    config: Rc<RefCell<AppConfig>>,
) -> (libadwaita::HeaderBar, gtk::SearchBar, gtk::SearchEntry) {
    // Header Bar (main area - only search, filter and sort, no add button or menu)
    let header_bar = libadwaita::HeaderBar::new();
    // Centralni naslov prazan — NavigationPage ima title samo da GTK ne upozorava
    header_bar.set_show_title(false);

    // win.sort-by / win.sort-direction — dele ih meniji oba header-a
    install_sort_actions(window, config);

    // pack_end: Sort najdesnije, pa Filter, pa Search
    header_bar.pack_end(&sort_menu_button());
    header_bar.pack_end(&filter_menu_button());

    // Search toggle button - pack third (biće najlevlje)
    let search_button = gtk::ToggleButton::builder()
        .icon_name("edit-find-symbolic")
        .tooltip_text("Search torrents")
        .build();

    header_bar.pack_end(&search_button);
    register_search_indicator(&search_button);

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

/// Creates collapsed header bar with Add, Search, Sort, and Hamburger menu
pub fn create_collapsed_header_bar(
    window: &libadwaita::ApplicationWindow,
    config: Rc<RefCell<AppConfig>>,
    search_bar: &gtk::SearchBar,
    piece_map_sv: libadwaita::OverlaySplitView,
) -> libadwaita::HeaderBar {
    let header_bar = libadwaita::HeaderBar::new();

    // Set title for collapsed mode
    let title_label = libadwaita::WindowTitle::new("Torrenter", "");
    header_bar.set_title_widget(Some(&title_label));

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

    // Hamburger menu button
    let menu_button = create_main_menu_button();

    header_bar.pack_end(&menu_button);

    // Sort i Filter (pack_end #2 i #3)
    header_bar.pack_end(&sort_menu_button());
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

    header_bar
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

/// `win.sort-by` i `win.sort-direction`: stateful akcije sa string parametrom
/// (radio stavke u meniju) → config + odmah preslaži listu
fn install_sort_actions(window: &libadwaita::ApplicationWindow, config: Rc<RefCell<AppConfig>>) {
    let (criteria, direction) = {
        let c = config.borrow();
        (c.sort_criteria.clone(), c.sort_direction.clone())
    };
    for (name, current, is_criteria) in [("sort-by", criteria, true), ("sort-direction", direction, false)] {
        let action = gtk::gio::SimpleAction::new_stateful(
            name,
            Some(gtk::glib::VariantTy::STRING),
            &current.to_variant(),
        );
        let config = config.clone();
        action.connect_change_state(move |action, value| {
            let Some(value) = value.and_then(|v| v.get::<String>()) else { return };
            action.set_state(&value.to_variant());
            {
                let mut c = config.borrow_mut();
                let field = if is_criteria { &mut c.sort_criteria } else { &mut c.sort_direction };
                if *field == value {
                    return;
                }
                *field = value.clone();
            }
            println!("🔄 Sort {} → {}", if is_criteria { "criteria" } else { "direction" }, value);
            if let Err(e) = config.borrow().save() {
                println!("❌ Failed to save config: {}", e);
            }
            // Odmah preslaži listu iz poslednjih podataka (bez čekanja na sledeći fetch)
            crate::ui::torrent_list::apply_view_change();
        });
        window.add_action(&action);
    }
}

/// Dugme ↑↓ ▾ sa menijem: kriterijum (jedan izbor), pa smer
fn sort_menu_button() -> gtk::MenuButton {
    let radio_section = |action: &str, items: &[(&str, &str)]| {
        let section = gtk::gio::Menu::new();
        for (name, label) in items {
            let item = gtk::gio::MenuItem::new(Some(label), None);
            item.set_action_and_target_value(Some(action), Some(&name.to_variant()));
            section.append_item(&item);
        }
        section
    };
    let menu = gtk::gio::Menu::new();
    menu.append_section(None, &radio_section("win.sort-by", &SORT_CRITERIA));
    menu.append_section(
        None,
        &radio_section("win.sort-direction", &[("asc", "Ascending"), ("desc", "Descending")]),
    );

    gtk::MenuButton::builder()
        .icon_name("torrenter-sort-symbolic")
        .always_show_arrow(true)
        .menu_model(&menu)
        .tooltip_text("Sort torrents")
        .build()
}

/// Dugme sa menijem filtera: polja za štikliranje (više statusa odjednom) koja
/// ostaju otvorena dok se ne klikne van menija, i „Show All“ na dnu.
/// Stanje je u FILTER_STATE, pa oba header-a prikazuju isto (čita se pri otvaranju).
fn filter_menu_button() -> gtk::MenuButton {
    let popover = gtk::Popover::new();
    popover.add_css_class("filter-popover");
    popover.set_has_arrow(false);

    let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let checks: Vec<(gtk::CheckButton, u8)> = FILTER_STATUSES
        .iter()
        .map(|(label, code)| {
            let check = gtk::CheckButton::with_label(label);
            content.append(&check);
            (check, *code)
        })
        .collect();
    content.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    let show_all = gtk::Button::builder().label("Show All").build();
    show_all.add_css_class("flat");
    if let Some(label) = show_all.child().and_downcast::<gtk::Label>() {
        label.set_xalign(0.0);
    }
    content.append(&show_all);
    popover.set_child(Some(&content));

    let updating = Rc::new(std::cell::Cell::new(false));
    let apply = {
        let checks = checks.clone();
        let show_all = show_all.clone();
        move || {
            let new_filter: std::collections::HashSet<u8> =
                checks.iter().filter(|(c, _)| c.is_active()).map(|(_, code)| *code).collect();
            show_all.set_sensitive(!new_filter.is_empty());
            // Ikona filtera u accent boji dok je filter aktivan
            set_filter_indicator_active(!new_filter.is_empty());
            crate::ui::torrent_list::set_filter_state(new_filter);
            // Odmah preslaži listu iz poslednjih podataka (bez čekanja na sledeći fetch)
            crate::ui::torrent_list::apply_view_change();
        }
    };
    let apply = Rc::new(apply);

    // Pri otvaranju: stanje iz FILTER_STATE (drugi header ga je možda promenio)
    popover.connect_show({
        let checks = checks.clone();
        let show_all = show_all.clone();
        let updating = updating.clone();
        move |_| {
            let current = crate::ui::torrent_list::types::FILTER_STATE
                .lock()
                .map(|f| f.clone())
                .unwrap_or_default();
            updating.set(true);
            for (check, code) in &checks {
                check.set_active(current.contains(code));
            }
            updating.set(false);
            show_all.set_sensitive(!current.is_empty());
        }
    });
    for (check, _) in &checks {
        let updating = updating.clone();
        let apply = apply.clone();
        check.connect_toggled(move |_| {
            if !updating.get() {
                apply();
            }
        });
    }
    show_all.connect_clicked({
        let checks = checks.clone();
        let popover = popover.clone();
        move |_| {
            updating.set(true);
            for (check, _) in &checks {
                check.set_active(false);
            }
            updating.set(false);
            apply();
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
