//! Brzo podešavanje kornjače iz statusne trake: strelica pored dugmeta (ili desni klik na
//! kornjaču) otvara popover sa prekidačem i limitima. Vrednosti su u daemonu
//! (alt-speed-down / -up), iste koje prikazuju Preferences › Downloading i tab Limits.

use gtk::prelude::*;
use libadwaita::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use super::status_bar::{alt_speed, set_alt_limits};

/// Posle poslednje izmene se čeka ovoliko, da svaki taster ne šalje svoj zahtev
const SEND_DELAY: std::time::Duration = std::time::Duration::from_millis(500);

struct Limits {
    down: libadwaita::SpinRow,
    up: libadwaita::SpinRow,
    /// Zakazano slanje; dok postoji, redovi imaju noviju vrednost od daemona
    pending: RefCell<Option<gtk::glib::SourceId>>,
    /// Redovi se pune iz daemona (ne šalji nazad)
    loading: Cell<bool>,
}

impl Limits {
    /// Upiši poslednje vrednosti iz daemona
    fn load(&self) {
        let Some(alt) = alt_speed() else { return };
        if self.pending.borrow().is_some() {
            return;
        }
        self.loading.set(true);
        self.down.set_value(alt.down.into());
        self.up.set_value(alt.up.into());
        self.loading.set(false);
    }

    fn schedule(self: &Rc<Self>) {
        if self.loading.get() {
            return;
        }
        if let Some(id) = self.pending.take() {
            id.remove();
        }
        let this = self.clone();
        let id = gtk::glib::timeout_add_local_once(SEND_DELAY, move || {
            this.pending.take();
            this.send();
        });
        self.pending.replace(Some(id));
    }

    /// Pošalji odmah ono što čeka (popover se zatvorio)
    fn flush(&self) {
        if let Some(id) = self.pending.take() {
            id.remove();
            self.send();
        }
    }

    fn send(&self) {
        // Obrisano polje dok se kuca nova vrednost
        if self.down.text().is_empty() || self.up.text().is_empty() {
            return;
        }
        self.loading.set(true);
        self.down.update();
        self.up.update();
        self.loading.set(false);
        set_alt_limits(self.down.value() as u32, self.up.value() as u32);
    }
}

fn limit_row(title: &str) -> libadwaita::SpinRow {
    let row = libadwaita::SpinRow::with_range(1.0, 999_999.0, 10.0);
    row.set_title(title);
    row.set_subtitle("KB/s");
    row.set_numeric(true);
    row
}

/// Strelica pored kornjače sa popover-om
pub fn create_turtle_menu(turtle: &gtk::ToggleButton) -> gtk::MenuButton {
    let enabled = libadwaita::SwitchRow::builder().title("Turtle Mode").build();
    // Dugme šalje izmenu daemonu i prati ga; prekidač samo prati dugme
    turtle
        .bind_property("active", &enabled, "active")
        .flags(gtk::glib::BindingFlags::BIDIRECTIONAL | gtk::glib::BindingFlags::SYNC_CREATE)
        .build();

    let limits = Rc::new(Limits {
        down: limit_row("Download Limit"),
        up: limit_row("Upload Limit"),
        pending: RefCell::new(None),
        loading: Cell::new(false),
    });

    let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).build();
    list.add_css_class("boxed-list");
    list.append(&enabled);
    for row in [&limits.down, &limits.up] {
        list.append(row);
        let limits = Rc::downgrade(&limits);
        row.connect_changed(move |_| {
            if let Some(limits) = limits.upgrade() {
                limits.schedule();
            }
        });
    }

    let popover = gtk::Popover::builder()
        .child(&list)
        .position(gtk::PositionType::Top)
        .width_request(300)
        .build();
    popover.add_css_class("turtle-popover");
    popover.connect_show({
        let limits = limits.clone();
        move |_| {
            limits.load();
            // Odmah može da se kuca nova vrednost (GTK bi fokus dao prekidaču)
            let down = limits.down.clone();
            gtk::glib::idle_add_local_once(move || {
                down.grab_focus();
                down.select_region(0, -1);
            });
        }
    });
    popover.connect_closed(move |_| limits.flush());

    let button = gtk::MenuButton::builder()
        .icon_name("pan-up-symbolic")
        .tooltip_text("Set turtle speed limits")
        .valign(gtk::Align::Center)
        .popover(&popover)
        .build();
    button.add_css_class("flat");
    button.add_css_class("turtle-menu");
    turtle
        .bind_property("sensitive", &button, "sensitive")
        .flags(gtk::glib::BindingFlags::SYNC_CREATE)
        .build();

    // Desni klik na kornjaču otvara isti popover
    let right_click = gtk::GestureClick::builder().button(gtk::gdk::BUTTON_SECONDARY).build();
    right_click.connect_pressed({
        let button = button.downgrade();
        move |gesture, _, _, _| {
            gesture.set_state(gtk::EventSequenceState::Claimed);
            if let Some(button) = button.upgrade() {
                button.popup();
            }
        }
    });
    turtle.add_controller(right_click);
    button
}
