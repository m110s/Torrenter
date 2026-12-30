//! Red sa imenom torrenta (Info u izgledu Tabs, „Selected Torrent“ u izgledu Classic): ispod
//! imena folder, a kad torrent stoji ili je spor — razlog i dugme koje pomaže (core `why`).
//! Red uvek ima dva reda teksta, pa se ostatak trake ne pomera kad se razlog pojavi.

use std::cell::RefCell;
use std::rc::Rc;

use gtk::prelude::*;
use libadwaita::prelude::*;
use torrenter_core::why::{why, Fix, Level, Reason, Session};

use crate::transmission::TorrentInfo;

thread_local! {
    /// Brzina i red čekanja svih torrenta, limiti, kornjača — iz poslednjeg osvežavanja liste
    static SESSION: RefCell<Session> = RefCell::new(Session::default());
}

pub fn update_session(torrents: &[TorrentInfo]) {
    let limits = crate::ui::window::app_config()
        .map(|c| torrenter_core::details::global_limits(&c.borrow()))
        .unwrap_or_default();
    let session = Session::new(torrents, limits, crate::ui::status_bar::alt_speed());
    SESSION.with(|s| *s.borrow_mut() = session);
}

pub fn reason_for(torrent: &TorrentInfo) -> Option<Reason> {
    SESSION.with(|s| why(torrent, &s.borrow()))
}

#[derive(Clone)]
pub struct WhyRow {
    pub row: libadwaita::ActionRow,
    icon: gtk::Image,
    /// Ikonica kad nema šta da se objasni
    plain_icon: &'static str,
    button: gtk::Button,
    /// Uzana traka (Classic): dugme je ikonica, da razlog ne bi bio skraćen
    compact: bool,
    action: Rc<RefCell<Option<(i32, Fix)>>>,
}

impl WhyRow {
    pub fn new(plain_icon: &'static str, compact: bool) -> Self {
        // Ime i greška nisu markup (mogu da sadrže & i <). Uvek po jedan red (…).
        let row = libadwaita::ActionRow::builder()
            .use_markup(false)
            .title_lines(1)
            .subtitle_lines(1)
            .build();
        row.add_css_class("why-row");
        let icon = gtk::Image::from_icon_name(plain_icon);
        icon.set_pixel_size(20);
        icon.add_css_class("status-icon");
        row.add_prefix(&icon);
        let button = gtk::Button::builder().valign(gtk::Align::Center).visible(false).build();
        button.add_css_class("flat");
        button.add_css_class("why-button");
        row.add_suffix(&button);

        let action: Rc<RefCell<Option<(i32, Fix)>>> = Default::default();
        button.connect_clicked({
            let action = action.clone();
            move |button| {
                let current = *action.borrow();
                if let Some((id, fix)) = current {
                    apply_fix(button, id, fix);
                }
            }
        });
        Self { row, icon, plain_icon, button, compact, action }
    }

    pub fn show(&self, torrent: &TorrentInfo) {
        let reason = reason_for(torrent);
        let folder = torrent.download_dir.as_deref().unwrap_or("Unknown");
        self.row.set_title(&torrent.name);
        let (icon, icon_class, row_class) = match reason.as_ref().map(|r| r.level) {
            Some(Level::Error) => (crate::ui::ERROR_ICON, "error", "problem-error"),
            Some(Level::Warning) => (crate::ui::WARNING_ICON, "warning", "problem-warning"),
            Some(Level::Note) => (crate::ui::NOTE_ICON, "status-icon", ""),
            None => (self.plain_icon, "status-icon", ""),
        };
        for class in ["problem-error", "problem-warning"] {
            if class == row_class {
                self.row.add_css_class(class);
            } else {
                self.row.remove_css_class(class);
            }
        }
        self.icon.set_icon_name(Some(icon));
        self.icon.set_css_classes(&[icon_class]);

        let fix = reason.as_ref().and_then(|r| r.fix);
        self.button.set_visible(fix.is_some());
        if let Some(fix) = fix {
            if self.compact {
                self.button.set_icon_name(fix_icon(fix));
                self.button.set_tooltip_text(Some(&format!("{}\n{}", fix.label(), fix.tooltip())));
            } else {
                self.button.set_label(fix.label());
                self.button.set_tooltip_text(Some(fix.tooltip()));
            }
        }
        *self.action.borrow_mut() = fix.map(|fix| (torrent.id, fix));

        let tooltip = match &reason {
            Some(reason) => format!("{}\n{}\n\n{}", torrent.name, folder, reason.detail),
            None => format!("{}\n{}", torrent.name, folder),
        };
        self.row.set_subtitle(reason.as_ref().map_or(folder, |r| &r.text));
        self.row.set_tooltip_text(Some(&tooltip));
    }

