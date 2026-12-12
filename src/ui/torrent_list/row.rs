//! Red torrenta u glavnoj listi (GtkListView). Widgeti se prave jednom po redu
//! (`TorrentRow::new`, iz factory `setup`), a `update` ih puni podacima torrenta koji red
//! trenutno prikazuje — ListView isti red koristi za razne torrente pri skrolovanju.
//! Izgled je isti kao ranije: kartica `.torrent-container`, ikonica statusa, naslov,
//! podnaslov, dugmad (limit / ⏸▶ / brisanje) i tanka traka napretka.

use gtk::prelude::*;
use libadwaita::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

use crate::transmission::TorrentInfo;
use crate::ui::dialogs::remove_torrent::show_remove_dialog;
use crate::ui::dialogs::torrent_properties::open_torrent_properties;
use crate::{get_transmission_client, update_client_session_id};

use super::row_text::create_combined_tooltip;
use super::types::*;
use super::wanted_files::*;

/// Torrent koji red trenutno prikazuje — handleri dugmadi i gesture-a čitaju ga u trenutku
/// klika, pa uvek rade sa svežim podacima (i sa pravim torrentom posle recikliranja reda)
type Current = Rc<RefCell<Option<TorrentInfo>>>;

pub struct TorrentRow {
    /// Dete ListView reda: zaglavlje sekcije (samo kod prvog torrenta u sekciji) + kartica
    pub root: gtk::Box,
    header_label: gtk::Label,
    group: gtk::Box,
    status_icon: gtk::Image,
    title_label: gtk::Label,
    subtitle_label: gtk::Label,
    progress_bar: gtk::ProgressBar,
    action_button: gtk::Button,
    limit_icon: gtk::Button,
    current: Current,
}

const STATUS_ICON_CLASSES: [&str; 3] = ["status-icon", "status-icon-download", "status-icon-upload"];
const PROGRESS_CLASSES: [&str; 4] = ["downloading", "seeding", "queued", "paused"];

impl TorrentRow {
    /// `item` je ListItem koji drži red (za proveru "već selektovan" pri single-click modu)
    pub fn new(item: &gtk::ListItem) -> Rc<Self> {
        let current: Current = Rc::new(RefCell::new(None));

        // Zaglavlje sekcije ("Downloading", "Seeding"…) je deo reda prvog torrenta u sekciji,
        // ne poseban header ListView-a: ListView pamti mesto skrola kao "sidro" = red i
        // pomeraj u njemu, a kad je na vrhu prikaza header, sidro postane red ispod njega
        // poravnat na vrh — pa svaki sledeći raspored (npr. promena teksta u prvom redu kad
        // torrent krene) sakrije zaglavlje i pomeri listu. Ovako je zaglavlje unutar reda.
        let header_label = gtk::Label::builder()
            .halign(gtk::Align::Start)
            .margin_start(16)
            .margin_end(12)
            .margin_top(8)
            // 4 kao ranije + 4 = razmak koji su davali padding header-a i reda
            .margin_bottom(8)
            .visible(false)
            .build();
        header_label.add_css_class("section-header-text");
        // Klik na zaglavlje ne bira torrent ispod njega (ListView bi ga tretirao kao klik na red)
        let header_click = gtk::GestureClick::new();
        header_click.set_button(0);
        header_click.connect_pressed(|gesture, _, _, _| {
            gesture.set_state(gtk::EventSequenceState::Claimed);
        });
        header_label.add_controller(header_click);

        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        root.append(&header_label);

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

        text_box.append(&title_label);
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

        group.append(&row);
        group.append(&progress_bar);

        Rc::new(Self {
            root,
            header_label,
            group,
            status_icon,
            title_label,
            subtitle_label,
            progress_bar,
            action_button,
            limit_icon,
            current,
        })
    }

