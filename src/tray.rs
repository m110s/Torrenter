//! Tray ikonica (StatusNotifierItem preko `ksni`): levi klik prikazuje prozor, desni
//! daje meni (Show, Resume All, Pause All, Alternative Speed Limits, Quit). Radi samo kad
//! sistem ima tray — na GNOME-u AppIndicator ekstenzija (`org.kde.StatusNotifierWatcher`).
//! Uključuje se opcijom Preferences › General › „When the window is closed“.

use gtk::prelude::*;
use ksni::TrayMethods;
use std::sync::Mutex;

struct TorrenterTray {
    icon: Vec<ksni::Icon>,
    /// "↓ 3.1 MB/s · ↑ 383 KB/s"
    speeds: String,
    alt_speed: bool,
}

static HANDLE: Mutex<Option<ksni::Handle<TorrenterTray>>> = Mutex::new(None);

thread_local! {
    /// Drži aplikaciju živom dok je prozor sakriven (samo dok tray radi)
    static HOLD: std::cell::RefCell<Option<gtk::gio::ApplicationHoldGuard>> =
        const { std::cell::RefCell::new(None) };
}

/// Posao na GTK glavnoj niti (tray callback-i stižu sa tokio niti)
fn on_main(f: impl FnOnce() + Send + 'static) {
    gtk::glib::MainContext::default().invoke(f);
}

fn app() -> Option<libadwaita::Application> {
    gtk::gio::Application::default().and_then(|a| a.downcast::<libadwaita::Application>().ok())
}

/// Prikaži (i podigni) glavni prozor
pub fn show_window() {
    if let Some(window) = app().and_then(|a| a.windows().into_iter().next()) {
        window.set_visible(true);
        window.present();
    }
}

/// RPC bez čekanja + odmah osvežavanje liste
fn rpc(method: &'static str, arguments: serde_json::Value) {
    let url = crate::config::transmission_url();
    crate::TOKIO_RUNTIME.spawn(async move {
        match crate::get_transmission_client(&url) {
            Ok(mut client) => {
                if let Err(e) = client.raw_request(method, arguments).await {
                    eprintln!("❌ Tray: {} failed: {}", method, e);
                }
                if let Some(session_id) = &client.session_id {
                    crate::update_client_session_id(&url, session_id.clone());
                }
                crate::ui::torrent_list::trigger_immediate_refresh();
            }
            Err(e) => eprintln!("❌ Tray: no Transmission client: {}", e),
        }
    });
}

impl ksni::Tray for TorrenterTray {
    fn id(&self) -> String {
        crate::APP_ID.into()
    }
    fn title(&self) -> String {
        "Torrenter".into()
    }
    fn category(&self) -> ksni::Category {
        ksni::Category::ApplicationStatus
    }
    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        self.icon.clone()
    }
    fn tool_tip(&self) -> ksni::ToolTip {
        ksni::ToolTip {
            title: "Torrenter".into(),
            description: self.speeds.clone(),
            ..Default::default()
        }
    }
    fn activate(&mut self, _x: i32, _y: i32) {
        on_main(show_window);
    }
    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        use ksni::menu::*;
        vec![
            StandardItem {
                label: "Show Torrenter".into(),
                activate: Box::new(|_| on_main(show_window)),
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            StandardItem {
                label: "Resume All".into(),
                icon_name: "media-playback-start-symbolic".into(),
                activate: Box::new(|_| rpc("torrent-start", serde_json::json!({}))),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: "Pause All".into(),
                icon_name: "media-playback-pause-symbolic".into(),
                activate: Box::new(|_| rpc("torrent-stop", serde_json::json!({}))),
                ..Default::default()
            }
            .into(),
            CheckmarkItem {
                label: "Alternative Speed Limits".into(),
                checked: self.alt_speed,
                activate: Box::new(|tray: &mut Self| {
                    tray.alt_speed = !tray.alt_speed;
                    rpc("session-set", serde_json::json!({ "alt-speed-enabled": tray.alt_speed }));
                }),
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            StandardItem {
                label: "Quit".into(),
                icon_name: "application-exit-symbolic".into(),
                activate: Box::new(|_| {
                    on_main(|| {
                        if let Some(app) = app() {
                            // app.quit akcija: sačuva podešavanja, pa izađe
                            app.activate_action("quit", None);
                        }
                    })
                }),
                ..Default::default()
            }
            .into(),
        ]
    }
    fn watcher_offline(&self, reason: ksni::OfflineReason) -> bool {
        eprintln!("⚠️ Tray host went away: {:?}", reason);
        true // nastavi da čekaš — ekstenzija se može ponovo uključiti
    }
}

