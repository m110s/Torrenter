//! Red torrenta u glavnoj listi (GtkListView). Widgeti se prave jednom po redu
//! (`TorrentRow::new`, iz factory `setup`), a `update` ih puni podacima torrenta koji red
//! trenutno prikazuje — ListView isti red koristi za razne torrente pri skrolovanju.
//! Izgled je isti kao ranije: kartica `.torrent-container`, naslov, podnaslov,
//! limit brzine, boksić sa dugmadima na hover (⏸▶ / Download Later / brisanje) i tanka traka napretka.

use gtk::prelude::*;
use libadwaita::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use crate::transmission::TorrentInfo;
use crate::ui::dialogs::remove_torrent::show_remove_dialog;
use crate::ui::sidebar_layout::{self, SidebarLayout};

use super::row_text::create_combined_tooltip;
use super::types::*;
use super::wanted_files::*;

/// Torrent koji red trenutno prikazuje — handleri dugmadi i gesture-a čitaju ga u trenutku
/// klika, pa uvek rade sa svežim podacima (i sa pravim torrentom posle recikliranja reda)
type Current = Rc<RefCell<Option<TorrentInfo>>>;

pub struct TorrentRow {
    /// Dete ListView reda: zaglavlje sekcije (samo kod prvog torrenta u sekciji) + kartica
    pub root: gtk::Box,
    header: gtk::Box,
    header_chevron: gtk::Image,
    header_label: gtk::Label,
    header_count: gtk::Label,
    header_rank: Rc<Cell<u8>>,
    /// Kartica i boksić sa dugmadima preko nje
    frame: gtk::Overlay,
    group: gtk::Box,
    title_label: gtk::Label,
    badge: gtk::Label,
    subtitle_label: gtk::Label,
    progress_bar: gtk::ProgressBar,
    action_button: gtk::Button,
    later_button: gtk::Button,
    /// Limit brzine u redu i isto dugme u boksiću (koji ga prekrije)
    limit_buttons: [gtk::Button; 2],
    selected: Cell<bool>,
    current: Current,
}

thread_local! {
    /// Red izabranog torrenta (meni sa tastature se otvara na njemu)
    static SELECTED_ROW: RefCell<Weak<TorrentRow>> = const { RefCell::new(Weak::new()) };
}

/// Red izabranog torrenta, ako ga lista trenutno prikazuje
pub fn selected_row() -> Option<Rc<TorrentRow>> {
    SELECTED_ROW.with_borrow(|row| row.upgrade())
}

const PROGRESS_CLASSES: [&str; 4] = ["downloading", "seeding", "queued", "paused"];
const BADGE_CLASSES: [&str; 3] = ["badge-error", "badge-accent", "badge-dim"];

