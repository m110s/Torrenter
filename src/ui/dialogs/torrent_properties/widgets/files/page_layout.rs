use gtk::prelude::*;
use libadwaita::prelude::*;
use std::ffi::CString;
use std::mem::MaybeUninit;

use crate::transmission::TorrentInfo;
use crate::utils::format_size;

use crate::ui::dialogs::torrent_properties::widgets::structs::FilesWidgets;
use super::file_tree::{create_content_group, create_file_tree_group};
use crate::ui::play::PlayCard;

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
    let (files_group, file_tree) = create_file_tree_group(torrent, transmission_url);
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
    let free_space = get_free_space(download_path);

    // Skrati putanju ako je predugačka
    let display_path = crate::utils::truncate_chars(download_path, 50);

    let location_row = libadwaita::ActionRow::builder()
        .title(gtk::glib::markup_escape_text(&display_path))
        .subtitle(format!("💾 Available Space: {}  •  Click to open folder", format_size(free_space)))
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
            
            stat.f_bavail as i64 * stat.f_frsize as i64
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
