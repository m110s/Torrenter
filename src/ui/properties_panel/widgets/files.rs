use gtk::prelude::*;
use libadwaita::prelude::*;

use crate::transmission::TorrentInfo;
use crate::utils::format_size;

use super::structs::FilesWidgets;
use crate::ui::dialogs::torrent_properties::widgets::files::{
    file_tree::create_panel_file_tree_group,
    page_layout::{create_file_controls_group, get_free_space},
    wanted_stats::*,
};

// === MAIN PAGE CREATION ===

pub fn create_files_page_with_refs(torrent: &TorrentInfo, transmission_url: &str) -> (libadwaita::PreferencesPage, FilesWidgets) {
    let page = libadwaita::PreferencesPage::new();
    page.set_title("Files");
    page.set_icon_name(Some("folder-open-symbolic"));
    page.add_css_class("accent-tab");

    // Download Location + Open Folder grupa
    page.add(&create_download_location_group(torrent));

    // File Controls grupa
    let (controls_group, select_all_btn, select_none_btn, invert_btn) = create_file_controls_group(torrent);
    page.add(&controls_group);

    // File Summary grupa - SA WANTED FILES SUPPORT
    let (summary_group, file_info_row, file_info_progress_bar) = create_file_summary_group(torrent);
    page.add(&summary_group);

    // File List — stablo sa ulaskom u foldere (model + podstrane)
    let (files_group, file_tree) = create_panel_file_tree_group(torrent, transmission_url);
    page.add(&files_group);

    // Bulk operacije rade nad modelom (ne pretražuju widgete)
    if file_tree.file_count() > 1 {
        select_all_btn.connect_clicked({
            let tree = file_tree.clone();
            move |_| tree.select_all()
        });
        select_none_btn.connect_clicked({
            let tree = file_tree.clone();
            move |_| tree.select_none()
        });
        invert_btn.connect_clicked({
            let tree = file_tree.clone();
            move |_| tree.invert()
        });
    }

    let widgets = FilesWidgets {
        file_info_row,
        file_info_progress_bar,
        file_tree,
        select_all_btn,
        select_none_btn,
        invert_btn,
    };

    (page, widgets)
}

// === SECTION CREATORS ===

fn create_download_location_group(torrent: &TorrentInfo) -> libadwaita::PreferencesGroup {
    let location_group = libadwaita::PreferencesGroup::new();
    location_group.set_title("Download Location");

    let download_path = torrent.download_dir.as_deref().unwrap_or("Unknown");
    // Skrati putanju ako je predugačka
    let display_path = crate::utils::truncate_chars(download_path, 50);

    let location_row = libadwaita::ActionRow::builder()
        .title(gtk::glib::markup_escape_text(&display_path))
        .title_lines(1)
        .subtitle_selectable(true)
        .build();

    // Slobodan prostor: svaki put kad se tab prikaže (panel ostaje prikazan satima)
    let path_for_space = download_path.to_string();
    location_row.connect_map(move |row| {
        let free_space = get_free_space(&path_for_space);
        row.set_subtitle(&format!(
            "💾 Available Space: {}  •  Click to open folder",
            format_size(free_space)
        ));
    });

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
    open_folder_btn.connect_clicked(move |button| {
        let folder_to_open = if let Some(ref dir) = download_dir {
            std::path::PathBuf::from(dir)
        } else {
            dirs::download_dir().unwrap_or_else(|| std::path::PathBuf::from("/home"))
        };

        let parent = button.root().and_downcast::<gtk::Window>();
        crate::utils::open_folder(parent.as_ref(), &folder_to_open);
    });

    location_row.add_suffix(&open_folder_btn);
    location_group.add(&location_row);

    location_group
}

fn create_file_summary_group(torrent: &TorrentInfo) -> (libadwaita::PreferencesGroup, libadwaita::ActionRow, gtk::ProgressBar) {
    let summary_group = libadwaita::PreferencesGroup::new();
    summary_group.set_title("File Summary");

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
        .title(format!("Size: {} • {:.1}% complete",
                       size_text,
                       effective_progress * 100.0))
        .title_lines(1)
        .subtitle(&downloaded_text)
        .subtitle_lines(1)
        .build();

    let file_icon = gtk::Image::from_icon_name("folder-symbolic");
    file_icon.set_pixel_size(20);
    file_icon.add_css_class("status-icon");
    file_info_row.add_prefix(&file_icon);

    let file_info_progress_bar = gtk::ProgressBar::builder()
        .fraction(effective_progress)
        .valign(gtk::Align::Center)
        .build();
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

    file_info_row.add_suffix(&file_info_progress_bar);
    summary_group.add(&file_info_row);

    (summary_group, file_info_row, file_info_progress_bar)
}
