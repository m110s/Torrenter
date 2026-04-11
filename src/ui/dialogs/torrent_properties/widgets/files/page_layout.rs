use gtk::prelude::*;
use libadwaita::prelude::*;
use std::ffi::CString;
use std::mem::MaybeUninit;

use crate::transmission::TorrentInfo;
use crate::utils::format_size;

use crate::ui::dialogs::torrent_properties::widgets::structs::FilesWidgets;
use super::wanted_stats::*;
use super::bulk_controls::setup_bulk_operations;
use super::file_list::create_real_file_list_with_references;

// === MAIN PAGE CREATION ===

pub fn create_files_page_with_refs(torrent: &TorrentInfo, transmission_url: &str) -> (libadwaita::PreferencesPage, FilesWidgets) {
    let (page, file_info_row, file_info_progress_bar, file_rows, file_progress_bars, file_list_container, file_checkboxes, select_all_btn, select_none_btn, invert_btn) = create_files_page_internal(torrent, transmission_url);

    let widgets = FilesWidgets {
        file_info_row,
        file_info_progress_bar,
        file_rows,
        file_progress_bars,
        file_list_container,
        file_checkboxes: file_checkboxes.clone(),
        checkboxes_initialized: std::rc::Rc::new(std::cell::Cell::new(false)),
        select_all_btn: select_all_btn.clone(),
        select_none_btn: select_none_btn.clone(),
        invert_btn: invert_btn.clone(),
    };

    // IMPLEMENTACIJA BULK OPERATIONS SA ZAŠTITOM
    setup_bulk_operations(file_checkboxes, select_all_btn, select_none_btn, invert_btn, torrent.id, transmission_url.to_string());

    (page, widgets)
}

fn create_files_page_internal(torrent: &TorrentInfo, transmission_url: &str) -> (libadwaita::PreferencesPage, libadwaita::ActionRow, gtk::ProgressBar, Vec<libadwaita::ActionRow>, Vec<gtk::ProgressBar>, gtk::ListBox, Vec<gtk::CheckButton>, gtk::Button, gtk::Button, gtk::Button) {
    let page = libadwaita::PreferencesPage::new();
    page.set_title("Files");
    page.set_icon_name(Some("folder-open-symbolic"));
    page.add_css_class("accent-tab");

    // Download Location + Open Folder grupa
    let location_group = create_download_location_group(torrent);
    page.add(&location_group);

    // File Controls grupa
    let (controls_group, select_all_btn, select_none_btn, invert_btn) = create_file_controls_group(torrent);
    page.add(&controls_group);

    // File Summary grupa - SA WANTED FILES SUPPORT
    let (summary_group, file_info_row, file_info_progress_bar) = create_file_summary_group(torrent);
    page.add(&summary_group);

    // File List grupa - HIJERARHIJSKI PRIKAZ SA POSTOJEĆOM STRUKTUROM
    let (files_group, file_rows, file_progress_bars, file_list_container, file_checkboxes) = create_file_list_group(torrent, transmission_url);
    page.add(&files_group);

    (page, file_info_row, file_info_progress_bar, file_rows, file_progress_bars, file_list_container, file_checkboxes, select_all_btn, select_none_btn, invert_btn)
}

// === SECTION CREATORS ===

fn create_download_location_group(torrent: &TorrentInfo) -> libadwaita::PreferencesGroup {
    let location_group = libadwaita::PreferencesGroup::new();
    location_group.set_title("Download Location");

    let download_path = torrent.download_dir.as_deref().unwrap_or("Unknown");
    let free_space = get_free_space(download_path);

    // Skrati putanju ako je predugačka
    let display_path = if download_path.len() > 50 {
        format!("{}...", &download_path[..47])
    } else {
        download_path.to_string()
    };

    let location_row = libadwaita::ActionRow::builder()
        .title(&display_path)
        .subtitle(&format!("💾 Available Space: {}  •  Click to open folder", format_size(free_space)))
        .subtitle_selectable(true)
        .build();

    // Dodaj tooltip sa celom putanjom
    location_row.set_tooltip_text(Some(download_path));

    let location_icon = gtk::Image::from_icon_name("folder-symbolic");
    location_icon.set_pixel_size(20);
    location_icon.add_css_class("status-icon");
    location_row.add_prefix(&location_icon);

    // Open folder dugme
    let open_folder_btn = gtk::Button::builder()
        .icon_name("folder-open-symbolic")
        .valign(gtk::Align::Center)
        .tooltip_text("Open Download Folder")
        .build();
    open_folder_btn.add_css_class("flat");
    open_folder_btn.add_css_class("circular");
    open_folder_btn.add_css_class("action-button");

    let download_dir = torrent.download_dir.clone();
    open_folder_btn.connect_clicked(move |_| {
        let folder_to_open = if let Some(ref dir) = download_dir {
            std::path::PathBuf::from(dir)
        } else {
            dirs::download_dir().unwrap_or_else(|| std::path::PathBuf::from("/home"))
        };

        if let Err(_) = std::process::Command::new("xdg-open").arg(&folder_to_open).spawn() {
            let _ = std::process::Command::new("nautilus").arg(&folder_to_open).spawn();
        }
    });

    location_row.add_suffix(&open_folder_btn);
    location_group.add(&location_row);

    location_group
}

