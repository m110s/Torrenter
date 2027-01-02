// window.rs - KOMPLETAN FAJL

use gtk::prelude::*;
use libadwaita::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

use super::dialogs::about::show_about_dialog;
use super::dialogs::preferences::show_preferences;
use super::header::{bind_sidebar_button, create_collapsed_header_bar, create_header_bar};
use super::piece_map_panel::{build_piece_map_panel, register_piece_map_widgets, start_pieces_refresh_timer};
use super::dialogs::add_torrent::{show_add_dialog_focused, AddFocus};
use super::sidebar::{create_sidebar, show_shortcuts_window};
use super::sidebar_layout::{self, SidebarLayout};
use super::status_bar::create_status_bar;
use super::torrent_list::start_torrent_updates;
use crate::config::AppConfig;

pub fn build_ui(app: &libadwaita::Application) {
    // Aplikacija već radi (npr. sakrivena u tray-u, ili ponovo pokrenuta iz menija) —
    // prikaži postojeći prozor umesto da praviš drugi
    if let Some(existing) = app.windows().into_iter().next() {
        existing.set_visible(true);
        existing.present();
        return;
    }

    let config = Rc::new(RefCell::new(
        AppConfig::load().unwrap_or_else(|_| AppConfig::default()),
    ));

    APP_CONFIG.with(|c| *c.borrow_mut() = Some(config.clone()));

    // Jedna adresa Transmission RPC-a za celu aplikaciju
    crate::config::set_transmission_url(&config.borrow().transmission_url);

    // Inicijalizuj globalni flag za single/double klik iz config-a
    super::torrent_list::types::set_single_click_open(config.borrow().single_click_open);

    // Izgled bočne trake (Classic / Tabs) — pre pravljenja zaglavlja i trake
    sidebar_layout::init(&config.borrow());

    let window = libadwaita::ApplicationWindow::builder()
        .application(app)
        .title("Torrenter")
        .default_width(config.borrow().window_width)
        .default_height(config.borrow().window_height)
        .build();

    // Postavi minimalnu širinu i visinu prozora
    window.set_size_request(700, 900);

    // Piece map OverlaySplitView (overlay s desne strane, inicijalno skriveno)
    let piece_map_sv = libadwaita::OverlaySplitView::new();
    piece_map_sv.set_sidebar_position(gtk::PackType::End);
    piece_map_sv.set_collapsed(true);
    piece_map_sv.set_show_sidebar(false);
    piece_map_sv.set_min_sidebar_width(500.0);
    piece_map_sv.set_max_sidebar_width(500.0);

    let (piece_map_toolbar, piece_map_widgets) = build_piece_map_panel(&piece_map_sv);
    register_piece_map_widgets(piece_map_widgets);
    super::piece_map_panel::register_piece_map_sv(piece_map_sv.clone());
    piece_map_sv.set_sidebar(Some(&piece_map_toolbar));

    // Odmah popuni panel kad se otvori (ne čekaj 2s refresh ni 3s pieces timer)
    {
        let transmission_url = config.borrow().transmission_url.clone();
        piece_map_sv.connect_notify_local(Some("show-sidebar"), move |sv, _| {
            if sv.shows_sidebar() {
                super::piece_map_panel::update_piece_map_from_cache();
                super::piece_map_panel::fetch_pieces_now(transmission_url.clone());
            }
        });
    }

    // Create sidebar
    let (sidebar, sidebar_stack, sidebar_widgets) = create_sidebar(&window, config.clone(), piece_map_sv.clone());
    let sidebar_widgets = Rc::new(RefCell::new(sidebar_widgets));

    // Create main area header bar with search, filter AND sort (no add button, no menu)
    let (header_bar_normal, search_bar, search_entry) = create_header_bar(&window, config.clone());

    // Create collapsed header bar (kreiran jednom, koristi se po potrebi)
    let (header_bar_collapsed, sidebar_button) = create_collapsed_header_bar(
        &window,
        config.clone(),
        &search_bar,
        piece_map_sv.clone(),
    );

    // Main area ToolbarView
    let main_toolbar_view = libadwaita::ToolbarView::new();
    main_toolbar_view.add_top_bar(&header_bar_normal);
    main_toolbar_view.add_top_bar(&search_bar);

    // Banner kad veza sa Transmission-om nije aktivna (daemon pao / ne odgovara)
    let connection_banner = libadwaita::Banner::builder()
        .title("Not connected to Transmission")
        .button_label("Reconnect")
        .revealed(false)
        .build();
    connection_banner.connect_button_clicked({
        let window = window.clone();
        move |_| perform_reconnect(&window)
    });
    main_toolbar_view.add_top_bar(&connection_banner);
    super::torrent_list::register_connection_banner(connection_banner.clone());

    // Create status bar labels
    let dl_speed_label = Rc::new(RefCell::new(gtk::Label::new(Some("↓ 0"))));
    let ul_speed_label = Rc::new(RefCell::new(gtk::Label::new(Some("↑ 0"))));
    let count_label = Rc::new(RefCell::new(gtk::Label::new(Some("0 torrents"))));

    // Content
    let content = create_main_content(
        config.clone(),
        dl_speed_label.clone(),
        ul_speed_label.clone(),
        count_label.clone(),
        search_entry,
        &window,
        sidebar_widgets,
    );

    // Status bar
    let status_bar = create_status_bar(dl_speed_label, ul_speed_label, count_label);

    // Set main content and status bar
    main_toolbar_view.set_content(Some(&content));
    main_toolbar_view.add_bottom_bar(&status_bar);

    // Wrap main area in NavigationPage (bez title-a jer sidebar ima svoj title)
    let main_page = libadwaita::NavigationPage::builder()
        .title("Torrents")
        .child(&main_toolbar_view)
        .build();

    // Create OverlaySplitView with sidebar and main content
    let split_view = libadwaita::OverlaySplitView::new();
    split_view.set_sidebar(Some(&sidebar));
    split_view.set_content(Some(&main_page));
    super::properties_panel::register_split_view(&split_view);
    bind_sidebar_button(&sidebar_button, &split_view);

    // Piece map panel wraps cijeli split_view — dim pokriva i sidebar i main
    piece_map_sv.set_content(Some(&split_view));

    // Toast overlay oko celog sadržaja — za kratke poruke (Reconnect i sl.)
    let toast_overlay = libadwaita::ToastOverlay::new();
    toast_overlay.set_child(Some(&piece_map_sv));
    TOAST_OVERLAY.with(|t| *t.borrow_mut() = Some(toast_overlay.clone()));

    // Torrent sajtovi se otvaraju desno od svega ovoga (ui/site_panel)
    let (paned, list_bin) =
        super::site_panel::wrap(&window, &toast_overlay, &[&header_bar_normal, &header_bar_collapsed]);
    window.set_content(Some(&paned));

    // Uzak prozor sklapa sidebar; širina prozora i širina trake zavise od izgleda.
    // Meri se deo bez panela sa sajtom, ne ceo prozor.
    let breakpoint = libadwaita::Breakpoint::new(sidebar_layout::collapse_condition(sidebar_layout::current()));
    breakpoint.add_setter(&split_view, "collapsed", Some(&true.to_value()));
    list_bin.add_breakpoint(breakpoint.clone());
    sidebar_layout::register(&sidebar_stack, &split_view, &breakpoint);

    // Listen for collapse state changes and swap header bars (optimizovano - oba header-a već kreirani)
    split_view.connect_notify_local(Some("collapsed"), {
        let main_toolbar_view = main_toolbar_view.clone();
        let search_bar = search_bar.clone();
        let header_bar_normal = header_bar_normal.clone();
        let header_bar_collapsed = header_bar_collapsed.clone();
        let connection_banner = connection_banner.clone();

        move |split_view, _| {
            let is_collapsed = split_view.is_collapsed();
            println!("🔄 Sidebar collapsed state changed: {}", is_collapsed);

            if is_collapsed {
                // Remove normal header, add collapsed header
                main_toolbar_view.remove(&header_bar_normal);
                main_toolbar_view.remove(&search_bar);
                main_toolbar_view.remove(&connection_banner);

                // Add collapsed header (already created at startup)
                main_toolbar_view.add_top_bar(&header_bar_collapsed);
                main_toolbar_view.add_top_bar(&search_bar);
                main_toolbar_view.add_top_bar(&connection_banner);
            } else {
                // Remove collapsed header, add normal header
                main_toolbar_view.remove(&header_bar_collapsed);
                main_toolbar_view.remove(&search_bar);
                main_toolbar_view.remove(&connection_banner);

                // Add normal header
                main_toolbar_view.add_top_bar(&header_bar_normal);
                main_toolbar_view.add_top_bar(&search_bar);
                main_toolbar_view.add_top_bar(&connection_banner);
            }
        }
    });

    // Zatvori piece map panel klikom na lijevi sidebar
    {
        let click = gtk::GestureClick::new();
        click.set_button(0);
        let piece_map_sv_close = piece_map_sv.clone();
        click.connect_pressed(move |gesture, _, _, _| {
            if piece_map_sv_close.shows_sidebar() {
                piece_map_sv_close.set_show_sidebar(false);
                gesture.set_state(gtk::EventSequenceState::Claimed);
            }
        });
        sidebar.add_controller(click);
    }

    // Pokreni 3s timer za osvježavanje piece mape (samo kad je panel otvoren)
    let transmission_url = config.borrow().transmission_url.clone();
    start_pieces_refresh_timer(piece_map_sv.clone(), transmission_url);

    // Ctrl+M — toggle piece map panel
    {
        let key_ctrl = gtk::EventControllerKey::new();
        key_ctrl.set_propagation_phase(gtk::PropagationPhase::Capture);
        let piece_map_sv_km = piece_map_sv.clone();
        key_ctrl.connect_key_pressed(move |_, keyval, _, modifiers| {
            let ctrl = modifiers.contains(gtk::gdk::ModifierType::CONTROL_MASK);
            if ctrl && keyval == gtk::gdk::Key::m {
                let show = !piece_map_sv_km.shows_sidebar();
                piece_map_sv_km.set_show_sidebar(show);
                return gtk::glib::Propagation::Stop;
            }
            gtk::glib::Propagation::Proceed
        });
        window.add_controller(key_ctrl);
    }

    // Setup window close handler
    window.connect_close_request({
        let config = config.clone();
        let app_clone = app.clone();
        move |window| {
            // Sakrij prozor odmah — korisnik ne vidi gašenje (kao Fragments)
            window.set_visible(false);

            // Save window size on close (bez panela sa sajtom: on je pri startu zatvoren)
            let (width, height) = window.default_size();
            let width = width - super::site_panel::added_width();
            super::site_panel::close_now();
            {
                let mut config_mut = config.borrow_mut();
                config_mut.window_width = width;
                config_mut.window_height = height;
            }

            if let Err(e) = config.borrow().save() {
                eprintln!("Failed to save config on window close: {}", e);
            }

            // Preferences › "Keep running in the tray": prozor se samo sakrije, torrenti idu dalje
            if config.borrow().close_to_tray && crate::tray::is_running() {
                notify_still_running(&app_clone);
                return gtk::glib::Propagation::Stop;
            }

            // Quit the application to trigger shutdown handler (which will stop daemon)
            app_clone.quit();

            gtk::glib::Propagation::Proceed
        }
    });

    // Setup keyboard shortcuts and menu actions
    setup_actions(&window, config.clone());

    window.present();

    // Tray ikonica (Preferences › General › "Keep running in the tray")
    if config.borrow().close_to_tray {
        crate::tray::start();
    }

    // Check if there's a startup torrent argument (magnet link or .torrent file)
    // and auto-open the add torrent dialog with it
    if let Some(startup_arg) = crate::take_startup_torrent_arg() {
        println!("🚀 Auto-opening Add Torrent dialog with: {}", startup_arg);

        // Use idle_add to ensure window is fully displayed before showing dialog
        gtk::glib::idle_add_local_once({
            let window = window.clone();
            let config = config.clone();
            move || {
                use crate::ui::dialogs::add_torrent::show_add_dialog_with_initial;
                let dialog = show_add_dialog_with_initial(&window, config, Some(startup_arg));
                dialog.present(Some(&window));
            }
        });
    }
}

