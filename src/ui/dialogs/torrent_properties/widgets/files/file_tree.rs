// Files tab — stablo fajlova sa ulaskom u foldere (kao Fragments / Nautilus).
//
// Model podataka je jedini izvor istine:
//   - stablo foldera se pravi JEDNOM iz putanja fajlova
//   - wanted stanje i napredak se čuvaju po INDEKSU fajla
//   - broj fajlova, veličine, procenti i tri-state checkbox foldera se RAČUNAJU iz modela
// Widgeti se nikad ne pretražuju po tekstu (stari kod je koristio `title.contains(path)`,
// što je mešalo foldere i podfoldere).
//
// Prikaz: Files strana pokazuje sadržaj korena; klik na folder otvara podstranu
// sa strelicom nazad (`TreePlace`: Properties dijalog, Files tab u sidebar-u, Choose Files).

use gtk::prelude::*;
use libadwaita::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use crate::ui::progress_row::ProgressRow;
use crate::transmission::TorrentInfo;
use crate::utils::format_size;

// ── Model ─────────────────────────────────────────────────────────────────────

struct FolderNode {
    name: String,
    /// Putanja relativno na koren torrenta (za opis podstrane)
    path: String,
    folders: Vec<FolderNode>,
    /// Fajlovi direktno u ovom folderu (indeksi)
    files: Vec<usize>,
    /// Svi fajlovi u ovom folderu i podfolderima (indeksi)
    all_files: Vec<usize>,
}

impl FolderNode {
    fn new(name: &str, path: &str) -> Self {
        Self {
            name: name.to_string(),
            path: path.to_string(),
            folders: Vec::new(),
            files: Vec::new(),
            all_files: Vec::new(),
        }
    }

    fn insert(&mut self, components: &[&str], index: usize, prefix: &str) {
        self.all_files.push(index);
        if components.len() <= 1 {
            self.files.push(index);
            return;
        }
        let name = components[0];
        let path = if prefix.is_empty() { name.to_string() } else { format!("{}/{}", prefix, name) };
        let pos = match self.folders.iter().position(|f| f.name == name) {
            Some(pos) => pos,
            None => {
                self.folders.push(FolderNode::new(name, &path));
                self.folders.len() - 1
            }
        };
        self.folders[pos].insert(&components[1..], index, &path);
    }

    fn sort(&mut self, names: &[String]) {
        self.folders.sort_by_key(|f| f.name.to_lowercase());
        self.files.sort_by_key(|&i| file_name(&names[i]).to_lowercase());
        for f in &mut self.folders {
            f.sort(names);
        }
    }
}

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// Agregat za folder (ili ceo torrent) izračunat iz modela
struct FolderStats {
    file_count: usize,
    wanted_count: usize,
    wanted_size: i64,
    wanted_completed: i64,
    /// All files, also the skipped ones
    size: i64,
    completed: i64,
}

impl FolderStats {
    /// How much of a skipped folder was downloaded before it was skipped
    fn downloaded(&self) -> f64 {
        if self.size > 0 { self.completed as f64 / self.size as f64 } else { 1.0 }
    }

    fn progress(&self) -> f64 {
        if self.wanted_size > 0 {
            self.wanted_completed as f64 / self.wanted_size as f64
        } else {
            1.0
        }
    }
}

/// Gde je stablo prikazano
#[derive(Clone, Copy, PartialEq, Eq)]
enum TreePlace {
    /// Properties dijalog (izgled Classic)
    Dialog,
    /// Files tab u sidebar-u (izgled Tabs): lista ide do dna taba
    Panel,
    /// Izbor fajlova pre preuzimanja (Add): bez napretka, samo veličine i kvadratići
    Choosing,
}

pub struct FileTreeState {
    torrent_id: i32,
    download_dir: String,
    transmission_url: String,
    names: Vec<String>,
    lengths: Vec<i64>,
    completed: RefCell<Vec<i64>>,
    wanted: RefCell<Vec<bool>>,
    /// Wanted stanje je postavljeno iz podataka sa servera (posle toga ga menja samo korisnik)
    wanted_initialized: Cell<bool>,
    root: FolderNode,
    /// true dok se widgeti programski ažuriraju — handleri checkbox-a tada ne rade ništa
    updating: Cell<bool>,
    /// Funkcije za osvežavanje prikazanih redova; vraćaju false kad widget više ne postoji
    updaters: RefCell<Vec<Box<dyn Fn(&FileTreeState) -> bool>>>,
    place: TreePlace,
}