fn create_file_controls_group(torrent: &TorrentInfo) -> (libadwaita::PreferencesGroup, gtk::Button, gtk::Button, gtk::Button) {
    let controls_group = libadwaita::PreferencesGroup::new();
    controls_group.set_title("File Controls");

    let controls_row = libadwaita::ActionRow::new();

    // Main horizontal container - 3 dugmeta za bulk operacije
    let controls_container = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    controls_container.set_homogeneous(true); // Jednaka širina svih dugmića
    controls_container.set_margin_start(8);
    controls_container.set_margin_end(8);
    controls_container.set_margin_top(8);
    controls_container.set_margin_bottom(8);

    // Select All dugme
    let select_all_btn = gtk::Button::with_label("Select All");
    select_all_btn.add_css_class("flat");
    select_all_btn.set_tooltip_text(Some("Select all files for download"));

    // Select None dugme
    let select_none_btn = gtk::Button::with_label("Select None");
    select_none_btn.add_css_class("flat");
    select_none_btn.set_tooltip_text(Some("Unselect all files (skip download)"));

    // Invert Selection dugme
    let invert_btn = gtk::Button::with_label("Invert");
    invert_btn.add_css_class("flat");
    invert_btn.set_tooltip_text(Some("Invert file selection"));

    // NOVA LOGIKA: Disable bulk dugmeta za single file torrents
    let file_count = if let Some(files) = &torrent.files {
        files.len()
    } else {
        0
    };

    if file_count <= 1 {
        select_all_btn.set_sensitive(false);
        select_all_btn.set_tooltip_text(Some("Single file torrents don't need bulk operations"));

        select_none_btn.set_sensitive(false);
        select_none_btn.set_tooltip_text(Some("Cannot unselect all files from single file torrent"));

        invert_btn.set_sensitive(false);
        invert_btn.set_tooltip_text(Some("Single file torrents don't need invert operation"));
    }

    // Dodaj dugmiće u container
    controls_container.append(&select_all_btn);
    controls_container.append(&select_none_btn);
    controls_container.append(&invert_btn);

    controls_row.set_child(Some(&controls_container));
    controls_group.add(&controls_row);

    (controls_group, select_all_btn, select_none_btn, invert_btn)
}

fn create_file_summary_group(torrent: &TorrentInfo) -> (libadwaita::PreferencesGroup, libadwaita::ActionRow, gtk::ProgressBar) {
    let summary_group = libadwaita::PreferencesGroup::new();
    summary_group.set_title("File Summary");

    // NOVO: Kreiraj container sa 3/5 i 2/5 podelom
    let summary_container = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    summary_container.set_margin_start(12);
    summary_container.set_margin_end(12);
    summary_container.set_margin_top(8);
    summary_container.set_margin_bottom(8);

    // === WANTED FILES CALCULATION ZA INICIJALNO KREIRANJE ===
    let wanted_stats = calculate_wanted_files_stats_initial(torrent);
    let show_wanted = should_show_wanted_size_initial(torrent);
    let effective_progress = get_effective_progress_initial(torrent);

    // File info summary sa wanted files support
    let size_text = if show_wanted {
        format!("{} ✴️", format_size(wanted_stats.wanted_total_size))
    } else {
        format_size(torrent.total_size)
    };

    let downloaded_text = if show_wanted {
        format!("Downloaded: {} of wanted files", format_size(wanted_stats.wanted_downloaded))
    } else {
        format!("Downloaded: {}", format_size(torrent.downloaded_ever))
    };

    let file_info_row = libadwaita::ActionRow::builder()
        .title(&format!("Total Size: {} • {:.1}% complete",
                       size_text,
                       effective_progress * 100.0))
        .subtitle(&downloaded_text)
        .build();

    let file_icon = gtk::Image::from_icon_name("folder-symbolic");
    file_icon.set_pixel_size(20);
    file_icon.add_css_class("status-icon");
    file_info_row.add_prefix(&file_icon);

    // NOVO: Progress bar sa 2/5 širine
    /*
    let file_info_progress_bar = gtk::ProgressBar::builder()
        .fraction(effective_progress)
        .valign(gtk::Align::Center)
        .build();
    */
    // SA:
let file_info_progress_bar = gtk::ProgressBar::new();
file_info_progress_bar.set_fraction(effective_progress);
file_info_progress_bar.set_valign(gtk::Align::Center);
file_info_progress_bar.add_css_class("osd");

    // ISPRAVKA: CSS klasa na osnovu wanted completion + torrent status
    let is_wanted_complete = is_wanted_torrent_completed(torrent);
    if is_wanted_complete {
        file_info_progress_bar.add_css_class("seeding");
    } else {
        match torrent.status {
            4 => file_info_progress_bar.add_css_class("downloading"),
            6 => file_info_progress_bar.add_css_class("seeding"),
            0 => file_info_progress_bar.add_css_class("paused"),
            _ => {}
        }
    }

    // NOVO: Dodaj widget-e u container sa prirodnim flex layoutom
    summary_container.append(&file_info_row);
    summary_container.append(&file_info_progress_bar);

    // VRATI NA PRIRODNI FLEX - 60/40 odnos
    file_info_row.set_hexpand(true);
    file_info_progress_bar.set_hexpand(false);
    file_info_progress_bar.set_width_request(180);  // Smanjeno sa 220 na 180 za 60/40 odnos

    // NOVO: Wrapper row za container
    let summary_wrapper_row = libadwaita::ActionRow::new();
    summary_wrapper_row.set_child(Some(&summary_container));

    summary_group.add(&summary_wrapper_row);

    (summary_group, file_info_row, file_info_progress_bar)
}