impl TorrentRow {
    /// `item` je ListItem koji drži red (za proveru "već selektovan" pri single-click modu)
    pub fn new(item: &gtk::ListItem) -> Rc<Self> {
        let current: Current = Rc::new(RefCell::new(None));

        // Zaglavlje sekcije ("Downloading", "Seeding"…) je deo reda prvog torrenta u sekciji,
        // ne poseban header ListView-a: ListView pamti mesto skrola kao "sidro" = red i
        // pomeraj u njemu, a kad je na vrhu prikaza header, sidro postane red ispod njega
        // poravnat na vrh — pa svaki sledeći raspored (npr. promena teksta u prvom redu kad
        // torrent krene) sakrije zaglavlje i pomeri listu. Ovako je zaglavlje unutar reda.
        // Zaglavlje: strelica (sklopi / otvori sekciju), naslov, broj torrenta u sekciji
        let header_chevron = gtk::Image::from_icon_name("pan-down-symbolic");
        header_chevron.set_pixel_size(16);
        let header_label = gtk::Label::builder().halign(gtk::Align::Start).build();
        header_label.add_css_class("section-header-text");
        let header_count = gtk::Label::builder().valign(gtk::Align::Center).build();
        header_count.add_css_class("section-count");
        header_count.add_css_class("numeric");
        let header = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(6)
            .halign(gtk::Align::Start)
            // Naslov ostaje gde je bio pre strelice: 16 + 16 (CSS) − strelica i razmak
            .margin_start(10)
            .margin_end(12)
            .margin_top(16)
            .margin_bottom(12)
            .visible(false)
            .build();
        header.add_css_class("section-header");
        header.set_cursor_from_name(Some("pointer"));
        header.append(&header_chevron);
        header.append(&header_label);
        header.append(&header_count);
        // Klik na zaglavlje sklapa / otvara sekciju i ne bira torrent ispod njega
        let header_rank: Rc<Cell<u8>> = Rc::new(Cell::new(0));
        let header_click = gtk::GestureClick::new();
        header_click.set_button(0);
        let rank_for_click = header_rank.clone();
        header_click.connect_pressed(move |gesture, _, _, _| {
            gesture.set_state(gtk::EventSequenceState::Claimed);
            if gesture.current_button() == 1 {
                super::list_view::toggle_section(rank_for_click.get());
            }
        });
        header.add_controller(header_click);

        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        root.append(&header);

        let group = gtk::Box::new(gtk::Orientation::Vertical, 0);
        group.add_css_class("torrent-container");
        // Kartica + boksić sa dugmadima preko nje. Boksić nije u kartici jer je kartica
        // stopiranog torrenta providna (`.torrent-stopped`).
        let frame = gtk::Overlay::new();
        frame.add_css_class("torrent-frame");
        frame.set_child(Some(&group));
        root.append(&frame);

        // Glavni horizontalni red: tekst, ikonica limita
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        row.set_margin_top(2);
        row.set_margin_bottom(1);
        row.set_margin_start(8);
        row.set_margin_end(8);

        // Kombinovani tooltip (ime + detalji) — računa se pri ulasku mišem
        let motion = gtk::EventControllerMotion::new();
        let current_tooltip = current.clone();
        motion.connect_enter(move |controller, _, _| {
            if CONTEXT_MENU_OPEN.lock().map(|m| *m).unwrap_or(false) {
                return;
            }
            if let (Some(widget), Some(torrent)) =
                (controller.widget(), current_tooltip.borrow().as_ref())
            {
                widget.set_tooltip_markup(Some(&create_combined_tooltip(torrent)));
            }
        });
        group.add_controller(motion);

        // Naslov (ime torrenta) + podnaslov (status, veličina, brzine…)
        let text_box = gtk::Box::new(gtk::Orientation::Vertical, 3);
        text_box.set_valign(gtk::Align::Center);
        text_box.set_hexpand(true);
        text_box.set_margin_top(4);
        text_box.set_margin_bottom(4);

        let title_label = gtk::Label::builder()
            .halign(gtk::Align::Start)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .single_line_mode(true)
            .xalign(0.0)
            .build();
        title_label.add_css_class("heading");

        let subtitle_label = gtk::Label::builder()
            .halign(gtk::Align::Start)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .single_line_mode(true)
            .xalign(0.0)
            .use_markup(true)
            .build();
        subtitle_label.add_css_class("subtitle");
        subtitle_label.add_css_class("numeric");

        // Oznaka stanja posle imena (Error / Verifying / Fetching metadata / Stalled)
        let badge = gtk::Label::builder().valign(gtk::Align::Center).visible(false).build();
        badge.add_css_class("status-badge");
        let title_box = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        title_box.append(&title_label);
        title_box.append(&badge);

        text_box.append(&title_box);
        text_box.append(&subtitle_label);
        row.append(&text_box);

        // Limit brzine se vidi uvek (to je podatak); ostala dugmad su u boksiću iznad reda
        let limit_icon = limit_button(&current);
        limit_icon.set_margin_end(2);
        row.append(&limit_icon);

        // Boksić sa dugmadima: pojavi se preko desnog kraja teksta dok je miš na redu, pa ime
        // inače ima celu širinu
        let actions = gtk::Box::new(gtk::Orientation::Horizontal, 2);
        actions.add_css_class("row-actions");
        actions.set_halign(gtk::Align::End);
        actions.set_valign(gtk::Align::Center);
        // Nevidljiva dugmad ne smeju da prime klik (dodir nema hover) ni fokus
        actions.set_can_target(false);
        actions.set_can_focus(false);

        let limit_action = limit_button(&current);
        actions.append(&limit_action);

        // Start / Stop
        let action_button = small_round_button("media-playback-pause-symbolic", "action-button");
        let current_action = current.clone();
        action_button.connect_clicked(move |button| {
            let Some(torrent) = current_action.borrow().clone() else { return };
            toggle_start_stop(button, &torrent);
        });
        actions.append(&action_button);

        // Download Later: stoji dok se neki drugi ne preuzme (samo dok se preuzimaju bar dva)
        let later_button = small_round_button("torrenter-later-symbolic", "action-button");
        let current_later = current.clone();
        later_button.connect_clicked(move |_| {
            if let Some(id) = current_later.borrow().as_ref().map(|t| t.id) {
                download_later(id);
            }
        });
        actions.append(&later_button);

        let delete_button = small_round_button("user-trash-symbolic", "delete-button");
        delete_button.set_tooltip_text(Some("Remove torrent"));
        let current_delete = current.clone();
        delete_button.connect_clicked(move |button| {
            let Some((id, name)) = current_delete.borrow().as_ref().map(|t| (t.id, t.name.clone()))
            else {
                return;
            };
            if let Some(window) = button.root().and_downcast::<gtk::Window>() {
                show_remove_dialog(&window, id, &name, false);
            }
        });
        actions.append(&delete_button);
        frame.add_overlay(&actions);

        let hover = gtk::EventControllerMotion::new();
        let actions_weak = actions.downgrade();
        hover.connect_contains_pointer_notify(move |controller| {
            let Some(actions) = actions_weak.upgrade() else { return };
            let shown = controller.contains_pointer();
            actions.set_can_target(shown);
            if shown {
                actions.add_css_class("shown");
            } else {
                actions.remove_css_class("shown");
            }
        });
        frame.add_controller(hover);

        // Desni klik bilo gde u redu, i na dugmad → context meni
        let context_gesture = gtk::GestureClick::new();
        context_gesture.set_button(3);
        let current_menu = current.clone();
        context_gesture.connect_pressed(move |gesture, _, x, y| {
            let Some(widget) = gesture.widget() else { return };
            let Some(torrent) = current_menu.borrow().clone() else { return };
            super::context_menu::show_torrent_context_menu(
                &widget,
                torrent.id,
                torrent.status,
                &torrent.name,
                &torrent,
                x,
                y,
            );
        });
        frame.add_controller(context_gesture);

        // Levi klik bira red (to radi sam ListView). Opcija "Open properties with single
        // click": klik na VEĆ izabran red otvara Properties. Ovaj gesture je na detetu
        // ListView reda, pa se izvršava pre ListView-ovog — selekcija je još stara.
        let single_click = gtk::GestureClick::new();
        single_click.set_button(1);
        let item_weak = item.downgrade();
        let current_click = current.clone();
        single_click.connect_pressed(move |gesture, n_press, x, y| {
            // Izgled Tabs nema dijalog — klik samo bira torrent
            let dialog = sidebar_layout::current() == SidebarLayout::Classic;
            if n_press != 1 || !dialog || !is_single_click_open() {
                return;
            }
            let Some(widget) = gesture.widget() else { return };
            if clicked_on_button(&widget, x, y) {
                return;
            }
            let was_selected = item_weak.upgrade().is_some_and(|i| i.is_selected());
            let id = current_click.borrow().as_ref().map(|t| t.id);
            if let (true, Some(id)) = (was_selected, id) {
                if let Some(window) = widget.root().and_downcast::<libadwaita::ApplicationWindow>() {
                    sidebar_layout::open_properties(&window, id);
                }
            }
        });
        row.add_controller(single_click);

        // Tanka traka napretka ispod reda
        let progress_bar = gtk::ProgressBar::new();
        progress_bar.set_margin_start(8);
        progress_bar.set_margin_end(8);
        progress_bar.set_margin_bottom(4);
        progress_bar.set_margin_top(0);
        progress_bar.add_css_class("osd");

        group.append(&row);
        group.append(&progress_bar);

        Rc::new(Self {
            root,
            header,
            header_chevron,
            header_label,
            header_count,
            header_rank,
            frame,
            group,
            title_label,
            badge,
            subtitle_label,
            progress_bar,
            action_button,
            later_button,
            limit_buttons: [limit_icon, limit_action],
            selected: Cell::new(false),
            current,
        })
    }

