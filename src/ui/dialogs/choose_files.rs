//! Izbor fajlova pre preuzimanja (ideja: „torrent_choice“ iz rustyfiles; isto kao Windows).
//! Dijalog samo prikazuje događaje i šalje jednu odluku; sve sa daemonom radi
//! `torrenter_core::choose` (tu piše i kako magnet dolazi do spiska fajlova).
//!
//! Spisak je isto stablo foldera kao Properties › Files. **Download** isključi neoznačene
//! fajlove i pokrene torrent; **Cancel** (i zatvaranje dijaloga, Esc) ukloni torrent — kao
//! da nije ni dodat. Magnet čeka da neko pošalje spisak; Download tada dodaje ceo torrent.

use gtk::prelude::*;
use libadwaita::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

use torrenter_core::choose::{self, Decision, Event};
use torrenter_core::transmission::AddSource;

use crate::ui::dialogs::torrent_properties::widgets::files::file_tree::{
    create_choose_files_group, files_word, FileTreeState,
};
use crate::utils::format_size;

/// Da li dodavanje (Add dijalog, clipboard baner) prvo pita koje fajlove
pub fn choose_files_enabled() -> bool {
    match crate::ui::window::app_config() {
        Some(config) => config.borrow().choose_files_on_add,
        None => crate::config::AppConfig::load().map(|c| c.choose_files_on_add).unwrap_or(true),
    }
}

/// Opcija iz Add dijaloga — u podešavanja prozora (snimaju se i pri izlasku) i odmah na disk
pub fn set_choose_files_enabled(enabled: bool) {
    if let Some(config) = crate::ui::window::app_config() {
        config.borrow_mut().choose_files_on_add = enabled;
        if let Err(e) = config.borrow().save() {
            eprintln!("Failed to save config: {}", e);
        }
    }
}

/// Dodaj torrent: odmah (opcija isključena) ili uz izbor fajlova
pub fn add_torrent(window: &libadwaita::ApplicationWindow, source: AddSource) {
    let url = crate::config::transmission_url();
    if !choose_files_enabled() {
        gtk::glib::spawn_future_local(async move {
            crate::run_on_tokio(async move {
                let mut client = match crate::get_transmission_client(&url) {
                    Ok(client) => client,
                    Err(e) => return eprintln!("❌ Failed to create client: {}", e),
                };
                let result = match &source {
                    AddSource::Metainfo(data) => client.add_torrent_file(data).await,
                    AddSource::Link(link) => client.add_torrent_url(link).await,
                };
                match result {
                    Ok(_) => println!("✅ Torrent added"),
                    Err(e) => eprintln!("❌ Failed to add torrent: {}", e),
                }
                if let Some(session_id) = &client.session_id {
                    crate::update_client_session_id(&url, session_id.clone());
                }
            })
            .await;
            crate::ui::torrent_list::trigger_immediate_refresh();
        });
        return;
    }

    let (event_tx, mut events) = tokio::sync::mpsc::unbounded_channel();
    let (decision_tx, decision_rx) = tokio::sync::oneshot::channel();
    crate::TOKIO_RUNTIME.spawn(choose::run(url.clone(), source, event_tx, decision_rx));

    let window = window.clone();
    gtk::glib::spawn_future_local(async move {
        let mut decision_tx = Some(decision_tx);
        let mut dialog: Option<ChooseDialog> = None;
        // Petlja živi i posle zatvaranja dijaloga — do kraja posla u `choose::run`
        while let Some(event) = events.recv().await {
            match event {
                Event::Added { name } => {
                    if let Some(tx) = decision_tx.take() {
                        dialog = Some(ChooseDialog::open(&window, &name, tx));
                    }
                }
                Event::Duplicate { name } => {
                    crate::ui::window::show_app_toast(&format!("“{}” is already in the list", name));
                }
                Event::Waiting { percent, slow } => {
                    if let Some(d) = &dialog {
                        d.show_waiting(percent, slow);
                    }
                }
                Event::Files(torrent) => {
                    if let Some(d) = &dialog {
                        d.show_files(&torrent, &url);
                    }
                }
                Event::Gone => {
                    if let Some(d) = &dialog {
                        d.dialog.close();
                    }
                }
                Event::Failed(e) => {
                    eprintln!("❌ Add torrent: {}", e);
                    crate::ui::window::show_app_toast(&format!("Could not add the torrent: {}", e));
                    if let Some(d) = &dialog {
                        d.dialog.close();
                    }
                }
                Event::Changed => crate::ui::torrent_list::trigger_immediate_refresh(),
            }
        }
    });
}

struct ChooseDialog {
    dialog: libadwaita::Dialog,
    title: libadwaita::WindowTitle,
    stack: gtk::Stack,
    waiting: libadwaita::StatusPage,
    files_page: libadwaita::PreferencesPage,
    select_all: gtk::Button,
    select_none: gtk::Button,
    download: gtk::Button,
    tree: Rc<RefCell<Option<Rc<FileTreeState>>>>,
}