fn create_file_list_group(torrent: &TorrentInfo, transmission_url: &str) -> (libadwaita::PreferencesGroup, Vec<libadwaita::ActionRow>, Vec<gtk::ProgressBar>, gtk::ListBox, Vec<gtk::CheckButton>) {
    let files_group = libadwaita::PreferencesGroup::new();

    let mut file_rows = Vec::new();
    let mut file_progress_bars = Vec::new();
    let mut file_checkboxes = Vec::new();
    let file_list_container = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .build();
    file_list_container.add_css_class("boxed-list");

    let file_count = if let Some(files) = &torrent.files {
        files.len()
    } else {
        0
    };

    files_group.set_title(&format!("File List ({} total)", file_count));
    files_group.set_description(Some("Hierarchical file structure - expand folders to see contents"));

    if file_count > 0 {
        if let Some(files) = &torrent.files {
            // Spoji 'wanted' iz file_stats ili wanted array u svaki file objekat
            // jer Transmission 'files' array nema 'wanted' polje — samo fileStats ima
            let files_with_wanted: Vec<serde_json::Value> = files.iter().enumerate().map(|(i, file)| {
                let is_wanted = torrent.file_stats.as_ref()
                    .and_then(|fs| fs.get(i))
                    .and_then(|fs| fs.get("wanted"))
                    .and_then(|w| w.as_bool())
                    .unwrap_or_else(|| {
                        torrent.wanted.as_ref()
                            .and_then(|w| w.get(i))
                            .map(|&v| v != 0)
                            .unwrap_or(true)
                    });
                let mut f = file.clone();
                if let Some(obj) = f.as_object_mut() {
                    obj.insert("wanted".to_string(), serde_json::Value::Bool(is_wanted));
                }
                f
            }).collect();

            create_real_file_list_with_references(&file_list_container, &files_with_wanted, &mut file_rows, &mut file_progress_bars, &mut file_checkboxes, torrent.id, transmission_url);
        }
    } else {
        let no_files_row = libadwaita::ActionRow::builder()
            .title("No Files Available")
            .subtitle("File information is not yet available for this torrent")
            .sensitive(false)
            .build();

        let info_icon = gtk::Image::from_icon_name("dialog-information-symbolic");
        info_icon.set_pixel_size(20);
        info_icon.add_css_class("dim-label");
        no_files_row.add_prefix(&info_icon);
        file_list_container.append(&no_files_row);
    }

    // Scroll container - vraćeno na originalnu visinu
    let scrolled_window = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vscrollbar_policy(gtk::PolicyType::Automatic)
        .min_content_height(300)  // Povećano jer nema File Controls
        .max_content_height(400)  // Povećano
        .build();

    scrolled_window.add_css_class("card");
    scrolled_window.add_css_class("scrolled-list");
    scrolled_window.set_child(Some(&file_list_container));

    files_group.add(&scrolled_window);

    (files_group, file_rows, file_progress_bars, file_list_container, file_checkboxes)
}

// === HELPER FUNCTIONS ===

// NOVA FUNKCIJA: Dobijanje free space sa libc
pub fn get_free_space(path: &str) -> i64 {
    let c_path = match CString::new(path) {
        Ok(path) => path,
        Err(_) => return 0, // Invalid path
    };

    unsafe {
        let mut stat: MaybeUninit<libc::statvfs> = MaybeUninit::uninit();

        if libc::statvfs(c_path.as_ptr(), stat.as_mut_ptr()) == 0 {
            let stat = stat.assume_init();

            // Free space = free blocks * block size
            let free_space = stat.f_bavail as i64 * stat.f_frsize as i64;
            free_space
        } else {
            // Fallback - pokušaj sa parent direktorijumom
            if let Some(parent) = std::path::Path::new(path).parent() {
                if let Some(parent_str) = parent.to_str() {
                    if parent_str != path && !parent_str.is_empty() {
                        return get_free_space(parent_str);
                    }
                }
            }
            0 // Failed to get space
        }
    }
}
