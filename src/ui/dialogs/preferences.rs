use gtk::prelude::*;
use torrenter_core::health::Dot;
use torrenter_core::speed_limit;
use libadwaita::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

use torrenter_core::why::SeedGoal;

use crate::config::AppConfig;
use crate::ui::sidebar_layout::{self, SidebarLayout};
use crate::{
    apply_speed_limits_to_transmission, get_transmission_client, update_client_session_id,
};

/// Pošalji daemonu session-set sa SAMO datim poljima (na TOKIO_RUNTIME, ne blokira GTK).
/// Ranije su setter-i slali i polja koja se ne menjaju (fiksne vrednosti), pa je npr.
/// promena "Maximum Peers per Torrent" resetovala globalni limit na 200.
fn session_set(what: &'static str, arguments: serde_json::Value) {
    let url = crate::config::transmission_url();
    crate::TOKIO_RUNTIME.spawn(async move {
        match get_transmission_client(&url) {
            Ok(mut client) => {
                match client.session_set(arguments.clone()).await {
                    Ok(()) => println!("✅ Updated {}: {}", what, arguments),
                    Err(e) => eprintln!("❌ Failed to update {}: {}", what, e),
                }
                if let Some(session_id) = &client.session_id {
                    update_client_session_id(&url, session_id.clone());
                }
            }
            Err(e) => eprintln!("❌ Failed to create transmission client: {}", e),
        }
    });
}

/// Debounce za EntryRow: akcija tek 500 ms posle poslednjeg kucanja. Bez ovoga svaki
/// taster šalje RPC (port "51413" → 5, 51, 514, …), a paralelni zahtevi mogu da stignu
/// obrnutim redom pa daemon završi sa međuvrednošću.
type Debounce = Rc<RefCell<Option<gtk::glib::SourceId>>>;

fn debounce(pending: &Debounce, action: impl FnOnce() + 'static) {
    if let Some(id) = pending.borrow_mut().take() {
        id.remove();
    }
    let pending_inner = pending.clone();
    let id = gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(500), move || {
        // Izvor je upravo okinut — ukloni ga iz stanja da ga sledeći poziv ne remove()-uje
        pending_inner.borrow_mut().take();
        action();
    });
    *pending.borrow_mut() = Some(id);
}

/// Otkaži zakazanu akciju (npr. korisnik je nastavio da kuca i vrednost više nije ispravna)
fn cancel_debounce(pending: &Debounce) {
    if let Some(id) = pending.borrow_mut().take() {
        id.remove();
    }
}

// Funkcija za dobijanje free space
fn get_free_space(path: &str) -> i64 {
    use std::ffi::CString;
    use std::mem::MaybeUninit;

    let c_path = match CString::new(path) {
        Ok(path) => path,
        Err(_) => return 0,
    };

    unsafe {
        let mut stat: MaybeUninit<libc::statvfs> = MaybeUninit::uninit();

        if libc::statvfs(c_path.as_ptr(), stat.as_mut_ptr()) == 0 {
            let stat = stat.assume_init();
            
            stat.f_bavail as i64 * stat.f_frsize as i64
        } else {
            if let Some(parent) = std::path::Path::new(path).parent() {
                if let Some(parent_str) = parent.to_str() {
                    if parent_str != path && !parent_str.is_empty() {
                        return get_free_space(parent_str);
                    }
                }
            }
            0
        }
    }
}

// ISPRAVLJENA funkcija skraćivanja - početak...kraj
fn smart_truncate_path(path: &str, max_length: usize) -> String {
    if path.len() <= max_length {
        return path.to_string();
    }

    if max_length < 10 {
        return "...".to_string();
    }

    // Jednostavno: početak + ... + kraj
    // Podeli dostupnu dužinu na pola (minus 3 za ...)
    let available = max_length.saturating_sub(3); // -3 za "..."
    let start_len = available / 2;
    let end_len = available - start_len;

    // Po znakovima, ne bajtovima (ranije `&path[..n]` → pad na putanji sa č / ш)
    let chars: Vec<char> = path.chars().collect();
    let start: String = chars.iter().take(start_len).collect();
    let end: String = if chars.len() > end_len {
        chars[chars.len() - end_len..].iter().collect()
    } else {
        String::new()
    };

    format!("{}...{}", start, end)
}

// Kombinuj putanju i free space u subtitle - ISPRAVKA: dodato "free"
fn format_path_subtitle(path: &str, free_space: i64) -> String {
    let free_space_text = if free_space > 0 {
        format!(" • 📁 {} free", crate::utils::format_size(free_space)) // DODANO "free"
    } else {
        String::new()
    };

    // Maksimalno 60 karaktera za subtitle
    let available_for_path = 60usize.saturating_sub(free_space_text.len());
    let truncated_path = smart_truncate_path(path, available_for_path);

    format!("{}{}", truncated_path, free_space_text)
}