impl FileTreeState {
    fn from_torrent(torrent: &TorrentInfo, transmission_url: &str, place: TreePlace) -> Rc<Self> {
        let files = torrent.files.clone().unwrap_or_default();
        let names: Vec<String> = files
            .iter()
            .map(|f| f.get("name").and_then(|n| n.as_str()).unwrap_or("Unknown").to_string())
            .collect();
        let lengths: Vec<i64> = files
            .iter()
            .map(|f| f.get("length").and_then(|l| l.as_i64()).unwrap_or(0))
            .collect();

        let mut root = FolderNode::new("", "");
        for (i, name) in names.iter().enumerate() {
            let components: Vec<&str> = name.split('/').filter(|c| !c.is_empty()).collect();
            if components.is_empty() {
                root.all_files.push(i);
                root.files.push(i);
            } else {
                root.insert(&components, i, "");
            }
        }
        root.sort(&names);

        let state = Rc::new(Self {
            torrent_id: torrent.id,
            download_dir: torrent.download_dir.clone().unwrap_or_default(),
            transmission_url: transmission_url.to_string(),
            completed: RefCell::new(vec![0; names.len()]),
            wanted: RefCell::new(vec![true; names.len()]),
            wanted_initialized: Cell::new(false),
            names,
            lengths,
            root,
            updating: Cell::new(false),
            updaters: RefCell::new(Vec::new()),
            place,
        });
        state.apply_server_data(torrent);
        state
    }

    pub fn file_count(&self) -> usize {
        self.names.len()
    }

    /// Napredak uvek; wanted samo prvi put (posle toga ga kontroliše korisnik —
    /// sprečava da refresh "vrati" checkbox-e dok RPC još nije stigao do daemona)
    fn apply_server_data(&self, torrent: &TorrentInfo) {
        let file_stats = torrent.file_stats.as_ref();
        let files = torrent.files.as_ref();

        {
            let mut completed = self.completed.borrow_mut();
            for (i, c) in completed.iter_mut().enumerate() {
                let bytes = file_stats
                    .and_then(|fs| fs.get(i))
                    .and_then(|f| f.get("bytesCompleted"))
                    .or_else(|| files.and_then(|f| f.get(i)).and_then(|f| f.get("bytesCompleted")))
                    .and_then(|b| b.as_i64());
                if let Some(bytes) = bytes {
                    *c = bytes;
                }
            }
        }

        if !self.wanted_initialized.get() {
            let mut any = false;
            let mut wanted = self.wanted.borrow_mut();
            for (i, w) in wanted.iter_mut().enumerate() {
                let value = file_stats
                    .and_then(|fs| fs.get(i))
                    .and_then(|f| f.get("wanted"))
                    .and_then(|w| w.as_bool())
                    .or_else(|| torrent.wanted.as_ref().and_then(|w| w.get(i)).map(|&v| v != 0));
                if let Some(value) = value {
                    *w = value;
                    any = true;
                }
            }
            if any {
                self.wanted_initialized.set(true);
            }
        }
    }

    fn stats(&self, indices: &[usize]) -> FolderStats {
        let wanted = self.wanted.borrow();
        let completed = self.completed.borrow();
        let mut s = FolderStats { file_count: indices.len(), wanted_count: 0, wanted_size: 0, wanted_completed: 0, size: 0, completed: 0 };
        for &i in indices {
            s.size += self.lengths[i];
            s.completed += completed[i].min(self.lengths[i]);
            if wanted[i] {
                s.wanted_count += 1;
                s.wanted_size += self.lengths[i];
                s.wanted_completed += completed[i].min(self.lengths[i]);
            }
        }
        s
    }

    fn file_progress(&self, i: usize) -> f64 {
        let len = self.lengths[i];
        if len > 0 {
            (self.completed.borrow()[i] as f64 / len as f64).min(1.0)
        } else {
            1.0
        }
    }

