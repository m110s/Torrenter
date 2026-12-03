use gtk::prelude::*;
use libadwaita::prelude::AdwDialogExt;
use std::sync::LazyLock;
use std::sync::{Arc, Mutex};

// Module imports
mod clipboard_monitor;
mod config;
mod css; // Vrati nazad na css
mod transmission;
mod ui;
mod utils; // DODANO
mod tray;

/// App ID (D-Bus ime, .desktop, ikonica, GResource prefiks /io/github/m110s/Torrenter)
pub const APP_ID: &str = "io.github.m110s.Torrenter";

use config::AppConfig;
use css::load_css; // Vrati nazad na css::load_css
use ui::build_ui;
use utils::stop_daemon_if_started_by_us;

// Trenutak pokretanja procesa (za merenje vremena do prve liste torrenta)
pub static APP_LAUNCH: LazyLock<std::time::Instant> = LazyLock::new(std::time::Instant::now);

// Global Tokio runtime - created once, reused everywhere
pub static TOKIO_RUNTIME: LazyLock<tokio::runtime::Runtime> = LazyLock::new(|| {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("Failed to create Tokio runtime")
});

/// Pokreni async posao (RPC) na TOKIO_RUNTIME i sačekaj rezultat iz GTK konteksta
/// (`glib::spawn_future_local`). reqwest/hyper traži Tokio reactor: direktan `.await`
/// RPC-a na GTK executor-u radi samo dok u pool-u postoji slobodna konekcija — kad
/// treba otvoriti novu, panikuje ("no reactor running") i poziv se tiho izgubi.
pub async fn run_on_tokio<F>(fut: F) -> Option<F::Output>
where
    F: std::future::Future + Send + 'static,
    F::Output: Send + 'static,
{
    match TOKIO_RUNTIME.spawn(fut).await {
        Ok(output) => Some(output),
        Err(e) => {
            eprintln!("❌ Tokio task failed: {}", e);
            None
        }
    }
}

// Global client instance to reuse session - using Arc<Mutex> for thread safety
static TRANSMISSION_CLIENT: std::sync::LazyLock<Arc<Mutex<Option<transmission::TransmissionClient>>>> =
    std::sync::LazyLock::new(|| Arc::new(Mutex::new(None)));

// Global storage for startup magnet link or torrent file path
static STARTUP_TORRENT_ARG: std::sync::LazyLock<Arc<Mutex<Option<String>>>> =
    std::sync::LazyLock::new(|| Arc::new(Mutex::new(None)));

// Helper function to get or create client - make it public for modules
pub fn get_transmission_client(url: &str) -> anyhow::Result<transmission::TransmissionClient> {
    let mut client_opt = TRANSMISSION_CLIENT.lock().unwrap();

    // Check if we have a client and if URL matches
    if let Some(ref client) = *client_opt {
        if client.url == url {
            return Ok(client.clone());
        }
    }

    // Create new client
    let new_client = transmission::TransmissionClient::new(url)?;
    *client_opt = Some(new_client.clone());
    Ok(new_client)
}

// Update the client's session ID in global storage - make it public for modules
pub fn update_client_session_id(url: &str, session_id: String) {
    let mut client_opt = TRANSMISSION_CLIENT.lock().unwrap();
    if let Some(ref mut client) = *client_opt {
        if client.url == url {
            client.session_id = Some(session_id);
        }
    }
}

// Get startup torrent argument (magnet link or file path) and clear it
pub fn take_startup_torrent_arg() -> Option<String> {
    let mut arg = STARTUP_TORRENT_ARG.lock().unwrap();
    arg.take()
}

// Check if there's a startup torrent argument without consuming it
pub fn has_startup_torrent_arg() -> bool {
    let arg = STARTUP_TORRENT_ARG.lock().unwrap();
    arg.is_some()
}

// Function for applying speed limits to transmission - make it public for modules
// Now uses global runtime, non-blocking
pub fn apply_speed_limits_to_transmission(config: &AppConfig) {
    let transmission_url = config.transmission_url.clone();

    let dl_limit = if config.download_speed_enabled {
        config.max_download_speed
    } else {
        0
    };

    let ul_limit = if config.upload_speed_enabled {
        config.max_upload_speed
    } else {
        0
    };

    println!("📊 DEBUG: Config values before applying to transmission:");
    println!(
        "  - download_speed_enabled: {}",
        config.download_speed_enabled
    );
    println!("  - max_download_speed: {}", config.max_download_speed);
    println!("  - upload_speed_enabled: {}", config.upload_speed_enabled);
    println!("  - max_upload_speed: {}", config.max_upload_speed);
    println!("  - dl_limit: {}, ul_limit: {}", dl_limit, ul_limit);

    // Spawn on global runtime - non-blocking
    TOKIO_RUNTIME.spawn(async move {
        match get_transmission_client(&transmission_url) {
            Ok(mut client) => {
                if let Err(e) = client.set_speed_limits(dl_limit, ul_limit).await {
                    eprintln!("Failed to apply speed limits: {}", e);
                } else {
                    println!(
                        "✅ Applied speed limits: DL={}KB/s UL={}KB/s",
                        dl_limit, ul_limit
                    );
                }
                if let Some(session_id) = &client.session_id {
                    update_client_session_id(&transmission_url, session_id.clone());
                }
            }
            Err(e) => eprintln!("Failed to create transmission client: {}", e),
        }
    });
}

