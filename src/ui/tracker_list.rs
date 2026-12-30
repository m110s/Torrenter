//! Lista trackera jednog torrenta: u svakom redu kanta, a posle brisanja toast sa Undo.
//! Ista za Peers tab u bočnoj traci (`compact`) i za Properties dijalog; zaglavlje iznad liste
//! je njihovo i osvežava se kroz `on_update`.

use gtk::prelude::*;
use libadwaita::prelude::*;
use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;
use torrenter_core::details::{self, Tracker};

use crate::transmission::TorrentInfo;
use crate::{get_transmission_client, update_client_session_id};

/// U bočnoj traci lista je do ovoliko redova visoka koliko treba; duža skroluje
const ROWS_VISIBLE: i32 = 5;

struct Row {
    id: i32,
    row: libadwaita::ActionRow,
    icon: gtk::Image,
}

/// Obrisani trackeri koje toast još može da vrati
type Undo = Rc<RefCell<Vec<String>>>;

struct Inner {
    list: gtk::ListBox,
    torrent_id: i32,
    compact: bool,
    rows: RefCell<Vec<Row>>,
    /// Transmission ne koristi isti broj dva puta: obrisan ostaje sakriven i ako ga donese
    /// odgovor koji je krenuo pre brisanja
    removed: RefCell<HashSet<i32>>,
    undo: RefCell<Option<(libadwaita::Toast, Undo)>>,
    on_update: Box<dyn Fn(&TorrentInfo)>,
}

#[derive(Clone)]
pub struct TrackerList(Rc<Inner>);

enum Change {
    Add(Vec<String>),
    Remove(i32),
    Announce,
}