    /// Osveži sve prikazane redove iz modela (bez okidanja handlera)
    fn refresh_widgets(&self) {
        self.updating.set(true);
        self.updaters.borrow_mut().retain(|update| update(self));
        self.updating.set(false);
    }

    pub(crate) fn register(&self, updater: Box<dyn Fn(&FileTreeState) -> bool>) {
        self.updating.set(true);
        updater(self);
        self.updating.set(false);
        self.updaters.borrow_mut().push(updater);
    }

    /// Promeni wanted za date fajlove: model → widgeti → RPC
    fn set_wanted(&self, indices: Vec<usize>, value: bool) {
        if indices.is_empty() {
            return;
        }
        {
            let mut wanted = self.wanted.borrow_mut();
            for &i in &indices {
                wanted[i] = value;
            }
        }
        self.wanted_initialized.set(true);
        self.refresh_widgets();
        self.send_wanted(indices, value);
    }

    fn send_wanted(&self, indices: Vec<usize>, value: bool) {
        let torrent_id = self.torrent_id;
        let url = self.transmission_url.clone();
        crate::TOKIO_RUNTIME.spawn(async move {
            match crate::get_transmission_client(&url) {
                Ok(mut client) => {
                    if let Err(e) = client.set_files_wanted(torrent_id, indices, value).await {
                        eprintln!("❌ Failed to set files wanted={}: {}", value, e);
                    }
                    if let Some(sid) = &client.session_id {
                        crate::update_client_session_id(&url, sid.clone());
                    }
                }
                Err(e) => eprintln!("❌ Failed to get transmission client: {}", e),
            }
            // Lista torrenta (✴️, veličina, progres) odmah prati promenu
            crate::ui::torrent_list::trigger_immediate_refresh();
        });
    }

    pub(crate) fn total_wanted(&self) -> usize {
        self.wanted.borrow().iter().filter(|&&w| w).count()
    }

    /// (izabranih fajlova, svih fajlova, veličina izabranih)
    pub(crate) fn wanted_summary(&self) -> (usize, usize, i64) {
        let s = self.stats(&self.root.all_files);
        (s.wanted_count, s.file_count, s.wanted_size)
    }

    /// Od čega se sastoji (kartica Content)
    fn content(&self) -> torrenter_core::content::Content {
        torrenter_core::content::Content::new(&self.names, &self.lengths, &self.completed.borrow(), &self.wanted.borrow())
    }

    /// Indeksi fajlova koji se NE preuzimaju
    pub(crate) fn skipped(&self) -> Vec<usize> {
        self.wanted.borrow().iter().enumerate().filter(|(_, &w)| !w).map(|(i, _)| i).collect()
    }

    // ── Bulk operacije ──

    pub fn select_all(&self) {
        let indices: Vec<usize> = (0..self.file_count()).filter(|&i| !self.wanted.borrow()[i]).collect();
        self.set_wanted(indices, true);
    }

    pub fn select_none(&self) {
        let indices: Vec<usize> = (0..self.file_count()).filter(|&i| self.wanted.borrow()[i]).collect();
        self.set_wanted(indices, false);
    }

    pub fn invert(&self) {
        let (to_want, to_skip): (Vec<usize>, Vec<usize>) =
            (0..self.file_count()).partition(|&i| !self.wanted.borrow()[i]);
        if to_want.is_empty() {
            // Invert bi preskočio sve fajlove — ne radi ništa
            return;
        }
        {
            let mut wanted = self.wanted.borrow_mut();
            for &i in &to_want {
                wanted[i] = true;
            }
            for &i in &to_skip {
                wanted[i] = false;
            }
        }
        self.wanted_initialized.set(true);
        self.refresh_widgets();
        self.send_wanted(to_want, true);
        self.send_wanted(to_skip, false);
    }
}

// ── Javni interfejs za page_layout / refresh ─────────────────────────────────

/// Napravi "File List" grupu i stanje stabla
pub fn create_file_tree_group(
    torrent: &TorrentInfo,
    transmission_url: &str,
) -> (libadwaita::PreferencesGroup, Rc<FileTreeState>) {
    build_file_tree_group(torrent, transmission_url, TreePlace::Dialog)
}