fn setup_actions(window: &libadwaita::ApplicationWindow, config: Rc<RefCell<AppConfig>>) {
    let app = window.application().unwrap();

    // Prečice sa tastature ne otvaraju novi dijalog preko već otvorenog
    let no_dialog = |window: &libadwaita::ApplicationWindow| window.visible_dialog().is_none();

    // Add Torrent File / Add Magnet Link — isti Add dijalog, fokus na odgovarajućem delu
    for (name, focus) in [("add-file", AddFocus::File), ("add-magnet", AddFocus::Link)] {
        let action = gtk::gio::SimpleAction::new(name, None);
        action.connect_activate({
            let window = window.clone();
            let config = config.clone();
            move |_, _| {
                if no_dialog(&window) {
                    window.present();
                    show_add_dialog_focused(&window, config.clone(), focus);
                }
            }
        });
        app.add_action(&action);
    }

    // Settings action
    let settings_action = gtk::gio::SimpleAction::new("settings", None);
    settings_action.connect_activate({
        let window = window.clone();
        let config = config.clone();
        move |_, _| {
            if no_dialog(&window) {
                show_preferences(&window, config.clone())
            }
        }
    });
    app.add_action(&settings_action);

    // Keyboard Shortcuts
    let shortcuts_action = gtk::gio::SimpleAction::new("shortcuts", None);
    shortcuts_action.connect_activate({
        let window = window.clone();
        move |_, _| {
            if no_dialog(&window) {
                show_shortcuts_window(&window)
            }
        }
    });
    app.add_action(&shortcuts_action);

    // About action
    let about_action = gtk::gio::SimpleAction::new("about", None);
    about_action.connect_activate({
        let window = window.clone();
        move |_, _| {
            if no_dialog(&window) {
                show_about_dialog(&window)
            }
        }
    });
    app.add_action(&about_action);

    // Reconnect action
    let reconnect_action = gtk::gio::SimpleAction::new("reconnect", None);
    reconnect_action.connect_activate({
        let window = window.clone();
        move |_, _| {
            perform_reconnect(&window);
        }
    });
    app.add_action(&reconnect_action);

    let verify_all_action = gtk::gio::SimpleAction::new("verify-all", None);
    verify_all_action.connect_activate({
        let window = window.clone();
        move |_, _| ask_verify_all(&window)
    });
    app.add_action(&verify_all_action);

    // Globus u zaglavlju
    let sites_action = gtk::gio::SimpleAction::new("sites", None);
    sites_action.connect_activate({
        let window = window.clone();
        move |_, _| {
            if no_dialog(&window) {
                super::site_panel::toggle()
            }
        }
    });
    app.add_action(&sites_action);

    // Quit (Ctrl+Q, glavni meni, tray) — sa tray opcijom zatvaranje prozora ne gasi aplikaciju
    let quit_action = gtk::gio::SimpleAction::new("quit", None);
    quit_action.connect_activate({
        let window = window.clone();
        let app = app.clone();
        move |_, _| {
            // Veličina prozora se inače čuva u close_request, koji quit preskače
            if window.is_visible() {
                let (width, height) = window.default_size();
                let width = width - super::site_panel::added_width();
                super::site_panel::close_now();
                let mut c = config.borrow_mut();
                c.window_width = width;
                c.window_height = height;
            }
            if let Err(e) = config.borrow().save() {
                eprintln!("Failed to save config on quit: {}", e);
            }
            app.quit();
        }
    });
    app.add_action(&quit_action);
    // Spisak u Keyboard Shortcuts dijalogu: sidebar.rs (show_shortcuts_window)
    app.set_accels_for_action("app.quit", &["<ctrl>q"]);
    app.set_accels_for_action("app.add-file", &["<ctrl>o"]);
    app.set_accels_for_action("app.add-magnet", &["<ctrl>u"]); // kao Transmission ("Open URL")
    app.set_accels_for_action("app.sites", &["<ctrl>b"]);
    app.set_accels_for_action("app.settings", &["<ctrl>comma"]);
    app.set_accels_for_action("app.shortcuts", &["<ctrl>question"]);
}