impl TrackerList {
    /// `on_update`: sveži podaci za zaglavlje iznad liste
    pub fn new(torrent: &TorrentInfo, compact: bool, on_update: impl Fn(&TorrentInfo) + 'static) -> Self {
        let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).build();
        let this = Self(Rc::new(Inner {
            list,
            torrent_id: torrent.id,
            compact,
            rows: RefCell::default(),
            removed: RefCell::default(),
            undo: RefCell::default(),
            on_update: Box::new(on_update),
        }));
        if compact {
            // Prava visina reda se zna tek kad je lista u prozoru (CSS, font)
            this.0.list.connect_realize(fit_height);
        }
        this.update(torrent);
        this
    }

    pub fn widget(&self) -> &gtk::ListBox {
        &self.0.list
    }

    /// Redovi ostaju na mestu: menja se samo tekst, a dodaju se i sklanjaju samo oni koji treba
    pub fn update(&self, torrent: &TorrentInfo) {
        let inner = &self.0;
        let trackers: Vec<Tracker> = {
            let removed = inner.removed.borrow();
            details::trackers(torrent).into_iter().filter(|t| !removed.contains(&t.id)).collect()
        };
        {
            let mut rows = inner.rows.borrow_mut();
            let mut drop_rows = |keep: &dyn Fn(&Row) -> bool| {
                rows.retain(|row| {
                    let keep = keep(row);
                    if !keep {
                        inner.list.remove(&row.row);
                    }
                    keep
                })
            };
            drop_rows(&|row| trackers.iter().any(|t| t.id == row.id));
            // Promenjen redosled: sve iznova
            let ids: Vec<i32> = trackers.iter().map(|t| t.id).collect();
            let position = |id: i32| ids.iter().position(|i| *i == id);
            if !rows.iter().enumerate().all(|(i, row)| position(row.id) == Some(i)) {
                rows.drain(..).for_each(|row| inner.list.remove(&row.row));
            }
            for tracker in &trackers[rows.len()..] {
                let row = self.create_row(tracker);
                inner.list.append(&row.row);
                rows.push(row);
            }
            for (row, tracker) in rows.iter().zip(&trackers) {
                let (title, text) = tracker.texts(!inner.compact);
                row.row.set_title(&gtk::glib::markup_escape_text(&title));
                crate::ui::set_status_dot(&row.row, Some(tracker.dot()));
                row.row.set_subtitle(&gtk::glib::markup_escape_text(&text));
                row.icon.set_opacity(if tracker.working { 1.0 } else { 0.4 });
            }
        }
        if inner.compact {
            fit_height(&inner.list);
        }
        (inner.on_update)(torrent);
    }

    fn create_row(&self, tracker: &Tracker) -> Row {
        // Uvek isti broj linija: lista se završava na granici reda
        let row = libadwaita::ActionRow::builder().title_lines(1).subtitle_lines(1).build();
        let icon = gtk::Image::from_icon_name("network-server-symbolic");
        icon.set_pixel_size(20);
        icon.add_css_class("status-icon");
        row.add_prefix(&icon);

        let delete = gtk::Button::builder()
            .css_classes(["flat", "circular", "row-button", "tracker-delete"])
            .icon_name("user-trash-symbolic")
            .valign(gtk::Align::Center)
            .build();
        // Bez tooltip-a: prekrio bi kante ispod
        delete.update_property(&[gtk::accessible::Property::Label("Remove this tracker")]);
        let this = Rc::downgrade(&self.0);
        let (id, announce) = (tracker.id, tracker.announce.clone());
        delete.connect_clicked(move |_| {
            if let Some(this) = this.upgrade() {
                TrackerList(this).remove(id, &announce);
            }
        });
        row.add_suffix(&delete);
        Row { id: tracker.id, row, icon }
    }

    /// Red nestaje odmah, a Transmission stiže za njim
    fn remove(&self, id: i32, announce: &str) {
        let inner = &self.0;
        if !inner.removed.borrow_mut().insert(id) {
            return;
        }
        // Bez ovoga prozor ostane bez fokusa, pa u dijalogu ne radi Esc
        if let Some(dialog) = self.dialog() {
            dialog.grab_focus();
        } else if let Some(window) = inner.list.root().and_downcast::<gtk::Window>() {
            GtkWindowExt::set_focus(&window, gtk::Widget::NONE);
        }
        inner.rows.borrow_mut().retain(|row| {
            if row.id == id {
                inner.list.remove(&row.row);
            }
            row.id != id
        });
        if inner.compact {
            fit_height(&inner.list);
        }
        let this = self.clone();
        let announce = announce.to_string();
        gtk::glib::spawn_future_local(async move {
            if this.change(Change::Remove(id)).await {
                this.offer_undo(announce);
            } else {
                this.0.removed.borrow_mut().remove(&id);
            }
            this.reload().await;
        });
    }

    /// Jedan toast za sve što je obrisano dok je bio na ekranu
    fn offer_undo(&self, announce: String) {
        let previous = self.0.undo.borrow_mut().take();
        let urls = previous.as_ref().map(|(_, urls)| urls.take()).unwrap_or_default();
        if let Some((toast, _)) = previous {
            toast.dismiss();
        }
        let urls: Undo = Rc::new(RefCell::new([urls, vec![announce]].concat()));
        let toast = libadwaita::Toast::builder()
            .title(details::trackers_removed_text(urls.borrow().len()))
            .button_label("Undo")
            .timeout(6)
            .priority(libadwaita::ToastPriority::High)
            .build();
        toast.connect_button_clicked({
            let (this, urls) = (self.clone(), urls.clone());
            move |_| this.add(urls.take())
        });
        // Toast drži listu (zbog Undo), a lista toast — prekida se kad nestane sa ekrana
        toast.connect_dismissed({
            let this = Rc::downgrade(&self.0);
            move |toast| {
                let Some(this) = this.upgrade() else { return };
                let ours = this.undo.borrow().as_ref().is_some_and(|(shown, _)| shown == toast);
                if ours {
                    this.undo.take();
                }
            }
        });
        *self.0.undo.borrow_mut() = Some((toast.clone(), urls));
        self.show(toast);
    }

    fn add(&self, urls: Vec<String>) {
        if !urls.is_empty() {
            self.run(Change::Add(urls));
        }
    }

    pub fn announce(&self) {
        self.run(Change::Announce);
    }

    fn run(&self, change: Change) {
        let this = self.clone();
        gtk::glib::spawn_future_local(async move {
            this.change(change).await;
            this.reload().await;
        });
    }

    /// Posle svake promene se ostali trackeri odmah pitaju ponovo
    async fn change(&self, change: Change) -> bool {
        let id = self.0.torrent_id;
        let what = match &change {
            Change::Add(_) => "add the tracker",
            Change::Remove(_) => "remove the tracker",
            Change::Announce => "ask the trackers",
        };
        let result = crate::run_on_tokio(async move {
            let url = crate::config::transmission_url();
            let mut client = get_transmission_client(&url)?;
            let only_announce = matches!(change, Change::Announce);
            match change {
                Change::Add(urls) => {
                    for tracker in &urls {
                        client.add_tracker(id, tracker).await?;
                    }
                }
                Change::Remove(tracker) => client.remove_tracker(id, tracker).await?,
                Change::Announce => {}
            }
            let announced = client.set_torrent_action(id, "torrent-reannounce").await;
            if let Some(session_id) = &client.session_id {
                update_client_session_id(&url, session_id.clone());
            }
            if only_announce { announced } else { Ok(()) }
        })
        .await
        .unwrap_or_else(|| Err(anyhow::anyhow!("Tokio task failed")));
        if let Err(e) = &result {
            eprintln!("❌ Could not {what}: {e}");
            self.show(libadwaita::Toast::builder().title(format!("Could not {what}")).timeout(4).build());
        }
        result.is_ok()
    }

    /// Lista se osvežava sama, ali tek za 2–3 s
    async fn reload(&self) {
        let id = self.0.torrent_id;
        let torrent = crate::run_on_tokio(async move {
            get_transmission_client(&crate::config::transmission_url())?.get_torrent_details(id).await
        })
        .await;
        if let Some(Ok(Some(torrent))) = torrent {
            self.update(&torrent);
        }
    }

    fn dialog(&self) -> Option<libadwaita::PreferencesDialog> {
        self.0.list.ancestor(libadwaita::PreferencesDialog::static_type()).and_downcast()
    }

    /// Dijalog prekriva toast-ove glavnog prozora, pa ima svoje
    fn show(&self, toast: libadwaita::Toast) {
        match self.dialog() {
            Some(dialog) => dialog.add_toast(toast),
            None => crate::ui::window::add_app_toast(toast),
        }
    }

    pub fn show_add_dialog(&self) {
        let entry = libadwaita::EntryRow::builder().title("Announce URL").build();
        entry.add_prefix(&gtk::Image::from_icon_name("network-server-symbolic"));
        let group = libadwaita::PreferencesGroup::builder()
            .title("Tracker URL")
            .description("Enter the announce URL for the new tracker")
            .build();
        group.add(&entry);
        let content = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .margin_top(32)
            .margin_bottom(32)
            .margin_start(32)
            .margin_end(32)
            .width_request(380)
            .build();
        content.append(&group);

        let dialog = libadwaita::AlertDialog::builder().heading("Add Tracker").extra_child(&content).build();
        dialog.add_responses(&[("cancel", "Cancel"), ("add", "Add")]);
        dialog.set_response_appearance("add", libadwaita::ResponseAppearance::Suggested);
        let this = self.clone();
        dialog.connect_response(Some("add"), move |_, _| {
            let url = entry.text().trim().to_string();
            if !url.is_empty() {
                this.add(vec![url]);
            }
        });
        dialog.present(Some(&self.0.list));
    }
}

/// Visina liste u bočnoj traci. Duža lista je visoka tačno ROWS_VISIBLE redova (mereno, zavisi
/// od fonta), pa se završava na liniji između redova.
fn fit_height(list: &gtk::ListBox) {
    let Some(scrolled) = list.ancestor(gtk::ScrolledWindow::static_type()).and_downcast::<gtk::ScrolledWindow>() else {
        return;
    };
    // Bez trackera nema ni prazne kartice; "No trackers" piše u zaglavlju
    if let Some(card) = scrolled.parent() {
        card.set_visible(list.row_at_index(0).is_some());
    }
    let height = if list.row_at_index(ROWS_VISIBLE).is_none() {
        scrolled.set_vscrollbar_policy(gtk::PolicyType::Never);
        -1
    } else {
        scrolled.set_vscrollbar_policy(gtk::PolicyType::Automatic);
        (0..ROWS_VISIBLE)
            .filter_map(|i| list.row_at_index(i))
            .map(|row| row.measure(gtk::Orientation::Vertical, -1).1)
            .sum()
    };
    // Redosled: GTK traži da min nikad ne pređe max
    scrolled.set_min_content_height(-1);
    scrolled.set_max_content_height(height);
    scrolled.set_min_content_height(height);
}
