//! Izbor fajlova pre preuzimanja (ideja: „torrent_choice“ iz rustyfiles; isto kao Windows).
//! Torrent se doda zaustavljen (`add_paused`), u dijalogu se u stablu foldera (isto kao
//! Properties › Files) bira šta se preuzima, pa **Download** isključi ostale fajlove i
//! pokrene torrent. **Cancel** (i zatvaranje dijaloga, Esc) ukloni torrent — kao da nije
//! ni dodat.
//!
//! Magnet nema spisak fajlova dok metadata ne stigne od peer-ova; do tada dijalog čeka
//! (sa procentom), a Download pokreće ceo torrent. Torrent sa jednim fajlom nema šta da
//! se bira: pokreće se odmah, bez dijaloga.

use gtk::prelude::*;
use libadwaita::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use torrenter_core::transmission::{AddSource, TorrentInfo};

use crate::ui::dialogs::torrent_properties::widgets::files::file_tree::{
    create_choose_files_group, files_word, FileTreeState,
};
use crate::utils::format_size;

/// Da li dodavanje (Add dijalog, clipboard baner) prvo pita koje fajlove
pub fn choose_files_enabled() -> bool {
    match crate::ui::window::app_config() {
        Some(config) => config.borrow().choose_files_on_add,
        None => crate::config::AppConfig::load().map(|c| c.choose_files_on_add).unwrap_or(true),
    }
}

/// Opcija iz Add dijaloga — u podešavanja prozora (snimaju se i pri izlasku) i odmah na disk
pub fn set_choose_files_enabled(enabled: bool) {
    if let Some(config) = crate::ui::window::app_config() {
        config.borrow_mut().choose_files_on_add = enabled;
        if let Err(e) = config.borrow().save() {
            eprintln!("Failed to save config: {}", e);
        }
    }
}

/// Dodaj torrent: odmah (opcija isključena) ili zaustavljen, pa izbor fajlova
pub fn add_torrent(window: &libadwaita::ApplicationWindow, source: AddSource) {
    let url = crate::config::transmission_url();
    // Magnet: spisak fajlova stiže tek sa metadata (često minutima) → odmah preuzimanje
    if !choose_files_enabled() || source.is_magnet() {
        gtk::glib::spawn_future_local(async move {
            crate::run_on_tokio(async move {
                let mut client = match crate::get_transmission_client(&url) {
                    Ok(client) => client,
                    Err(e) => return eprintln!("❌ Failed to create client: {}", e),
                };
                let result = match &source {
                    AddSource::Metainfo(data) => client.add_torrent_file(data).await,
                    AddSource::Link(link) => client.add_torrent_url(link).await,
                };
                match result {
                    Ok(_) => println!("✅ Torrent added"),
                    Err(e) => eprintln!("❌ Failed to add torrent: {}", e),
                }
                if let Some(session_id) = &client.session_id {
                    crate::update_client_session_id(&url, session_id.clone());
                }
            })
            .await;
            crate::ui::torrent_list::trigger_immediate_refresh();
        });
        return;
    }

    let window = window.clone();
    gtk::glib::spawn_future_local(async move {
        let added = crate::run_on_tokio(async move {
            let mut client = crate::get_transmission_client(&url).map_err(|e| e.to_string())?;
            let added = client.add_paused(&source).await.map_err(|e| e.to_string());
            if let Some(session_id) = &client.session_id {
                crate::update_client_session_id(&url, session_id.clone());
            }
            added
        })
        .await;
        crate::ui::torrent_list::trigger_immediate_refresh();
        match added {
            Some(Ok(added)) if added.duplicate => {
                crate::ui::window::show_app_toast(&format!("“{}” is already in the list", added.name));
            }
            Some(Ok(added)) => open(&window, added.id, added.name),
            Some(Err(e)) => crate::ui::window::show_app_toast(&format!("Could not add the torrent: {}", e)),
            None => {}
        }
    });
}