thread_local! {
    static TOAST_OVERLAY: RefCell<Option<libadwaita::ToastOverlay>> = const { RefCell::new(None) };
    /// Podešavanja prozora (ista koja se snimaju pri zatvaranju) — za delove koji ih
    /// inače ne dobijaju (npr. Add dijalog otvoren iz pregledača)
    static APP_CONFIG: RefCell<Option<Rc<RefCell<AppConfig>>>> = const { RefCell::new(None) };
}

/// Podešavanja glavnog prozora (samo sa GTK main threada)
pub fn app_config() -> Option<Rc<RefCell<AppConfig>>> {
    APP_CONFIG.with(|c| c.borrow().clone())
}

/// Prikaži toast poruku na dnu prozora (samo sa GTK main threada)
pub fn show_toast(_window: &libadwaita::ApplicationWindow, message: &str) {
    show_app_toast(message);
}

/// Prikaži toast bez reference na prozor (samo sa GTK main threada).
/// Iz pozadinskog threada: `gtk::glib::MainContext::default().invoke(move || show_app_toast(&msg))`
pub fn show_app_toast(message: &str) {
    println!("🔔 {}", message);
    let toast = libadwaita::Toast::new(message);
    toast.set_timeout(3);
    // Nova poruka odmah zamenjuje prethodnu (npr. "Reconnecting…" → "Connected")
    toast.set_priority(libadwaita::ToastPriority::High);
    add_app_toast(toast);
}

