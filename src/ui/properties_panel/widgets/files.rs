use gtk::prelude::*;
use libadwaita::prelude::*;

use crate::transmission::TorrentInfo;
use crate::ui::play::PlayCard;
use crate::utils::format_size;

use super::structs::FilesWidgets;
use crate::ui::dialogs::torrent_properties::widgets::files::{
    file_tree::{create_content_group, create_panel_file_tree_group},
    page_layout::get_free_space,
};

// === MAIN PAGE CREATION ===

pub fn create_files_page_with_refs(torrent: &TorrentInfo, transmission_url: &str) -> (libadwaita::PreferencesPage, FilesWidgets) {
    let page = libadwaita::PreferencesPage::new();
    page.set_title("Files");
    page.set_icon_name(Some("folder-open-symbolic"));
    page.add_css_class("accent-tab");

    // Download Location + Open Folder grupa
    page.add(&create_download_location_group(torrent));

    // Play: film ili muzika, i „Download in order“
    let play = PlayCard::new(torrent);
    page.add(&play.group);

    // File List — stablo sa ulaskom u foldere (model + podstrane)
    let (files_group, file_tree) = create_panel_file_tree_group(torrent, transmission_url);
    page.add(&create_content_group(&file_tree));
    page.add(&files_group);

    let widgets = FilesWidgets { play, file_tree };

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
            "Available Space: {}  •  Click to open",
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
