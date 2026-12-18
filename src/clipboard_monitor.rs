use gtk::prelude::*;
use torrenter_core::magnet::{display_name, is_magnet_link, magnet_info_hash};
use std::sync::{Arc, Mutex};
// Uklonjen unused import libadwaita::prelude::*

// Global state za poslednji clipboard sadržaj
static LAST_CLIPBOARD_CONTENT: std::sync::LazyLock<Arc<Mutex<String>>> =
    std::sync::LazyLock::new(|| Arc::new(Mutex::new(String::new())));
static NOTIFICATION_SHOWN: std::sync::LazyLock<Arc<Mutex<bool>>> =
    std::sync::LazyLock::new(|| Arc::new(Mutex::new(false)));
static IGNORED_CONTENT: std::sync::LazyLock<Arc<Mutex<String>>> =
    std::sync::LazyLock::new(|| Arc::new(Mutex::new(String::new())));  // Sadržaj koji treba ignorisati

/// Koliko puta je provera clipboard-a odložena jer lista torrenta još nije učitana
static LIST_WAIT_RETRIES: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

pub struct ClipboardMonitor {
    window: libadwaita::ApplicationWindow,
    notification_revealer: gtk::Revealer,
}

impl ClipboardMonitor {
    pub fn new(window: libadwaita::ApplicationWindow) -> Self {
        let notification_revealer = create_notification_widget(&window);

        Self {
            window,
            notification_revealer,
        }
    }

    pub fn start_monitoring(&self) {
        let window = self.window.clone();
        let notification_revealer = self.notification_revealer.clone();

        // Bez polling-a: proveri clipboard kad se njegov sadržaj promeni i kad prozor
        // dobije fokus (na Wayland-u aplikacija ionako vidi clipboard samo dok je u fokusu)
        let check = move |window: &libadwaita::ApplicationWindow| {
            let notification_revealer = notification_revealer.clone();
            window
                .clipboard()
                .read_text_async(None::<&gtk::gio::Cancellable>, move |result| {
                    if let Ok(Some(text)) = result {
                        check_for_magnet_link(&text, &notification_revealer);
                    }
                });
        };

        window.clipboard().connect_changed({
            let window = window.clone();
            let check = check.clone();
            move |_| check(&window)
        });

        window.connect_is_active_notify({
            let check = check.clone();
            move |window| {
                if window.is_active() {
                    check(window);
                }
            }
        });

        // Početna provera (npr. magnet link kopiran pre pokretanja aplikacije)
        check(&window);
    }

    pub fn get_revealer(&self) -> &gtk::Revealer {
        &self.notification_revealer
    }
}

