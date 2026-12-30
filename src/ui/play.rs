//! Play: kartica u Files tabu (dugme, dokle je film spreman, „Download in order“) i otvaranje
//! fajla u podrazumevanom plejeru. Koji je fajl i koliko je spremno računa `torrenter_core::play`.

use gtk::prelude::*;
use libadwaita::prelude::*;
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use crate::transmission::TorrentInfo;
use torrenter_core::content::Kind;
use torrenter_core::play::{self, ORDER_ABOUT, ORDER_TIP, ORDER_TITLE};

pub const PLAY_ICON: &str = "torrenter-watch-symbolic";

/// Toliko se posle klika na prekidač veruje njemu, a ne odgovoru koji je možda krenuo pre klika
const SWITCH_WAIT: Duration = Duration::from_secs(6);

/// Poruka u dijalogu ako je otvoren (on prekriva toast-ove glavnog prozora)
fn show_error(widget: &gtk::Widget, message: &str) {
    match widget.ancestor(libadwaita::PreferencesDialog::static_type()).and_downcast::<libadwaita::PreferencesDialog>() {
        Some(dialog) => dialog.add_toast(libadwaita::Toast::new(message)),
        None => crate::ui::window::show_app_toast(message),
    }
}

/// Pusti film (ili prvu epizodu, prvu pesmu) torrenta
pub fn play_torrent(widget: &impl IsA<gtk::Widget>, torrent: &TorrentInfo) {
    if let Some(playable) = &torrent.play {
        open(widget, torrent.download_dir.clone().unwrap_or_default(), playable.path.clone());
    }
}

/// Otvori fajl torrenta u podrazumevanoj aplikaciji; `path` = od foldera za preuzimanje
pub fn open(widget: &impl IsA<gtk::Widget>, download_dir: String, path: String) {
    let widget = widget.clone().upcast::<gtk::Widget>();
    let url = crate::config::transmission_url();
    gtk::glib::spawn_future_local(async move {
        let name = path.rsplit('/').next().unwrap_or(&path).to_string();
        let found = crate::run_on_tokio(async move { play::locate(&url, &download_dir, &path).await }).await;
        match found {
            Some(Ok(file)) => launch(&widget, &file, &name),
            Some(Err(message)) => show_error(&widget, &message),
            None => {}
        }
    });
}

fn launch(widget: &gtk::Widget, file: &Path, name: &str) {
    let object = gtk::gio::File::for_path(file);
    // „film.mkv.part“ nema svoju aplikaciju: bira se po pravom imenu. Iz Flatpak-a aplikacije
    // sistema nisu dostupne, a tamo ni nema takvih fajlova (`daemon::keep_file_names`).
    if file.extension().is_some_and(|e| e == "part") {
        let (content_type, _) = gtk::gio::content_type_guess(Some(PathBuf::from(name)), None::<&[u8]>);
        let opened = gtk::gio::AppInfo::default_for_type(&content_type, false)
            .is_some_and(|app| app.launch(&[object], Some(&widget.display().app_launch_context())).is_ok());
        if !opened {
            show_error(widget, &format!("No application can play {name} before it is finished"));
        }
        return;
    }
    let window = widget.root().and_downcast::<gtk::Window>();
    let widget = widget.clone();
    let launcher = gtk::FileLauncher::new(Some(&object));
    // Ovo može biti i program (.exe kroz Wine, .sh): samo se pokaže u folderu
    if !Kind::opens(name) {
        launcher.open_containing_folder(window.as_ref(), gtk::gio::Cancellable::NONE, |_| {});
        return;
    }
    let name = name.to_string();
    launcher.launch(window.as_ref(), gtk::gio::Cancellable::NONE, move |result| {
        if let Err(e) = result {
            // Zatvoren izbor aplikacije nije greška
            if !e.matches(gtk::DialogError::Dismissed) && !e.matches(gtk::DialogError::Cancelled) {
                eprintln!("⚠️ Could not open {}: {}", name, e);
                show_error(&widget, &format!("Could not open {name}"));
            }
        }
    });
}