/// Isto stablo u Files tabu sidebar-a
pub fn create_panel_file_tree_group(
    torrent: &TorrentInfo,
    transmission_url: &str,
) -> (libadwaita::PreferencesGroup, Rc<FileTreeState>) {
    build_file_tree_group(torrent, transmission_url, TreePlace::Panel)
}

/// Isto stablo za izbor fajlova pre preuzimanja (bez napretka)
pub fn create_choose_files_group(
    torrent: &TorrentInfo,
    transmission_url: &str,
) -> (libadwaita::PreferencesGroup, Rc<FileTreeState>) {
    build_file_tree_group(torrent, transmission_url, TreePlace::Choosing)
}

fn build_file_tree_group(
    torrent: &TorrentInfo,
    transmission_url: &str,
    place: TreePlace,
) -> (libadwaita::PreferencesGroup, Rc<FileTreeState>) {
    let state = FileTreeState::from_torrent(torrent, transmission_url, place);
    let group = libadwaita::PreferencesGroup::new();

    if state.file_count() == 0 {
        group.set_title("File List");
        let row = libadwaita::ActionRow::builder()
            .title("No Files Available")
            .subtitle("File information is not yet available for this torrent")
            .sensitive(false)
            .build();
        let icon = gtk::Image::from_icon_name(crate::ui::NOTE_ICON);
        icon.set_pixel_size(20);
        icon.add_css_class("dim-label");
        row.add_prefix(&icon);
        group.add(&row);
        return (group, state);
    }

    // Jedan glavni folder bez drugih fajlova (najčešće ime torrenta) — prikaži odmah njegov
    // sadržaj, bez suvišnog klika
    let root: &FolderNode = if state.root.files.is_empty() && state.root.folders.len() == 1 {
        &state.root.folders[0]
    } else {
        &state.root
    };

    group.set_title(&if place == TreePlace::Choosing {
        "Files".to_string()
    } else {
        format!("File List ({} total)", state.file_count())
    });
    if !root.name.is_empty() {
        group.set_description(Some(&format!("📁 {}", escape(&root.name))));
    } else if !root.folders.is_empty() {
        group.set_description(Some("Click a folder to open it"));
    }

    let list = new_boxed_list();
    fill_folder_list(&list, &state, folder_id(&state, root));
    if place == TreePlace::Panel {
        group.add(&fit_panel(&group, &list));
    } else {
        group.add(&list);
    }

    // Zaglavlje: meni ⋯ i checkbox za ceo prikazani koren (kad je koren jedan glavni folder)
    if state.file_count() > 1 {
        let suffix = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        if place != TreePlace::Choosing {
            suffix.append(&create_select_menu(&state));
        }
        if !root.name.is_empty() {
            suffix.append(&create_header_checkbox(&state, folder_id(&state, root)));
        }
        group.set_header_suffix(Some(&suffix));
    }

    (group, state)
}

/// Kartica Content: odmah prati izbor fajlova, a napredak pri osvežavanju
pub fn create_content_group(state: &FileTreeState) -> libadwaita::PreferencesGroup {
    let group = libadwaita::PreferencesGroup::builder().title("Content").visible(state.file_count() > 0).build();
    let card = crate::ui::content_card::ContentCard::new();
    group.add(&card.root);
    let weak = group.downgrade();
    state.register(Box::new(move |state| {
        card.update(state.content());
        weak.upgrade().is_some()
    }));
    group
}

/// Select All / Select None / Invert
fn create_select_menu(state: &Rc<FileTreeState>) -> gtk::MenuButton {
    let menu = gtk::gio::Menu::new();
    let actions = gtk::gio::SimpleActionGroup::new();
    let items: [(&str, &str, fn(&FileTreeState)); 3] = [
        ("Select All", "all", FileTreeState::select_all),
        ("Select None", "none", FileTreeState::select_none),
        ("Invert Selection", "invert", FileTreeState::invert),
    ];
    for (label, name, run) in items {
        menu.append(Some(label), Some(&format!("files.{name}")));
        let action = gtk::gio::SimpleAction::new(name, None);
        let state = state.clone();
        action.connect_activate(move |_, _| run(&state));
        actions.add_action(&action);
    }
    let button = gtk::MenuButton::builder()
        .icon_name("view-more-symbolic")
        .menu_model(&menu)
        .valign(gtk::Align::Center)
        .tooltip_text("Select files")
        .build();
    button.add_css_class("flat");
    button.add_css_class("select-menu");
    button.insert_action_group("files", Some(&actions));
    button
}