    /// Zaglavlje sekcije iznad kartice (`None` = torrent nije prvi u svojoj sekciji).
    /// Sklopljena sekcija: red njenog prvog torrenta prikazuje samo zaglavlje.
    pub fn set_header(&self, header: Option<SectionHeader>) {
        match header {
            Some(h) => {
                let title = super::sections::section_title(h.rank);
                if self.header_label.label() != title {
                    self.header_label.set_label(title);
                }
                self.header_count.set_label(&h.count.to_string());
                self.header_chevron.set_icon_name(Some(if h.collapsed {
                    "pan-end-symbolic"
                } else {
                    "pan-down-symbolic"
                }));
                self.header_rank.set(h.rank);
                // Sklopljena sekcija: bez razmaka za karticu ispod zaglavlja
                self.header.set_margin_bottom(if h.collapsed { 0 } else { 12 });
                self.header.set_visible(true);
                self.frame.set_visible(!h.collapsed);
            }
            None => {
                self.header.set_visible(false);
                self.frame.set_visible(true);
            }
        }
    }

    /// Prikaz izabranog reda: okvir i podloga u akcentnoj boji (CSS `.torrent-container.selected`)
    pub fn set_selected(self: &Rc<Self>, selected: bool) {
        self.selected.set(selected);
        SELECTED_ROW.with_borrow_mut(|row| {
            if selected {
                *row = Rc::downgrade(self);
            } else if row.upgrade().is_some_and(|r| Rc::ptr_eq(&r, self)) {
                *row = Weak::new();
            }
        });
        if let Some(torrent) = self.current.borrow().as_ref() {
            self.set_button_tooltips(torrent);
        }
        if selected {
            self.group.add_css_class("selected");
            self.group.add_css_class("accent");
        } else {
            self.group.remove_css_class("selected");
            self.group.remove_css_class("accent");
        }
    }