// Function to initialize and apply the saved theme
fn initialize_theme() {
    // Load config to get saved theme
    let config = AppConfig::load().unwrap_or_default();

    // Apply the saved theme
    let style_manager = libadwaita::StyleManager::default();
    let color_scheme = match config.theme.as_str() {
        "light" => {
            println!("🎨 Applying Light theme");
            libadwaita::ColorScheme::ForceLight
        }
        "dark" => {
            println!("🎨 Applying Dark theme");
            libadwaita::ColorScheme::ForceDark
        }
        _ => {
            println!("🎨 Applying Auto theme (follows system)");
            libadwaita::ColorScheme::Default
        }
    };
    style_manager.set_color_scheme(color_scheme);
}

fn main() -> anyhow::Result<()> {
    LazyLock::force(&APP_LAUNCH);

    // Initialize GTK
    gtk::init()?;

    // Initialize libadwaita
    libadwaita::init().expect("Failed to initialize libadwaita");

    // Resursi ugrađeni u binarku (ikonice) — build.rs
    gtk::gio::resources_register_include!("torrenter.gresource")
        .expect("Failed to register built-in resources");

    // Load CSS styles
    load_css();

    // Ikonice ugrađene u binarku (resources/torrenter.gresource.xml): ikonica aplikacije,
    // limit brzine, filter — rade i bez instalacije i u Flatpak-u
    if let Some(display) = gtk::gdk::Display::default() {
        let icon_theme = gtk::IconTheme::for_display(&display);
        icon_theme.add_resource_path("/io/github/m110s/Torrenter/icons");
    }

    // Initialize and apply saved theme
    initialize_theme();

    // Initialize notification system with startup protection
    ui::torrent_list::refresh::initialize_notification_system();

    // Create the application with HANDLES_OPEN flag to accept files/URIs
    let app = libadwaita::Application::builder()
        .application_id(APP_ID)
        .flags(gtk::gio::ApplicationFlags::HANDLES_OPEN)
        .build();

    // Build the UI when the application is activated
    app.connect_activate(build_ui);

    // Handle opening files/URIs (magnet links, .torrent files)
    app.connect_open(move |app, files, _hint| {
        // Extract the first file/URI argument
        if let Some(file) = files.first() {
            // Try to get URI (works for magnet links and file:// URIs)
            let uri_str = file.uri().to_string();
            println!("📎 Received URI via open signal: {}", uri_str);

            // If it's a file:// URI, try to get the local path instead
            let arg_str = if let Some(path) = file.path() {
                path.to_string_lossy().to_string()
            } else {
                uri_str
            };

            // Get the active window if app is already running
            if let Some(window) = app.active_window() {
                println!("📎 App already running, opening dialog in existing window");
                // App is already running - open dialog immediately
                if let Ok(window) = window.downcast::<libadwaita::ApplicationWindow>() {
                    let config = std::rc::Rc::new(std::cell::RefCell::new(
                        AppConfig::load().unwrap_or_default(),
                    ));

                    gtk::glib::idle_add_local_once({
                        let window = window.clone();
                        let config = config.clone();
                        let arg_str = arg_str.clone();
                        move || {
                            use crate::ui::dialogs::add_torrent::show_add_dialog_with_initial;
                            let dialog = show_add_dialog_with_initial(&window, config, Some(arg_str));
                            dialog.present(Some(&window));

                            // Bring window to front
                            window.present();
                        }
                    });
                }
            } else {
                println!("📎 App not running yet, storing arg for activation");
                // App not running yet - store for later
                let mut startup_arg = STARTUP_TORRENT_ARG.lock().unwrap();
                *startup_arg = Some(arg_str.clone());
                drop(startup_arg); // Release lock

                println!("📎 Calling build_ui directly since app not activated yet");
                // Call build_ui directly since activate might not trigger
                build_ui(app);
            }
        }
    });

    // Setup shutdown handler
    app.connect_shutdown(|_| {
        println!("🛑 Application shutting down...");
        // SIGTERM samo našem daemonu, bez čekanja — daemon sam završava snimanje
        stop_daemon_if_started_by_us();
        // Force exit to avoid hanging
        std::process::exit(0);
    });

    // Run the application
    app.run();

    Ok(())
}
