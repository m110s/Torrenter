use base64::Engine;
use gtk::prelude::*;
use libadwaita::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

use crate::config::AppConfig;
use crate::{get_transmission_client, update_client_session_id};

pub fn show_add_dialog(window: &libadwaita::ApplicationWindow, _config: Rc<RefCell<AppConfig>>) -> libadwaita::AlertDialog {
    show_add_dialog_with_initial(window, _config, None)
}

/// Koji deo Add dijaloga dobija fokus (glavni meni: Add Torrent File / Add Magnet Link)
#[derive(Clone, Copy)]
pub enum AddFocus {
    File,
    Link,
}

/// Isti Add dijalog, sa fokusom na polju za link ili na dugmetu "Browse files"
pub fn show_add_dialog_focused(
    window: &libadwaita::ApplicationWindow,
    _config: Rc<RefCell<AppConfig>>,
    focus: AddFocus,
) -> libadwaita::AlertDialog {
    build_add_dialog(window, None, Some(focus))
}

pub fn show_add_dialog_with_initial(
    window: &libadwaita::ApplicationWindow,
    _config: Rc<RefCell<AppConfig>>,
    initial_value: Option<String>,
) -> libadwaita::AlertDialog {
    build_add_dialog(window, initial_value, None)
}

fn build_add_dialog(
    window: &libadwaita::ApplicationWindow,
    initial_value: Option<String>,
    focus: Option<AddFocus>,
) -> libadwaita::AlertDialog {
    let dialog = libadwaita::AlertDialog::builder()
        .heading("Add Torrent")
        .build();

    let content_box = gtk::Box::new(gtk::Orientation::Vertical, 20);
    content_box.set_margin_top(32);
    content_box.set_margin_bottom(32);
    content_box.set_margin_start(32);
    content_box.set_margin_end(32);
    // Postavimo minimalnu širinu da imamo dovoljno prostora
    content_box.set_size_request(450, -1);

    // Group za URL/Magnet link
    let url_group = libadwaita::PreferencesGroup::new();
    url_group.set_title("From URL or Magnet Link");
    url_group.set_description(Some("Paste a torrent URL or magnet link below"));

    // URL/Magnet entry kao EntryRow
    let url_entry = libadwaita::EntryRow::builder()
        .title("Torrent URL or Magnet Link")
        .build();

    // Set initial value if provided
    if let Some(ref value) = initial_value {
        if value.starts_with("magnet:") || value.starts_with("http") {
            url_entry.set_text(value);
        }
    }

    // Dodaj ikonicu na početak
    let url_icon = gtk::Image::from_icon_name("insert-link-symbolic");
    url_entry.add_prefix(&url_icon);

    url_group.add(&url_entry);
    content_box.append(&url_group);

    // Group za file selection sa drag & drop
    let file_group = libadwaita::PreferencesGroup::new();
    file_group.set_title("From Torrent File");
    file_group.set_description(Some("Select a .torrent file or drag and drop it below"));

    // Drag & drop area - uklanjamo margine da bude iste širine kao magnet polje
    let drop_area = gtk::Box::new(gtk::Orientation::Vertical, 12);
    drop_area.set_margin_top(16);
    drop_area.set_margin_bottom(16);
    // Uklanjamo start/end margine da drop area bude iste širine kao magnet entry
    drop_area.set_margin_start(0);
    drop_area.set_margin_end(0);
    // Eksplicitno postavi visinu, širina će pratiti container
    drop_area.set_size_request(-1, 120);
    drop_area.set_valign(gtk::Align::Center);
    drop_area.set_halign(gtk::Align::Fill);
    drop_area.add_css_class("torrent-drop-area");

    // Drop area content
    let drop_icon = gtk::Label::new(Some("📄"));
    drop_icon.add_css_class("drop-icon");

    let drop_text = gtk::Label::new(Some("Drag .torrent file here"));
    drop_text.add_css_class("drop-main-text");

    let or_text = gtk::Label::new(Some("or"));
    or_text.add_css_class("drop-or-text");

    let browse_button = gtk::Button::with_label("Browse files");
    browse_button.add_css_class("suggested-action");
    browse_button.set_size_request(120, 36);

    // Status label for selected file
    let file_status_label = gtk::Label::new(Some("No file selected"));
    file_status_label.add_css_class("drop-desc-text");
    file_status_label.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
    file_status_label.set_max_width_chars(50);

    drop_area.append(&drop_icon);
    drop_area.append(&drop_text);
    drop_area.append(&or_text);
    drop_area.append(&browse_button);
    drop_area.append(&file_status_label);

    file_group.add(&drop_area);
    content_box.append(&file_group);

    let selected_file: Rc<RefCell<Option<std::path::PathBuf>>> = Rc::new(RefCell::new(None));

    // Set initial file if provided (torrent file path from command-line)
    if let Some(ref value) = initial_value {
        if value.ends_with(".torrent") && std::path::Path::new(value).exists() {
            let path_buf = std::path::PathBuf::from(value);
            *selected_file.borrow_mut() = Some(path_buf.clone());

            if let Some(file_name) = path_buf.file_name() {
                file_status_label.set_text(&format!("Selected: {}", file_name.to_string_lossy()));
                file_status_label.remove_css_class("drop-desc-text");
                file_status_label.add_css_class("file-selected");
            }
        }
    }

    // Setup drag and drop
    let drop_target =
        gtk::DropTarget::new(gtk::gio::File::static_type(), gtk::gdk::DragAction::COPY);

    let selected_file_drop = selected_file.clone();
    let file_status_label_drop = file_status_label.clone();
    drop_target.connect_drop(move |_, value, _, _| {
        if let Ok(file) = value.get::<gtk::gio::File>() {
            if let Some(path) = file.path() {
                let path_str = path.to_string_lossy().to_string();
                if path_str.to_lowercase().ends_with(".torrent") {
                    let path_buf = std::path::PathBuf::from(path_str);
                    *selected_file_drop.borrow_mut() = Some(path_buf.clone());

                    if let Some(file_name) = path_buf.file_name() {
                        file_status_label_drop
                            .set_text(&format!("Selected: {}", file_name.to_string_lossy()));
                        file_status_label_drop.remove_css_class("drop-desc-text");
                        file_status_label_drop.add_css_class("file-selected");
                    }
                    return true;
                }
            }
        }
        false
    });

    // Visual feedback for drag events
    let drop_area_enter = drop_area.clone();
    drop_target.connect_enter(move |_, _, _| {
        drop_area_enter.add_css_class("torrent-drop-active");
        gtk::gdk::DragAction::COPY
    });

    let drop_area_leave = drop_area.clone();
    drop_target.connect_leave(move |_| {
        drop_area_leave.remove_css_class("torrent-drop-active");
    });

    drop_area.add_controller(drop_target);

    // Browse button functionality
    browse_button.connect_clicked({
        let window = window.clone();
        let selected_file = selected_file.clone();
        let file_status_label = file_status_label.clone();
        move |_| {
            let filter = gtk::FileFilter::new();
            filter.set_name(Some("Torrent files"));
            filter.add_pattern("*.torrent");

            let filters = gtk::gio::ListStore::new::<gtk::FileFilter>();
            filters.append(&filter);

            let file_dialog = gtk::FileDialog::builder()
                .title("Select torrent file")
                .modal(true)
                .filters(&filters)
                .build();

            let selected_file = selected_file.clone();
            let file_status_label = file_status_label.clone();
            file_dialog.open(Some(&window), gtk::gio::Cancellable::NONE, move |result| {
                if let Ok(file) = result {
                    if let Some(path) = file.path() {
                        *selected_file.borrow_mut() = Some(path.clone());

                        // Update status label
                        if let Some(file_name) = path.file_name() {
                            file_status_label
                                .set_text(&format!("Selected: {}", file_name.to_string_lossy()));
                            file_status_label.remove_css_class("drop-desc-text");
                            file_status_label.add_css_class("file-selected");
                        }
                    }
                }
            });
        }
    });

    dialog.set_extra_child(Some(&content_box));
    dialog.add_response("cancel", "Cancel");
    dialog.add_response("add", "Add");
    dialog.set_response_appearance("add", libadwaita::ResponseAppearance::Suggested);

    // Fokus posle present-a (dijalog sam postavlja početni fokus)
    let focus_target: Option<gtk::Widget> = match focus {
        Some(AddFocus::Link) => Some(url_entry.clone().upcast()),
        Some(AddFocus::File) => Some(browse_button.clone().upcast()),
        None => None,
    };

    dialog.connect_response(None, move |dialog, response| {
        if response == "add" {
            let url_text = url_entry.text();
            let file_path = selected_file.borrow().clone();

            println!("🔵 Add button clicked - URL: '{}', File: {:?}", url_text, file_path);

            if !url_text.is_empty() || file_path.is_some() {
                // Run transmission operation on GTK main thread using spawn_future_local
                let transmission_url = crate::config::transmission_url();

                if let Some(path) = file_path {
                    // Read file and add via transmission
                    // RPC na TOKIO_RUNTIME (reqwest traži Tokio reactor), refresh na GTK threadu
                    gtk::glib::spawn_future_local(async move {
                        crate::run_on_tokio(async move {
                            match std::fs::read(&path) {
                                Ok(file_data) => {
                                    let base64_data = base64::prelude::BASE64_STANDARD.encode(&file_data);

                                    if let Ok(mut client) = get_transmission_client(&transmission_url) {
                                        match client.add_torrent_file(&base64_data).await {
                                            Ok(_) => println!("✅ Successfully added torrent file: {:?}", path),
                                            Err(e) => eprintln!("❌ Failed to add torrent file: {}", e),
                                        }
                                        if let Some(session_id) = &client.session_id {
                                            update_client_session_id(&transmission_url, session_id.clone());
                                        }
                                    }
                                }
                                Err(e) => eprintln!("❌ Failed to read torrent file {:?}: {}", path, e),
                            }
                        })
                        .await;

                        // Trigger immediate UI refresh (already on main thread)
                        crate::ui::torrent_list::trigger_immediate_refresh();
                    });
                } else {
                    // Add URL/magnet
                    let mut url = url_text.to_string();

                    // Normalize magnet links: GTK sometimes adds extra slashes
                    // magnet:/// or magnet:// → magnet:?
                    if url.starts_with("magnet:") {
                        // Find where the query part starts (after ?)
                        if let Some(query_start) = url.find('?') {
                            // Rebuild as magnet:?...
                            url = format!("magnet:{}", &url[query_start..]);
                        }
                    }

                    println!("🟢 Adding torrent from URL/magnet (normalized): {}", url);
                    gtk::glib::spawn_future_local(async move {
                        crate::run_on_tokio(async move {
                            match get_transmission_client(&transmission_url) {
                                Ok(mut client) => {
                                    match client.add_torrent_url(&url).await {
                                        Ok(_) => println!("✅ Successfully added torrent: {}", url),
                                        Err(e) => eprintln!("❌ Failed to add torrent: {}", e),
                                    }
                                    if let Some(session_id) = &client.session_id {
                                        update_client_session_id(&transmission_url, session_id.clone());
                                    }
                                }
                                Err(e) => eprintln!("❌ Failed to create client: {}", e),
                            }
                        })
                        .await;

                        // Trigger immediate UI refresh (already on main thread)
                        crate::ui::torrent_list::trigger_immediate_refresh();
                    });
                }
            }
        }
        dialog.close();
    });

    dialog.present(Some(window));
    if let Some(target) = focus_target {
        gtk::glib::idle_add_local_once(move || {
            target.grab_focus();
        });
    }
    dialog
}
