use std::rc::Rc;
use std::cell::RefCell;
use gtk::prelude::*;

use crate::transmission::AltSpeed;
use torrenter_core::speed_limit;

/// Poslednje stanje kornjače iz daemona (piše ga pozadinsko osvežavanje, čita GTK)
static ALT_SPEED: std::sync::Mutex<Option<AltSpeed>> = std::sync::Mutex::new(None);

thread_local! {
    static BUSY_LABEL: RefCell<Option<gtk::Label>> = const { RefCell::new(None) };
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
    super::speed_menu::sync_speed_menu();
    send_alt_speed(serde_json::json!({ "alt-speed-down": down, "alt-speed-up": up }));
}

/// Kornjača svedena na limite izbora Limited: nikad nije brža od njih
pub fn capped_turtle() -> Option<AltSpeed> {
    let alt = alt_speed()?;
    Some(match super::window::app_config() {
        Some(config) => speed_limit::cap_turtle(alt, speed_limit::turtle_cap(&config.borrow())),
        None => alt,
    })
}

/// Limited je spušten ispod kornjače: spusti i nju
pub fn settle_turtle() {
    if let Some(alt) = capped_turtle() {
        set_alt_limits(alt.down, alt.up);
    }
}

/// Uključi / isključi kornjaču: izbor u meniju brzina, desni klik na njegovo dugme, tray,
/// „Turn Off“ kod razloga zašto je torrent spor
pub fn set_turtle(enabled: bool) {
    // Prvo sačuvaj ono što je menjano za stare limite
    super::speed_menu::turtle_will_change();
    if alt_speed().is_none_or(|a| a.enabled == enabled) {
        return;
    }
    let Some(alt) = capped_turtle() else { return };
    // Odmah u prozoru; daemon potvrdi pri sledećem osvežavanju
    store_alt_speed(AltSpeed { enabled, ..alt });
    super::speed_menu::sync_speed_menu();
    send_alt_speed(serde_json::json!({ "alt-speed-enabled": enabled, "alt-speed-down": alt.down, "alt-speed-up": alt.up }));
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

    // Limiti za sve torrente: šta važi, i meni koji ih menja
    status_box.append(&crate::ui::speed_menu::create_speed_menu());
    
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
