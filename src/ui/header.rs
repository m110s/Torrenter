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
        .icon_name("nautilus-search-filters-symbolic")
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
        .icon_name("nautilus-search-filters-symbolic")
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

    // Title
    let title_label = gtk::Label::builder()
        .label("<b>Sort Options</b>")
        .use_markup(true)
        .halign(gtk::Align::Start)
        .build();
    title_label.add_css_class("heading");
    main_box.append(&title_label);

    // Sort criteria section
    let criteria_group = libadwaita::PreferencesGroup::new();
    criteria_group.set_title("Sort By");

    let criteria_container = gtk::Box::new(gtk::Orientation::Vertical, 8);
    criteria_container.set_margin_start(12);
    criteria_container.set_margin_end(12);
    criteria_container.set_margin_top(8);
    criteria_container.set_margin_bottom(8);

    // NOVI REDOSLED BUTTON-A - 6 opcija u 3x2 grid-u
    let name_button = gtk::Button::with_label("Name (A → Z)");
    let progress_button = gtk::Button::with_label("Progress (High → Low)");
    let added_date_button = gtk::Button::with_label("Added Date (Newest First)");
    let finished_date_button = gtk::Button::with_label("Finished Date (Newest First)"); // NOVA
    let size_button = gtk::Button::with_label("Size (Large → Small)");
    let upload_ratio_button = gtk::Button::with_label("Upload Ratio (High → Low)"); // NOVA

    for btn in &[&name_button, &progress_button, &added_date_button, &finished_date_button, &size_button, &upload_ratio_button] {
        btn.set_hexpand(true);
    }

    // Collect buttons u Vec za lakše upravljanje - NOVI REDOSLED
    let criteria_buttons = vec![
        (&name_button, "name"),
        (&progress_button, "progress"),
        (&added_date_button, "added_date"),
        (&finished_date_button, "finished_date"), // NOVA
        (&size_button, "size"),
        (&upload_ratio_button, "upload_ratio"), // NOVA
    ];

    // Set initial selection from config - SIVA BOJA
    {
        let config_borrow = config.borrow();
        let current_criteria = &config_borrow.sort_criteria;

        for (button, criteria) in &criteria_buttons {
            if *criteria == current_criteria {
                button.add_css_class("sort-button-active");
            } else {
                button.add_css_class("sort-button-inactive");
            }
        }
    }

    // Click handlers sa proper toggle logikom - SIVA BOJA
    for (button, criteria_str) in criteria_buttons {
        let config_clone = config.clone();
        let criteria_str = criteria_str.to_string();
        let all_buttons = vec![
            name_button.clone(),
            progress_button.clone(),
            added_date_button.clone(),
            finished_date_button.clone(), // NOVA
            size_button.clone(),
            upload_ratio_button.clone(), // NOVA
        ];

        button.connect_clicked(move |clicked_button| {
            println!("🔄 Sort criteria changed to: {}", criteria_str);

            // Update config
            {
                let mut config_mut = config_clone.borrow_mut();
                config_mut.sort_criteria = criteria_str.clone();
            }

            // Save config
            if let Err(e) = config_clone.borrow().save() {
                println!("❌ Failed to save config: {}", e);
            }

            // Update button styles - SIVA BOJA
            for btn in &all_buttons {
                btn.remove_css_class("sort-button-active");
                btn.add_css_class("sort-button-inactive");
            }
            clicked_button.remove_css_class("sort-button-inactive");
            clicked_button.add_css_class("sort-button-active");

            // Trigger force refresh
            crate::ui::dialogs::torrent_properties::widgets::files::trigger_sort_refresh();

            println!("✅ Sort criteria saved and applied");
        });
    }

    // NOVI GRID LAYOUT: 3x2 - po dogovoru
    let grid = gtk::Grid::new();
    grid.set_column_spacing(24);
    grid.set_row_spacing(8);
    grid.set_hexpand(true);

    // GRID LAYOUT (3x2):
    // Red 1: Name | Progress
    grid.attach(&name_button, 0, 0, 1, 1);
    grid.attach(&progress_button, 1, 0, 1, 1);

    // Red 2: Added Date | Finished Date
    grid.attach(&added_date_button, 0, 1, 1, 1);
    grid.attach(&finished_date_button, 1, 1, 1, 1);

    // Red 3: Size | Upload Ratio
    grid.attach(&size_button, 0, 2, 1, 1);
    grid.attach(&upload_ratio_button, 1, 2, 1, 1);

    criteria_container.append(&grid);
    criteria_group.add(&criteria_container);
    main_box.append(&criteria_group);

    // Direction section - OSTAJE ISTO
    let direction_group = libadwaita::PreferencesGroup::new();
    direction_group.set_title("Direction");

    let direction_container = gtk::Box::new(gtk::Orientation::Horizontal, 24);
    direction_container.set_margin_start(12);
    direction_container.set_margin_end(12);
    direction_container.set_margin_top(8);
    direction_container.set_margin_bottom(8);
    direction_container.set_homogeneous(true);
    direction_container.set_hexpand(true);

    let asc_button = gtk::Button::with_label("↑ Ascending");
    let desc_button = gtk::Button::with_label("↓ Descending");

    // Set initial selection - SIVA BOJA
    {
        let config_borrow = config.borrow();
        let current_direction = &config_borrow.sort_direction;

        if current_direction == "asc" {
            asc_button.add_css_class("sort-button-active");
            desc_button.add_css_class("sort-button-inactive");
        } else {
            desc_button.add_css_class("sort-button-active");
            asc_button.add_css_class("sort-button-inactive");
        }
    }

    direction_container.append(&asc_button);
    direction_container.append(&desc_button);
    direction_group.add(&direction_container);
    main_box.append(&direction_group);

    // Direction button callbacks - SIVA BOJA
    let config_clone = config.clone();
    let asc_button_clone = asc_button.clone();
    let desc_button_clone = desc_button.clone();
    asc_button.connect_clicked(move |_| {
        println!("🔄 Sort direction changed to: asc");

        // Update config
        {
            let mut config_mut = config_clone.borrow_mut();
            config_mut.sort_direction = "asc".to_string();
        }

        // Save config
        if let Err(e) = config_clone.borrow().save() {
            println!("❌ Failed to save config: {}", e);
        }

        // Update button styles - SIVA BOJA
        asc_button_clone.remove_css_class("sort-button-inactive");
        asc_button_clone.add_css_class("sort-button-active");
        desc_button_clone.remove_css_class("sort-button-active");
        desc_button_clone.add_css_class("sort-button-inactive");

        // Trigger force refresh
        crate::ui::dialogs::torrent_properties::widgets::files::trigger_sort_refresh();

        println!("✅ Sort direction saved and applied");
    });

    let config_clone = config.clone();
    let asc_button_clone = asc_button.clone();
    let desc_button_clone = desc_button.clone();
    desc_button.connect_clicked(move |_| {
        println!("🔄 Sort direction changed to: desc");

        // Update config
        {
            let mut config_mut = config_clone.borrow_mut();
            config_mut.sort_direction = "desc".to_string();
        }

        // Save config
        if let Err(e) = config_clone.borrow().save() {
            println!("❌ Failed to save config: {}", e);
        }

        // Update button styles - SIVA BOJA
        desc_button_clone.remove_css_class("sort-button-inactive");
        desc_button_clone.add_css_class("sort-button-active");
        asc_button_clone.remove_css_class("sort-button-active");
        asc_button_clone.add_css_class("sort-button-inactive");

        // Trigger force refresh
        crate::ui::dialogs::torrent_properties::widgets::files::trigger_sort_refresh();

        println!("✅ Sort direction saved and applied");
    });

    main_box
}

