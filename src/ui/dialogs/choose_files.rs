//! Izbor fajlova pre preuzimanja (ideja: „torrent_choice“ iz rustyfiles; isto kao Windows).
//! Dijalog samo prikazuje događaje i šalje jednu odluku; sve sa daemonom radi
//! `torrenter_core::choose` (tu piše i kako magnet dolazi do spiska fajlova).
//!
//! Spisak je isto stablo foldera kao Properties › Files. **Download** isključi neoznačene
//! fajlove i pokrene torrent; **Cancel** (i zatvaranje dijaloga, Esc) ukloni torrent — kao
//! da nije ni dodat. Magnet čeka da neko pošalje spisak; Download tada dodaje ceo torrent.

use gtk::prelude::*;
use libadwaita::prelude::*;
use std::cell::{Cell, RefCell};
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
                        dialog = Some(ChooseDialog::open(&window, &name, &url, tx));
                    }
                }
                Event::Folder { dir, free } => {
                    if let Some(d) = &dialog {
                        d.folder.show(dir, free);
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

/// Red „Download Folder“ iznad spiska: putanja, slobodno mesto i Change…
struct FolderRow {
    clamp: libadwaita::Clamp,
    row: libadwaita::ActionRow,
    dir: RefCell<String>,
    free: Cell<Option<i64>>,
    /// Veličina označenih fajlova (0 dok nema spiska)
    needed: Cell<i64>,
    /// Folder koji je korisnik izabrao (None = podrazumevani)
    chosen: RefCell<Option<String>>,
}

impl FolderRow {
    fn new(window: &libadwaita::ApplicationWindow, url: &str) -> Rc<Self> {
        let row = libadwaita::ActionRow::builder().title("Download Folder").title_lines(1).subtitle_lines(1).build();
        // Ista ikonica kao folderi u spisku ispod
        let icon = gtk::Image::from_icon_name("folder-symbolic");
        icon.set_pixel_size(20);
        icon.add_css_class("accent-color");
        row.add_prefix(&icon);
        let group = libadwaita::PreferencesGroup::new();
        group.add(&row);
        // Iste mere kao AdwPreferencesPage ispod
        group.set_margin_top(12);
        group.set_margin_start(12);
        group.set_margin_end(12);
        // Razmak ostaje i kad se spisak skroluje; za toliko je manja gornja margina strane
        // (.choose-files-page), pa je razmak u mirovanju isti kao u Preferences
        group.set_margin_bottom(12);
        let clamp = libadwaita::Clamp::builder().maximum_size(600).tightening_threshold(400).child(&group).build();
        let this = Rc::new(Self {
            clamp,
            row,
            dir: RefCell::default(),
            free: Cell::new(None),
            needed: Cell::new(0),
            chosen: RefCell::default(),
        });
        if choose::can_change_folder(url) {
            let change = gtk::Button::with_label("Change…");
            change.set_valign(gtk::Align::Center);
            change.set_tooltip_text(Some("Choose another folder for this torrent"));
            this.row.add_suffix(&change);
            let weak = Rc::downgrade(&this);
            let window = window.downgrade();
            let url = url.to_string();
            change.connect_clicked(move |_| {
                if let (Some(this), Some(window)) = (weak.upgrade(), window.upgrade()) {
                    this.pick(&window, &url);
                }
            });
        }
        this
    }

    fn pick(self: &Rc<Self>, window: &libadwaita::ApplicationWindow, url: &str) {
        let picker = gtk::FileDialog::builder().title("Select Download Folder").modal(true).build();
        let current = self.dir.borrow().clone();
        if std::path::Path::new(&current).is_dir() {
            picker.set_initial_folder(Some(&gtk::gio::File::for_path(&current)));
        }
        let weak = Rc::downgrade(self);
        let url = url.to_string();
        picker.select_folder(Some(window), gtk::gio::Cancellable::NONE, move |result| {
            let Some(path) = result.ok().and_then(|f| f.path()) else { return };
            let Some(this) = weak.upgrade() else { return };
            let dir = path.to_string_lossy().into_owned();
            *this.chosen.borrow_mut() = Some(dir.clone());
            this.show(dir.clone(), None);
            gtk::glib::spawn_future_local(async move {
                let free = crate::run_on_tokio(choose::free_space(url, dir.clone())).await.flatten();
                if *this.dir.borrow() == dir {
                    this.show(dir, free);
                }
            });
        });
    }

    fn show(&self, dir: String, free: Option<i64>) {
        self.row.set_title(&gtk::glib::markup_escape_text(&dir));
        self.row.set_tooltip_text(Some(&dir));
        *self.dir.borrow_mut() = dir;
        self.free.set(free);
        self.show_space();
    }

    fn need(&self, bytes: i64) {
        self.needed.set(bytes);
        self.show_space();
    }

    fn show_space(&self) {
        // Folder još nije stigao od daemona
        if self.dir.borrow().is_empty() {
            return;
        }
        let (text, fits) = choose::space_text(self.free.get(), self.needed.get());
        self.row.set_subtitle(&text);
        if fits {
            self.row.remove_css_class("not-enough-space");
        } else {
            self.row.add_css_class("not-enough-space");
        }
    }
}

struct ChooseDialog {
    folder: Rc<FolderRow>,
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
        url: &str,
        decision: tokio::sync::oneshot::Sender<Decision>,
    ) -> Self {
        let decision = Rc::new(RefCell::new(Some(decision)));
        let tree: Rc<RefCell<Option<Rc<FileTreeState>>>> = Rc::default();
        let folder = FolderRow::new(window, url);

        let title = libadwaita::WindowTitle::new("Choose Files", name);
        let header = libadwaita::HeaderBar::new();
        header.set_title_widget(Some(&title));

        let waiting = libadwaita::StatusPage::builder()
            .build();
        waiting.set_paintable(Some(&libadwaita::SpinnerPaintable::new(Some(&waiting))));
        let files_page = libadwaita::PreferencesPage::new();
        files_page.add_css_class("choose-files-page");
        let stack = gtk::Stack::new();
        stack.set_transition_type(gtk::StackTransitionType::Crossfade);
        stack.add_named(&waiting, Some("wait"));
        stack.add_named(&files_page, Some("tree"));
        stack.set_visible_child_name("wait");

        let root_toolbar = libadwaita::ToolbarView::new();
        root_toolbar.add_top_bar(&header);
        stack.set_vexpand(true);
        let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
        content.append(&folder.clamp);
        content.append(&stack);
        root_toolbar.set_content(Some(&content));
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
        dialog.add_css_class("choose-files-dialog");

        download.connect_clicked({
            let decision = decision.clone();
            let tree = tree.clone();
            let folder = folder.clone();
            let dialog = dialog.downgrade();
            move |_| {
                if let Some(tx) = decision.borrow_mut().take() {
                    let skipped = tree.borrow().as_ref().map(|s| s.skipped()).unwrap_or_default();
                    let _ = tx.send(Decision::Download { skipped, folder: folder.chosen.borrow().clone() });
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
            folder,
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
        let folder = Rc::downgrade(&self.folder);
        state.register(Box::new(move |state| {
            let (Some(title), Some(download)) = (title.upgrade(), download.upgrade()) else {
                return false;
            };
            let (wanted, total, size) = state.wanted_summary();
            title.set_subtitle(&format!("{} of {}  •  {}", wanted, files_word(total), format_size(size)));
            download.set_sensitive(wanted > 0);
            if let Some(folder) = folder.upgrade() {
                folder.need(size);
            }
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
