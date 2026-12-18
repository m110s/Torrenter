//! Red torrenta u glavnoj listi (GtkListView). Widgeti se prave jednom po redu
//! (`TorrentRow::new`, iz factory `setup`), a `update` ih puni podacima torrenta koji red
//! trenutno prikazuje — ListView isti red koristi za razne torrente pri skrolovanju.
//! Izgled je isti kao ranije: kartica `.torrent-container`, ikonica statusa, naslov,
//! podnaslov, dugmad (limit / ⏸▶ / brisanje) i tanka traka napretka.

use gtk::prelude::*;
use libadwaita::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use crate::transmission::TorrentInfo;
use crate::ui::dialogs::remove_torrent::show_remove_dialog;
use crate::ui::dialogs::torrent_properties::open_torrent_properties;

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
    group: gtk::Box,
    status_icon: gtk::Image,
    title_label: gtk::Label,
    badge: gtk::Label,
    subtitle_label: gtk::Label,
    progress_bar: gtk::ProgressBar,
    piece_bar: gtk::DrawingArea,
    piece_cells: Rc<RefCell<Vec<f32>>>,
    action_button: gtk::Button,
    limit_icon: gtk::Button,
    current: Current,
}

const STATUS_ICON_CLASSES: [&str; 3] = ["status-icon", "status-icon-download", "status-icon-upload"];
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
        root.append(&group);

        // Glavni horizontalni red: ikonica statusa, tekst, dugmad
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

        let status_icon = gtk::Image::builder()
            .pixel_size(32)
            .halign(gtk::Align::Center)
            .valign(gtk::Align::Center)
            .margin_start(8)
            .margin_end(8)
            .build();
        row.append(&status_icon);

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

        let button_box = gtk::Box::new(gtk::Orientation::Horizontal, 8);

        // Dugme limita brzine (vidljivo samo kad torrent ima sopstveni limit; klik → Properties › Limits)
        let limit_icon = small_round_button(LIMIT_ICON_NAME, "limit-indicator");
        let current_limit = current.clone();
        limit_icon.connect_clicked(move |b| {
            let Some(id) = current_limit.borrow().as_ref().map(|t| t.id) else { return };
            if let Some(window) = b.root().and_downcast::<libadwaita::ApplicationWindow>() {
                crate::ui::dialogs::torrent_properties::open_torrent_properties_on(
                    &window,
                    id,
                    crate::ui::dialogs::torrent_properties::PropertiesTab::Limits,
                );
            }
        });
        button_box.append(&limit_icon);

        // Start / Stop (desni klik na Stop dok se preuzima = Send to Pending)
        let action_button = small_round_button("media-playback-pause-symbolic", "action-button");
        let current_action = current.clone();
        action_button.connect_clicked(move |button| {
            let Some(torrent) = current_action.borrow().clone() else { return };
            on_start_stop_clicked(button, &torrent);
        });
        let current_pending = current.clone();
        let right_click = gtk::GestureClick::new();
        right_click.set_button(3);
        right_click.connect_pressed(move |gesture, _, _, _| {
            let Some(torrent) = current_pending.borrow().clone() else { return };
            // Samo za torrente koji se preuzimaju (status 4)
            if torrent.status != 4 {
                return;
            }
            // Ne otvaraj context menu reda
            gesture.set_state(gtk::EventSequenceState::Claimed);
            eprintln!("🔄 RIGHT-CLICK DETECTED on pause button: sending torrent {} to pending", torrent.id);
            send_to_pending(torrent.id);
        });
        action_button.add_controller(right_click);
        button_box.append(&action_button);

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
        button_box.append(&delete_button);

        button_box.set_valign(gtk::Align::Center);
        button_box.set_margin_end(8);
        row.append(&button_box);

        // Desni klik na prazan deo reda → context meni
        let context_gesture = gtk::GestureClick::new();
        context_gesture.set_button(3);
        let current_menu = current.clone();
        context_gesture.connect_pressed(move |gesture, _, x, y| {
            let Some(widget) = gesture.widget() else { return };
            if clicked_on_button(&widget, x, y) {
                return;
            }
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
        row.add_controller(context_gesture);

        // Levi klik bira red (to radi sam ListView). Opcija "Open properties with single
        // click": klik na VEĆ izabran red otvara Properties. Ovaj gesture je na detetu
        // ListView reda, pa se izvršava pre ListView-ovog — selekcija je još stara.
        let single_click = gtk::GestureClick::new();
        single_click.set_button(1);
        let item_weak = item.downgrade();
        let current_click = current.clone();
        single_click.connect_pressed(move |gesture, n_press, x, y| {
            if n_press != 1 || !is_single_click_open() {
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
                    open_torrent_properties(&window, id);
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

        // Torrent koji se preuzima: traka je mapa delova — svaki odsek je to jači što je
        // više njegovih delova stiglo (ideja iz rustyfiles); iste mere kao traka napretka
        let piece_cells: Rc<RefCell<Vec<f32>>> = Rc::default();
        let piece_bar = gtk::DrawingArea::builder()
            .content_height(4)
            .margin_start(8)
            .margin_end(8)
            .margin_top(2)
            .margin_bottom(4)
            .visible(false)
            .build();
        piece_bar.add_css_class("accent");
        let cells_draw = piece_cells.clone();
        piece_bar.set_draw_func(move |area, cr, width, height| {
            draw_piece_bar(area, cr, width as f64, height as f64, &cells_draw.borrow());
        });

        group.append(&row);
        group.append(&progress_bar);
        group.append(&piece_bar);

        Rc::new(Self {
            root,
            header,
            header_chevron,
            header_label,
            header_count,
            header_rank,
            group,
            status_icon,
            title_label,
            badge,
            subtitle_label,
            progress_bar,
            piece_bar,
            piece_cells,
            action_button,
            limit_icon,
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
                self.group.set_visible(!h.collapsed);
            }
            None => {
                self.header.set_visible(false);
                self.group.set_visible(true);
            }
        }
    }

    /// Prikaz izabranog reda: okvir i podloga u akcentnoj boji (CSS `.torrent-container.selected`)
    pub fn set_selected(&self, selected: bool) {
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

        // Ikonica statusa (preuzimanje i seed: ista ikonica, različita rotacija)
        let icon_name = match torrent.status {
            0 if is_pending => "content-loading-symbolic",
            0 => "network-offline-symbolic",
            1 | 2 => "view-refresh-symbolic",
            3 | 5 => "content-loading-symbolic",
            4 | 6 => "network-transmit-symbolic",
            _ => "dialog-question-symbolic",
        };
        self.status_icon.set_icon_name(Some(icon_name));
        let icon_class = match torrent.status {
            4 => "status-icon-download",
            6 => "status-icon-upload",
            _ => "status-icon",
        };
        set_one_class(&self.status_icon, &STATUS_ICON_CLASSES, Some(icon_class));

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

        // Mapa delova umesto obične trake dok se torrent preuzima
        let cells = (torrent.status == 4)
            .then(|| PIECE_BARS.lock().ok().and_then(|bars| bars.get(&torrent.id).cloned()))
            .flatten();
        match cells {
            Some(cells) => {
                if *self.piece_cells.borrow() != cells {
                    *self.piece_cells.borrow_mut() = cells;
                    self.piece_bar.queue_draw();
                }
                if !menu_open {
                    self.piece_bar.set_tooltip_text(Some(&format!(
                        "{}\nEach stretch of the bar is part of the torrent; brighter = more of it has arrived",
                        progress_tooltip(torrent)
                    )));
                }
                self.piece_bar.set_visible(true);
                self.progress_bar.set_visible(false);
            }
            None => {
                self.piece_bar.set_visible(false);
                self.progress_bar.set_visible(true);
            }
        }

        // Start / Stop
        let (icon, tooltip) = match torrent.status {
            0 => ("media-playback-start-symbolic", "Start torrent"),
            4 => ("media-playback-pause-symbolic", "Left-click to stop\nRight-click to pending"),
            _ => ("media-playback-pause-symbolic", "Stop torrent"),
        };
        self.action_button.set_icon_name(icon);
        if !menu_open {
            self.action_button.set_tooltip_text(Some(tooltip));
        }

        // Ikonica limita brzine
        let limited = has_speed_limit(torrent);
        self.limit_icon.set_visible(limited);
        if limited {
            self.limit_icon.set_tooltip_text(Some(&speed_limit_tooltip(torrent)));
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

/// Traka mape delova: podloga kao trough trake napretka, pa odseci u akcentnoj boji
/// (pun odsek = 0,7 kao `progressbar.downloading`)
fn draw_piece_bar(area: &gtk::DrawingArea, cr: &gtk::cairo::Context, width: f64, height: f64, cells: &[f32]) {
    let color = area.color();
    let (r, g, b) = (color.red() as f64, color.green() as f64, color.blue() as f64);
    // Zaobljeni krajevi kao kod trake napretka
    let radius = height / 2.0;
    cr.new_sub_path();
    cr.arc(width - radius, radius, radius, -std::f64::consts::FRAC_PI_2, std::f64::consts::FRAC_PI_2);
    cr.arc(radius, radius, radius, std::f64::consts::FRAC_PI_2, 3.0 * std::f64::consts::FRAC_PI_2);
    cr.close_path();
    cr.clip();
    cr.set_source_rgba(r, g, b, 0.15);
    cr.paint().ok();
    if cells.is_empty() {
        return;
    }
    // Susedni odseci iste jačine = jedan pravougaonik, ivice na celim pikselima
    // (preklapanje providnih odseka pravi tamnije šavove)
    let step = width / cells.len() as f64;
    let mut i = 0;
    while i < cells.len() {
        let v = cells[i];
        let mut j = i + 1;
        while j < cells.len() && cells[j] == v {
            j += 1;
        }
        if v > 0.0 {
            let (x0, x1) = ((i as f64 * step).round(), (j as f64 * step).round());
            cr.set_source_rgba(r, g, b, 0.15 + 0.55 * v as f64);
            cr.rectangle(x0, 0.0, x1 - x0, height);
            let _ = cr.fill();
        }
        i = j;
    }
}

/// Okruglo flat dugme 32×32 sa ikonicom 16 px (pause / start / delete / limit)
fn small_round_button(icon: &str, class: &str) -> gtk::Button {
    let button = gtk::Button::builder()
        .icon_name(icon)
        .valign(gtk::Align::Center)
        .width_request(32)
        .height_request(32)
        .build();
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

/// Levi klik na ⏸ / ▶
fn on_start_stop_clicked(button: &gtk::Button, torrent: &TorrentInfo) {
    let action = if torrent.status == 0 { "torrent-start" } else { "torrent-stop" };

    // Torrent sa greškom se ne pokreće — prikaži grešku
    if action == "torrent-start" && torrent.error > 0 {
        let error_msg = if torrent.error_string.is_empty() {
            "Unknown error".to_string()
        } else {
            torrent.error_string.clone()
        };
        if let Some(window) = button.root().and_downcast::<gtk::Window>() {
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

    println!("🔘 Button clicked: action={} torrent_id={}", action, torrent.id);
    run_start_stop(torrent.id, action, has_pending_label(&torrent.labels));
}

fn run_start_stop(torrent_id: i32, action: &'static str, has_auto_resume_label: bool) {
    let url = crate::config::transmission_url();
    crate::TOKIO_RUNTIME.spawn(async move {
        let start = action == "torrent-start";
        if let Err(e) = torrenter_core::pending::start_stop(&url, torrent_id, start, has_auto_resume_label).await {
            eprintln!("Failed to {} torrent {}: {}", action, torrent_id, e);
        }
        gtk::glib::idle_add_once(super::trigger_immediate_refresh);
    });
}

/// Desni klik na ⏸ torrenta koji se preuzima: stopiraj ga i stavi u pending red
fn send_to_pending(torrent_id: i32) {
    let url = crate::config::transmission_url();
    crate::TOKIO_RUNTIME.spawn(async move {
        if let Err(e) = torrenter_core::pending::send_to_pending(&url, torrent_id).await {
            eprintln!("Failed to send torrent {} to pending: {}", torrent_id, e);
        }
        gtk::glib::idle_add_once(super::trigger_immediate_refresh);
    });
}