fn create_notification_widget(window: &libadwaita::ApplicationWindow) -> gtk::Revealer {
    let revealer = gtk::Revealer::builder()
        .transition_type(gtk::RevealerTransitionType::SlideDown)
        .transition_duration(300)
        .build();

    // Glavni container sa rounded uglovima i senkom
    let notification_box = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    notification_box.set_margin_start(12);
    notification_box.set_margin_end(12);
    notification_box.set_margin_top(12);
    notification_box.set_height_request(48);
    notification_box.set_halign(gtk::Align::Center);
    notification_box.add_css_class("toolbar");
    notification_box.add_css_class("osd");

    // Ikonica magnet link-a
    let magnet_icon = gtk::Image::from_icon_name("insert-link-symbolic");
    magnet_icon.set_pixel_size(20);
    notification_box.append(&magnet_icon);

    // Tekst sa dinamičkim skraćivanjem
    let label = gtk::Label::builder()
        .label("Add magnet link")
        .ellipsize(gtk::pango::EllipsizeMode::Middle)
        .max_width_chars(50)
        .build();
    label.add_css_class("body");
    notification_box.append(&label);

    // Spacer
    let spacer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    spacer.set_hexpand(true);
    notification_box.append(&spacer);

    // Add dugme
    let add_button = gtk::Button::with_label("Add");
    add_button.add_css_class("suggested-action");
    add_button.set_size_request(60, 32);
    notification_box.append(&add_button);

    // Close dugme (X)
    let close_button = gtk::Button::builder()
        .icon_name("window-close-symbolic")
        .build();
    close_button.add_css_class("flat");
    close_button.add_css_class("circular");
    close_button.set_size_request(32, 32);
    notification_box.append(&close_button);

    // Callback za Add dugme
    add_button.connect_clicked({
        let window = window.clone();
        let revealer = revealer.clone();
        move |_| {
            // Dobij poslednji magnet link iz clipboard-a
            let clipboard = window.clipboard();
            let revealer = revealer.clone();

            clipboard.read_text_async(None::<&gtk::gio::Cancellable>, move |result| {
                if let Ok(Some(text)) = result {
                    if is_magnet_link(&text) {
                        // Dodaj magnet link
                        add_magnet_link(&text);

                        // Sakrij notifikaciju
                        revealer.set_reveal_child(false);

                        // Reset flag
                        if let Ok(mut shown) = NOTIFICATION_SHOWN.lock() {
                            *shown = false;
                        }

                        // NOVO: Obriši sistemski clipboard
                        let clipboard = revealer
                            .root()
                            .and_then(|root| root.downcast::<gtk::Window>().ok())
                            .map(|window| window.clipboard());

                        if let Some(clipboard) = clipboard {
                            clipboard.set_text("");
                            println!("🗑️ Clipboard cleared after adding magnet link");
                        }

                        // Očisti i naše tracking varijable
                        if let Ok(mut last_content) = LAST_CLIPBOARD_CONTENT.lock() {
                            last_content.clear();
                        }
                        if let Ok(mut ignored) = IGNORED_CONTENT.lock() {
                            ignored.clear();
                        }
                    }
                }
            });
        }
    });

    // Callback za Close dugme - GLAVNA IZMENA
    close_button.connect_clicked({
        let revealer = revealer.clone();
        move |_| {
            revealer.set_reveal_child(false);

            // Reset flag
            if let Ok(mut shown) = NOTIFICATION_SHOWN.lock() {
                *shown = false;
            }

            // NOVO: Obriši sistemski clipboard umesto dodavanja u ignored listu
            let clipboard = revealer
                .root()
                .and_then(|root| root.downcast::<gtk::Window>().ok())
                .map(|window| window.clipboard());

            if let Some(clipboard) = clipboard {
                clipboard.set_text("");
                println!("🗑️ Clipboard cleared after closing notification");
            }

            // Očisti i naše tracking varijable
            if let Ok(mut last_content) = LAST_CLIPBOARD_CONTENT.lock() {
                last_content.clear();
            }
            if let Ok(mut ignored) = IGNORED_CONTENT.lock() {
                ignored.clear();
            }
        }
    });

    revealer.set_child(Some(&notification_box));
    revealer
}