/// Pozvati iz Properties refresh-a sa svežim podacima
pub fn update_file_tree(state: &FileTreeState, torrent: &TorrentInfo) {
    state.apply_server_data(torrent);
    state.refresh_widgets();
}

// ── Navigacija kroz stablo ────────────────────────────────────────────────────

/// Folder se identifikuje putanjom indeksa od korena (bez referenci u closure-ima)
type FolderId = Vec<usize>;

fn folder_id(state: &FileTreeState, target: &FolderNode) -> FolderId {
    fn find(node: &FolderNode, target: *const FolderNode, path: &mut Vec<usize>) -> bool {
        if std::ptr::eq(node, target) {
            return true;
        }
        for (i, child) in node.folders.iter().enumerate() {
            path.push(i);
            if find(child, target, path) {
                return true;
            }
            path.pop();
        }
        false
    }
    let mut path = Vec::new();
    find(&state.root, target, &mut path);
    path
}

fn folder_by_id<'a>(state: &'a FileTreeState, id: &[usize]) -> &'a FolderNode {
    let mut node = &state.root;
    for &i in id {
        node = &node.folders[i];
    }
    node
}

fn new_boxed_list() -> gtk::ListBox {
    let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).build();
    list.add_css_class("boxed-list");
    list
}

fn fill_folder_list(list: &gtk::ListBox, state: &Rc<FileTreeState>, id: FolderId) {
    let node = folder_by_id(state, &id);
    for i in 0..node.folders.len() {
        let mut child_id = id.clone();
        child_id.push(i);
        list.append(&create_folder_row(state, child_id));
    }
    for &file_index in &node.files {
        list.append(&create_file_row(state, file_index));
    }
}

fn open_folder_page(widget: &gtk::Widget, state: &Rc<FileTreeState>, id: FolderId) {
    // Properties = PreferencesDialog (push_subpage); Files tab i izbor fajlova = NavigationView
    let dialog = widget
        .ancestor(libadwaita::PreferencesDialog::static_type())
        .and_downcast::<libadwaita::PreferencesDialog>();
    let nav_view = widget
        .ancestor(libadwaita::NavigationView::static_type())
        .and_downcast::<libadwaita::NavigationView>();
    if dialog.is_none() && nav_view.is_none() {
        return;
    }
    let node = folder_by_id(state, &id);

    let group = libadwaita::PreferencesGroup::new();
    group.set_title(&escape(&node.name));
    group.set_description(Some(&escape(&node.path)));
    group.set_header_suffix(Some(&create_header_checkbox(state, id.clone())));

    let list = new_boxed_list();
    fill_folder_list(&list, state, id);
    if state.place == TreePlace::Panel {
        group.add(&fit_panel(&group, &list));
    } else {
        group.add(&list);
    }

    let page = libadwaita::PreferencesPage::new();
    page.add(&group);

    let header = libadwaita::HeaderBar::new();
    // U sidebar-u je ovo zaglavlje usred prozora — bez dugmadi za zatvaranje prozora
    if state.place == TreePlace::Panel {
        header.set_show_start_title_buttons(false);
        header.set_show_end_title_buttons(false);
    }
    let toolbar = libadwaita::ToolbarView::new();
    toolbar.add_top_bar(&header);
    toolbar.set_content(Some(&page));

    let nav_page = libadwaita::NavigationPage::builder()
        .title(&node.name)
        .child(&toolbar)
        .build();
    match (dialog, nav_view) {
        (Some(dialog), _) => dialog.push_subpage(&nav_page),
        (None, Some(nav_view)) => nav_view.push(&nav_page),
        _ => {}
    }
}

// ── Redovi ────────────────────────────────────────────────────────────────────