/// Gotov toast (npr. sa dugmetom Undo) na dnu glavnog prozora
pub fn add_app_toast(toast: libadwaita::Toast) {
    TOAST_OVERLAY.with(|t| {
        if let Some(overlay) = t.borrow().as_ref() {
            overlay.add_toast(toast);
        }
    });
}

/// Verify All čita sve fajlove sa diska (satima), zato pita
fn ask_verify_all(window: &libadwaita::ApplicationWindow) {
    use torrenter_core::details::{verify_all_text, VERIFY_ALL_TITLE};
    let torrents = super::torrent_list::cached_torrents();
    if window.visible_dialog().is_some() || torrents.is_empty() {
        return;
    }
    let dialog = libadwaita::AlertDialog::builder()
        .heading(VERIFY_ALL_TITLE)
        .body(verify_all_text(&torrents))
        .default_response("verify")
        .close_response("cancel")
        .build();
    dialog.add_responses(&[("cancel", "Cancel"), ("verify", "Verify All")]);
    dialog.set_response_appearance("verify", libadwaita::ResponseAppearance::Suggested);
    dialog.connect_response(Some("verify"), |_, _| crate::tray::rpc("torrent-verify", serde_json::json!({})));
    dialog.present(Some(window));
}

// Perform reconnect to transmission daemon.
// Sve blokirajuće (RPC provera, gašenje, start) radi u pozadinskom threadu — GTK ne zamrzava.
fn perform_reconnect(window: &libadwaita::ApplicationWindow) {
    println!("🔄 Starting reconnect process...");
    show_toast(window, "Reconnecting to Transmission daemon...");

    super::torrent_list::mark_daemon_starting();

    std::thread::spawn(|| {
        let result = crate::utils::daemon::reconnect();
        let message = match &result {
            Ok(_) => "Connected to Transmission".to_string(),
            Err(e) => format!("Reconnect failed: {}", e),
        };
        gtk::glib::MainContext::default().invoke(move || show_app_toast(&message));
        super::torrent_list::mark_daemon_result(&result);
    });
}