    /// Puni red podacima torrenta (pri vezivanju reda za stavku i pri svakom osvežavanju)
    pub fn update(&self, torrent: &TorrentInfo) {
        let menu_open = CONTEXT_MENU_OPEN.lock().map(|m| *m).unwrap_or(false);
        let is_pending = has_pending_label(&torrent.labels);

        if self.title_label.label() != torrent.name {
            self.title_label.set_label(&torrent.name);
        }
        self.subtitle_label.set_label(&super::row_text::subtitle_markup(torrent));

        match torrenter_core::live::StatusBadge::of(torrent) {
            Some(badge) => {
                use torrenter_core::live::StatusBadge;
                self.badge.set_label(badge.label());
                let variant = match badge {
                    StatusBadge::Error(_) => "badge-error",
                    StatusBadge::Metadata(_) => "badge-accent",
                    StatusBadge::Verifying | StatusBadge::Stalled => "badge-dim",
                };
                set_one_class(&self.badge, &BADGE_CLASSES, Some(variant));
                if !menu_open {
                    self.badge.set_tooltip_text(Some(&badge.tooltip()));
                }
                self.badge.set_visible(true);
            }
            None => self.badge.set_visible(false),
        }

        // Veliki tooltip samo za red ispod miša (ostali ga dobiju pri ulasku mišem)
        let hovered = self.group.state_flags().contains(gtk::StateFlags::PRELIGHT);
        if !menu_open && hovered {
            self.group.set_tooltip_markup(Some(&create_combined_tooltip(torrent)));
        }

        // Traka napretka (wanted fajlovi) + boja po statusu
        self.progress_bar.set_fraction(get_effective_progress(torrent));
        if !menu_open {
            self.progress_bar.set_tooltip_text(Some(&progress_tooltip(torrent)));
        }
        let progress_class = match torrent.status {
            4 => Some("downloading"),
            6 => Some("seeding"),
            3 | 5 => Some("queued"),
            0 => Some("paused"),
            _ => None,
        };
        set_one_class(&self.progress_bar, &PROGRESS_CLASSES, progress_class);

        // Start / Stop
        self.action_button.set_icon_name(if torrent.status == 0 {
            "media-playback-start-symbolic"
        } else {
            "media-playback-pause-symbolic"
        });
        if !menu_open {
            self.set_button_tooltips(torrent);
        }

        self.later_button.set_visible(can_download_later(torrent));

        // Ikonica limita brzine
        let limited = has_speed_limit(torrent);
        for button in &self.limit_buttons {
            button.set_visible(limited);
            if limited {
                button.set_tooltip_text(Some(&speed_limit_tooltip(torrent)));
            }
        }

        // Stopiran torrent je bleđi (ali ne pending)
        if torrent.status == 0 && !is_pending {
            self.group.add_css_class("torrent-stopped");
        } else {
            self.group.remove_css_class("torrent-stopped");
        }

        *self.current.borrow_mut() = Some(torrent.clone());
    }
}