    /// Nijedan torrent nije izabran
    pub fn clear(&self) {
        self.row.set_title("No torrent selected");
        self.row.set_subtitle("—");
        self.row.set_tooltip_text(None);
        self.icon.set_icon_name(Some(self.plain_icon));
        self.icon.set_css_classes(&["status-icon"]);
        for class in ["problem-error", "problem-warning"] {
            self.row.remove_css_class(class);
        }
        self.button.set_visible(false);
        *self.action.borrow_mut() = None;
    }
}

fn fix_icon(fix: Fix) -> &'static str {
    match fix {
        Fix::StartNow | Fix::TryAgain => "media-playback-start-symbolic",
        Fix::AskAgain => "view-refresh-symbolic",
        Fix::TorrentLimits | Fix::SpeedMenu => crate::ui::torrent_list::types::LIMIT_ICON_NAME,
        Fix::TurtleOff => "torrenter-turtle-symbolic",
    }
}

fn apply_fix(button: &gtk::Button, id: i32, fix: Fix) {
    match fix {
        Fix::TorrentLimits => {
            if let Some(window) = button.root().and_downcast::<libadwaita::ApplicationWindow>() {
                crate::ui::sidebar_layout::open_limits(&window, id);
            }
        }
        Fix::SpeedMenu => crate::ui::speed_menu::open_speed_menu(),
        Fix::TurtleOff => crate::ui::status_bar::turn_turtle_off(),
        Fix::StartNow | Fix::TryAgain | Fix::AskAgain => {
            let Some(method) = fix.method() else { return };
            let done = (fix == Fix::AskAgain).then_some("Asked the trackers for more peers");
            torrent_rpc(method, serde_json::json!({ "ids": [id] }), done);
        }
    }
}

/// Jedan RPC poziv, poruka o ishodu i osvežavanje liste
pub fn torrent_rpc(method: &'static str, arguments: serde_json::Value, done: Option<&'static str>) {
    torrent_rpcs(vec![(method, arguments)], done);
}

/// Pozivi redom; prvi neuspeo prekida
pub fn torrent_rpcs(calls: Vec<(&'static str, serde_json::Value)>, done: Option<&'static str>) {
    gtk::glib::spawn_future_local(async move {
        let result = crate::run_on_tokio(async move {
            let url = crate::config::transmission_url();
            let mut client = crate::get_transmission_client(&url)?;
            let mut result = Ok(());
            for (method, arguments) in calls {
                result = client.raw_request(method, arguments).await;
                if result.is_err() {
                    break;
                }
            }
            if let Some(session_id) = &client.session_id {
                crate::update_client_session_id(&url, session_id.clone());
            }
            result
        })
        .await
        .unwrap_or_else(|| Err(anyhow::anyhow!("Tokio task failed")));
        match result {
            Ok(()) => {
                if let Some(text) = done {
                    crate::ui::window::show_app_toast(text);
                }
            }
            Err(e) => crate::ui::window::show_app_toast(&format!("Transmission: {e}")),
        }
        torrenter_core::fixes::check_soon();
        crate::ui::torrent_list::trigger_immediate_refresh();
    });
}