    /// Zaglavlje sekcije iznad kartice (`None` = torrent nije prvi u svojoj sekciji)
    pub fn set_header(&self, title: Option<&str>) {
        match title {
            Some(title) => {
                if self.header_label.label() != title {
                    self.header_label.set_label(title);
                }
                self.header_label.set_visible(true);
            }
            None => self.header_label.set_visible(false),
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
    let transmission_url = crate::config::transmission_url();

    // Koristi TOKIO_RUNTIME za async operacije
    crate::TOKIO_RUNTIME.spawn(async move {
        match get_transmission_client(&transmission_url) {
            Ok(mut client) => {
                // If starting a torrent with pending label, handle properly
                if action == "torrent-start" && has_auto_resume_label {
                    // 1. Dobij sve torrente
                    let all_torrents = match client.get_torrents_light().await {
                        Ok(t) => t,
                        Err(e) => {
                            eprintln!("Failed to get torrents: {}", e);
                            return;
                        }
                    };

                    // 2. Prvo dobij queue_position torrenta koji se startuje (PRE nego što mu ukloniš label!)
                    let started_torrent_queue_pos = all_torrents.iter()
                        .find(|t| t.id == torrent_id)
                        .and_then(|t| super::types::extract_pending_queue_position(&t.labels));

                    // 3. Ukloni pending label sa ovog torrenta
                    if let Err(e) = client.set_torrent_labels(torrent_id, vec![]).await {
                        eprintln!("Failed to remove pending label from torrent {}: {}", torrent_id, e);
                    }

                    // 4. Ažuriraj ostale pending torrente
                    for other_torrent in all_torrents.iter() {
                        if other_torrent.id == torrent_id {
                            continue;
                        }

                        if super::types::has_pending_label(&other_torrent.labels) {
                            if let Some(old_target) = super::types::extract_pending_target(&other_torrent.labels) {
                                if let Some(old_queue_pos) = super::types::extract_pending_queue_position(&other_torrent.labels) {
                                    // Povećaj target za +1 (više torrenta je aktivno) - UVEK
                                    let new_target = old_target + 1;

                                    // Smanji queue_position za -1 SAMO ako je ovaj torrent IZA torrenta koji se startuje
                                    let new_queue_pos = if let Some(started_pos) = started_torrent_queue_pos {
                                        if old_queue_pos > started_pos {
                                            old_queue_pos - 1
                                        } else {
                                            old_queue_pos
                                        }
                                    } else {
                                        old_queue_pos
                                    };

                                    let new_label = super::types::create_pending_label(new_target, new_queue_pos);

                                    if let Err(e) = client.set_torrent_labels(other_torrent.id, vec![new_label.clone()]).await {
                                        eprintln!("❌ Failed to update pending torrent {}: {}", other_torrent.id, e);
                                    }
                                }
                            }
                        }
                    }
                }

                // Execute action
                if let Err(e) = client.set_torrent_action(torrent_id, action).await {
                    eprintln!("Failed to {} torrent {}: {}", action, torrent_id, e);
                } else {
                    println!("Successfully {} torrent {}", action, torrent_id);
                }
                if let Some(session_id) = &client.session_id {
                    update_client_session_id(&transmission_url, session_id.clone());
                }
            }
            Err(e) => eprintln!("Failed to create client: {}", e),
        }

        // Trigger immediate UI refresh
        gtk::glib::idle_add_once(|| {
            super::trigger_immediate_refresh();
        });
    });
}

/// Desni klik na ⏸ torrenta koji se preuzima: stopiraj ga i stavi u pending red
fn send_to_pending(torrent_id_right: i32) {
    let transmission_url = crate::config::transmission_url();


    // Use TOKIO_RUNTIME instead of glib spawn
    crate::TOKIO_RUNTIME.spawn(async move {
        // PROVERA: Direktno dobij fresh state od Transmission daemon-a
        let mut client = match get_transmission_client(&transmission_url) {
            Ok(c) => c,
            Err(e) => {
                eprintln!("Failed to create client: {}", e);
                return;
            }
        };

        // Dobij trenutnu listu torrenta
        let torrents = match client.get_torrents_light().await {
            Ok(t) => t,
            Err(e) => {
                eprintln!("Failed to get torrents: {}", e);
                return;
            }
        };

        // Broji UKUPNO DOWNLOADING torrente (status 4, bez pending)
        let total_active = torrents.iter()
            .filter(|t| t.status == 4 && !super::types::has_pending_label(&t.labels))
            .count() as i32;

        eprintln!("🔍 Pending check: total_active={}", total_active);

        // PROVERA: Mora biti bar 2 aktiva
        if total_active < 2 {
            eprintln!("⚠️ BLOCKED: need at least 2 active (current: {})", total_active);
            return;
        }

        eprintln!("✅ ALLOWED: sending to pending (current active: {})", total_active);

        // === NOVI QUEUE SISTEM ===
        match get_transmission_client(&transmission_url) {
            Ok(mut client) => {
                // 1. Dobij sve torrente da bi brojali pending i ažurirali targetove
                let all_torrents = match client.get_torrents_light().await {
                    Ok(t) => t,
                    Err(e) => {
                        eprintln!("Failed to get torrents: {}", e);
                        return;
                    }
                };

                // 2. Brojimo postojeće pending torrente
                let existing_pending: Vec<&crate::transmission::TorrentInfo> = all_torrents.iter()
                    .filter(|t| super::types::has_pending_label(&t.labels))
                    .collect();

                let queue_position = existing_pending.len() as i32;

                // 3. SMANJI target SVIM postojećim pending torrentima za -1
                for pending_torrent in &existing_pending {
                    if let Some(old_target) = super::types::extract_pending_target(&pending_torrent.labels) {
                        if let Some(old_queue_pos) = super::types::extract_pending_queue_position(&pending_torrent.labels) {
                            let new_target = old_target - 1;
                            let new_label = super::types::create_pending_label(new_target, old_queue_pos);

                            if let Err(e) = client.set_torrent_labels(pending_torrent.id, vec![new_label]).await {
                                eprintln!("Failed to update pending label for torrent {}: {}", pending_torrent.id, e);
                            }
                        }
                    }
                }

                // 4. Stop ovaj torrent
                if let Err(e) = client.set_torrent_action(torrent_id_right, "torrent-stop").await {
                    eprintln!("Failed to stop torrent {}: {}", torrent_id_right, e);
                    return;
                }

                // 5. Novi target za ovaj pending torrent = total_active - 2
                // (-1 jer ovaj ide u pending, -1 jer treba da čeka dok ne ostane još manje)
                let new_target = total_active - 2;

                // 6. Kreiraj pending label za ovaj torrent: "pending:target:queue_position"
                let pending_label = super::types::create_pending_label(new_target, queue_position);

                if let Err(e) = client.set_torrent_labels(torrent_id_right, vec![pending_label.clone()]).await {
                    eprintln!("Failed to set pending label on torrent {}: {}", torrent_id_right, e);
                    return;
                }

                println!("✅ Torrent {} sent to pending queue (target={}, queue_position={})",
                         torrent_id_right, new_target, queue_position);

                if let Some(session_id) = &client.session_id {
                    update_client_session_id(&transmission_url, session_id.clone());
                }
            }
            Err(e) => eprintln!("Failed to create client: {}", e),
        }

        // Trigger immediate UI refresh - use glib::idle_add for GTK thread safety
        gtk::glib::idle_add_once(|| {
            super::trigger_immediate_refresh();
        });
    });
}
