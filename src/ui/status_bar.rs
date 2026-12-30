use std::rc::Rc;
use std::cell::{Cell, RefCell};
use gtk::prelude::*;

use crate::transmission::AltSpeed;

/// Poslednje stanje kornjače iz daemona (piše ga pozadinsko osvežavanje, čita GTK)
static ALT_SPEED: std::sync::Mutex<Option<AltSpeed>> = std::sync::Mutex::new(None);

thread_local! {
    static BUSY_LABEL: RefCell<Option<gtk::Label>> = const { RefCell::new(None) };
    static TURTLE_BUTTON: RefCell<Option<gtk::ToggleButton>> = const { RefCell::new(None) };
    /// true dok se dugme postavlja programski (da ne pošalje RPC nazad daemonu)
    static TURTLE_SYNCING: Cell<bool> = const { Cell::new(false) };
}

/// „Transmission is busy (15 s)“ dok odgovor kasni; `None` = odgovorio je
pub fn show_busy(quiet: Option<std::time::Duration>) {
    BUSY_LABEL.with(|l| {
        if let Some(label) = l.borrow().as_ref() {
            if let Some(quiet) = quiet {
                label.set_text(&torrenter_core::link::busy_text(quiet));
            }
            label.set_visible(quiet.is_some());
        }
    });
}

/// Da li je kornjača uključena (poslednje stanje iz daemona)
pub fn alt_speed_enabled() -> Option<bool> {
    alt_speed().map(|a| a.enabled)
}

pub fn alt_speed() -> Option<AltSpeed> {
    ALT_SPEED.lock().ok().and_then(|a| *a)
}

pub fn store_alt_speed(alt: AltSpeed) {
    if let Ok(mut a) = ALT_SPEED.lock() {
        *a = Some(alt);
    }
}

fn turtle_tooltip(alt: &AltSpeed) -> String {
    use torrenter_core::speed_limit::text;
    let limits = format!("↓ {} · ↑ {}", text(alt.down), text(alt.up));
    if alt.enabled {
        format!("Alternative speed limits are on: {limits}\nClick to turn them off, right-click to change them")
    } else {
        format!("Turn on alternative speed limits ({limits})\nRight-click to change them")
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
    super::speed_menu::sync_speed_menu();
}

/// Pošalji izmenu kornjače daemonu, pa osveži prozor
fn send_alt_speed(arguments: serde_json::Value) {
    let url = crate::config::transmission_url();
    crate::TOKIO_RUNTIME.spawn(async move {
        match crate::get_transmission_client(&url) {
            Ok(mut client) => {
                if let Err(e) = client
                    .session_set(arguments)
                    .await
                {
                    eprintln!("❌ Failed to set alternative speed limits: {}", e);
                }
                if let Some(session_id) = &client.session_id {
                    crate::update_client_session_id(&url, session_id.clone());
                }
                crate::ui::torrent_list::trigger_immediate_refresh();
            }
            Err(e) => eprintln!("❌ Failed to create transmission client: {}", e),
        }
    });
}

/// Novi limiti kornjače (popover); da li je uključena ostaje kako jeste
pub fn set_alt_limits(down: u32, up: u32) {
    let Some(alt) = alt_speed() else { return };
    if (alt.down, alt.up) == (down, up) {
        return;
    }
    store_alt_speed(AltSpeed { down, up, ..alt });
    sync_turtle();
    send_alt_speed(serde_json::json!({ "alt-speed-down": down, "alt-speed-up": up }));
}

/// „Turn Off“ kod razloga zašto je torrent spor
pub fn turn_turtle_off() {
    if let Some(button) = TURTLE_BUTTON.with(|b| b.borrow().clone()) {
        button.set_active(false);
    }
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
        super::speed_menu::turtle_will_change();
        // Odmah osveži tooltip (vrednosti ostaju), daemon potvrdi pri sledećem osvežavanju
        if let Ok(mut a) = ALT_SPEED.lock() {
            if let Some(alt) = a.as_mut() {
                alt.enabled = enabled;
                button.set_tooltip_text(Some(&turtle_tooltip(alt)));
            }
        }
        super::speed_menu::sync_speed_menu();
        send_alt_speed(serde_json::json!({ "alt-speed-enabled": enabled }));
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
    // (dugme pored: limiti koji važe i meni za brzinu)
    let turtle = create_turtle_button();
    let turtle_box = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    turtle_box.append(&turtle);
    turtle_box.append(&crate::ui::speed_menu::create_speed_menu(&turtle));
    status_box.append(&turtle_box);
    
    // Download speed
    let dl_label = dl_speed_label.borrow();
    dl_label.add_css_class("dim-label");
    dl_label.add_css_class("status-bar-text");
    crate::ui::tiles::register_replaced(&*dl_label);
    status_box.append(&*dl_label);
    drop(dl_label);
    
    // Upload speed
    let ul_label = ul_speed_label.borrow();
    ul_label.add_css_class("dim-label");
    ul_label.add_css_class("status-bar-text");
    crate::ui::tiles::register_replaced(&*ul_label);
    status_box.append(&*ul_label);
    drop(ul_label);
    
    // Spacer
    let spacer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    spacer.set_hexpand(true);
    status_box.append(&spacer);
    
    let busy = gtk::Label::new(None);
    busy.add_css_class("dim-label");
    busy.add_css_class("status-bar-text");
    busy.set_ellipsize(gtk::pango::EllipsizeMode::End);
    busy.set_tooltip_text(Some(torrenter_core::link::BUSY_TOOLTIP));
    busy.set_visible(false);
    status_box.append(&busy);
    BUSY_LABEL.with(|l| *l.borrow_mut() = Some(busy));

    // Torrent count
    let count_lbl = count_label.borrow();
    count_lbl.add_css_class("dim-label");
    count_lbl.add_css_class("status-bar-text");
    count_lbl.set_ellipsize(gtk::pango::EllipsizeMode::End);
    status_box.append(&*count_lbl);
    drop(count_lbl);
    
    // Veza sa daemonom (prekid prikazuje baner iznad liste)
    let connection_icon = gtk::Image::from_icon_name("network-wireless-symbolic");
    connection_icon.add_css_class("dim-label");
    connection_icon.set_tooltip_text(Some("Connected to Transmission"));
    status_box.append(&connection_icon);

    status_box.upcast()
}