fn create_folder_checkbox(state: &Rc<FileTreeState>, id: FolderId) -> gtk::CheckButton {
    let checkbox = gtk::CheckButton::new();
    checkbox.set_valign(gtk::Align::Center);
    checkbox.set_tooltip_text(Some("Download all files in this folder"));

    checkbox.connect_toggled({
        let state = state.clone();
        let id = id.clone();
        move |_| {
            if state.updating.get() {
                return;
            }
            let node = folder_by_id(&state, &id);
            let all_wanted = state.stats(&node.all_files).wanted_count == node.all_files.len();
            let indices = node.all_files.clone();
            // Pun folder → preskoči sve; delimičan/prazan → uzmi sve
            state.set_wanted(indices, !all_wanted);
        }
    });

    let weak = checkbox.downgrade();
    state.register(Box::new(move |state| {
        let Some(cb) = weak.upgrade() else { return false };
        let node = folder_by_id(state, &id);
        let s = state.stats(&node.all_files);
        let all = s.wanted_count == s.file_count;
        let partial = s.wanted_count > 0 && !all;
        cb.set_inconsistent(partial);
        cb.set_active(all);
        true
    }));

    checkbox
}

/// Checkbox celog foldera u zaglavlju, u istoj koloni sa checkbox-ovima redova ispod
/// (12 px = Adwaita padding ActionRow-a, 2 px = padding reda liste)
fn create_header_checkbox(state: &Rc<FileTreeState>, id: FolderId) -> gtk::CheckButton {
    let checkbox = create_folder_checkbox(state, id);
    checkbox.set_margin_end(14);
    checkbox
}

/// Najmanje ovoliko redova; tek u nižem prozoru se skroluje ceo tab
const PANEL_ROWS_MIN: i32 = 3;
const PANEL_ROW_HEIGHT: i32 = 55;

/// U sidebar-u kartica zauzima ostatak visine taba, a lista se skroluje u njoj (kao Peers):
/// ono iznad ostaje na ekranu i kod torrenta sa stotinama fajlova
fn fit_panel(group: &libadwaita::PreferencesGroup, list: &gtk::ListBox) -> gtk::ScrolledWindow {
    single_line_description(group);
    list.remove_css_class("boxed-list");
    list.add_css_class("card-list");
    let rows = (0..PANEL_ROWS_MIN).take_while(|i| list.row_at_index(*i).is_some()).count() as i32;
    let scrolled = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vexpand(true)
        .min_content_height(rows * PANEL_ROW_HEIGHT)
        .overflow(gtk::Overflow::Hidden)
        .child(list)
        .build();
    scrolled.add_css_class("card");
    scrolled
}

/// Opis grupe (ime foldera) u jednom redu sa … — PreferencesGroup ga inače prelama, pa bi
/// lista stajala niže kod torrenta sa dugim imenom. Celo ime je u tooltip-u.
fn single_line_description(group: &libadwaita::PreferencesGroup) {
    fn find(widget: &gtk::Widget) -> Option<gtk::Label> {
        if let Some(label) = widget.downcast_ref::<gtk::Label>() {
            // Naslov se ne prelama, samo opis
            return label.wraps().then(|| label.clone());
        }
        let mut child = widget.first_child();
        while let Some(current) = child {
            if let Some(label) = find(&current) {
                return Some(label);
            }
            child = current.next_sibling();
        }
        None
    }
    if let Some(label) = find(group.upcast_ref()) {
        label.set_wrap(false);
        label.set_ellipsize(gtk::pango::EllipsizeMode::End);
        label.set_tooltip_text(Some(&label.text()));
    }
}

/// Naslovi redova i grupa su Pango markup, a imena fajlova mogu da sadrže & i <
fn escape(text: &str) -> gtk::glib::GString {
    gtk::glib::markup_escape_text(text)
}