impl TorrentRow {
    /// Opisi dugmadi; prečica piše samo kod izabranog torrenta, jer tasteri rade na njemu
    fn set_button_tooltips(&self, torrent: &TorrentInfo) {
        let key = |key: &str| if self.selected.get() { format!(" ({key})") } else { String::new() };
        let action = match torrent.status {
            0 if has_pending_label(&torrent.labels) => "Start now",
            0 => "Start torrent",
            _ => "Stop torrent",
        };
        self.action_button.set_tooltip_text(Some(&format!("{action}{}", key("Space"))));
        self.later_button.set_tooltip_text(Some(&format!(
            "Download later{}\nStarts by itself when another download finishes",
            key("Shift+Space")
        )));
    }

    /// Meni desnog klika otvoren sa tastature: ispod imena, da se vidi čiji je
    pub fn open_menu(&self) {
        let Some(torrent) = self.current.borrow().clone() else { return };
        super::context_menu::show_torrent_context_menu(
            self.frame.upcast_ref(),
            torrent.id,
            torrent.status,
            &torrent.name,
            &torrent,
            130.0,
            f64::from(self.frame.height()) - 10.0,
        );
    }
}

/// Dugme limita brzine (vidljivo samo kad torrent ima sopstveni limit; klik → Properties › Limits)
fn limit_button(current: &Current) -> gtk::Button {
    let button = small_round_button(LIMIT_ICON_NAME, "limit-indicator");
    let current = current.clone();
    button.connect_clicked(move |b| {
        let Some(id) = current.borrow().as_ref().map(|t| t.id) else { return };
        if let Some(window) = b.root().and_downcast::<libadwaita::ApplicationWindow>() {
            sidebar_layout::open_limits(&window, id);
        }
    });
    button
}

/// Okruglo flat dugme 30×30 (`.row-button`) sa ikonicom 16 px (pause / start / delete / limit)
fn small_round_button(icon: &str, class: &str) -> gtk::Button {
    let button = gtk::Button::builder()
        .icon_name(icon)
        .valign(gtk::Align::Center)
        .build();
    button.add_css_class("row-button");
    button.add_css_class("flat");
    button.add_css_class("circular");
    button.add_css_class(class);
    button
}