fn create_filter_content() -> gtk::Box {
    let main_box = gtk::Box::new(gtk::Orientation::Vertical, 12);
    main_box.set_margin_top(12);
    main_box.set_margin_bottom(12);
    main_box.set_margin_start(24);
    main_box.set_margin_end(24);

    // Title
    let title_label = gtk::Label::builder()
        .label("<b>Torrent Filter</b>")
        .use_markup(true)
        .halign(gtk::Align::Start)
        .build();
    title_label.add_css_class("heading");
    main_box.append(&title_label);

    // Filter buttons group
    let filter_group = libadwaita::PreferencesGroup::new();

    let filter_container = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    filter_container.set_margin_start(12);
    filter_container.set_margin_end(12);
    filter_container.set_margin_top(8);
    filter_container.set_margin_bottom(8);
    filter_container.set_homogeneous(true);

    // 4 filter buttons: Downloading(4), Queued(3), Seeding(6), Stopped(0)
    let dl_button = gtk::Button::with_label("Downloading");
    let queue_button = gtk::Button::with_label("Queued");
    let seed_button = gtk::Button::with_label("Seeding");
    let stop_button = gtk::Button::with_label("Stopped");

    // All start inactive (empty filter = show all)
    for btn in &[&dl_button, &queue_button, &seed_button, &stop_button] {
        btn.add_css_class("sort-button-inactive");
    }

    let all_buttons: Vec<(gtk::Button, u8)> = vec![
        (dl_button.clone(), 4),
        (queue_button.clone(), 3),
        (seed_button.clone(), 6),
        (stop_button.clone(), 0),
    ];

    for (button, _) in &all_buttons {
        let all_buttons_clone = all_buttons.clone();
        button.connect_clicked(move |clicked| {
            // Toggle clicked button
            let was_active = clicked.has_css_class("sort-button-active");

            if was_active {
                clicked.remove_css_class("sort-button-active");
                clicked.add_css_class("sort-button-inactive");
            } else {
                clicked.remove_css_class("sort-button-inactive");
                clicked.add_css_class("sort-button-active");
            }

            // Build new filter state from current button states
            let mut new_filter = std::collections::HashSet::new();
            for (btn, code) in &all_buttons_clone {
                if btn.has_css_class("sort-button-active") {
                    new_filter.insert(*code);
                }
            }

            // Boldiraj filter ikonu dok je bar jedan filter aktivan
            let filter_active = !new_filter.is_empty();
            crate::ui::torrent_list::set_filter_state(new_filter);
            set_filter_indicator_active(filter_active);

            // Trigger immediate refresh
            crate::ui::torrent_list::trigger_immediate_refresh();
        });
    }

    filter_container.append(&dl_button);
    filter_container.append(&queue_button);
    filter_container.append(&seed_button);
    filter_container.append(&stop_button);

    filter_group.add(&filter_container);
    main_box.append(&filter_group);

    main_box
}