fn create_main_content(
    config: Rc<RefCell<AppConfig>>,
    dl_speed_label: Rc<RefCell<gtk::Label>>,
    ul_speed_label: Rc<RefCell<gtk::Label>>,
    count_label: Rc<RefCell<gtk::Label>>,
    search_entry: gtk::SearchEntry,
    window: &libadwaita::ApplicationWindow, // DODANO za clipboard monitor
    sidebar_widgets: Rc<RefCell<super::sidebar::SidebarWidgets>>,
) -> gtk::Widget {
    // Main container with proper padding
    let main_box = gtk::Box::new(gtk::Orientation::Vertical, 0);
    main_box.set_margin_start(12);
    main_box.set_margin_end(12);
    main_box.set_margin_top(12);

    // NOVO: Dodaj clipboard notification na vrh
    let clipboard_revealer = crate::clipboard_monitor::setup_clipboard_monitoring(window);
    main_box.append(&clipboard_revealer);

    // Brzine, kad je sve gotovo i danas — za sve torrente, uvek iznad liste
    let tiles = super::tiles::create_tiles(&sidebar_widgets.borrow().speed_chart, config.borrow().show_tiles);
    main_box.append(&tiles);

    // Lista torrenta (GtkListView, vidi torrent_list/list_view.rs).
    // Placeholder: "loading" dok se daemon pokreće / prvi fetch ne stigne,
    // "empty" tek kad znamo da stvarno nema torrenta, "error" ako daemon ne može da se pokrene.
    let loading_page = libadwaita::StatusPage::builder()
        .title("Connecting to Transmission…")
        .build();
    loading_page.set_paintable(Some(&libadwaita::SpinnerPaintable::new(Some(&loading_page))));

    let empty_page = libadwaita::StatusPage::builder()
        .title("No torrents")
        .description("Add a torrent by clicking the '+' button")
        .icon_name("folder-download-symbolic")
        .build();

    let error_page = libadwaita::StatusPage::builder()
        .title("Cannot connect to Transmission")
        .icon_name("network-offline-symbolic")
        .build();

    let placeholder = gtk::Stack::new();
    placeholder.set_transition_type(gtk::StackTransitionType::Crossfade);
    placeholder.add_named(&loading_page, Some("loading"));
    placeholder.add_named(&empty_page, Some("empty"));
    placeholder.add_named(&error_page, Some("error"));
    placeholder.set_visible_child_name("loading");
    super::torrent_list::register_list_placeholder(placeholder.clone(), loading_page, error_page);

    let torrent_list = super::torrent_list::create_torrent_list(config.clone(), search_entry, &placeholder);
    main_box.append(&torrent_list);

    // Periodično osvežavanje (fetch → ListView model)
    start_torrent_updates(
        config,
        dl_speed_label,
        ul_speed_label,
        count_label,
        sidebar_widgets,
    );

    // Tastatura za listu (↑/↓, Enter, Delete) — na prozoru, radi i bez fokusa u listi
    setup_torrent_list_key_navigation(window);

    main_box.upcast()
}