pub fn show_preferences(window: &libadwaita::ApplicationWindow, config: Rc<RefCell<AppConfig>>) {
    // Fiksna širina; visinu ne postavljamo — AdwDialog koristi prirodnu visinu
    // sadržaja (koliko redovi traže) i ograničava je na prozor. Znači: nema
    // praznog prostora dole, a smanjuje se kad je prozor manji od sadržaja.
    let dialog = libadwaita::PreferencesDialog::builder()
        .title("Settings")
        // Tabovi su gore samo iznad 110pt po strani (4 × 110pt = 587 px), inače padnu na dno
        .content_width(620)
        .build();
    dialog.add_css_class("settings-dialog");

    // General Page
    let general_page = libadwaita::PreferencesPage::new();
    general_page.set_title("General");
    general_page.set_icon_name(Some("preferences-system-symbolic"));

    // Appearance Page
    let appearance_page = libadwaita::PreferencesPage::new();
    appearance_page.set_title("Appearance");
    appearance_page.set_icon_name(Some("applications-graphics-symbolic"));

    let appearance_group = libadwaita::PreferencesGroup::new();
    appearance_group.set_title("Style");
    let theme = config.borrow().theme.clone();
    appearance_group.add(&crate::ui::theme_picker::theme_picker(&theme, {
        let config = config.clone();
        move |theme| {
            config.borrow_mut().theme = theme.to_string();
            libadwaita::StyleManager::default().set_color_scheme(match theme {
                "light" => libadwaita::ColorScheme::ForceLight,
                "dark" => libadwaita::ColorScheme::ForceDark,
                _ => libadwaita::ColorScheme::Default,
            });
        }
    }));
    appearance_page.add(&appearance_group);

    // Izgled Tabs nema Properties dijalog — tabovi u sidebar-u prate izbor u listi
    let single_click_row = libadwaita::SwitchRow::builder()
        .title("Open properties with single click")
        .active(config.borrow().single_click_open)
        .build();
    let update_single_click = |row: &libadwaita::SwitchRow, layout: SidebarLayout| {
        let classic = layout == SidebarLayout::Classic;
        row.set_sensitive(classic);
        row.set_subtitle(if classic {
            "Off: double click opens properties (default)"
        } else {
            "Only for the Classic sidebar — Tabs always shows the selected torrent"
        });
    };
    update_single_click(&single_click_row, sidebar_layout::current());

    // Izgled bočne trake (ui/sidebar_layout.rs): slike i dugme u zaglavlju
    let sidebar_group = libadwaita::PreferencesGroup::new();
    sidebar_group.set_title("Sidebar");
    sidebar_group.set_description(Some(
        "Classic: overview of the session and the torrent. Tabs: properties of the selected torrent, always there.",
    ));
    sidebar_group.add(&crate::ui::layout_picker::layout_picker(sidebar_layout::current(), {
        let row = single_click_row.downgrade();
        move |layout| {
            sidebar_layout::set_layout(layout);
            if let Some(row) = row.upgrade() {
                update_single_click(&row, layout);
            }
        }
    }));
    appearance_page.add(&sidebar_group);

    let layout_button_row = libadwaita::SwitchRow::builder()
        .title("Layout button in the header bar")
        .subtitle("Classic / Tabs with one click. Off: the layout is changed only here")
        .active(config.borrow().show_layout_button)
        .build();
    layout_button_row.connect_active_notify({
        let config = config.clone();
        move |row| {
            config.borrow_mut().show_layout_button = row.is_active();
            sidebar_layout::set_button_shown(row.is_active());
        }
    });

    // Pločice iznad liste (ui/tiles.rs)
    let tiles_row = libadwaita::SwitchRow::builder()
        .title("Overview above the list")
        .subtitle("Speeds, time left and today's transfer. Off: speeds are in the sidebar and the status bar")
        .active(config.borrow().show_tiles)
        .build();
    tiles_row.connect_active_notify({
        let config = config.clone();
        move |row| {
            config.borrow_mut().show_tiles = row.is_active();
            crate::ui::tiles::set_shown(row.is_active());
        }
    });
    let overview_group = libadwaita::PreferencesGroup::new();
    overview_group.add(&layout_button_row);
    overview_group.add(&tiles_row);
    appearance_page.add(&overview_group);

    // Trackeri i port sakriveni u „What to fix“ (ui/fixes.rs)
    let hidden = config.borrow().hidden_problems.clone();
    let hidden_group = libadwaita::PreferencesGroup::builder().title("What to Fix").visible(!hidden.is_empty()).build();
    if !hidden.is_empty() {
        let hidden_row = libadwaita::ActionRow::builder()
            .title("Hidden problems")
            .subtitle(torrenter_core::fixes::hidden_text(&hidden))
            .build();
        let show_button = gtk::Button::builder().label("Show Again").valign(gtk::Align::Center).build();
        show_button.connect_clicked({
            let config = config.clone();
            let group = hidden_group.downgrade();
            move |_| {
                config.borrow_mut().hidden_problems.clear();
                if let Some(group) = group.upgrade() {
                    group.set_visible(false);
                }
                crate::ui::torrent_list::trigger_immediate_refresh();
            }
        });
        hidden_row.add_suffix(&show_button);
        hidden_group.add(&hidden_row);
    }

    // Interaction Group — single vs double click za otvaranje properties
    let interaction_group = libadwaita::PreferencesGroup::new();
    interaction_group.set_title("Interaction");
    interaction_group.set_description(Some("How the torrent list responds to clicks"));

    single_click_row.connect_active_notify({
        let config = config.clone();
        move |switch| {
            let enabled = switch.is_active();
            config.borrow_mut().single_click_open = enabled;
            // Primeni odmah (bez restarta)
            crate::ui::torrent_list::types::set_single_click_open(enabled);
        }
    });

    interaction_group.add(&single_click_row);
    general_page.add(&interaction_group);
    general_page.add(&crate::ui::site_panel::sites_group());

    // Background — zatvaranje prozora: izlaz ili tray ikonica
    let background_group = libadwaita::PreferencesGroup::new();
    background_group.set_title("Background");
    let close_row = libadwaita::SwitchRow::builder()
        .title("Keep running in the tray")
        .build();
    let tray_available = crate::tray::is_available();
    close_row.set_active(config.borrow().close_to_tray && tray_available);
    if tray_available {
        close_row.set_subtitle(
            "Closing the window keeps torrents downloading — click the tray icon to open it again",
        );
    } else {
        close_row.set_sensitive(false);
        close_row.set_subtitle("Needs a system tray — on GNOME, the AppIndicator extension");
    }
    close_row.connect_active_notify({
        let config = config.clone();
        move |row| {
            let to_tray = row.is_active();
            config.borrow_mut().close_to_tray = to_tray;
            if to_tray {
                crate::tray::start();
            } else {
                crate::tray::stop();
            }
        }
    });
    background_group.add(&close_row);
    general_page.add(&background_group);

    // Transmission Connection Group
    let connection_group = libadwaita::PreferencesGroup::new();
    connection_group.set_title("Transmission");
    connection_group.set_description(Some("The daemon that downloads the torrents"));

    let url_entry = libadwaita::EntryRow::builder()
        .title("Transmission URL")
        .text(&config.borrow().transmission_url)
        .build();

    let config_clone = config.clone();
    url_entry.connect_changed(move |entry| {
        config_clone.borrow_mut().transmission_url = entry.text().to_string();
        crate::config::set_transmission_url(&entry.text());
    });

    connection_group.add(&url_entry);

    let test_row = libadwaita::ActionRow::builder()
        .title("Test Connection")
        .subtitle("Check if daemon responds")
        .css_classes(["dot-subtitle"])
        .build();

    let test_button = gtk::Button::builder()
        .label("Test")
        .valign(gtk::Align::Center)
        .build();

    test_button.connect_clicked({
        let config = config.clone();
        let test_row = test_row.clone();
        move |button| {
            button.set_sensitive(false);
            button.set_label("Testing...");
            test_row.set_subtitle("Testing connection…");
            crate::ui::set_status_dot(&test_row, Some(Dot::Unknown));

            let transmission_url = config.borrow().transmission_url.clone();
            let button = button.clone();
            let test_row = test_row.clone();

            gtk::glib::spawn_future_local(async move {
                // Na TOKIO_RUNTIME sa timeout-om — GTK ostaje responzivan, a daemon
                // koji visi ne ostavlja dugme zauvek na "Testing..."
                let result = crate::run_on_tokio(async move {
                    let mut client = get_transmission_client(&transmission_url)?;
                    let result = tokio::time::timeout(
                        std::time::Duration::from_secs(5),
                        client.test_connection(),
                    )
                    .await
                    .unwrap_or(Ok(false));
                    if let Some(session_id) = &client.session_id {
                        update_client_session_id(&transmission_url, session_id.clone());
                    }
                    result
                })
                .await
                .unwrap_or_else(|| Err(anyhow::anyhow!("Tokio task failed")));

                button.set_sensitive(true);
                button.set_label("Test");

                let connected = matches!(result, Ok(true));
                test_row.set_subtitle(if connected { "Connection successful" } else { "Connection failed" });
                crate::ui::set_status_dot(&test_row, Some(Some(connected).into()));
            });
        }
    });

    test_row.add_suffix(&test_button);
    connection_group.add(&test_row);
    general_page.add(&connection_group);
    general_page.add(&hidden_group);

    // DHT Settings Group
    let dht_group = libadwaita::PreferencesGroup::new();
    dht_group.set_title("Peer Discovery");
    dht_group.set_description(Some("DHT and PEX settings for finding peers"));

    let dht_row = libadwaita::SwitchRow::builder()
        .title("Enable DHT")
        .subtitle("Improve peer discovery and connection speeds")
        .build();

    {
        let config_borrow = config.borrow();
        dht_row.set_active(config_borrow.dht_enabled);
    }

    dht_row.connect_active_notify({
        let config = config.clone();
        move |switch| {
            let enabled = switch.is_active();
            config.borrow_mut().dht_enabled = enabled;
            session_set("DHT", serde_json::json!({ "dht-enabled": enabled }));
        }
    });

    dht_group.add(&dht_row);

    let pex_row = libadwaita::SwitchRow::builder()
        .title("Enable PEX")
        .subtitle("Peer Exchange — share peer lists between connected peers")
        .build();

    {
        let config_borrow = config.borrow();
        pex_row.set_active(config_borrow.pex_enabled);
    }

    pex_row.connect_active_notify({
        let config = config.clone();
        move |switch| {
            let enabled = switch.is_active();
            config.borrow_mut().pex_enabled = enabled;
            session_set("PEX", serde_json::json!({ "pex-enabled": enabled }));
        }
    });

    dht_group.add(&pex_row);
    // Downloading Page
    let downloading_page = libadwaita::PreferencesPage::new();
    downloading_page.set_title("Downloads");
    downloading_page.set_icon_name(Some("folder-download-symbolic"));

    // Dok vrednosti ne stignu od daemona (session-get na kraju), `loading` sprečava da
    // programsko postavljanje vrednosti pošalje RPC nazad
    let loading = Rc::new(std::cell::Cell::new(true));

    // Download Location Group
    let location_group = libadwaita::PreferencesGroup::new();
    location_group.set_title("New Torrents");

    let download_dir_row = libadwaita::ActionRow::builder()
        .title("Download Directory")
        .subtitle("Where to store downloaded torrents")
        .build();

    let dir_button = gtk::Button::builder()
        .label("Browse...")
        .valign(gtk::Align::Center)
        .build();

    // Setup inicial display
    {
        let config_borrow = config.borrow();

        // Kombinuj skraćenu putanju + free space u subtitle
        let path_str = config_borrow.download_dir.to_string_lossy();
        let free_space = get_free_space(&path_str);
        let subtitle = format_path_subtitle(&path_str, free_space);
        download_dir_row.set_subtitle(&subtitle);

        // Puna putanja u tooltip
        download_dir_row.set_tooltip_text(Some(&path_str));
    }

    dir_button.connect_clicked({
        let window = window.clone();
        let config = config.clone();
        let download_dir_row = download_dir_row.clone();
        move |_button| {
            let file_dialog = gtk::FileDialog::builder()
                .title("Select download directory")
                .modal(true)
                .build();

            let config = config.clone();
            let download_dir_row = download_dir_row.clone();
            let window_ref = window.clone();
            file_dialog.select_folder(Some(&window_ref), gtk::gio::Cancellable::NONE, move |result| {
                if let Ok(folder) = result {
                    if let Some(new_path) = folder.path() {
                        // Kombinuj skraćenu putanju + free space u subtitle
                        let path_str = new_path.to_string_lossy();
                        let free_space = get_free_space(&path_str);
                        let subtitle = format_path_subtitle(&path_str, free_space);
                        download_dir_row.set_subtitle(&subtitle);

                        // Puna putanja u tooltip
                        download_dir_row.set_tooltip_text(Some(&path_str));

                        config.borrow_mut().download_dir = new_path.clone();

                        if let Err(e) = config.borrow().save() {
                            eprintln!("Failed to save config after directory change: {}", e);
                        }

                        let new_path_str = new_path.to_string_lossy().to_string();
                        session_set(
                            "download directory",
                            serde_json::json!({ "download-dir": new_path_str }),
                        );
                    }
                }
            });
        }
    });

    download_dir_row.add_suffix(&dir_button);
    location_group.add(&download_dir_row);

    // Bez veze, ili uz Transmission stariji od 4.1, red ostaje neaktivan
    let order_row = libadwaita::SwitchRow::builder()
        .title(torrenter_core::play::ORDER_TITLE)
        .subtitle(torrenter_core::play::ORDER_ALL_ABOUT)
        .tooltip_text(torrenter_core::play::ORDER_TIP)
        .sensitive(false)
        .build();
    order_row.connect_active_notify({
        let loading = loading.clone();
        move |row| {
            if !loading.get() {
                session_set("download in order", serde_json::json!({ "sequential_download": row.is_active() }));
            }
        }
    });
    location_group.add(&order_row);
    downloading_page.add(&location_group);

    // Speed Limits Group
    let speed_group = libadwaita::PreferencesGroup::new();
    speed_group.set_title("Speed Limits");

    let dl_speed_enabled = libadwaita::SwitchRow::builder()
        .title("Limit download speed")
        .subtitle("Enable download speed limiting")
        .build();

    {
        let config_borrow = config.borrow();
        dl_speed_enabled.set_active(config_borrow.download_speed_enabled);
    }

    dl_speed_enabled.connect_active_notify({
        let config = config.clone();
        move |switch| {
            config.borrow_mut().download_speed_enabled = switch.is_active();
        }
    });

    speed_group.add(&dl_speed_enabled);

    let dl_speed_row = libadwaita::EntryRow::builder()
        .title("Download speed limit (KB/s)")
        .text(config.borrow().max_download_speed.to_string())
        .build();

    let config_for_callback = config.clone();
    dl_speed_row.connect_changed(move |entry_row| {
        let text = entry_row.text();
        if let Ok(value) = text.parse::<u32>() {
            if (1..=999999).contains(&value) {
                config_for_callback.borrow_mut().max_download_speed = value;
                entry_row.remove_css_class("error");
            } else {
                entry_row.add_css_class("error");
            }
        } else if !text.is_empty() {
            entry_row.add_css_class("error");
        }
    });

    speed_group.add(&dl_speed_row);

    let ul_speed_enabled = libadwaita::SwitchRow::builder()
        .title("Limit upload speed")
        .subtitle("Enable upload speed limiting")
        .build();

    {
        let config_borrow = config.borrow();
        ul_speed_enabled.set_active(config_borrow.upload_speed_enabled);
    }

    ul_speed_enabled.connect_active_notify({
        let config = config.clone();
        move |switch| {
            config.borrow_mut().upload_speed_enabled = switch.is_active();
        }
    });

    speed_group.add(&ul_speed_enabled);

    let ul_speed_row = libadwaita::EntryRow::builder()
        .title("Upload speed limit (KB/s)")
        .text(config.borrow().max_upload_speed.to_string())
        .build();

    let config_for_ul_callback = config.clone();
    ul_speed_row.connect_changed(move |entry_row| {
        let text = entry_row.text();
        if let Ok(value) = text.parse::<u32>() {
            if (1..=999999).contains(&value) {
                config_for_ul_callback.borrow_mut().max_upload_speed = value;
                entry_row.remove_css_class("error");
            } else {
                entry_row.add_css_class("error");
            }
        } else if !text.is_empty() {
            entry_row.add_css_class("error");
        }
    });

    speed_group.add(&ul_speed_row);
    downloading_page.add(&speed_group);

    // ===== QUEUE & NETWORK SETTINGS (iz daemona) =====
    // Vrednosti stižu async (session-get na TOKIO_RUNTIME) — dijalog se otvara odmah,
    // umesto da GTK čeka dva sinhrona session-get-a (ranije: `.join()`, bez timeout-a).
    // Dok vrednosti ne stignu grupe su neaktivne (vidi `loading`).

    // Turtle Limits (kornjača) — vrednosti su u daemonu (alt-speed-down / -up),
    // uključuje se u meniju brzina u statusnoj traci
    let alt_group = libadwaita::PreferencesGroup::new();
    alt_group.set_title("Turtle Limits");
    alt_group.set_description(Some(
        "Used while Turtle is on, never higher than the limits above",
    ));
    alt_group.set_sensitive(false);
    let alt_down_row = libadwaita::EntryRow::builder()
        .title("Turtle download limit (KB/s)")
        .input_purpose(gtk::InputPurpose::Digits)
        .build();
    let alt_up_row = libadwaita::EntryRow::builder()
        .title("Turtle upload limit (KB/s)")
        .input_purpose(gtk::InputPurpose::Digits)
        .build();
    for (row, key) in [(&alt_down_row, "alt-speed-down"), (&alt_up_row, "alt-speed-up")] {
        let loading = loading.clone();
        let config = config.clone();
        let pending: Debounce = Default::default();
        row.connect_changed(move |entry| {
            let text = entry.text();
            let cap = speed_limit::turtle_cap(&config.borrow());
            let cap = if key == "alt-speed-down" { cap.0 } else { cap.1 }.unwrap_or(speed_limit::MAX);
            match text.parse::<u32>() {
                Ok(value) if (1..=cap).contains(&value) => {
                    entry.remove_css_class("error");
                    if !loading.get() {
                        debounce(&pending, move || {
                            session_set("alternative speed limit", serde_json::json!({ key: value }));
                            // tooltip kornjače dobija nove vrednosti
                            crate::ui::torrent_list::trigger_immediate_refresh();
                        });
                    }
                }
                _ => {
                    cancel_debounce(&pending);
                    if !text.is_empty() {
                        entry.add_css_class("error");
                    }
                }
            }
        });
    }
    // Obični limit je promenjen: kornjača možda više nije ispravna, ili je tek sad postala
    let recheck = {
        let rows = [alt_down_row.clone(), alt_up_row.clone()];
        let pending: Debounce = Default::default();
        move || {
            let rows = rows.clone();
            debounce(&pending, move || {
                for row in rows.iter().filter(|r| !r.text().is_empty()) {
                    row.emit_by_name::<()>("changed", &[]);
                }
            });
        }
    };
    for row in [&dl_speed_row, &ul_speed_row] {
        let recheck = recheck.clone();
        row.connect_changed(move |_| recheck());
    }
    for switch in [&dl_speed_enabled, &ul_speed_enabled] {
        let recheck = recheck.clone();
        switch.connect_active_notify(move |_| recheck());
    }
    alt_group.add(&alt_down_row);
    alt_group.add(&alt_up_row);
    downloading_page.add(&alt_group);

    // Seeding: važi za torrente koji u Properties › Limits nemaju svoju vrednost
    let seeding_group = libadwaita::PreferencesGroup::builder()
        .title("Seeding")
        .description("How much of a torrent's size to upload before it stops")
        .sensitive(false)
        .build();
    let seed_goal_row = crate::ui::seed_goal::SeedGoalRow::new(&SeedGoal::ALL[1..], None, |goal| {
        session_set("seeding goal", goal.session_arguments());
    });
    seeding_group.add(&seed_goal_row.row);
    downloading_page.add(&seeding_group);

    // Queue Management Group
    let queue_group = libadwaita::PreferencesGroup::new();
    queue_group.set_title("Queue Management");
    queue_group.set_description(Some(
        "Control how many torrents can download simultaneously",
    ));
    queue_group.set_sensitive(false);

    // Download Queue Switch
    let dl_queue_switch_row = libadwaita::SwitchRow::builder()
        .title("Limit Active Downloads")
        .subtitle("Automatically queue downloads when limit is reached")
        .build();

    // Download Queue Size Entry
    let dl_queue_size_row = libadwaita::EntryRow::builder()
        .title("Maximum Active Downloads")
        .build();

    dl_queue_switch_row.connect_active_notify({
        let loading = loading.clone();
        let dl_queue_size_row = dl_queue_size_row.clone();
        move |switch| {
            let enabled = switch.is_active();
            dl_queue_size_row.set_sensitive(enabled);
            if loading.get() {
                return;
            }
            // Samo enabled — veličina reda ostaje kakva jeste (ranije se resetovala na 5)
            session_set(
                "download queue",
                serde_json::json!({ "download-queue-enabled": enabled }),
            );
        }
    });

    dl_queue_size_row.connect_changed({
        let loading = loading.clone();
        let pending: Debounce = Default::default();
        move |entry| {
            let text = entry.text();
            match text.parse::<u32>() {
                Ok(value) if (1..=20).contains(&value) => {
                    entry.remove_css_class("error");
                    if !loading.get() {
                        debounce(&pending, move || {
                            session_set(
                                "download queue size",
                                serde_json::json!({ "download-queue-size": value }),
                            )
                        });
                    }
                }
                _ => {
                    cancel_debounce(&pending);
                    if !text.is_empty() {
                        entry.add_css_class("error");
                    }
                }
            }
        }
    });

    queue_group.add(&dl_queue_switch_row);
    queue_group.add(&dl_queue_size_row);
    downloading_page.add(&queue_group);

    dialog.add(&general_page);
    dialog.add(&appearance_page);
    dialog.add(&downloading_page);

    // Network Page
    let network_page = libadwaita::PreferencesPage::new();
    network_page.set_title("Network");
    network_page.set_icon_name(Some("network-wired-symbolic"));
    network_page.add(&dht_group);

    // 1. Connection Encryption Group
    let encryption_group = libadwaita::PreferencesGroup::new();
    encryption_group.set_title("Connection Encryption");
    encryption_group.set_description(Some("BitTorrent Protocol Encryption for improved privacy"));
    encryption_group.set_sensitive(false);

    let encryption_row = libadwaita::ComboRow::builder()
        .title("Encryption Mode")
        .build();

    let encryption_model = gtk::StringList::new(&["Prefer", "Require", "Tolerate"]);
    encryption_row.set_model(Some(&encryption_model));

    encryption_row.connect_selected_notify({
        let loading = loading.clone();
        move |combo| {
            if loading.get() {
                return;
            }
            let mode = match combo.selected() {
                1 => "required",
                2 => "tolerated",
                _ => "preferred",
            };
            session_set("encryption mode", serde_json::json!({ "encryption": mode }));
        }
    });

    encryption_group.add(&encryption_row);
    network_page.add(&encryption_group);

    // 2. Listening Port Group
    let port_group = libadwaita::PreferencesGroup::new();
    port_group.set_title("Listening Port");
    port_group.set_description(Some("Port used for incoming peer connections"));
    port_group.set_sensitive(false);

    let port_row = libadwaita::EntryRow::builder()
        .title("Port")
        .build();

    port_row.connect_changed({
        let loading = loading.clone();
        let pending: Debounce = Default::default();
        move |entry| {
            let text = entry.text();
            match text.parse::<u16>() {
                Ok(port) if port >= 1 => {
                    entry.remove_css_class("error");
                    if !loading.get() {
                        // Samo port — "Random Port" ostaje kakav jeste (ranije se gasio)
                        debounce(&pending, move || {
                            session_set("peer port", serde_json::json!({ "peer-port": port }));
                            crate::ui::port_status::check_soon();
                        });
                    }
                }
                _ => {
                    cancel_debounce(&pending);
                    if !text.is_empty() {
                        entry.add_css_class("error");
                    }
                }
            }
        }
    });

    let random_port_row = libadwaita::SwitchRow::builder()
        .title("Random Port")
        .subtitle("Select a random port on each session startup")
        .build();

    random_port_row.connect_active_notify({
        let loading = loading.clone();
        move |switch| {
            if loading.get() {
                return;
            }
            // Samo random flag — port ostaje kakav jeste (ranije se resetovao na 51413)
            session_set(
                "random port",
                serde_json::json!({ "peer-port-random-on-start": switch.is_active() }),
            );
            crate::ui::port_status::check_soon();
        }
    });

    let port_forwarding_row = libadwaita::SwitchRow::builder()
        .title("Port Forwarding")
        .subtitle("Try using UPnP/NAT-PMP for automatic port forwarding")
        .build();

    port_forwarding_row.connect_active_notify({
        let loading = loading.clone();
        move |switch| {
            if loading.get() {
                return;
            }
            session_set(
                "port forwarding",
                serde_json::json!({ "port-forwarding-enabled": switch.is_active() }),
            );
            crate::ui::port_status::check_soon();
        }
    });

    // Da li je port dostupan spolja (i u Properties › Health). Proverava se tek kad se
    // strana prikaže, jer test pita spoljni server.
    let port_status_row = libadwaita::ActionRow::builder()
        .title("Port Status")
        .subtitle("Checking…")
        .build();
    let port_check_button = gtk::Button::builder()
        .icon_name("view-refresh-symbolic")
        .tooltip_text("Check again")
        .valign(gtk::Align::Center)
        .build();
    port_check_button.add_css_class("flat");
    port_status_row.add_css_class("dot-subtitle");
    port_status_row.add_suffix(&port_check_button);
    port_check_button.connect_clicked(|_| crate::ui::port_status::check());
    port_status_row.connect_map(|_| crate::ui::port_status::check_if_old());
    crate::ui::port_status::listen({
        let row = port_status_row.downgrade();
        let button = port_check_button.downgrade();
        move |state| {
            let (Some(row), Some(button)) = (row.upgrade(), button.upgrade()) else { return false };
            row.set_subtitle(&match state.status {
                _ if state.checking => "Checking…".to_string(),
                Some(status) => status.text(),
                None => "Could not check".to_string(),
            });
            crate::ui::set_status_dot(&row, Some(state.dot()));
            button.set_sensitive(!state.checking);
            true
        }
    });

    port_group.add(&port_row);
    port_group.add(&port_status_row);
    port_group.add(&random_port_row);
    port_group.add(&port_forwarding_row);
    network_page.add(&port_group);

    // 3. Peer Limits Group
    let peer_group = libadwaita::PreferencesGroup::new();
    peer_group.set_title("Peer Limits");
    peer_group.set_description(Some("Control maximum number of peer connections"));
    peer_group.set_sensitive(false);

    let max_peers_torrent_row = libadwaita::EntryRow::builder()
        .title("Maximum Peers per Torrent")
        .build();

    let max_peers_overall_row = libadwaita::EntryRow::builder()
        .title("Maximum Peers Overall")
        .build();

    // Svaki red šalje SAMO svoje polje (ranije je drugi limit resetovan na 50/200)
    for (row, field, what) in [
        (&max_peers_torrent_row, "peer-limit-per-torrent", "max peers per torrent"),
        (&max_peers_overall_row, "peer-limit-global", "max peers overall"),
    ] {
        let loading = loading.clone();
        let pending: Debounce = Default::default();
        row.connect_changed(move |entry| {
            let text = entry.text();
            match text.parse::<u32>() {
                Ok(value) if value >= 1 => {
                    entry.remove_css_class("error");
                    if !loading.get() {
                        debounce(&pending, move || {
                            session_set(what, serde_json::json!({ field: value }))
                        });
                    }
                }
                _ => {
                    cancel_debounce(&pending);
                    if !text.is_empty() {
                        entry.add_css_class("error");
                    }
                }
            }
        });
    }

    peer_group.add(&max_peers_torrent_row);
    peer_group.add(&max_peers_overall_row);
    network_page.add(&peer_group);

    dialog.add(&network_page);

    // Jedan session-get za Queue + Network (ranije dva sinhrona)
    {
        let url = crate::config::transmission_url();
        let loading = loading.clone();
        let groups = [
            alt_group.clone(),
            seeding_group.clone(),
            queue_group.clone(),
            encryption_group.clone(),
            port_group.clone(),
            peer_group.clone(),
        ];
        let order_row = order_row.clone();
        let dl_queue_switch_row = dl_queue_switch_row.clone();
        let dl_queue_size_row = dl_queue_size_row.clone();
        let encryption_row = encryption_row.clone();
        let port_row = port_row.clone();
        let random_port_row = random_port_row.clone();
        let port_forwarding_row = port_forwarding_row.clone();
        let max_peers_torrent_row = max_peers_torrent_row.clone();
        let max_peers_overall_row = max_peers_overall_row.clone();
        let alt_down_row = alt_down_row.clone();
        let alt_up_row = alt_up_row.clone();

        gtk::glib::spawn_future_local(async move {
            let result = crate::run_on_tokio(async move {
                let mut client = get_transmission_client(&url)?;
                let result = tokio::time::timeout(
                    std::time::Duration::from_secs(5),
                    client.get_session_settings(),
                )
                .await
                .unwrap_or_else(|_| Err(anyhow::anyhow!("Transmission did not respond within 5 s")));
                if let Some(session_id) = &client.session_id {
                    update_client_session_id(&url, session_id.clone());
                }
                result
            })
            .await
            .unwrap_or_else(|| Err(anyhow::anyhow!("Tokio task failed")));

            match result {
                Ok(settings) => {
                    order_row.set_active(settings.sequential_download == Some(true));
                    order_row.set_sensitive(settings.sequential_download.is_some());
                    dl_queue_switch_row.set_active(settings.download_queue_enabled);
                    dl_queue_size_row.set_text(&settings.download_queue_size.to_string());
                    dl_queue_size_row.set_sensitive(settings.download_queue_enabled);
                    encryption_row.set_selected(match settings.encryption.as_str() {
                        "required" => 1,
                        "tolerated" => 2,
                        _ => 0,
                    });
                    port_row.set_text(&settings.peer_port.to_string());
                    random_port_row.set_active(settings.peer_port_random);
                    port_forwarding_row.set_active(settings.port_forwarding_enabled);
                    max_peers_torrent_row.set_text(&settings.peer_limit_per_torrent.to_string());
                    max_peers_overall_row.set_text(&settings.peer_limit_global.to_string());
                    alt_down_row.set_text(&settings.alt_speed_down.to_string());
                    alt_up_row.set_text(&settings.alt_speed_up.to_string());
                    seed_goal_row.set(Some(SeedGoal::from_session(settings.seed_ratio_limited, settings.seed_ratio_limit)));

                    loading.set(false);
                    for group in &groups {
                        group.set_sensitive(true);
                    }
                    println!("✅ Loaded session settings from daemon");
                }
                Err(e) => {
                    // Bez veze sa daemonom izmene ionako ne bi prošle — grupe ostaju neaktivne
                    eprintln!("⚠️ Could not load session settings: {}", e);
                    for group in &groups {
                        group.set_description(Some("Not available — Transmission is not connected"));
                    }
                }
            }
        });
    }

    let config_clone = config.clone();
    dialog.connect_closed(move |_| {
        match config_clone.borrow().save() {
            Ok(_) => println!("✅ Config saved successfully when closing settings"),
            Err(e) => eprintln!("❌ Failed to save config: {}", e),
        }

        // Apply speed limits (non-blocking, spawns on global runtime)
        {
            let config_borrow = config_clone.borrow();
            apply_speed_limits_to_transmission(&config_borrow);
        }
        crate::ui::speed_menu::sync_speed_menu();
    });

    dialog.present(Some(window));
}
