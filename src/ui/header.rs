// header.rs - Main area header bar (search and sort only)

use gtk::prelude::*;
use libadwaita::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

use crate::config::AppConfig;
use crate::ui::dialogs::add_torrent::show_add_dialog;
use crate::ui::sidebar::show_shortcuts_window;

// Indikator dugmad (filter/search) — registruju se iz oba header-a (normalni i
// collapsed), a stiluju zajedno kada je filter aktivan / search polje popunjeno.
thread_local! {
    static FILTER_INDICATOR_BTNS: RefCell<Vec<gtk::ToggleButton>> = const { RefCell::new(Vec::new()) };
    static SEARCH_INDICATOR_BTNS: RefCell<Vec<gtk::ToggleButton>> = const { RefCell::new(Vec::new()) };
}

fn register_filter_indicator(btn: &gtk::ToggleButton) {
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
) -> (
    libadwaita::HeaderBar,
    gtk::SearchBar,
    gtk::SearchEntry,
    gtk::Revealer,
    gtk::Revealer,
    gtk::Box,
) {
    // Header Bar (main area - only search, filter and sort, no add button or menu)
    let header_bar = libadwaita::HeaderBar::new();
    // Centralni naslov prazan — NavigationPage ima title samo da GTK ne upozorava
    header_bar.set_show_title(false);

    // Sort toggle button - pack first (biće najdesnije od pack_end widgeta)
    let sort_button = gtk::ToggleButton::builder()
        .icon_name("view-list-symbolic")
        .tooltip_text("Sort torrents")
        .build();

    header_bar.pack_end(&sort_button);

    // Filter toggle button - pack second (biće između Search i Sort)
    let filter_button = gtk::ToggleButton::builder()
        .icon_name("torrenter-filter-symbolic")
        .tooltip_text("Filter torrents")
        .build();

    header_bar.pack_end(&filter_button);
    register_filter_indicator(&filter_button);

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

    // Create sort revealer with container
    let sort_revealer = gtk::Revealer::builder()
        .transition_type(gtk::RevealerTransitionType::SlideDown)
        .transition_duration(300)
        .build();

    let sort_container = gtk::Box::new(gtk::Orientation::Vertical, 0);
    sort_container.add_css_class("sort-panel");
    sort_container.set_margin_start(36);
    sort_container.set_margin_end(36);
    sort_container.set_margin_top(8);
    sort_container.set_margin_bottom(8);

    let sort_content = create_sort_content(config.clone());
    sort_container.append(&sort_content);
    sort_revealer.set_child(Some(&sort_container));

    // Connect sort button to revealer
    sort_button.connect_toggled({
        let sort_revealer = sort_revealer.clone();
        move |button| {
            sort_revealer.set_reveal_child(button.is_active());
        }
    });

    // Sakrij tooltip dok je sort panel otvoren
    sort_revealer.connect_notify_local(Some("reveal-child"), {
        let sort_button = sort_button.clone();
        move |revealer, _| {
            sort_button.set_has_tooltip(!revealer.reveals_child());
        }
    });

    // Create filter revealer with container (isti dizajn kao sort)
    let filter_revealer = gtk::Revealer::builder()
        .transition_type(gtk::RevealerTransitionType::SlideDown)
        .transition_duration(300)
        .build();

    let filter_container = gtk::Box::new(gtk::Orientation::Vertical, 0);
    filter_container.add_css_class("sort-panel");
    filter_container.set_margin_start(36);
    filter_container.set_margin_end(36);
    filter_container.set_margin_top(8);
    filter_container.set_margin_bottom(8);

    let filter_content = create_filter_content();
    filter_container.append(&filter_content);
    filter_revealer.set_child(Some(&filter_container));

    // Connect filter button to revealer
    filter_button.connect_toggled({
        let filter_revealer = filter_revealer.clone();
        move |button| {
            filter_revealer.set_reveal_child(button.is_active());
        }
    });

    // Sakrij tooltip dok je filter panel otvoren
    filter_revealer.connect_notify_local(Some("reveal-child"), {
        let filter_button = filter_button.clone();
        move |revealer, _| {
            filter_button.set_has_tooltip(!revealer.reveals_child());
        }
    });

    (
        header_bar,
        search_bar,
        search_entry,
        sort_revealer,
        filter_revealer,
        sort_content,
    )
}