impl ChooseDialog {
    fn open(
        window: &libadwaita::ApplicationWindow,
        name: &str,
        decision: tokio::sync::oneshot::Sender<Decision>,
    ) -> Self {
        let decision = Rc::new(RefCell::new(Some(decision)));
        let tree: Rc<RefCell<Option<Rc<FileTreeState>>>> = Rc::default();

        let title = libadwaita::WindowTitle::new("Choose Files", name);
        let header = libadwaita::HeaderBar::new();
        header.set_title_widget(Some(&title));

        let waiting = libadwaita::StatusPage::builder()
            .build();
        waiting.set_paintable(Some(&libadwaita::SpinnerPaintable::new(Some(&waiting))));
        let files_page = libadwaita::PreferencesPage::new();
        let stack = gtk::Stack::new();
        stack.set_transition_type(gtk::StackTransitionType::Crossfade);
        stack.add_named(&waiting, Some("wait"));
        stack.add_named(&files_page, Some("tree"));
        stack.set_visible_child_name("wait");

        let root_toolbar = libadwaita::ToolbarView::new();
        root_toolbar.add_top_bar(&header);
        root_toolbar.set_content(Some(&stack));
        let root_page = libadwaita::NavigationPage::builder()
            .title("Choose Files")
            .child(&root_toolbar)
            .build();
        // Folderi se otvaraju kao podstrane (isto kao Properties › Files)
        let nav = libadwaita::NavigationView::new();
        nav.add(&root_page);

        let select_all = gtk::Button::with_label("Select All");
        let select_none = gtk::Button::with_label("Select None");
        for b in [&select_all, &select_none] {
            b.add_css_class("flat");
            b.set_sensitive(false);
        }
        let cancel = gtk::Button::with_label("Cancel");
        let download = gtk::Button::with_label("Download");
        download.add_css_class("suggested-action");
        download.set_tooltip_text(Some("Download the checked files"));

        let bar = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        bar.set_margin_top(12);
        bar.set_margin_bottom(12);
        bar.set_margin_start(12);
        bar.set_margin_end(12);
        bar.append(&select_all);
        bar.append(&select_none);
        let spacer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        spacer.set_hexpand(true);
        bar.append(&spacer);
        bar.append(&cancel);
        bar.append(&download);

        let outer = libadwaita::ToolbarView::new();
        outer.set_content(Some(&nav));
        outer.add_bottom_bar(&bar);
        outer.set_bottom_bar_style(libadwaita::ToolbarStyle::Raised);

        let dialog = libadwaita::Dialog::builder()
            .title("Choose Files")
            .content_width(600)
            .content_height(640)
            .child(&outer)
            .build();

        download.connect_clicked({
            let decision = decision.clone();
            let tree = tree.clone();
            let dialog = dialog.downgrade();
            move |_| {
                if let Some(tx) = decision.borrow_mut().take() {
                    let skipped = tree.borrow().as_ref().map(|s| s.skipped()).unwrap_or_default();
                    let _ = tx.send(Decision::Download { skipped });
                }
                if let Some(dialog) = dialog.upgrade() {
                    dialog.close();
                }
            }
        });
        cancel.connect_clicked({
            let dialog = dialog.downgrade();
            move |_| {
                if let Some(dialog) = dialog.upgrade() {
                    dialog.close();
                }
            }
        });
        select_all.connect_clicked({
            let tree = tree.clone();
            move |_| {
                if let Some(state) = tree.borrow().as_ref() {
                    state.select_all();
                }
            }
        });
        select_none.connect_clicked({
            let tree = tree.clone();
            move |_| {
                if let Some(state) = tree.borrow().as_ref() {
                    state.select_none();
                }
            }
        });
        // Zatvaranje bez Download (Cancel, X, Esc) = torrent se uklanja
        dialog.connect_closed(move |_| {
            if let Some(tx) = decision.borrow_mut().take() {
                let _ = tx.send(Decision::Cancel);
            }
        });

        let this = Self {
            dialog,
            title,
            stack,
            waiting,
            files_page,
            select_all,
            select_none,
            download,
            tree,
        };
        this.show_waiting(0.0, false);
        this.dialog.present(Some(window));
        this
    }

    fn show_waiting(&self, percent: f64, slow: bool) {
        let (title, text) = choose::waiting_text(percent, slow);
        self.waiting.set_title(title);
        self.waiting.set_description(Some(&text));
        self.download.set_label(choose::download_label(false, slow));
        self.download.set_tooltip_text(Some("Add the whole torrent without waiting for the file list"));
    }

    fn show_files(&self, torrent: &torrenter_core::transmission::TorrentInfo, url: &str) {
        if self.tree.borrow().is_some() {
            return;
        }
        let (group, state) = create_choose_files_group(torrent, url);
        self.files_page.add(&group);
        // Ime torrenta (kod magneta iz linka, sada pravo) ostaje iznad spiska
        self.title.set_title(&torrent.name);
        self.download.set_label(choose::download_label(true, false));
        self.download.set_tooltip_text(Some("Download the checked files"));
        let title = self.title.downgrade();
        let download = self.download.downgrade();
        state.register(Box::new(move |state| {
            let (Some(title), Some(download)) = (title.upgrade(), download.upgrade()) else {
                return false;
            };
            let (wanted, total, size) = state.wanted_summary();
            title.set_subtitle(&format!("{} of {}  •  {}", wanted, files_word(total), format_size(size)));
            download.set_sensitive(wanted > 0);
            true
        }));
        // Jedan fajl: vidi se šta je, ali nema šta da se bira
        let many = state.file_count() > 1;
        for b in [&self.select_all, &self.select_none] {
            b.set_sensitive(many);
            b.set_visible(many);
        }
        *self.tree.borrow_mut() = Some(state);
        self.stack.set_visible_child_name("tree");
    }
}