/// Od grupe klasa ostavi samo `keep` (ili nijednu)
fn set_one_class(widget: &impl IsA<gtk::Widget>, classes: &[&str], keep: Option<&str>) {
    for class in classes {
        if Some(*class) != keep {
            widget.remove_css_class(class);
        }
    }
    if let Some(class) = keep {
        widget.add_css_class(class);
    }
}

/// Da li je klik bio na dugmetu unutar reda (dugmad imaju svoje akcije)
fn clicked_on_button(widget: &gtk::Widget, x: f64, y: f64) -> bool {
    widget
        .pick(x, y, gtk::PickFlags::DEFAULT)
        .is_some_and(|pick| pick.ancestor(gtk::Button::static_type()).is_some())
}

fn progress_tooltip(torrent: &TorrentInfo) -> String {
    let effective_progress = get_effective_progress(torrent);
    if should_show_wanted_size(torrent) {
        let wanted_stats = calculate_wanted_files_stats(torrent);
        format!(
            "Progress: {:.1}% of wanted files\nWanted: {} of {}\nSkipped: {}",
            effective_progress * 100.0,
            crate::utils::format_size(wanted_stats.wanted_downloaded),
            crate::utils::format_size(wanted_stats.wanted_total_size),
            crate::utils::format_size(torrent.total_size - wanted_stats.wanted_total_size)
        )
    } else {
        format!(
            "Progress: {:.1}% complete\nDownloaded: {} of {}",
            effective_progress * 100.0,
            crate::utils::format_size(torrent.downloaded_ever),
            crate::utils::format_size(torrent.total_size)
        )
    }
}

/// ⏸ / ▶ u redu, ili Space
pub fn toggle_start_stop(widget: &impl IsA<gtk::Widget>, torrent: &TorrentInfo) {
    let action = if torrent.status == 0 { "torrent-start" } else { "torrent-stop" };

    // Torrent sa greškom se ne pokreće — prikaži grešku
    if action == "torrent-start" && torrent.error > 0 {
        let error_msg = if torrent.error_string.is_empty() {
            "Unknown error".to_string()
        } else {
            torrent.error_string.clone()
        };
        if let Some(window) = widget.root().and_downcast::<gtk::Window>() {
            let dialog = libadwaita::AlertDialog::builder()
                .heading("Cannot Start Torrent")
                .body(&error_msg)
                .build();
            dialog.add_response("ok", "OK");
            dialog.set_default_response(Some("ok"));
            dialog.present(Some(&window));
        }
        return;
    }

    run_start_stop(torrent.id, action == "torrent-start", has_pending_label(&torrent.labels));
}

pub fn run_start_stop(torrent_id: i32, start: bool, has_pending: bool) {
    let url = crate::config::transmission_url();
    crate::TOKIO_RUNTIME.spawn(async move {
        if let Err(e) = torrenter_core::pending::start_stop(&url, torrent_id, start, has_pending).await {
            eprintln!("Failed to {} torrent {}: {}", if start { "start" } else { "stop" }, torrent_id, e);
        }
        gtk::glib::idle_add_once(super::trigger_immediate_refresh);
    });
}

/// Stopiraj torrent koji se preuzima; krenuće sam kad se neki drugi završi
pub fn download_later(torrent_id: i32) {
    let url = crate::config::transmission_url();
    crate::TOKIO_RUNTIME.spawn(async move {
        let error = match torrenter_core::pending::download_later(&url, torrent_id).await {
            Ok(true) => None,
            Ok(false) => Some(torrenter_core::pending::LATER_BLOCKED.to_string()),
            Err(e) => Some(format!("Download Later: {}", e)),
        };
        gtk::glib::idle_add_once(move || {
            if let Some(error) = error {
                crate::ui::window::show_app_toast(&error);
            }
            super::trigger_immediate_refresh();
        });
    });
}