/// Creates collapsed header bar with Add, Search, Sort, and Hamburger menu
pub fn create_collapsed_header_bar(
    window: &libadwaita::ApplicationWindow,
    config: Rc<RefCell<AppConfig>>,
    search_bar: &gtk::SearchBar,
    sort_revealer: &gtk::Revealer,
    filter_revealer: &gtk::Revealer,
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
    let menu_button = gtk::MenuButton::builder()
        .icon_name("open-menu-symbolic")
        .tooltip_text("Main menu")
        .build();

    // Create custom popover for better styling
    let popover = gtk::Popover::new();
    let popover_box = gtk::Box::new(gtk::Orientation::Vertical, 4);
    popover_box.set_margin_top(8);
    popover_box.set_margin_bottom(8);
    popover_box.set_margin_start(4);
    popover_box.set_margin_end(4);

    // Menu items - hexpand za uniformnu širinu hover-a
    let reconnect_btn = gtk::Button::builder()
        .label("Reconnect")
        .css_classes(["flat"])
        .hexpand(true)
        .build();
    reconnect_btn.child().unwrap().set_halign(gtk::Align::Start);
    reconnect_btn.connect_clicked({
        let popover = popover.clone();
        move |_| {
            popover.popdown();
            if let Some(app) = gtk::gio::Application::default() {
                app.activate_action("reconnect", None);
            }
        }
    });

    let preferences_btn = gtk::Button::builder()
        .label("Preferences")
        .css_classes(["flat"])
        .hexpand(true)
        .build();
    preferences_btn.child().unwrap().set_halign(gtk::Align::Start);
    preferences_btn.connect_clicked({
        let popover = popover.clone();
        move |_| {
            popover.popdown();
            if let Some(app) = gtk::gio::Application::default() {
                app.activate_action("settings", None);
            }
        }
    });

    let about_btn = gtk::Button::builder()
        .label("About Torrenter")
        .css_classes(["flat"])
        .hexpand(true)
        .build();
    about_btn.child().unwrap().set_halign(gtk::Align::Start);
    about_btn.connect_clicked({
        let popover = popover.clone();
        move |_| {
            popover.popdown();
            if let Some(app) = gtk::gio::Application::default() {
                app.activate_action("about", None);
            }
        }
    });

    popover_box.append(&reconnect_btn);

    // Separator ispod Reconnect
    let sep1 = gtk::Separator::new(gtk::Orientation::Horizontal);
    sep1.set_margin_top(4);
    sep1.set_margin_bottom(4);
    popover_box.append(&sep1);

    // Shortcuts dugme
    let shortcuts_btn = gtk::Button::builder()
        .label("Shortcuts")
        .css_classes(["flat"])
        .hexpand(true)
        .build();
    shortcuts_btn.child().unwrap().set_halign(gtk::Align::Start);
    shortcuts_btn.connect_clicked({
        let popover = popover.clone();
        let window = window.clone();
        move |_| {
            popover.popdown();
            show_shortcuts_window(&window);
        }
    });
    popover_box.append(&shortcuts_btn);

    // Separator ispod Shortcuts
    let sep2 = gtk::Separator::new(gtk::Orientation::Horizontal);
    sep2.set_margin_top(4);
    sep2.set_margin_bottom(4);
    popover_box.append(&sep2);

    popover_box.append(&preferences_btn);
    popover_box.append(&about_btn);

    let sep3 = gtk::Separator::new(gtk::Orientation::Horizontal);
    sep3.set_margin_top(4);
    sep3.set_margin_bottom(4);
    popover_box.append(&sep3);

    let quit_btn = gtk::Button::builder()
        .label("Quit")
        .css_classes(["flat"])
        .hexpand(true)
        .build();
    quit_btn.child().unwrap().set_halign(gtk::Align::Start);
    quit_btn.connect_clicked({
        let popover = popover.clone();
        move |_| {
            popover.popdown();
            if let Some(app) = gtk::gio::Application::default() {
                app.activate_action("quit", None);
            }
        }
    });
    popover_box.append(&quit_btn);

    popover.set_child(Some(&popover_box));
    menu_button.set_popover(Some(&popover));

    // Sakrij tooltip dok je popover otvoren
    popover.connect_notify_local(Some("visible"), {
        let menu_button = menu_button.clone();
        move |popover, _| {
            if popover.is_visible() {
                menu_button.set_has_tooltip(false);
            } else {
                menu_button.set_has_tooltip(true);
            }
        }
    });

    header_bar.pack_end(&menu_button);

    // Sort toggle button (pack_end #2 - srednje)
    let sort_button = gtk::ToggleButton::builder()
        .icon_name("view-list-symbolic")
        .tooltip_text("Sort torrents")
        .build();

    // Connect sort button to existing revealer
    sort_button.connect_toggled({
        let sort_revealer = sort_revealer.clone();
        move |button| {
            sort_revealer.set_reveal_child(button.is_active());
        }
    });

    // Sakrij tooltip dok je sort panel otvoren
    sort_revealer.connect_notify_local(Some("reveal-child"), {
        let sort_button = sort_button.clone();
        move |revealer, _| {
            sort_button.set_has_tooltip(!revealer.reveals_child());
        }
    });

    header_bar.pack_end(&sort_button);

    // Filter toggle button (pack_end #3 - između Search i Sort)
    let filter_button = gtk::ToggleButton::builder()
        .icon_name("torrenter-filter-symbolic")
        .tooltip_text("Filter torrents")
        .build();

    // Connect filter button to existing revealer
    filter_button.connect_toggled({
        let filter_revealer = filter_revealer.clone();
        move |button| {
            filter_revealer.set_reveal_child(button.is_active());
        }
    });

    // Sakrij tooltip dok je filter panel otvoren
    filter_revealer.connect_notify_local(Some("reveal-child"), {
        let filter_button = filter_button.clone();
        move |revealer, _| {
            filter_button.set_has_tooltip(!revealer.reveals_child());
        }
    });

    header_bar.pack_end(&filter_button);
    register_filter_indicator(&filter_button);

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

// POTPUNO PREPRAVLJENA funkcija za kreiranje sort content-a sa novim opcijama
fn create_sort_content(config: Rc<RefCell<AppConfig>>) -> gtk::Box {
    let main_box = gtk::Box::new(gtk::Orientation::Vertical, 12);
    main_box.set_margin_top(12);
    main_box.set_margin_bottom(12);
    main_box.set_margin_start(24);
    main_box.set_margin_end(24);

    let title_label = gtk::Label::builder()
        .label("<b>Sort Options</b>")
        .use_markup(true)
        .halign(gtk::Align::Start)
        .build();
    title_label.add_css_class("heading");
    main_box.append(&title_label);

    // AdwToggleGroup: jedan izbor, bez ručnog prebacivanja CSS klasa.
    // Kratki nazivi (smer je posebna grupa); can_shrink → labele se skraćuju u uskom prozoru.
    let make_group = |toggles: &[(&str, &str, &str)], active: &str| {
        let group = libadwaita::ToggleGroup::builder()
            .homogeneous(true)
            .can_shrink(true)
            .hexpand(true)
            .margin_top(4)
            .build();
        for (name, label, tooltip) in toggles {
            group.add(
                libadwaita::Toggle::builder()
                    .name(*name)
                    .label(*label)
                    .tooltip(*tooltip)
                    .build(),
            );
        }
        if group.toggle_by_name(active).is_some() {
            group.set_active_name(Some(active));
        } else {
            group.set_active(u32::MAX); // izbor je u drugom redu
        }
        group
    };

    let (current_criteria, current_direction) = {
        let c = config.borrow();
        (c.sort_criteria.clone(), c.sort_direction.clone())
    };

    // Sort By: tri reda po 2 (kao stari 3x2 raspored, iste širine kao Direction).
    // Redovi se međusobno isključuju — izbor u jednom poništava ostale
    // (set_active van opsega = nijedan aktivan).
    let criteria_rows = [
        make_group(
            &[
                ("name", "Name", "Sort by torrent name"),
                ("progress", "Progress", "Sort by download progress (completed: by finished date)"),
            ],
            &current_criteria,
        ),
        make_group(
            &[
                ("added_date", "Added Date", "Sort by date added"),
                ("finished_date", "Finished Date", "Sort by date finished"),
            ],
            &current_criteria,
        ),
        make_group(
            &[
                ("size", "Size", "Sort by size (wanted files only)"),
                ("upload_ratio", "Upload Ratio", "Sort by upload ratio"),
            ],
            &current_criteria,
        ),
    ];
    let direction_group = make_group(
        &[
            ("asc", "↑ Ascending", "A → Z, Low → High, Oldest first"),
            ("desc", "↓ Descending", "Z → A, High → Low, Newest first"),
        ],
        &current_direction,
    );

    let criteria_section = libadwaita::PreferencesGroup::new();
    criteria_section.set_title("Sort By");
    let criteria_box = gtk::Box::new(gtk::Orientation::Vertical, 8);
    for row in &criteria_rows {
        criteria_box.append(row);
    }
    criteria_section.add(&criteria_box);
    main_box.append(&criteria_section);

    let direction_section = libadwaita::PreferencesGroup::new();
    direction_section.set_title("Direction");
    direction_section.add(&direction_group);
    main_box.append(&direction_section);

    let apply = move |config: &Rc<RefCell<AppConfig>>, is_criteria: bool, value: &str| {
        {
            let mut c = config.borrow_mut();
            let field = if is_criteria { &mut c.sort_criteria } else { &mut c.sort_direction };
            if *field == value {
                return;
            }
            *field = value.to_string();
        }
        println!("🔄 Sort {} → {}", if is_criteria { "criteria" } else { "direction" }, value);
        if let Err(e) = config.borrow().save() {
            println!("❌ Failed to save config: {}", e);
        }
        // Odmah preslaži listu iz poslednjih podataka (bez čekanja na sledeći fetch)
        crate::ui::torrent_list::apply_view_change();
    };

    for (i, row) in criteria_rows.iter().enumerate() {
        let others: Vec<libadwaita::ToggleGroup> = criteria_rows
            .iter()
            .enumerate()
            .filter(|(j, _)| *j != i)
            .map(|(_, g)| g.clone())
            .collect();
        let config = config.clone();
        row.connect_active_name_notify(move |row| {
            // None = poništeno jer je izabrano nešto u drugom redu
            let Some(value) = row.active_name() else { return };
            for other in &others {
                other.set_active(u32::MAX);
            }
            apply(&config, true, &value);
        });
    }

    let config = config.clone();
    direction_group.connect_active_name_notify(move |group| {
        if let Some(value) = group.active_name() {
            apply(&config, false, &value);
        }
    });

    main_box
}

fn create_filter_content() -> gtk::Box {
    let main_box = gtk::Box::new(gtk::Orientation::Vertical, 12);
    main_box.set_margin_top(12);
    main_box.set_margin_bottom(12);
    main_box.set_margin_start(24);
    main_box.set_margin_end(24);

    let title_label = gtk::Label::builder()
        .label("<b>Torrent Filter</b>")
        .use_markup(true)
        .halign(gtk::Align::Start)
        .build();
    title_label.add_css_class("heading");
    main_box.append(&title_label);

    // Izgled kao AdwToggleGroup (CSS .multi-toggle-group), ali sa VIŠE izbora:
    // statusi se pale/gase nezavisno i kombinuju; "All" = nijedan status (prikaži sve).
    // Status kodovi: Downloading 4, Queued 3 (+5 i Pending), Seeding 6, Stopped 0.
    let current: std::collections::HashSet<u8> = crate::ui::torrent_list::types::FILTER_STATE
        .lock()
        .map(|f| f.clone())
        .unwrap_or_default();

    let group = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    group.add_css_class("multi-toggle-group");
    group.set_hexpand(true);
    group.set_margin_top(4);
    let size_group = gtk::SizeGroup::new(gtk::SizeGroupMode::Horizontal);

    let make_toggle = |label: &str| {
        let button = gtk::ToggleButton::with_label(label);
        button.set_hexpand(true);
        button.set_focus_on_click(false);
        if let Some(l) = button.child().and_downcast::<gtk::Label>() {
            l.set_ellipsize(gtk::pango::EllipsizeMode::End);
        }
        size_group.add_widget(&button);
        button
    };

    let all_button = make_toggle("All");
    let status_buttons: Vec<(gtk::ToggleButton, u8)> = [
        ("Downloading", 4u8),
        ("Queued", 3),
        ("Seeding", 6),
        ("Stopped", 0),
    ]
    .into_iter()
    .map(|(label, code)| (make_toggle(label), code))
    .collect();

    all_button.set_active(current.is_empty());
    for (button, code) in &status_buttons {
        button.set_active(current.contains(code));
    }

    // Separator između dva dugmeta — sakriven kad je neko od susednih uključeno (kao Adw)
    let buttons: Vec<gtk::ToggleButton> = std::iter::once(all_button.clone())
        .chain(status_buttons.iter().map(|(b, _)| b.clone()))
        .collect();
    let mut separators = Vec::new();
    for (i, button) in buttons.iter().enumerate() {
        if i > 0 {
            let sep = gtk::Separator::new(gtk::Orientation::Vertical);
            group.append(&sep);
            separators.push(sep);
        }
        group.append(button);
    }
    let update_separators = {
        let buttons = buttons.clone();
        move || {
            for (i, sep) in separators.iter().enumerate() {
                let hide = buttons[i].is_active() || buttons[i + 1].is_active();
                if hide {
                    sep.add_css_class("sep-hidden");
                } else {
                    sep.remove_css_class("sep-hidden");
                }
            }
        }
    };
    update_separators();
    let update_separators = Rc::new(update_separators);

    let updating = Rc::new(std::cell::Cell::new(false));
    let apply_filter = {
        let status_buttons = status_buttons.clone();
        let all_button = all_button.clone();
        let updating = updating.clone();
        let update_separators = update_separators.clone();
        move || {
            let new_filter: std::collections::HashSet<u8> = status_buttons
                .iter()
                .filter(|(b, _)| b.is_active())
                .map(|(_, code)| *code)
                .collect();
            // All je uključen tačno onda kad nijedan status nije
            updating.set(true);
            all_button.set_active(new_filter.is_empty());
            updating.set(false);
            update_separators();

            // Ikona filtera u accent boji dok je filter aktivan
            set_filter_indicator_active(!new_filter.is_empty());
            crate::ui::torrent_list::set_filter_state(new_filter);

            // Odmah preslaži listu iz poslednjih podataka (bez čekanja na sledeći fetch)
            crate::ui::torrent_list::apply_view_change();
        }
    };
    let apply_filter = Rc::new(apply_filter);

    {
        let status_buttons = status_buttons.clone();
        let updating = updating.clone();
        let apply_filter = apply_filter.clone();
        all_button.connect_toggled(move |_| {
            if updating.get() {
                return;
            }
            // Klik na All: ugasi sve statuse (All ostaje uključen, ne može da se ugasi sam)
            updating.set(true);
            for (b, _) in &status_buttons {
                b.set_active(false);
            }
            updating.set(false);
            apply_filter();
        });
    }
    for (button, _) in &status_buttons {
        let updating = updating.clone();
        let apply_filter = apply_filter.clone();
        button.connect_toggled(move |_| {
            if !updating.get() {
                apply_filter();
            }
        });
    }

    let filter_group = libadwaita::PreferencesGroup::new();
    filter_group.add(&group);
    main_box.append(&filter_group);

    main_box
}
