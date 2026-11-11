use gtk::prelude::*;

use super::types::*;
use super::wanted_files::*;
use crate::transmission::TorrentInfo;

// AŽURIRANA FUNKCIJA: Sortiranje torrenta sa novim opcijama
pub fn sort_torrents(
    mut torrents: Vec<TorrentInfo>,
    criteria: &SortCriteria,
    direction: &SortDirection,
) -> Vec<TorrentInfo> {
    torrents.sort_by(|a, b| {
        let comparison = match criteria {
            SortCriteria::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),

            SortCriteria::Progress => {
                let a_progress = get_effective_progress(a);
                let b_progress = get_effective_progress(b);

                // FALLBACK: Ako su oba na 100% (seeding), sortira po Finished Date
                if a_progress >= 1.0 && b_progress >= 1.0 {
                    let a_finished = a.done_date.unwrap_or(0);
                    let b_finished = b.done_date.unwrap_or(0);

                    // Noviji na vrh (veći timestamp = noviji = ide napred)
                    b_finished.cmp(&a_finished)
                } else {
                    // Normalno progress sortiranje
                    a_progress
                        .partial_cmp(&b_progress)
                        .unwrap_or(std::cmp::Ordering::Equal)
                }
            }

            SortCriteria::AddedDate => {
                let a_date = a.added_date.unwrap_or(0);
                let b_date = b.added_date.unwrap_or(0);
                a_date.cmp(&b_date)
            }

            // NOVA OPCIJA: Finished Date - koristi done_date field
            SortCriteria::FinishedDate => {
                let a_finished = a.done_date.unwrap_or(0);
                let b_finished = b.done_date.unwrap_or(0);

                // Torrenti koji nisu završeni (done_date = 0) idu na kraj
                match (a_finished, b_finished) {
                    (0, 0) => std::cmp::Ordering::Equal,   // Oba nisu završena
                    (0, _) => std::cmp::Ordering::Greater, // A nije završen, ide na kraj
                    (_, 0) => std::cmp::Ordering::Less,    // B nije završen, A ide napred
                    (a, b) => a.cmp(&b),                   // Oba završena, sortira po datumu
                }
            }

            SortCriteria::Size => {
                let a_stats = calculate_wanted_files_stats(a);
                let b_stats = calculate_wanted_files_stats(b);
                let a_size = if should_show_wanted_size(a) {
                    a_stats.wanted_total_size
                } else {
                    a.total_size
                };
                let b_size = if should_show_wanted_size(b) {
                    b_stats.wanted_total_size
                } else {
                    b.total_size
                };
                a_size.cmp(&b_size)
            }

            // NOVA OPCIJA: Upload Ratio
            SortCriteria::UploadRatio => {
                let a_ratio = calculate_upload_ratio(a);
                let b_ratio = calculate_upload_ratio(b);
                a_ratio
                    .partial_cmp(&b_ratio)
                    .unwrap_or(std::cmp::Ordering::Equal)
            }
        };

        match direction {
            SortDirection::Ascending => comparison,
            SortDirection::Descending => comparison.reverse(),
        }
    });

    torrents
}

// NOVA HELPER FUNKCIJA: Izračunaj upload ratio sa wanted files support
fn calculate_upload_ratio(torrent: &TorrentInfo) -> f64 {
    // Prvo pokušaj sa transmission-ovim upload_ratio field-om
    if let Some(ratio) = torrent.upload_ratio {
        return ratio;
    }

    // Fallback: izračunaj manual sa wanted files support
    let wanted_stats = calculate_wanted_files_stats(torrent);
    let downloaded = if should_show_wanted_size(torrent) {
        wanted_stats.wanted_downloaded
    } else {
        torrent.downloaded_ever
    };

    if downloaded > 0 {
        torrent.uploaded_ever as f64 / downloaded as f64
    } else {
        0.0
    }
}