fn setup_torrent_list_key_navigation(window: &libadwaita::ApplicationWindow) {
    let key_ctrl = gtk::EventControllerKey::new();
    key_ctrl.set_propagation_phase(gtk::PropagationPhase::Capture);
    let window_nav = window.clone();

    // Space je i taster dugmeta koje ima fokus. Dugme ga dobija samo ako je korisnik do njega
    // došao Tab-om; posle klika mišem fokus ostane na dugmetu, a Space treba da radi na listi.
    let tab_used = std::rc::Rc::new(std::cell::Cell::new(false));
    let any_click = gtk::GestureClick::new();
    any_click.set_button(0);
    any_click.set_propagation_phase(gtk::PropagationPhase::Capture);
    let tab_used_click = tab_used.clone();
    any_click.connect_pressed(move |_, _, _, _| tab_used_click.set(false));
    window.add_controller(any_click);
    let key_guard = std::rc::Rc::new(std::cell::RefCell::new(torrenter_core::pending::KeyGuard::default()));
    let key_guard_release = key_guard.clone();
    key_ctrl.connect_key_released(move |_, keyval, _, _| {
        if matches!(keyval, gtk::gdk::Key::space | gtk::gdk::Key::nobreakspace) {
            key_guard_release.borrow_mut().release();
        }
    });

    key_ctrl.connect_key_pressed(move |_, keyval, _, modifiers| {
        // Dok je otvoren dijalog (Remove, Properties, Preferences…) tastatura pripada njemu —
        // npr. Enter u Remove dijalogu potvrđuje brisanje, ne otvara Properties
        if window_nav.visible_dialog().is_some() {
            return gtk::glib::Propagation::Proceed;
        }

        // Otvoren sajt: dok je fokus u njemu, tasteri su njegovi
        if super::site_panel::has_focus() {
            return gtk::glib::Propagation::Proceed;
        }

        // Izgled Tabs: Properties su u tabovima sidebar-a, bez dijaloga
        let tabs = sidebar_layout::current() == SidebarLayout::Tabs;

        // Ctrl+PageDown / Ctrl+PageUp — Properties tabovi (i dok je fokus u polju za unos)
        if modifiers.contains(gtk::gdk::ModifierType::CONTROL_MASK) {
            let forward = match keyval {
                gtk::gdk::Key::Page_Down | gtk::gdk::Key::KP_Page_Down => Some(true),
                gtk::gdk::Key::Page_Up | gtk::gdk::Key::KP_Page_Up => Some(false),
                _ => None,
            };
            if let (Some(forward), true) = (forward, tabs) {
                crate::ui::properties_panel::switch_properties_tab(forward);
                return gtk::glib::Propagation::Stop;
            }
        }

        // Ne presreći kada text input ima fokus (SearchEntry, Entry, SpinButton, itd.)
        if let Some(focus) = gtk::prelude::GtkWindowExt::focus(&window_nav) {
            // Otvoren popover (npr. limiti kornjače): tasteri su njegovi
            if focus.ancestor(gtk::Popover::static_type()).is_some() {
                return gtk::glib::Propagation::Proceed;
            }
            let focus_type = gtk::prelude::ObjectExt::type_(&focus);
            if focus_type.is_a(gtk::Editable::static_type()) || focus.is::<gtk::TextView>() {
                return gtk::glib::Propagation::Proceed;
            }
        }

        use crate::ui::torrent_list::types::get_selected_torrent_id;

        match keyval {
            gtk::gdk::Key::Down | gtk::gdk::Key::KP_Down
            | gtk::gdk::Key::Up | gtk::gdk::Key::KP_Up => {
                tab_used.set(false);
                let down = matches!(keyval, gtk::gdk::Key::Down | gtk::gdk::Key::KP_Down);
                if super::torrent_list::move_selection(down) {
                    gtk::glib::Propagation::Stop
                } else {
                    gtk::glib::Propagation::Proceed
                }
            }

            gtk::gdk::Key::Return | gtk::gdk::Key::KP_Enter => {
                // Dugme / red u Properties tabu: Enter aktivira njega
                if tabs && crate::ui::properties_panel::properties_have_focus() {
                    return gtk::glib::Propagation::Proceed;
                }

                if let Some(id) = get_selected_torrent_id() {
                    if let Some(torrent_info) = crate::ui::torrent_list::types::get_cached_torrent_info(id) {
                        sidebar_layout::open_properties(&window_nav, torrent_info.id);
                    }
                }

                gtk::glib::Propagation::Stop
            }

            // Delete = ukloni torrent (podaci ostaju), Shift+Delete = ukloni i podatke sa diska.
            // Otvara Remove dijalog sa odgovarajućim izborom; Enter potvrđuje.
            gtk::gdk::Key::Delete | gtk::gdk::Key::KP_Delete => {
                if let Some(id) = get_selected_torrent_id() {
                    if let Some(torrent_info) = crate::ui::torrent_list::types::get_cached_torrent_info(id) {
                        let delete_data = modifiers.contains(gtk::gdk::ModifierType::SHIFT_MASK);
                        crate::ui::dialogs::remove_torrent::show_remove_dialog(
                            window_nav.upcast_ref::<gtk::Window>(),
                            id,
                            &torrent_info.name,
                            delete_data,
                        );
                    }
                }
                gtk::glib::Propagation::Stop
            }

            gtk::gdk::Key::Tab | gtk::gdk::Key::ISO_Left_Tab | gtk::gdk::Key::KP_Tab => {
                tab_used.set(true);
                gtk::glib::Propagation::Proceed
            }

            // Space = Stop / Start, Shift+Space = Download Later
            gtk::gdk::Key::space | gtk::gdk::Key::nobreakspace => {
                let other = gtk::gdk::ModifierType::CONTROL_MASK
                    | gtk::gdk::ModifierType::ALT_MASK
                    | gtk::gdk::ModifierType::SUPER_MASK;
                let in_properties = tabs && crate::ui::properties_panel::properties_have_focus();
                if modifiers.intersects(other) || tab_used.get() || in_properties {
                    return gtk::glib::Propagation::Proceed;
                }
                if !key_guard.borrow_mut().press() {
                    return gtk::glib::Propagation::Stop;
                }
                let torrent = get_selected_torrent_id()
                    .and_then(crate::ui::torrent_list::types::get_cached_torrent_info);
                if let Some(torrent) = torrent {
                    if modifiers.contains(gtk::gdk::ModifierType::SHIFT_MASK) {
                        // Samo torrent koji se preuzima; sam ne može da čeka (piše zašto)
                        if torrent.status == 4 {
                            crate::ui::torrent_list::download_later(torrent.id);
                        }
                    } else {
                        crate::ui::torrent_list::toggle_start_stop(&window_nav, &torrent);
                    }
                }
                gtk::glib::Propagation::Stop
            }

            // Shift+F10 / Menu = desni klik na izabrani torrent (F10 je glavni meni)
            gtk::gdk::Key::F10 if modifiers.contains(gtk::gdk::ModifierType::SHIFT_MASK) => {
                super::torrent_list::open_selected_menu();
                gtk::glib::Propagation::Stop
            }
            gtk::gdk::Key::Menu => {
                super::torrent_list::open_selected_menu();
                gtk::glib::Propagation::Stop
            }

            _ => gtk::glib::Propagation::Proceed,
        }
    });

    // Controller na window umesto torrent_list — radi odmah od pokretanja bez klika
    window.add_controller(key_ctrl);
}

/// Jednom po pokretanju: obaveštenje da Torrenter radi i posle zatvaranja prozora
fn notify_still_running(app: &libadwaita::Application) {
    static SHOWN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if SHOWN.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    let notification = gtk::gio::Notification::new("Torrenter is still running");
    notification.set_body(Some(
        "Torrents keep downloading. Open the window or quit from the tray icon.",
    ));
    app.send_notification(Some("running-in-tray"), &notification);
}