fn check_for_magnet_link(text: &str, revealer: &gtk::Revealer) {
    // Proveri da li je magnet link
    if !is_magnet_link(text) {
        // Ako nije magnet link, očisti ignored content
        if let Ok(mut ignored) = IGNORED_CONTENT.lock() {
            ignored.clear();
        }
        return;
    }

    // POJEDNOSTAVLJENA LOGIKA - uklonjena ignored content provera
    // jer sada brišemo clipboard umesto dodavanja u ignored listu

    // Proveri da li je ovo novi sadržaj
    let is_new_content = {
        let mut last_content = LAST_CLIPBOARD_CONTENT.lock().unwrap();
        if *last_content != text {
            *last_content = text.to_string();
            true
        } else {
            false
        }
    };

    if !is_new_content {
        return;
    }

    // Lista torrenta još nije učitana (provera pri pokretanju) — sačekaj je, da link za
    // torrent koji već postoji ne ponudi dodavanje; najviše 5 × 2 s (lista može biti prazna)
    let list_empty = crate::ui::torrent_list::types::TORRENT_INFO_CACHE
        .lock()
        .map(|c| c.is_empty())
        .unwrap_or(false);
    if list_empty && LIST_WAIT_RETRIES.fetch_add(1, std::sync::atomic::Ordering::SeqCst) < 5 {
        if let Ok(mut last) = LAST_CLIPBOARD_CONTENT.lock() {
            last.clear();
        }
        let text = text.to_string();
        let revealer = revealer.clone();
        gtk::glib::timeout_add_seconds_local_once(2, move || check_for_magnet_link(&text, &revealer));
        return;
    }

    // Torrent sa ovim info-hash-om je već u listi (npr. "Copy Magnet Link" iz same
    // aplikacije) — ne nudi ponovno dodavanje
    if magnet_already_added(text) {
        return;
    }

    // Proveri da li je notifikacija već prikazana
    let already_shown = {
        let mut shown = NOTIFICATION_SHOWN.lock().unwrap();
        if *shown {
            false
        } else {
            *shown = true;
            true
        }
    };

    if already_shown {
        // Izvuci ime torrenta iz magnet link-a
        let torrent_name = display_name(text);

        // Ažuriraj label sa skraćenim imenom
        if let Some(child) = revealer.child() {
            if let Ok(notification_box) = child.downcast::<gtk::Box>() {
                let mut child_widget = notification_box.first_child();
                let mut index = 0;

                while let Some(widget) = child_widget {
                    if index == 1 {
                        // Label je drugi widget
                        if let Ok(label) = widget.downcast::<gtk::Label>() {
                            let display_text = format!("Add magnet link \"{}\"", torrent_name);
                            label.set_text(&display_text);
                        }
                        break;
                    }
                    child_widget = widget.next_sibling();
                    index += 1;
                }
            }
        }

        // Prikaži notifikaciju
        revealer.set_reveal_child(true);
    }
}

fn add_magnet_link(magnet_link: &str) {
    let transmission_url = crate::config::transmission_url();
    let magnet_link = magnet_link.to_string();

    // RPC na TOKIO_RUNTIME (reqwest traži Tokio reactor), refresh na GTK threadu
    gtk::glib::spawn_future_local(async move {
        crate::run_on_tokio(async move {
            match crate::get_transmission_client(&transmission_url) {
                Ok(mut client) => {
                    match client.add_magnet(&magnet_link, None).await {
                        Ok(_) => {
                            println!("✅ Successfully added magnet link from clipboard");
                        }
                        Err(e) => {
                            eprintln!("❌ Failed to add magnet link: {}", e);
                        }
                    }
                    if let Some(session_id) = &client.session_id {
                        crate::update_client_session_id(&transmission_url, session_id.clone());
                    }
                }
                Err(e) => eprintln!("❌ Failed to create transmission client: {}", e),
            }
        })
        .await;

        // Trigger immediate UI refresh
        crate::ui::torrent_list::trigger_immediate_refresh();
    });
}

// Funkcija za inicijalizaciju clipboard monitoring-a
pub fn setup_clipboard_monitoring(window: &libadwaita::ApplicationWindow) -> gtk::Revealer {
    let monitor = ClipboardMonitor::new(window.clone());
    let revealer = monitor.get_revealer().clone();

    // Startuj monitoring
    monitor.start_monitoring();

    revealer
}

fn magnet_already_added(magnet: &str) -> bool {
    let Some(hash) = magnet_info_hash(magnet) else { return false };
    crate::ui::torrent_list::types::TORRENT_INFO_CACHE
        .lock()
        .map(|cache| {
            cache.values().any(|t| {
                t.hash_string.as_deref().map(|h| h.eq_ignore_ascii_case(&hash)).unwrap_or(false)
            })
        })
        .unwrap_or(false)
}