// ISPRAVLJENA FUNKCIJA: Full rebuild + progress order update
pub fn full_rebuild_torrent_list(
    torrent_list: &gtk::ListBox,
    filtered_torrents: Vec<TorrentInfo>,
    widget_cache: TorrentWidgetCache,
    sort_criteria: &SortCriteria,
    sort_direction: &SortDirection,
) {
    // Sačuvaj scroll poziciju — rebuild (npr. Stop/Start premešta torrent u drugu sekciju)
    // ne sme da vrati listu na vrh
    let vadjustment = torrent_list
        .ancestor(gtk::ScrolledWindow::static_type())
        .and_downcast::<gtk::ScrolledWindow>()
        .map(|sw| sw.vadjustment());
    let saved_scroll = vadjustment.as_ref().map(|adj| adj.value());

    // Clear existing torrents
    while let Some(child) = torrent_list.first_child() {
        torrent_list.remove(&child);
    }

    // Clear widget cache
    widget_cache.borrow_mut().clear();

    // Sort torrents
    let sorted_torrents = sort_torrents(filtered_torrents, sort_criteria, sort_direction);

    // ISPRAVKA: Ažuriraj progress sorted order POSLE sortiranja
    update_progress_sorted_order(&sorted_torrents, sort_criteria, sort_direction);

    // Ažuriraj vidljivi redosled ID-jeva za keyboard navigaciju
    // Redosled sekcija: Downloading → Pending → Queued → Stopped → Seeding → Other
    {
        if let Ok(mut order) = super::types::VISIBLE_TORRENT_ORDER.lock() {
            order.clear();
            // Koristimo isti redosled grupisan po statusu
            let mut pending_ids: Vec<i32> = Vec::new();
            let mut other_groups: std::collections::HashMap<i32, Vec<i32>> = std::collections::HashMap::new();
            for t in &sorted_torrents {
                if t.status == 0 && super::types::has_pending_label(&t.labels) {
                    pending_ids.push(t.id);
                } else {
                    other_groups.entry(t.status).or_default().push(t.id);
                }
            }
            // Status 4 (downloading)
            if let Some(ids) = other_groups.get(&4) { order.extend(ids); }
            // Pending (status 0 + pending label)
            order.extend(&pending_ids);
            // Status 3, 5 (queued)
            for s in [3i32, 5] {
                if let Some(ids) = other_groups.get(&s) { order.extend(ids); }
            }
            // Status 0 (stopped, non-pending)
            if let Some(ids) = other_groups.get(&0) { order.extend(ids); }
            // Status 6 (seeding)
            if let Some(ids) = other_groups.get(&6) { order.extend(ids); }
            // Status 1, 2 (other)
            for s in [1i32, 2] {
                if let Some(ids) = other_groups.get(&s) { order.extend(ids); }
            }
        }
    }

    // Group sorted torrents by status
    let mut downloading = Vec::new();
    let mut auto_resume = Vec::new(); // NEW: Auto-resume group
    let mut seeding = Vec::new();
    let mut queued = Vec::new();
    let mut stopped = Vec::new();
    let mut other = Vec::new();

    // CLONE torrents za notification check
    let torrents_for_notifications = sorted_torrents.clone();

    for torrent in sorted_torrents {
        match torrent.status {
            4 => downloading.push(torrent), // Downloading
            6 => seeding.push(torrent),     // Seeding
            3 | 5 => queued.push(torrent),  // Download queued | Seed queued
            0 => {
                // Status 0 = Stopped
                // Check if it has pending label
                if super::types::has_pending_label(&torrent.labels) {
                    auto_resume.push(torrent); // Pending group
                } else {
                    stopped.push(torrent); // Regular stopped
                }
            }
            1 | 2 => other.push(torrent), // Check queued, Checking
            _ => other.push(torrent),     // Other states
        }
    }

    // Auto-selektuj prvi torrent ako nema selekcije (prioritet: Downloading > Pending > Queued > Stopped > Seeding > Other)
    if super::types::get_selected_torrent_id().is_none() {
        let first_torrent_id = if !downloading.is_empty() {
            Some(downloading[0].id)
        } else if !auto_resume.is_empty() {
            Some(auto_resume[0].id)
        } else if !queued.is_empty() {
            Some(queued[0].id)
        } else if !stopped.is_empty() {
            Some(stopped[0].id)
        } else if !seeding.is_empty() {
            Some(seeding[0].id)
        } else if !other.is_empty() {
            Some(other[0].id)
        } else {
            None
        };

        if let Some(id) = first_torrent_id {
            super::types::set_selected_torrent_id(id);
        }
    }

    // Add sections (već sortirani)
    // Order: Downloading → Pending → Queued → Stopped → Seeding → Other
    if !downloading.is_empty() {
        add_torrent_section(
            torrent_list,
            "Downloading",
            downloading,
            widget_cache.clone(),
        );
    }
    if !auto_resume.is_empty() {
        add_torrent_section(
            torrent_list,
            "Pending",
            auto_resume,
            widget_cache.clone(),
        );
    }
    if !queued.is_empty() {
        add_torrent_section(torrent_list, "Queued", queued, widget_cache.clone());
    }
    if !stopped.is_empty() {
        add_torrent_section(torrent_list, "Stopped", stopped, widget_cache.clone());
    }
    if !seeding.is_empty() {
        add_torrent_section(torrent_list, "Seeding", seeding, widget_cache.clone());
    }
    if !other.is_empty() {
        add_torrent_section(torrent_list, "Other", other, widget_cache);
    }

    // Vrati scroll poziciju. Odmah + posle layout-a (idle), jer se gornja granica
    // adjustment-a ažurira tek kad GTK ponovo rasporedi nove redove.
    if let (Some(adj), Some(value)) = (vadjustment, saved_scroll) {
        adj.set_value(value);
        gtk::glib::idle_add_local_once(move || {
            adj.set_value(value);
        });
    }

    // Provjeri completion notifications na kraju rebuild-a
    super::refresh::check_and_send_completion_notifications(&torrents_for_notifications);
}

pub fn add_torrent_section(
    torrent_list: &gtk::ListBox,
    title: &str,
    torrents: Vec<TorrentInfo>,
    widget_cache: TorrentWidgetCache,
) {
    // Header za sekciju - smanjen font i bolje poravnavanje
    let section_header = gtk::Label::builder()
        .label(title)
        .halign(gtk::Align::Start)
        .margin_start(16) // Poravnaj sa torrent poljima
        .margin_end(12)
        .margin_top(8) // Smanjeno
        .margin_bottom(4) // Smanjeno
        .build();

    section_header.add_css_class("section-header-text");

    let header_row = gtk::ListBoxRow::new();
    header_row.set_selectable(false);
    header_row.set_activatable(false);
    header_row.set_child(Some(&section_header));
    header_row.add_css_class("section-header");

    torrent_list.append(&header_row);

    // Dodaj sve torrente u sekciju (već sortirani)
    for torrent in torrents {
        let torrent_group = super::row_creation::create_torrent_row(&torrent, widget_cache.clone());
        let group_row = gtk::ListBoxRow::new();
        group_row.set_selectable(false);
        group_row.set_activatable(false);
        group_row.set_child(Some(&torrent_group));

        torrent_list.append(&group_row);
    }
}