fn create_folder_row(state: &Rc<FileTreeState>, id: FolderId) -> ProgressRow {
    let node = folder_by_id(state, &id);

    let row = ProgressRow::new();
    row.set_title(&escape(&node.name));
    row.set_title_lines(1);
    row.set_activatable(true);
    row.set_tooltip_text(Some(&node.name));

    let icon = gtk::Image::from_icon_name("folder-symbolic");
    icon.set_pixel_size(20);
    icon.add_css_class("accent-color");
    row.add_prefix(&icon);

    // Strelica ispred: checkbox-ovi foldera i fajlova su u istoj koloni
    let arrow = gtk::Image::from_icon_name("go-next-symbolic");
    arrow.add_css_class("dim-label");
    row.add_suffix(&arrow);
    row.add_suffix(&create_folder_checkbox(state, id.clone()));

    row.connect_activated({
        let state = state.clone();
        let id = id.clone();
        move |row| open_folder_page(row.upcast_ref(), &state, id.clone())
    });

    let weak = row.downgrade();
    state.register(Box::new(move |state| {
        let Some(row) = weak.upgrade() else { return false };
        let node = folder_by_id(state, &id);
        let s = state.stats(&node.all_files);
        let files_text = if s.wanted_count == s.file_count {
            files_word(s.file_count)
        } else {
            format!("{} of {}", s.wanted_count, files_word(s.file_count))
        };
        if state.place == TreePlace::Choosing {
            row.set_subtitle(&format!("{}  •  {}", files_text, format_size(s.wanted_size)));
        } else if s.wanted_count == 0 {
            row.set_subtitle(&format!(
                "{}  •  {}  •  {:.1}%  •  skipped",
                files_word(s.file_count),
                format_size(s.size),
                s.downloaded() * 100.0
            ));
        } else {
            row.set_subtitle(&format!(
                "{}  •  {}  •  {:.1}%",
                files_text,
                format_size(s.wanted_size),
                s.progress() * 100.0
            ));
        }
        if state.place == TreePlace::Panel {
            row.set_progress(if s.wanted_count == 0 { s.downloaded() } else { s.progress() }, s.wanted_count == 0);
        }
        true
    }));

    row
}

fn create_file_row(state: &Rc<FileTreeState>, index: usize) -> ProgressRow {
    let name = file_name(&state.names[index]).to_string();

    let row = ProgressRow::new();
    row.set_title(&escape(&name));
    row.set_title_lines(1);
    row.set_tooltip_text(Some(&name));
    row.add_prefix(&create_file_icon(&name));

    let progress_bar = gtk::ProgressBar::new();
    progress_bar.set_valign(gtk::Align::Center);
    progress_bar.set_width_request(60);
    progress_bar.add_css_class("osd");
    // U bočnoj traci je napredak linija ispod imena
    progress_bar.set_visible(state.place == TreePlace::Dialog);
    row.add_suffix(&progress_bar);

    let checkbox = gtk::CheckButton::new();
    checkbox.set_valign(gtk::Align::Center);
    if state.file_count() == 1 {
        checkbox.set_sensitive(false);
        checkbox.set_tooltip_text(Some("Single file torrents cannot be unchecked"));
    } else {
        checkbox.set_tooltip_text(Some("Download this file"));
        checkbox.connect_toggled({
            let state = state.clone();
            move |cb| {
                if state.updating.get() {
                    return;
                }
                let value = cb.is_active();
                // Zaštita od slučajnog preskakanja poslednjeg fajla
                if !value && state.total_wanted() <= 1 {
                    state.refresh_widgets();
                    return;
                }
                state.set_wanted(vec![index], value);
            }
        });
    }
    row.add_suffix(&checkbox);

    // Dupli klik otvara završen fajl
    if state.place != TreePlace::Choosing {
        let click = gtk::GestureClick::new();
        let weak_state = Rc::downgrade(state);
        click.connect_released(move |gesture, presses, x, y| {
            let (Some(state), Some(row)) = (weak_state.upgrade(), gesture.widget()) else { return };
            let on_checkbox = row
                .pick(x, y, gtk::PickFlags::DEFAULT)
                .is_some_and(|w| w.is::<gtk::CheckButton>() || w.ancestor(gtk::CheckButton::static_type()).is_some());
            if presses == 2 && !on_checkbox && state.file_progress(index) >= 1.0 {
                crate::ui::play::open(&row, state.download_dir.clone(), state.names[index].clone());
            }
        });
        row.add_controller(click);
    }

    let row_weak = row.downgrade();
    let bar_weak = progress_bar.downgrade();
    let cb_weak = checkbox.downgrade();
    state.register(Box::new(move |state| {
        let (Some(row), Some(bar), Some(cb)) = (row_weak.upgrade(), bar_weak.upgrade(), cb_weak.upgrade()) else {
            return false;
        };
        let progress = state.file_progress(index);
        let wanted = state.wanted.borrow()[index];
        if state.place == TreePlace::Choosing {
            row.set_subtitle(&format_size(state.lengths[index]));
            cb.set_active(wanted);
            return true;
        }
        row.set_subtitle(&format!(
            "{}  •  {:.1}%{}",
            format_size(state.lengths[index]),
            progress * 100.0,
            if wanted { "" } else { "  •  skipped" }
        ));
        if state.place == TreePlace::Panel {
            row.set_progress(progress, !wanted);
        }
        let name = file_name(&state.names[index]);
        let tooltip = if progress >= 1.0 { format!("{name}\nDouble-click to open") } else { name.to_string() };
        crate::ui::set_tooltip(&row, Some(&tooltip));
        bar.set_fraction(progress);
        for class in ["seeding", "downloading", "paused"] {
            bar.remove_css_class(class);
        }
        bar.add_css_class(if progress >= 1.0 {
            "seeding"
        } else if progress > 0.0 {
            "downloading"
        } else {
            "paused"
        });
        cb.set_active(wanted);
        true
    }));

    row
}

