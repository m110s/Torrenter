use std::rc::Rc;
use std::cell::{Cell, RefCell};
use gtk::prelude::*;

use crate::transmission::AltSpeed;

/// Poslednje stanje kornjače iz daemona (piše ga pozadinsko osvežavanje, čita GTK)
static ALT_SPEED: std::sync::Mutex<Option<AltSpeed>> = std::sync::Mutex::new(None);

thread_local! {
    static TURTLE_BUTTON: RefCell<Option<gtk::ToggleButton>> = const { RefCell::new(None) };
    /// true dok se dugme postavlja programski (da ne pošalje RPC nazad daemonu)
    static TURTLE_SYNCING: Cell<bool> = const { Cell::new(false) };
}

/// Da li je kornjača uključena (poslednje stanje iz daemona)
pub fn alt_speed_enabled() -> Option<bool> {
    ALT_SPEED.lock().ok().and_then(|a| a.map(|a| a.enabled))
}

pub fn store_alt_speed(alt: AltSpeed) {
    if let Ok(mut a) = ALT_SPEED.lock() {
        *a = Some(alt);
    }
}

fn turtle_tooltip(alt: &AltSpeed) -> String {
    if alt.enabled {
        format!(
            "Alternative speed limits are on: ↓ {} KB/s · ↑ {} KB/s\nClick to turn them off",
            alt.down, alt.up
        )
    } else {
        format!(
            "Turn on alternative speed limits (↓ {} KB/s · ↑ {} KB/s)\nSet the values in Preferences › Downloading",
            alt.down, alt.up
        )
    }
}

/// Dugme kornjače prati stanje iz daemona (posle svakog osvežavanja liste)
pub fn sync_turtle() {
    let Some(alt) = ALT_SPEED.lock().ok().and_then(|a| *a) else { return };
    TURTLE_BUTTON.with(|b| {
        if let Some(button) = b.borrow().as_ref() {
            button.set_sensitive(true);
            button.set_tooltip_text(Some(&turtle_tooltip(&alt)));
            if button.is_active() != alt.enabled {
                TURTLE_SYNCING.with(|s| s.set(true));
                button.set_active(alt.enabled);
                TURTLE_SYNCING.with(|s| s.set(false));
            }
        }
    });
}

fn create_turtle_button() -> gtk::ToggleButton {
    let button = gtk::ToggleButton::builder()
        .icon_name("torrenter-turtle-symbolic")
        .tooltip_text("Alternative speed limits")
        .valign(gtk::Align::Center)
        .sensitive(false) // dok ne stigne stanje iz daemona
        .build();
    button.add_css_class("flat");
    button.add_css_class("turtle-button");
    button.connect_toggled(|button| {
        if TURTLE_SYNCING.with(|s| s.get()) {
            return;
        }
        let enabled = button.is_active();
        // Odmah osveži tooltip (vrednosti ostaju), daemon potvrdi pri sledećem osvežavanju
        if let Ok(mut a) = ALT_SPEED.lock() {
            if let Some(alt) = a.as_mut() {
                alt.enabled = enabled;
                button.set_tooltip_text(Some(&turtle_tooltip(alt)));
            }
        }
        let url = crate::config::transmission_url();
        crate::TOKIO_RUNTIME.spawn(async move {
            match crate::get_transmission_client(&url) {
                Ok(mut client) => {
                    if let Err(e) = client
                        .session_set(serde_json::json!({ "alt-speed-enabled": enabled }))
                        .await
                    {
                        eprintln!("❌ Failed to switch alternative speed limits: {}", e);
                    }
                    if let Some(session_id) = &client.session_id {
                        crate::update_client_session_id(&url, session_id.clone());
                    }
                    crate::ui::torrent_list::trigger_immediate_refresh();
                }
                Err(e) => eprintln!("❌ Failed to create transmission client: {}", e),
            }
        });
    });
    TURTLE_BUTTON.with(|b| *b.borrow_mut() = Some(button.clone()));
    button
}

pub fn create_status_bar(
    dl_speed_label: Rc<RefCell<gtk::Label>>, 
    ul_speed_label: Rc<RefCell<gtk::Label>>, 
    count_label: Rc<RefCell<gtk::Label>>
) -> gtk::Widget {
    let status_box = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    status_box.set_margin_start(12);
    status_box.set_margin_end(12);
    status_box.set_margin_top(6);
    status_box.set_margin_bottom(6);
    status_box.add_css_class("toolbar");

    // Kornjača: alternativni (spori) limiti brzine, uz brzine levo
    status_box.append(&create_turtle_button());
    
    // Download speed
    let dl_label = dl_speed_label.borrow();
    dl_label.add_css_class("dim-label");
    dl_label.add_css_class("status-bar-text");
    status_box.append(&*dl_label);
    drop(dl_label);
    
    // Upload speed
    let ul_label = ul_speed_label.borrow();
    ul_label.add_css_class("dim-label");
    ul_label.add_css_class("status-bar-text");
    status_box.append(&*ul_label);
    drop(ul_label);
    
    // Spacer
    let spacer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    spacer.set_hexpand(true);
    status_box.append(&spacer);
    
    // Torrent count
    let count_lbl = count_label.borrow();
    count_lbl.add_css_class("dim-label");
    count_lbl.add_css_class("status-bar-text");
    status_box.append(&*count_lbl);
    drop(count_lbl);
    
    // Connection status
    let connection_icon = gtk::Image::from_icon_name("network-wireless-symbolic");
    connection_icon.add_css_class("dim-label");
    
    let connection_label = gtk::Label::new(Some("Connected (managed)"));
    connection_label.add_css_class("dim-label");
    connection_label.add_css_class("status-bar-text");
    
    let connection_box = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    connection_box.append(&connection_icon);
    connection_box.append(&connection_label);
    status_box.append(&connection_box);
    
    status_box.upcast()
}
