use gtk::prelude::*;
use std::collections::HashSet;

use crate::transmission::TorrentInfo;

use super::types::*;
use super::wanted_files::*;



use super::row_text::create_combined_tooltip;

// NOVO: Progress bar tooltip kreator
fn create_progress_tooltip(torrent: &TorrentInfo) -> String {
    let wanted_stats = calculate_wanted_files_stats(torrent);
    let show_wanted = should_show_wanted_size(torrent);
    let effective_progress = get_effective_progress(torrent);

    if show_wanted {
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

// NOVO: Pokušaj in-place refresh postojećih widget-a - OSNOVNE PROVERE
pub fn try_in_place_refresh(torrents: &[TorrentInfo], widget_cache: &TorrentWidgetCache) -> bool {
    let cache = widget_cache.borrow();

    // Proveri da li imamo iste torrent ID-jeve kao u cache-u
    let current_ids: HashSet<i32> = torrents.iter().map(|t| t.id).collect();
    let cached_ids: HashSet<i32> = cache.keys().cloned().collect();

    if current_ids != cached_ids {
        return false; // Različiti set torrent-a, potreban full rebuild
    }

    // OSNOVNE PROVERE: Samo kritične promene koje zahtevaju rebuild
    for torrent in torrents {
        if let Some(widget_refs) = cache.get(&torrent.id) {
            // 1. Proveri button status promene
            let current_button_icon = widget_refs.action_button.icon_name().unwrap_or_default();
            let expected_icon = if torrent.status == 0 {
                "media-playback-start-symbolic"
            } else {
                "media-playback-pause-symbolic"
            };

            if current_button_icon != expected_icon {
                return false;
            }

            // 2. Proveri metadata inicijalizaciju
            let current_title = widget_refs.title_label.label();
            let current_title_str = current_title.as_str();
            let new_title = &torrent.name;

            if current_title_str != new_title {
                println!(
                    "🔄 Metadata initialization detected for torrent {}: '{}' -> '{}'",
                    torrent.id, current_title_str, new_title
                );
                return false;
            }

            // 3. Proveri status section promene
            let widget_parent = widget_refs.group.parent();
            let is_currently_in_downloading = if let Some(ref parent) = widget_parent {
                check_if_in_section(parent, "Downloading")
            } else {
                false
            };
            let is_currently_in_seeding = if let Some(ref parent) = widget_parent {
                check_if_in_section(parent, "Seeding")
            } else {
                false
            };

            let should_be_in_downloading = torrent.status == 4;
            let should_be_in_seeding = torrent.status == 6;

            if (should_be_in_downloading && !is_currently_in_downloading && is_currently_in_seeding)
                || (should_be_in_seeding && !is_currently_in_seeding && is_currently_in_downloading)
            {
                println!(
                    "🔄 Status change detected for torrent {}: forcing rebuild",
                    torrent.id
                );
                return false;
            }
        }
    }

    // Ako nema kritičnih promena, nastavi sa in-place refresh
    for torrent in torrents {
        // Update priority cache
        if let Ok(mut priority_cache) = super::types::TORRENT_PRIORITY_CACHE.lock() {
            priority_cache.insert(torrent.id, torrent.bandwidth_priority);
        }

        if let Some(widget_refs) = cache.get(&torrent.id) {
            update_torrent_widget_in_place(widget_refs, torrent);
        }
    }

    check_and_send_completion_notifications(torrents);
    true
}

// AŽURIRANO: In-place ažuriranje postojećeg widget-a SA ENHANCED TOOLTIP SYSTEM
pub fn update_torrent_widget_in_place(widget_refs: &TorrentWidgetRefs, torrent: &TorrentInfo) {
    let effective_progress = get_effective_progress(torrent);

    // Ažuriraj subtitle sa novim podacima - KORISTI WANTED SIZE I PROGRESS
    let subtitle = super::row_text::subtitle_markup(torrent);
    widget_refs.subtitle_label.set_label(&subtitle);
    update_limit_icon(&widget_refs.limit_icon, torrent);

    // Ažuriraj tooltip samo ako context menu nije otvoren
    let menu_open = super::types::CONTEXT_MENU_OPEN
        .lock()
        .map(|m| *m)
        .unwrap_or(false);
    // Veliki tooltip samo za red ispod miša (ostali ga dobiju pri ulasku mišem,
    // setup_hover_tooltip) — ranije za SVE redove na svake 2 s, uz čitanje config.json
    let hovered = widget_refs.group.state_flags().contains(gtk::StateFlags::PRELIGHT);
    if !menu_open && hovered {
        let combined_tooltip = create_combined_tooltip(torrent);
        widget_refs
            .group
            .set_tooltip_markup(Some(&combined_tooltip));
    }

    // Ažuriraj progress bar - KORISTI WANTED PROGRESS
    widget_refs.progress_bar.set_fraction(effective_progress);

    // NOVO: Ažuriraj progress bar tooltip
    if !menu_open {
        let progress_tooltip = create_progress_tooltip(torrent);
        widget_refs
            .progress_bar
            .set_tooltip_text(Some(&progress_tooltip));
    }

    // Ažuriraj progress bar CSS klase
    widget_refs.progress_bar.remove_css_class("downloading");
    widget_refs.progress_bar.remove_css_class("seeding");
    widget_refs.progress_bar.remove_css_class("paused");

    match torrent.status {
        4 => widget_refs.progress_bar.add_css_class("downloading"),
        6 => widget_refs.progress_bar.add_css_class("seeding"),
        0 => widget_refs.progress_bar.add_css_class("paused"),
        _ => {}
    }

    // NOVO: Ažuriraj action button na osnovu trenutnog statusa
    if torrent.status == 0 {
        widget_refs
            .action_button
            .set_icon_name("media-playback-start-symbolic");
        if !menu_open {
            widget_refs
                .action_button
                .set_tooltip_text(Some("Start torrent"));
        }
    } else {
        widget_refs
            .action_button
            .set_icon_name("media-playback-pause-symbolic");
        if !menu_open {
            if torrent.status == 4 {
                // Downloading - right-click to pending is available
                widget_refs
                    .action_button
                    .set_tooltip_text(Some("Left-click to stop\nRight-click to pending"));
            } else {
                // Seeding/queued/other - pending not available
                widget_refs
                    .action_button
                    .set_tooltip_text(Some("Stop torrent"));
            }
        }
    }

    // Ažuriraj CSS klasu za stopped torrent (ali NE za pending)
    if torrent.status == 0 && !super::types::has_pending_label(&torrent.labels) {
        widget_refs.group.add_css_class("torrent-stopped");
    } else {
        widget_refs.group.remove_css_class("torrent-stopped");
    }
}

// HELPER FUNKCIJA: Provjeri da li je widget u određenoj sekciji
fn check_if_in_section(widget: &gtk::Widget, section_name: &str) -> bool {
    // Traži section header gore u hijerarhiji
    let mut current = Some(widget.clone());

    while let Some(current_widget) = current {
        // Ako je ovo ListBoxRow, provjeri da li sadrži section header
        if let Ok(row) = current_widget.clone().downcast::<gtk::ListBoxRow>() {
            if let Some(child) = row.child() {
                if let Ok(label) = child.downcast::<gtk::Label>() {
                    let text = label.text();
                    if text == section_name {
                        return true;
                    }
                }
            }
        }

        // Idi na prethodni sibling ili parent
        if let Some(prev_sibling) = current_widget.prev_sibling() {
            current = Some(prev_sibling);
        } else if let Some(parent) = current_widget.parent() {
            current = Some(parent);
        } else {
            break;
        }
    }

    false
}

// NOVA FUNKCIJA: Detektuj completion i pošalji notifikaciju
pub fn check_and_send_completion_notifications(torrents: &[TorrentInfo]) {
    // STARTUP PROTECTION: Ne šalji notifikacije prvih 30 sekundi
    if is_startup_protection_active() {
        // Tokom startup protection-a, samo označi completed torrents kao "seen"
        for torrent in torrents {
            // ISPRAVKA: Koristi originalni percent_done umesto wanted files progress
            if torrent.percent_done >= 1.0 && torrent.status == 6 {
                // Označava da je torrent completed, ali ne šalje notifikaciju
                mark_completion_notification_sent(torrent.id);
            }
        }
        return;
    }

    for torrent in torrents {
        // ISPRAVKA: Koristi originalni percent_done umesto wanted files progress
        // Ovo sprečava false positive notifikacije kada se menjaju wanted files
        let original_progress = torrent.percent_done;

        // Provjeri da li je ORIGINALNI torrent završen (100% ukupno)
        if original_progress >= 1.0 && torrent.status == 6 {
            // Torrent je seeding (završen) - provjeri da li smo već poslali notifikaciju
            if !has_completion_notification_been_sent(torrent.id) {
                // Prvi put da je ovaj torrent završen - pošalji notifikaciju
                mark_completion_notification_sent(torrent.id);

                // Pošalji GNOME notifikaciju
                if let Some(app) = gtk::gio::Application::default() {
                    if let Ok(app) = app.downcast::<libadwaita::Application>() {
                        // Direktan poziv funkcije umesto import-a
                        crate::utils::notifications::send_download_completed_notification(
                            &app,
                            &torrent.name,
                        );
                        println!("🎉 Completion notification sent for: {}", torrent.name);
                    }
                }
            }
        } else if original_progress < 1.0 {
            // ISPRAVKA: Samo ukloni flag ako je ORIGINALNI progress < 100%
            // Ovo sprečava resetovanje flag-a kada se menjaju wanted files
            clear_completion_notification_flag(torrent.id);
        }
    }
}

// Statična mapa za tracking completed torrents + startup protection
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

static COMPLETED_NOTIFICATIONS: std::sync::LazyLock<Arc<Mutex<HashMap<i32, bool>>>> =
    std::sync::LazyLock::new(|| Arc::new(Mutex::new(HashMap::new())));
static APP_START_TIME: std::sync::LazyLock<Arc<Mutex<u64>>> =
    std::sync::LazyLock::new(|| Arc::new(Mutex::new(0)));

// Inicijalizuj startup protection
pub fn initialize_notification_system() {
    if let Ok(mut start_time) = APP_START_TIME.lock() {
        *start_time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
    }
    println!("🔔 Notification system initialized with startup protection");
}

// Provjeri da li je prošlo dovoljno vremena od startup-a
fn is_startup_protection_active() -> bool {
    if let Ok(start_time) = APP_START_TIME.lock() {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();

        // Startup protection je aktivan prvih 30 sekundi
        now - *start_time < 30
    } else {
        true // Ako ne možemo da odredimo, ostani siguran
    }
}

fn has_completion_notification_been_sent(torrent_id: i32) -> bool {
    if let Ok(completed) = COMPLETED_NOTIFICATIONS.lock() {
        completed.contains_key(&torrent_id)
    } else {
        false
    }
}

fn mark_completion_notification_sent(torrent_id: i32) {
    if let Ok(mut completed) = COMPLETED_NOTIFICATIONS.lock() {
        completed.insert(torrent_id, true);
    }
}

fn clear_completion_notification_flag(torrent_id: i32) {
    if let Ok(mut completed) = COMPLETED_NOTIFICATIONS.lock() {
        completed.remove(&torrent_id);
    }
}

/// Brisanje bez full rebuild-a: ako su iz liste samo NESTALI torrenti (obrisani ili sakriveni
/// filterom/pretragom), ukloni samo njihove redove. Scroll pozicija ostaje ista.
/// Ako je obrisan selektovani torrent, selekcija prelazi na sledeći u listi (ili prethodni
/// ako je obrisan poslednji).
/// Vraća true ako je nešto uklonjeno.
pub fn remove_vanished_rows(
    torrents: &[TorrentInfo],
    widget_cache: &TorrentWidgetCache,
    torrent_list: &gtk::ListBox,
) -> bool {
    let current_ids: HashSet<i32> = torrents.iter().map(|t| t.id).collect();

    let removed: Vec<i32> = {
        let cache = widget_cache.borrow();
        // Novi torrenti → ovo nije čisto brisanje, ostavi full rebuild-u
        if current_ids.iter().any(|id| !cache.contains_key(id)) {
            return false;
        }
        cache.keys().filter(|id| !current_ids.contains(id)).copied().collect()
    };
    if removed.is_empty() {
        return false;
    }

    // Sledeći/prethodni torrent iz vidljivog redosleda (pre uklanjanja)
    let selected = super::types::get_selected_torrent_id();
    let new_selection = selected.filter(|id| removed.contains(id)).and_then(|sel| {
        let order = super::types::VISIBLE_TORRENT_ORDER.lock().ok()?.clone();
        let pos = order.iter().position(|&id| id == sel)?;
        let alive = |id: &&i32| current_ids.contains(*id);
        order[pos + 1..]
            .iter()
            .find(alive)
            .or_else(|| order[..pos].iter().rev().find(alive))
            .copied()
    });

    // Sačuvaj scroll poziciju (vraća se posle uklanjanja)
    let vadjustment = torrent_list
        .ancestor(gtk::ScrolledWindow::static_type())
        .and_downcast::<gtk::ScrolledWindow>()
        .map(|sw| sw.vadjustment());
    let saved_scroll = vadjustment.as_ref().map(|adj| adj.value());

    // Ukloni redove obrisanih torrenta
    {
        let root = torrent_list.root();
        let mut cache = widget_cache.borrow_mut();
        for id in &removed {
            if let Some(refs) = cache.remove(id) {
                if let Some(row) = refs.group.parent() {
                    // Ako je fokus u redu koji se uklanja (dugme za brisanje), skloni ga
                    // pre uklanjanja — inače GTK prebaci fokus na celu listu
                    if let Some(root) = root.as_ref() {
                        if root.focus().is_some_and(|f| f.is_ancestor(&row)) {
                            root.set_focus(None::<&gtk::Widget>);
                        }
                    }
                    torrent_list.remove(&row);
                }
            }
        }
    }

    if let (Some(adj), Some(value)) = (vadjustment.clone(), saved_scroll) {
        adj.set_value(value);
        gtk::glib::idle_add_local_once(move || adj.set_value(value));
    }

    // Ukloni naslove sekcija koje su ostale prazne
    let mut child = torrent_list.first_child();
    while let Some(row) = child {
        let next = row.next_sibling();
        if row.has_css_class("section-header") {
            let next_is_header_or_end = next
                .as_ref()
                .map(|n| n.has_css_class("section-header"))
                .unwrap_or(true);
            if next_is_header_or_end {
                torrent_list.remove(&row);
            }
        }
        child = next;
    }

    // Ažuriraj redosled za ↑/↓ navigaciju
    if let Ok(mut order) = super::types::VISIBLE_TORRENT_ORDER.lock() {
        order.retain(|id| !removed.contains(id));
    }

    // Prebaci selekciju na susedni torrent
    if selected.is_some_and(|id| removed.contains(&id)) {
        match new_selection {
            Some(new_id) => {
                super::types::set_selected_torrent_id(new_id);
                if let Some(refs) = widget_cache.borrow().get(&new_id) {
                    refs.group.add_css_class("selected");
                    refs.group.add_css_class("accent");
                    crate::ui::window::scroll_torrent_into_view(&refs.group, torrent_list);
                }
            }
            None => super::types::clear_selected_torrent_id(),
        }
        // Sidebar "Selected Torrent" prikazuje novi izbor
        super::updates::trigger_sidebar_refresh();
    }

    println!("🗑️ Removed {} row(s) without full rebuild", removed.len());
    true
}
