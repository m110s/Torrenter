//! Da li je port dostupan spolja: dugme u zaglavlju Peers taba (izgled Tabs) i red u
//! Preferences › Network. Test pita spoljni server, pa se ishod pamti (`port::RECHECK`).

use gtk::prelude::*;
use std::cell::RefCell;
use std::time::Instant;
use torrenter_core::health::Dot;
use torrenter_core::port::{PortStatus, RECHECK};

use crate::{get_transmission_client, update_client_session_id};

impl State {
    /// Boja tačkice; siva dok se proverava
    pub fn dot(&self) -> Dot {
        self.status.filter(|_| !self.checking).and_then(|s| s.open).into()
    }
}

/// Poziva se kad provera počne i kad se završi; vraća false kad widget više ne postoji
type Listener = Box<dyn Fn(&State) -> bool>;

#[derive(Default, Clone, Copy)]
pub struct State {
    pub status: Option<PortStatus>,
    pub checking: bool,
    checked: Option<Instant>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::default();
    static LISTENERS: RefCell<Vec<Listener>> = RefCell::default();
}

/// `update` odmah dobija trenutno stanje, pa svaku promenu dok widget postoji
pub fn listen(update: impl Fn(&State) -> bool + 'static) {
    update(&state());
    LISTENERS.with_borrow_mut(|l| l.push(Box::new(update)));
}

pub fn state() -> State {
    STATE.with_borrow(|s| *s)
}

fn set_state(state: State) {
    STATE.with_borrow_mut(|s| *s = state);
    LISTENERS.with_borrow_mut(|l| l.retain(|update| update(&state)));
}

/// Proveri ako nije skoro provereno
pub fn check_if_old() {
    if state().checked.is_none_or(|t| t.elapsed() > RECHECK) {
        check();
    }
}

/// Port ili port forwarding je upravo promenjen: daemon prvo mora da ga otvori
pub fn check_soon() {
    gtk::glib::timeout_add_local_once(std::time::Duration::from_secs(3), check);
}

pub fn check() {
    let before = state();
    if before.checking {
        return;
    }
    set_state(State { checking: true, ..before });
    let url = crate::config::transmission_url();
    gtk::glib::spawn_future_local(async move {
        let result = crate::run_on_tokio(async move {
            let mut client = get_transmission_client(&url)?;
            let result = PortStatus::check(&mut client).await;
            if let Some(session_id) = &client.session_id {
                update_client_session_id(&url, session_id.clone());
            }
            result
        })
        .await
        .unwrap_or_else(|| Err(anyhow::anyhow!("Tokio task failed")));
        if let Err(e) = &result {
            eprintln!("⚠️ Port check failed: {}", e);
        }
        // Bez odgovora daemona: probaj ponovo kad se tab sledeći put prikaže
        let checked = result.is_ok().then(Instant::now);
        set_state(State { status: result.ok(), checking: false, checked });
    });
}

/// "● Port 51413 open"; klik proverava ponovo
pub fn port_button() -> gtk::Button {
    let button = gtk::Button::builder().valign(gtk::Align::Center).focus_on_click(false).build();
    button.add_css_class("flat");
    button.add_css_class("port-status");
    let label = gtk::Label::new(None);
    label.add_css_class("dot-dim");
    button.set_child(Some(&label));
    button.connect_clicked(|_| check());
    button.connect_map(|_| check_if_old());

    let weak = button.downgrade();
    listen(move |state| {
        let Some(button) = weak.upgrade() else { return false };
        let label = button.child().and_downcast::<gtk::Label>();
        let (text, tooltip) = match state.status {
            _ if state.checking => ("Checking port…".to_string(), None),
            Some(status) => (status.text(), Some(status.tooltip())),
            None => ("Port not checked".to_string(), Some("Click to check".to_string())),
        };
        if let Some(label) = label {
            label.set_label(&text);
            crate::ui::set_status_dot(&label, Some(state.dot()));
        }
        button.set_tooltip_text(tooltip.as_deref());
        button.set_sensitive(!state.checking);
        true
    });
    button
}