/// Da li sistem ima tray (neko drži `org.kde.StatusNotifierWatcher` na session bus-u)
pub fn is_available() -> bool {
    let Ok(conn) = gtk::gio::bus_get_sync(gtk::gio::BusType::Session, gtk::gio::Cancellable::NONE) else {
        return false;
    };
    conn.call_sync(
        Some("org.freedesktop.DBus"),
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
        "NameHasOwner",
        Some(&("org.kde.StatusNotifierWatcher",).to_variant()),
        Some(gtk::glib::VariantTy::new("(b)").unwrap()),
        gtk::gio::DBusCallFlags::NONE,
        1000,
        gtk::gio::Cancellable::NONE,
    )
    .ok()
    .and_then(|v| v.get::<(bool,)>())
    .map(|(owned,)| owned)
    .unwrap_or(false)
}

pub fn is_running() -> bool {
    HANDLE.lock().map(|h| h.is_some()).unwrap_or(false)
}

/// Ikonica aplikacije (ugrađena SVG) → ARGB32 u mrežnom redosledu bajtova, kako SNI traži
fn app_icon() -> Vec<ksni::Icon> {
    let path = "/io/github/m110s/Torrenter/icons/scalable/apps/io.github.m110s.Torrenter.svg";
    let texture = gtk::gdk::Texture::from_resource(path);
    let mut downloader = gtk::gdk::TextureDownloader::new(&texture);
    downloader.set_format(gtk::gdk::MemoryFormat::A8r8g8b8);
    let (bytes, _stride) = downloader.download_bytes();
    vec![ksni::Icon {
        width: texture.width(),
        height: texture.height(),
        data: bytes.to_vec(),
    }]
}

/// Pokreni tray (ako sistem ima tray i već ne radi). Poziva se na GTK niti.
pub fn start() {
    if is_running() {
        return;
    }
    if !is_available() {
        eprintln!("⚠️ Tray icon requested, but there is no system tray (org.kde.StatusNotifierWatcher)");
        return;
    }
    if let Some(app) = app() {
        HOLD.with(|h| *h.borrow_mut() = Some(app.hold()));
    }
    let tray = TorrenterTray {
        icon: app_icon(),
        speeds: String::new(),
        alt_speed: false,
    };
    // U Flatpak-u D-Bus ime StatusNotifierItem-PID-… nije dozvoljeno (ksni dokumentacija)
    let sandboxed = std::path::Path::new("/.flatpak-info").exists();
    crate::TOKIO_RUNTIME.spawn(async move {
        match tray.disable_dbus_name(sandboxed).spawn().await {
            Ok(handle) => {
                if let Ok(mut h) = HANDLE.lock() {
                    *h = Some(handle);
                }
                println!("✅ Tray icon started");
            }
            Err(e) => {
                eprintln!("⚠️ Tray icon could not start: {}", e);
                on_main(|| HOLD.with(|h| *h.borrow_mut() = None));
            }
        }
    });
}

/// Ugasi tray (opcija isključena). Poziva se na GTK niti.
pub fn stop() {
    if let Some(handle) = HANDLE.lock().ok().and_then(|mut h| h.take()) {
        crate::TOKIO_RUNTIME.spawn(async move {
            handle.shutdown().await;
        });
    }
    HOLD.with(|h| *h.borrow_mut() = None);
}

/// Brzine u tooltip-u i stanje kornjače u meniju (posle svakog osvežavanja liste)
pub fn update(speeds: String, alt_speed: Option<bool>) {
    let Some(handle) = HANDLE.lock().ok().and_then(|h| h.clone()) else { return };
    // D-Bus signal samo kad se nešto promeni (osvežavanje je na 2 s)
    static LAST: Mutex<Option<(String, Option<bool>)>> = Mutex::new(None);
    if let Ok(mut last) = LAST.lock() {
        let current = (speeds.clone(), alt_speed);
        if last.as_ref() == Some(&current) {
            return;
        }
        *last = Some(current);
    }
    crate::TOKIO_RUNTIME.spawn(async move {
        handle
            .update(move |tray: &mut TorrenterTray| {
                tray.speeds = speeds;
                if let Some(alt) = alt_speed {
                    tray.alt_speed = alt;
                }
            })
            .await;
    });
}