/// Dijalog za torrent `id` koji je upravo dodat zaustavljen
fn open(window: &libadwaita::ApplicationWindow, id: i32, name: String) {
    let url = crate::config::transmission_url();
    // Download ili Cancel je već urađen — zatvaranje dijaloga tada ništa ne briše
    let done = Rc::new(Cell::new(false));
    let tree: Rc<RefCell<Option<Rc<FileTreeState>>>> = Rc::default();

    let title = libadwaita::WindowTitle::new("Choose Files", &name);
    let header = libadwaita::HeaderBar::new();
    header.set_title_widget(Some(&title));

    let waiting = libadwaita::StatusPage::builder()
        .title("Getting the File List")
        .description(waiting_text(0.0))
        .build();
    waiting.set_paintable(Some(&libadwaita::SpinnerPaintable::new(Some(&waiting))));
    let files_page = libadwaita::PreferencesPage::new();
    let stack = gtk::Stack::new();
    stack.set_transition_type(gtk::StackTransitionType::Crossfade);
    stack.add_named(&waiting, Some("wait"));
    stack.add_named(&files_page, Some("tree"));
    stack.set_visible_child_name("wait");

    let root_toolbar = libadwaita::ToolbarView::new();
    root_toolbar.add_top_bar(&header);
    root_toolbar.set_content(Some(&stack));
    let root_page = libadwaita::NavigationPage::builder()
        .title("Choose Files")
        .child(&root_toolbar)
        .build();
    // Folderi se otvaraju kao podstrane (isto kao Properties › Files)
    let nav = libadwaita::NavigationView::new();
    nav.add(&root_page);

    let select_all = gtk::Button::with_label("Select All");
    let select_none = gtk::Button::with_label("Select None");
    for b in [&select_all, &select_none] {
        b.add_css_class("flat");
        b.set_sensitive(false);
    }
    let cancel = gtk::Button::with_label("Cancel");
    let download = gtk::Button::with_label("Download");
    download.add_css_class("suggested-action");
    download.set_tooltip_text(Some("Download the checked files"));

    let bar = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    bar.set_margin_top(12);
    bar.set_margin_bottom(12);
    bar.set_margin_start(12);
    bar.set_margin_end(12);
    bar.append(&select_all);
    bar.append(&select_none);
    let spacer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    spacer.set_hexpand(true);
    bar.append(&spacer);
    bar.append(&cancel);
    bar.append(&download);

    let outer = libadwaita::ToolbarView::new();
    outer.set_content(Some(&nav));
    outer.add_bottom_bar(&bar);
    outer.set_bottom_bar_style(libadwaita::ToolbarStyle::Raised);

    let dialog = libadwaita::Dialog::builder()
        .title("Choose Files")
        .content_width(600)
        .content_height(640)
        .child(&outer)
        .build();

    // Download: isključi neoznačene fajlove i pokreni torrent
    let start = {
        let done = done.clone();
        let tree = tree.clone();
        let dialog = dialog.downgrade();
        let url = url.clone();
        Rc::new(move || {
            if done.replace(true) {
                return;
            }
            let skipped = tree.borrow().as_ref().map(|s| s.skipped()).unwrap_or_default();
            let url = url.clone();
            gtk::glib::spawn_future_local(async move {
                crate::run_on_tokio(async move {
                    let Ok(mut client) = crate::get_transmission_client(&url) else { return };
                    if !skipped.is_empty() {
                        if let Err(e) = client.set_files_wanted(id, skipped, false).await {
                            eprintln!("❌ Failed to skip files of torrent {}: {}", id, e);
                        }
                    }
                    if let Err(e) = client.set_torrent_action(id, "torrent-start").await {
                        eprintln!("❌ Failed to start torrent {}: {}", id, e);
                    }
                })
                .await;
                crate::ui::torrent_list::trigger_immediate_refresh();
            });
            if let Some(dialog) = dialog.upgrade() {
                dialog.close();
            }
        })
    };
    download.connect_clicked({
        let start = start.clone();
        move |_| start()
    });
    cancel.connect_clicked({
        let dialog = dialog.downgrade();
        move |_| {
            if let Some(dialog) = dialog.upgrade() {
                dialog.close();
            }
        }
    });
    select_all.connect_clicked({
        let tree = tree.clone();
        move |_| {
            if let Some(state) = tree.borrow().as_ref() {
                state.select_all();
            }
        }
    });
    select_none.connect_clicked({
        let tree = tree.clone();
        move |_| {
            if let Some(state) = tree.borrow().as_ref() {
                state.select_none();
            }
        }
    });

    // Zatvaranje bez Download (Cancel, X, Esc) = torrent se uklanja
    dialog.connect_closed({
        let done = done.clone();
        let url = url.clone();
        move |_| {
            if done.replace(true) {
                return;
            }
            let url = url.clone();
            gtk::glib::spawn_future_local(async move {
                crate::run_on_tokio(async move {
                    if let Ok(mut client) = crate::get_transmission_client(&url) {
                        if let Err(e) = client.remove_torrent(id, false).await {
                            eprintln!("❌ Failed to remove torrent {}: {}", id, e);
                        }
                    }
                })
                .await;
                crate::ui::torrent_list::trigger_immediate_refresh();
            });
        }
    });

    dialog.present(Some(window));

    // Čekaj spisak fajlova (magnet: dok metadata ne stigne)
    let dialog_weak = dialog.downgrade();
    gtk::glib::spawn_future_local(async move {
        loop {
            if done.get() || dialog_weak.upgrade().is_none() {
                break;
            }
            let fetch_url = url.clone();
            let info: Option<Result<Option<TorrentInfo>, String>> = crate::run_on_tokio(async move {
                let mut client = crate::get_transmission_client(&fetch_url).map_err(|e| e.to_string())?;
                client.get_file_list(id).await.map_err(|e| e.to_string())
            })
            .await;
            if done.get() {
                break;
            }
            match info {
                // Torrent je uklonjen spolja — nema šta da se bira
                Some(Ok(None)) => {
                    done.set(true);
                    if let Some(dialog) = dialog_weak.upgrade() {
                        dialog.close();
                    }
                    break;
                }
                Some(Ok(Some(t))) => {
                    if !t.name.is_empty() {
                        title.set_subtitle(&t.name);
                    }
                    let files = t.files.as_ref().map_or(0, |f| f.len());
                    if files == 1 {
                        start();
                        break;
                    }
                    if files > 1 {
                        let (group, state) = create_choose_files_group(&t, &url);
                        files_page.add(&group);
                        let title = title.downgrade();
                        let download = download.downgrade();
                        state.register(Box::new(move |state| {
                            let (Some(title), Some(download)) = (title.upgrade(), download.upgrade()) else {
                                return false;
                            };
                            let (wanted, total, size) = state.wanted_summary();
                            title.set_subtitle(&format!(
                                "{} of {}  •  {}",
                                wanted,
                                files_word(total),
                                format_size(size)
                            ));
                            download.set_sensitive(wanted > 0);
                            true
                        }));
                        *tree.borrow_mut() = Some(state);
                        select_all.set_sensitive(true);
                        select_none.set_sensitive(true);
                        stack.set_visible_child_name("tree");
                        break;
                    }
                    waiting.set_description(Some(&waiting_text(t.metadata_percent_complete)));
                }
                _ => {}
            }
            gtk::glib::timeout_future(Duration::from_millis(800)).await;
        }
    });
}

fn waiting_text(metadata: f64) -> String {
    format!(
        "Asking peers for the torrent's file list… {:.0}%\nDownload starts the whole torrent without waiting",
        metadata * 100.0
    )
}
