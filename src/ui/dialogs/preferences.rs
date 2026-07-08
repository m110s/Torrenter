use gtk::prelude::*;
use libadwaita::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

use crate::config::AppConfig;
use crate::{
    apply_speed_limits_to_transmission, get_transmission_client, update_client_session_id,
};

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
            let free_space = stat.f_bavail as i64 * stat.f_frsize as i64;
            free_space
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

    let start = &path[..start_len.min(path.len())];
    let end = if path.len() > end_len {
        &path[path.len() - end_len..]
    } else {
        ""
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
    // Fiksna širina; visina prati veličinu prozora.
    // AdwDialog nikad ne može biti veći od prozora, pa veliki content_height znači
    // da je visina uvek ograničena na prozor → dinamički se menja pri resize-u.
    let dialog = libadwaita::PreferencesDialog::builder()
        .title("Settings")
        .content_width(514)
        .content_height(10000)
        .build();

    // General Page
    let general_page = libadwaita::PreferencesPage::new();
    general_page.set_title("General");
    general_page.set_icon_name(Some("preferences-system-symbolic"));

    // Appearance Group - IDENTIČNA KOPIJA File Controls Group
    let appearance_group = libadwaita::PreferencesGroup::new();
    appearance_group.set_title("Appearance");
    appearance_group.set_description(Some("Choose application theme"));

    let controls_row = libadwaita::ActionRow::new();

    // Main horizontal container - 3 dugmeta identično kao File Controls
    let controls_container = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    controls_container.set_homogeneous(true); // Jednaka širina svih dugmića
    controls_container.set_margin_start(8);
    controls_container.set_margin_end(8);
    controls_container.set_margin_top(8);
    controls_container.set_margin_bottom(8);

    // Light dugme
    let light_button = gtk::Button::with_label("Light");
    light_button.add_css_class("flat");
    light_button.set_tooltip_text(Some("Light theme"));

    // Auto dugme
    let auto_button = gtk::Button::with_label("Auto");
    auto_button.add_css_class("flat");
    auto_button.set_tooltip_text(Some("Follow system theme"));

    // Dark dugme
    let dark_button = gtk::Button::with_label("Dark");
    dark_button.add_css_class("flat");
    dark_button.set_tooltip_text(Some("Dark theme"));

    // Set initial selection - blago siva pozadina umesto flat
    {
        let config_borrow = config.borrow();
        match config_borrow.theme.as_str() {
            "light" => {
                light_button.remove_css_class("flat");
                // Ostavi bez dodatnih klasa - default izgled sa blagom pozadinom
            }
            "auto" => {
                auto_button.remove_css_class("flat");
                // Ostavi bez dodatnih klasa - default izgled sa blagom pozadinom
            }
            "dark" => {
                dark_button.remove_css_class("flat");
                // Ostavi bez dodatnih klasa - default izgled sa blagom pozadinom
            }
            _ => {
                auto_button.remove_css_class("flat");
                // Ostavi bez dodatnih klasa - default izgled sa blagom pozadinom
            }
        };
    }

    // Light button callback
    light_button.connect_clicked({
        let config = config.clone();
        let light_button = light_button.clone();
        let auto_button = auto_button.clone();
        let dark_button = dark_button.clone();
        move |_| {
            config.borrow_mut().theme = "light".to_string();

            // Update button styles - blago siva pozadina za selektovan
            light_button.remove_css_class("flat");
            // Ostavi bez dodatnih klasa - default izgled sa blagom pozadinom

            auto_button.add_css_class("flat");

            dark_button.add_css_class("flat");

            // Apply theme immediately
            let style_manager = libadwaita::StyleManager::default();
            style_manager.set_color_scheme(libadwaita::ColorScheme::ForceLight);

            println!("✅ Theme changed to: light");
        }
    });

    auto_button.connect_clicked({
        let config = config.clone();
        let light_button = light_button.clone();
        let auto_button = auto_button.clone();
        let dark_button = dark_button.clone();
        move |_| {
            config.borrow_mut().theme = "auto".to_string();

            // Update button styles - blago siva pozadina za selektovan
            light_button.add_css_class("flat");

            auto_button.remove_css_class("flat");
            // Ostavi bez dodatnih klasa - default izgled sa blagom pozadinom

            dark_button.add_css_class("flat");

            // Apply theme immediately
            let style_manager = libadwaita::StyleManager::default();
            style_manager.set_color_scheme(libadwaita::ColorScheme::Default);

            println!("✅ Theme changed to: auto");
        }
    });

    dark_button.connect_clicked({
        let config = config.clone();
        let light_button = light_button.clone();
        let auto_button = auto_button.clone();
        let dark_button = dark_button.clone();
        move |_| {
            config.borrow_mut().theme = "dark".to_string();

            // Update button styles - blago siva pozadina za selektovan
            light_button.add_css_class("flat");

            auto_button.add_css_class("flat");

            dark_button.remove_css_class("flat");
            // Ostavi bez dodatnih klasa - default izgled sa blagom pozadinom

            // Apply theme immediately
            let style_manager = libadwaita::StyleManager::default();
            style_manager.set_color_scheme(libadwaita::ColorScheme::ForceDark);

            println!("✅ Theme changed to: dark");
        }
    });

    // Dodaj dugmiće u container
    controls_container.append(&light_button);
    controls_container.append(&auto_button);
    controls_container.append(&dark_button);

    controls_row.set_child(Some(&controls_container));
    appearance_group.add(&controls_row);
    general_page.add(&appearance_group);

    // Interaction Group — single vs double click za otvaranje properties
    let interaction_group = libadwaita::PreferencesGroup::new();
    interaction_group.set_title("Interaction");
    interaction_group.set_description(Some("How the torrent list responds to clicks"));

    let single_click_row = libadwaita::SwitchRow::builder()
        .title("Open properties with single click")
        .subtitle("Off: double click opens properties (default)")
        .build();

    {
        let config_borrow = config.borrow();
        single_click_row.set_active(config_borrow.single_click_open);
    }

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

    // Transmission Connection Group
    let connection_group = libadwaita::PreferencesGroup::new();
    connection_group.set_title("Connection");
    connection_group.set_description(Some("Configure connection to Transmission daemon"));

    let url_entry = libadwaita::EntryRow::builder()
        .title("Transmission URL")
        .text(&config.borrow().transmission_url)
        .build();

    let config_clone = config.clone();
    url_entry.connect_changed(move |entry| {
        config_clone.borrow_mut().transmission_url = entry.text().to_string();
    });

    connection_group.add(&url_entry);
    general_page.add(&connection_group);

    // Connection Test Group
    let test_group = libadwaita::PreferencesGroup::new();
    test_group.set_title("Connection Test");
    test_group.set_description(Some("Verify that Transmission daemon is reachable"));

    let test_row = libadwaita::ActionRow::builder()
        .title("Test Connection")
        .subtitle("Check if daemon responds")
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
            test_row.set_subtitle("Testing connection...");

            let transmission_url = config.borrow().transmission_url.clone();
            let button = button.clone();
            let test_row = test_row.clone();

            gtk::glib::spawn_future_local(async move {
                let result = std::thread::spawn(move || -> anyhow::Result<bool> {
                    let rt = tokio::runtime::Runtime::new()?;
                    rt.block_on(async {
                        let mut client = get_transmission_client(&transmission_url)?;
                        let result = client.test_connection().await;
                        if let Some(session_id) = &client.session_id {
                            update_client_session_id(&transmission_url, session_id.clone());
                        }
                        result
                    })
                })
                .join()
                .unwrap_or_else(|_| Err(anyhow::anyhow!("Thread panicked")));

                button.set_sensitive(true);
                button.set_label("Test");

                match result {
                    Ok(true) => {
                        test_row.set_subtitle("✅ Connection successful");
                        test_row.add_css_class("success");
                        test_row.remove_css_class("error");
                    }
                    Ok(false) | Err(_) => {
                        test_row.set_subtitle("❌ Connection failed");
                        test_row.add_css_class("error");
                        test_row.remove_css_class("success");
                    }
                }
            });
        }
    });

    test_row.add_suffix(&test_button);
    test_group.add(&test_row);
    general_page.add(&test_group);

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

            let transmission_url = config.borrow().transmission_url.clone();
            std::thread::spawn(move || {
                if let Ok(rt) = tokio::runtime::Runtime::new() {
                    rt.block_on(async {
                        if let Ok(mut client) = get_transmission_client(&transmission_url) {
                            if let Err(e) = client.set_dht(enabled).await {
                                eprintln!("Failed to update DHT setting: {}", e);
                            } else {
                                println!("✅ Updated DHT setting: {}", enabled);
                            }
                            if let Some(session_id) = &client.session_id {
                                update_client_session_id(&transmission_url, session_id.clone());
                            }
                        }
                    });
                }
            });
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

            let transmission_url = config.borrow().transmission_url.clone();
            std::thread::spawn(move || {
                if let Ok(rt) = tokio::runtime::Runtime::new() {
                    rt.block_on(async {
                        if let Ok(mut client) = get_transmission_client(&transmission_url) {
                            if let Err(e) = client.set_pex(enabled).await {
                                eprintln!("Failed to update PEX setting: {}", e);
                            } else {
                                println!("✅ Updated PEX setting: {}", enabled);
                            }
                            if let Some(session_id) = &client.session_id {
                                update_client_session_id(&transmission_url, session_id.clone());
                            }
                        }
                    });
                }
            });
        }
    });

    dht_group.add(&pex_row);
    general_page.add(&dht_group);

    // Downloading Page
    let downloading_page = libadwaita::PreferencesPage::new();
    downloading_page.set_title("Downloading");
    downloading_page.set_icon_name(Some("folder-download-symbolic"));

    // Download Location Group
    let location_group = libadwaita::PreferencesGroup::new();
    location_group.set_title("Location");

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

                        let transmission_url = config.borrow().transmission_url.clone();
                        let new_path_str = new_path.to_string_lossy().to_string();
                        std::thread::spawn(move || {
                            if let Ok(rt) = tokio::runtime::Runtime::new() {
                                rt.block_on(async {
                                    if let Ok(mut client) = get_transmission_client(&transmission_url) {
                                        if let Err(e) = client.set_download_directory(&new_path_str).await {
                                            eprintln!("Failed to update transmission download directory: {}", e);
                                        } else {
                                            println!("✅ Updated transmission download directory to: {}", new_path_str);
                                        }
                                        if let Some(session_id) = &client.session_id {
                                            update_client_session_id(&transmission_url, session_id.clone());
                                        }
                                    }
                                });
                            }
                        });
                    }
                }
            });
        }
    });

    download_dir_row.add_suffix(&dir_button);
    location_group.add(&download_dir_row);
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
        .title("Download speed limit")
        .text(&config.borrow().max_download_speed.to_string())
        .build();

    let config_for_callback = config.clone();
    dl_speed_row.connect_changed(move |entry_row| {
        let text = entry_row.text();
        if let Ok(value) = text.parse::<u32>() {
            if value >= 1 && value <= 999999 {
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
        .title("Upload speed limit")
        .text(&config.borrow().max_upload_speed.to_string())
        .build();

    let config_for_ul_callback = config.clone();
    ul_speed_row.connect_changed(move |entry_row| {
        let text = entry_row.text();
        if let Ok(value) = text.parse::<u32>() {
            if value >= 1 && value <= 999999 {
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

    // ===== QUEUE SETTINGS =====
    // Load queue settings from Transmission daemon
    let transmission_url_queue = config.borrow().transmission_url.clone();

    let mut download_queue_enabled = true;
    let mut download_queue_size = 5u32;

    // Load current queue settings
    let queue_result = std::thread::spawn(
        move || -> anyhow::Result<crate::transmission::SessionSettings> {
            let rt = tokio::runtime::Runtime::new()?;
            rt.block_on(async {
                let mut client = get_transmission_client(&transmission_url_queue)?;
                let result = client.get_session_settings().await;
                if let Some(session_id) = &client.session_id {
                    update_client_session_id(&transmission_url_queue, session_id.clone());
                }
                result
            })
        },
    )
    .join();

    if let Ok(Ok(queue_settings)) = queue_result {
        download_queue_enabled = queue_settings.download_queue_enabled;
        download_queue_size = queue_settings.download_queue_size;
        println!(
            "✅ Loaded queue settings: enabled={}, size={}",
            download_queue_enabled, download_queue_size
        );
    } else {
        println!("⚠️ Using default queue settings");
    }

    // Queue Management Group
    let queue_group = libadwaita::PreferencesGroup::new();
    queue_group.set_title("Queue Management");
    queue_group.set_description(Some(
        "Control how many torrents can download simultaneously",
    ));

    // Download Queue Switch
    let dl_queue_switch_row = libadwaita::SwitchRow::builder()
        .title("Limit Active Downloads")
        .subtitle("Automatically queue downloads when limit is reached")
        .active(download_queue_enabled)
        .build();

    let transmission_url_dlq = config.borrow().transmission_url.clone();
    dl_queue_switch_row.connect_active_notify(move |switch| {
        let enabled = switch.is_active();
        println!("Download queue enabled: {}", enabled);

        let transmission_url = transmission_url_dlq.clone();
        std::thread::spawn(move || {
            if let Ok(rt) = tokio::runtime::Runtime::new() {
                rt.block_on(async {
                    if let Ok(mut client) = get_transmission_client(&transmission_url) {
                        if let Err(e) = client.set_download_queue(enabled, 5).await {
                            eprintln!("Failed to update download queue: {}", e);
                        } else {
                            println!("✅ Updated download queue enabled: {}", enabled);
                        }
                        if let Some(session_id) = &client.session_id {
                            update_client_session_id(&transmission_url, session_id.clone());
                        }
                    }
                });
            }
        });
    });

    // Download Queue Size Entry
    let dl_queue_size_row = libadwaita::EntryRow::builder()
        .title("Maximum Active Downloads")
        .text(&download_queue_size.to_string())
        .sensitive(download_queue_enabled)
        .build();

    // Connect switch to entry row sensitivity
    let dl_queue_size_row_clone = dl_queue_size_row.clone();
    dl_queue_switch_row.connect_active_notify(move |switch| {
        dl_queue_size_row_clone.set_sensitive(switch.is_active());
    });

    let transmission_url_dlqs = config.borrow().transmission_url.clone();
    dl_queue_size_row.connect_changed(move |entry| {
        let text = entry.text();
        if let Ok(value) = text.parse::<u32>() {
            if value >= 1 && value <= 20 {
                println!("Download queue size: {}", value);
                entry.remove_css_class("error");

                let transmission_url = transmission_url_dlqs.clone();
                std::thread::spawn(move || {
                    if let Ok(rt) = tokio::runtime::Runtime::new() {
                        rt.block_on(async {
                            if let Ok(mut client) = get_transmission_client(&transmission_url) {
                                if let Err(e) = client.set_download_queue(true, value).await {
                                    eprintln!("Failed to update download queue size: {}", e);
                                } else {
                                    println!("✅ Updated download queue size: {}", value);
                                }
                                if let Some(session_id) = &client.session_id {
                                    update_client_session_id(&transmission_url, session_id.clone());
                                }
                            }
                        });
                    }
                });
            } else {
                entry.add_css_class("error");
            }
        } else if !text.is_empty() {
            entry.add_css_class("error");
        }
    });

    // Add widgets to group and group to page
    queue_group.add(&dl_queue_switch_row);
    queue_group.add(&dl_queue_size_row);
    downloading_page.add(&queue_group);

    dialog.add(&general_page);
    dialog.add(&downloading_page);

    // Network Page - ISPRAVLJEN REDOSLED
    let network_page = libadwaita::PreferencesPage::new();
    network_page.set_title("Network");
    network_page.set_icon_name(Some("network-wired-symbolic"));

    let transmission_url = config.borrow().transmission_url.clone();

    let mut session_port = 51413u16;
    let mut session_random_port = false;
    let mut session_port_forwarding = false;
    let mut session_peers_per_torrent = 50u32;
    let mut session_peers_global = 200u32;
    let mut session_encryption = "preferred".to_string();

    let result = std::thread::spawn(
        move || -> anyhow::Result<crate::transmission::SessionSettings> {
            let rt = tokio::runtime::Runtime::new()?;
            rt.block_on(async {
                let mut client = get_transmission_client(&transmission_url)?;
                let result = client.get_session_settings().await;
                if let Some(session_id) = &client.session_id {
                    update_client_session_id(&transmission_url, session_id.clone());
                }
                result
            })
        },
    )
    .join();

    if let Ok(Ok(settings)) = result {
        session_port = settings.peer_port;
        session_random_port = settings.peer_port_random;
        session_port_forwarding = settings.port_forwarding_enabled;
        session_peers_per_torrent = settings.peer_limit_per_torrent;
        session_peers_global = settings.peer_limit_global;
        session_encryption = settings.encryption;
        println!("✅ Loaded session settings from daemon");
    } else {
        println!("⚠️ Using default session settings");
    }

    // 1. Connection Encryption Group (PRVI)
    let encryption_group = libadwaita::PreferencesGroup::new();
    encryption_group.set_title("Connection Encryption");
    encryption_group.set_description(Some("BitTorrent Protocol Encryption for improved privacy"));

    let encryption_row = libadwaita::ComboRow::builder()
        .title("Encryption Mode")
        .build();

    let encryption_model = gtk::StringList::new(&["Prefer", "Require", "Tolerate"]);
    encryption_row.set_model(Some(&encryption_model));

    let initial_selection = match session_encryption.as_str() {
        "required" => 1,
        "tolerated" => 2,
        _ => 0,
    };
    encryption_row.set_selected(initial_selection);

    encryption_row.connect_selected_notify(move |combo| {
        let selected = combo.selected();
        let mode = match selected {
            0 => "preferred",
            1 => "required",
            2 => "tolerated",
            _ => "preferred",
        };
        println!("Encryption mode: {}", mode);

        let transmission_url = "http://localhost:9091/transmission/rpc".to_string();
        let mode_str = mode.to_string();
        std::thread::spawn(move || {
            if let Ok(rt) = tokio::runtime::Runtime::new() {
                rt.block_on(async {
                    if let Ok(mut client) = get_transmission_client(&transmission_url) {
                        if let Err(e) = client.set_encryption(&mode_str).await {
                            eprintln!("Failed to update encryption mode: {}", e);
                        } else {
                            println!("✅ Updated encryption mode: {}", mode_str);
                        }
                        if let Some(session_id) = &client.session_id {
                            update_client_session_id(&transmission_url, session_id.clone());
                        }
                    }
                });
            }
        });
    });

    encryption_group.add(&encryption_row);
    network_page.add(&encryption_group);

    // 2. Listening Port Group (DRUGI)
    let port_group = libadwaita::PreferencesGroup::new();
    port_group.set_title("Listening Port");
    port_group.set_description(Some("Port used for incoming peer connections"));

    let port_row = libadwaita::EntryRow::builder()
        .title("Port")
        .text(&session_port.to_string())
        .build();

    port_row.connect_changed(move |entry| {
        let port_text = entry.text();
        if let Ok(port) = port_text.parse::<u16>() {
            println!("Port changed to: {}", port);

            let transmission_url = "http://localhost:9091/transmission/rpc".to_string();
            std::thread::spawn(move || {
                if let Ok(rt) = tokio::runtime::Runtime::new() {
                    rt.block_on(async {
                        if let Ok(mut client) = get_transmission_client(&transmission_url) {
                            if let Err(e) = client.set_peer_port(port, false).await {
                                eprintln!("Failed to update peer port: {}", e);
                            } else {
                                println!("✅ Updated peer port: {}", port);
                            }
                            if let Some(session_id) = &client.session_id {
                                update_client_session_id(&transmission_url, session_id.clone());
                            }
                        }
                    });
                }
            });
        }
    });

    let random_port_row = libadwaita::SwitchRow::builder()
        .title("Random Port")
        .subtitle("Select a random port on each session startup")
        .active(session_random_port)
        .build();

    random_port_row.connect_active_notify(move |switch| {
        let enabled = switch.is_active();
        println!("Random port: {}", enabled);

        let transmission_url = "http://localhost:9091/transmission/rpc".to_string();
        std::thread::spawn(move || {
            if let Ok(rt) = tokio::runtime::Runtime::new() {
                rt.block_on(async {
                    if let Ok(mut client) = get_transmission_client(&transmission_url) {
                        if let Err(e) = client.set_peer_port(51413, enabled).await {
                            eprintln!("Failed to update random port setting: {}", e);
                        } else {
                            println!("✅ Updated random port setting: {}", enabled);
                        }
                        if let Some(session_id) = &client.session_id {
                            update_client_session_id(&transmission_url, session_id.clone());
                        }
                    }
                });
            }
        });
    });

    let port_forwarding_row = libadwaita::SwitchRow::builder()
        .title("Port Forwarding")
        .subtitle("Try using UPnP/NAT-PMP for automatic port forwarding")
        .active(session_port_forwarding)
        .build();

    port_forwarding_row.connect_active_notify(move |switch| {
        let enabled = switch.is_active();
        println!("Port forwarding: {}", enabled);

        let transmission_url = "http://localhost:9091/transmission/rpc".to_string();
        std::thread::spawn(move || {
            if let Ok(rt) = tokio::runtime::Runtime::new() {
                rt.block_on(async {
                    if let Ok(mut client) = get_transmission_client(&transmission_url) {
                        if let Err(e) = client.set_port_forwarding(enabled).await {
                            eprintln!("Failed to update port forwarding: {}", e);
                        } else {
                            println!("✅ Updated port forwarding: {}", enabled);
                        }
                        if let Some(session_id) = &client.session_id {
                            update_client_session_id(&transmission_url, session_id.clone());
                        }
                    }
                });
            }
        });
    });

    port_group.add(&port_row);
    port_group.add(&random_port_row);
    port_group.add(&port_forwarding_row);
    network_page.add(&port_group);

    // 3. Peer Limits Group (TREĆI)
    let peer_group = libadwaita::PreferencesGroup::new();
    peer_group.set_title("Peer Limits");
    peer_group.set_description(Some("Control maximum number of peer connections"));

    let max_peers_torrent_row = libadwaita::EntryRow::builder()
        .title("Maximum Peers per Torrent")
        .text(&session_peers_per_torrent.to_string())
        .build();

    max_peers_torrent_row.connect_changed(move |entry| {
        let text = entry.text();
        if let Ok(value) = text.parse::<u32>() {
            println!("Max peers per torrent: {}", value);

            let transmission_url = "http://localhost:9091/transmission/rpc".to_string();
            std::thread::spawn(move || {
                if let Ok(rt) = tokio::runtime::Runtime::new() {
                    rt.block_on(async {
                        if let Ok(mut client) = get_transmission_client(&transmission_url) {
                            if let Err(e) = client.set_peer_limits(value, 200).await {
                                eprintln!("Failed to update peer limits: {}", e);
                            } else {
                                println!("✅ Updated max peers per torrent: {}", value);
                            }
                            if let Some(session_id) = &client.session_id {
                                update_client_session_id(&transmission_url, session_id.clone());
                            }
                        }
                    });
                }
            });
        }
    });

    let max_peers_overall_row = libadwaita::EntryRow::builder()
        .title("Maximum Peers Overall")
        .text(&session_peers_global.to_string())
        .build();

    max_peers_overall_row.connect_changed(move |entry| {
        let text = entry.text();
        if let Ok(value) = text.parse::<u32>() {
            println!("Max peers overall: {}", value);

            let transmission_url = "http://localhost:9091/transmission/rpc".to_string();
            std::thread::spawn(move || {
                if let Ok(rt) = tokio::runtime::Runtime::new() {
                    rt.block_on(async {
                        if let Ok(mut client) = get_transmission_client(&transmission_url) {
                            if let Err(e) = client.set_peer_limits(50, value).await {
                                eprintln!("Failed to update global peer limit: {}", e);
                            } else {
                                println!("✅ Updated max peers overall: {}", value);
                            }
                            if let Some(session_id) = &client.session_id {
                                update_client_session_id(&transmission_url, session_id.clone());
                            }
                        }
                    });
                }
            });
        }
    });

    peer_group.add(&max_peers_torrent_row);
    peer_group.add(&max_peers_overall_row);
    network_page.add(&peer_group);

    dialog.add(&network_page);

    let config_clone = config.clone();
    dialog.connect_closed(move |_| {
        match config_clone.borrow().save() {
            Ok(_) => println!("✅ Config saved successfully when closing settings"),
            Err(e) => eprintln!("❌ Failed to save config: {}", e),
        }

        // Apply speed limits (non-blocking, spawns on global runtime)
        {
            let config_borrow = config_clone.borrow();
            apply_speed_limits_to_transmission(&*config_borrow);
        }
    });

    dialog.present(Some(window));
}