/// Kartica Play; nema je kod torrenta bez videa i muzike
#[derive(Clone)]
pub struct PlayCard {
    pub group: libadwaita::PreferencesGroup,
    row: libadwaita::ActionRow,
    button: gtk::Button,
    order: libadwaita::SwitchRow,
    current: Rc<RefCell<TorrentInfo>>,
    /// Izbor korisnika koji daemon još nije potvrdio
    chosen: Rc<Cell<Option<(bool, Instant)>>>,
    updating: Rc<Cell<bool>>,
}

impl PlayCard {
    pub fn new(torrent: &TorrentInfo) -> Self {
        let group = libadwaita::PreferencesGroup::builder().title("Play").build();
        let current = Rc::new(RefCell::new(torrent.clone()));

        let button = gtk::Button::builder().icon_name("media-playback-start-symbolic").valign(gtk::Align::Center).build();
        for class in ["circular", "suggested-action", "play-button"] {
            button.add_css_class(class);
        }
        button.connect_clicked({
            let current = current.clone();
            move |button| play_torrent(button, &current.borrow())
        });
        let row = libadwaita::ActionRow::builder().title_lines(1).subtitle_lines(1).activatable_widget(&button).build();
        row.add_prefix(&button);
        group.add(&row);

        let order = libadwaita::SwitchRow::builder()
            .title(ORDER_TITLE)
            .subtitle(ORDER_ABOUT)
            .subtitle_lines(1)
            .tooltip_text(ORDER_TIP)
            .build();
        let icon = gtk::Image::from_icon_name("view-sort-ascending-symbolic");
        icon.set_pixel_size(20);
        icon.add_css_class("status-icon");
        order.add_prefix(&icon);
        group.add(&order);

        let card = Self { group, row, button, order, current, chosen: Rc::default(), updating: Rc::default() };
        card.order.connect_active_notify({
            let (current, chosen, updating) = (card.current.clone(), card.chosen.clone(), card.updating.clone());
            move |order| {
                if updating.get() {
                    return;
                }
                let on = order.is_active();
                chosen.set(Some((on, Instant::now())));
                set_order(order.upcast_ref(), current.borrow().id, on);
            }
        });
        card.update(torrent);
        card
    }

    pub fn update(&self, torrent: &TorrentInfo) {
        *self.current.borrow_mut() = torrent.clone();
        let Some(playable) = &torrent.play else {
            self.group.set_visible(false);
            return;
        };
        self.group.set_visible(true);
        self.row.set_title(&gtk::glib::markup_escape_text(playable.name()));
        self.row.set_subtitle(&playable.text(torrent));
        super::set_tooltip(&self.row, Some(playable.name()));
        self.button.set_sensitive(playable.can_start());
        super::set_tooltip(&self.button, Some(&playable.tooltip()));

        self.order.set_visible(play::can_order(torrent));
        let on = torrent.sequential_download == Some(true);
        if self.chosen.get().is_some_and(|(chosen, at)| chosen != on && at.elapsed() < SWITCH_WAIT) {
            return;
        }
        self.chosen.set(None);
        self.updating.set(true);
        self.order.set_active(on);
        self.updating.set(false);
    }
}

fn set_order(widget: &gtk::Widget, id: i32, on: bool) {
    let url = crate::config::transmission_url();
    let widget = widget.clone();
    gtk::glib::spawn_future_local(async move {
        let result = crate::run_on_tokio(async move {
            let mut client = crate::get_transmission_client(&url)?;
            client.set_sequential(id, on).await
        })
        .await;
        if let Some(Err(e)) = result {
            show_error(&widget, &format!("{ORDER_TITLE}: {e}"));
        }
        crate::ui::torrent_list::trigger_immediate_refresh();
    });
}