/// "1 file" / "N files"
pub(crate) fn files_word(n: usize) -> String {
    if n == 1 { "1 file".to_string() } else { format!("{} files", n) }
}

fn create_file_icon(name: &str) -> gtk::Image {
    let ext = name.rsplit('.').next().unwrap_or("").to_lowercase();
    let (icon_name, class) = match ext.as_str() {
        "mkv" | "mp4" | "avi" | "mov" | "webm" | "m4v" | "ts" => ("video-x-generic-symbolic", "accent-color"),
        "mp3" | "flac" | "wav" | "ogg" | "m4a" | "opus" | "aac" => ("audio-x-generic-symbolic", "accent-color"),
        "jpg" | "png" | "jpeg" | "gif" | "bmp" | "webp" => ("image-x-generic-symbolic", "accent-color"),
        "iso" | "img" => ("media-optical-symbolic", "accent-color"),
        "pdf" => ("application-pdf-symbolic", "error-color"),
        "zip" | "rar" | "7z" | "tar" | "gz" => ("package-x-generic-symbolic", "warning-color"),
        _ => ("text-x-generic-symbolic", "dim-label"),
    };
    let icon = gtk::Image::from_icon_name(icon_name);
    icon.add_css_class(class);
    icon.set_pixel_size(20);
    icon
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build(names: &[&str]) -> FolderNode {
        let names: Vec<String> = names.iter().map(|s| s.to_string()).collect();
        let mut root = FolderNode::new("", "");
        for (i, name) in names.iter().enumerate() {
            let components: Vec<&str> = name.split('/').filter(|c| !c.is_empty()).collect();
            root.insert(&components, i, "");
        }
        root.sort(&names);
        root
    }

    #[test]
    fn nested_folders_are_separate_nodes() {
        let root = build(&[
            "Disc/Album.nfo",
            "Disc/(2003) Frank/01.flac",
            "Disc/(2003) Frank/02.flac",
            "Disc/(2003) Frank Deluxe/CD1/01.flac",
            "Disc/(2006) Back/01.flac",
        ]);
        assert_eq!(root.folders.len(), 1);
        let disc = &root.folders[0];
        assert_eq!(disc.all_files.len(), 5);
        assert_eq!(disc.files, vec![0]);
        let names: Vec<&str> = disc.folders.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, vec!["(2003) Frank", "(2003) Frank Deluxe", "(2006) Back"]);
        // "(2003) Frank" NE sme da sadrži fajlove iz "(2003) Frank Deluxe" (stari substring bag)
        assert_eq!(disc.folders[0].all_files, vec![1, 2]);
        assert_eq!(disc.folders[1].all_files, vec![3]);
        assert_eq!(disc.folders[1].folders[0].path, "Disc/(2003) Frank Deluxe/CD1");
    }
}
