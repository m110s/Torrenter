use gtk::prelude::*;
use libadwaita::prelude::*;

use crate::transmission::TorrentInfo;
use crate::{get_transmission_client, update_client_session_id};

use super::{
    widgets::{
        create_information_page_with_refs,
        create_peers_page_with_refs,
        create_trackers_page_with_refs,
        create_files_page_with_refs,
        create_limits_page_with_refs,
        create_health_page,
    },
    refresh::start_simple_refresh,
    helpers::truncate_name,
};

// true dok se detalji za Properties preuzimaju (sprečava dupli dijalog na višestruki Enter)
static PROPERTIES_LOADING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Otvori Properties za torrent: prvo preuzme SVEŽE detalje (files, peers, trackers…) samo za
/// taj torrent (~10 ms), pa otvori dijalog. Lista torrenta više ne drži ta teška polja za sve
/// torrente. Ako preuzimanje ne uspe, koristi podatke iz keša liste.
pub fn open_torrent_properties(window: &libadwaita::ApplicationWindow, torrent_id: i32) {
    use std::sync::atomic::Ordering;

    if crate::ui::torrent_list::types::is_properties_open()
        || PROPERTIES_LOADING.swap(true, Ordering::SeqCst)
    {
        return;
    }

    let url = crate::config::transmission_url();
    let (tx, rx) = tokio::sync::oneshot::channel::<Option<TorrentInfo>>();
    crate::TOKIO_RUNTIME.spawn({
        let url = url.clone();
        async move {
            let fetch = async {
                let mut client = get_transmission_client(&url).ok()?;
                let details = client.get_torrents_details_by_ids(&[torrent_id]).await.ok()?;
                if let Some(sid) = &client.session_id {
                    update_client_session_id(&url, sid.clone());
                }
                details.into_iter().next()
            };
            let result = tokio::time::timeout(std::time::Duration::from_secs(5), fetch)
                .await
                .ok()
                .flatten();
            let _ = tx.send(result);
        }
    });

    let window = window.clone();
    gtk::glib::spawn_future_local(async move {
        let fresh = rx.await.ok().flatten();
        PROPERTIES_LOADING.store(false, Ordering::SeqCst);

        let torrent = fresh.or_else(|| {
            eprintln!("⚠️ Properties: fresh details unavailable, using cached data");
            crate::ui::torrent_list::types::get_cached_torrent_info(torrent_id)
        });
        if let Some(torrent) = torrent {
            show_torrent_properties(&window, &torrent, &url);
        }
    });
}

pub fn show_torrent_properties(
    window: &libadwaita::ApplicationWindow,
    torrent: &TorrentInfo,
    transmission_url: &str
) {
    // Ako je Properties već otvoren, ne otvaraj još jedan (npr. višestruki Enter)
    if crate::ui::torrent_list::types::is_properties_open() {
        return;
    }
    crate::ui::torrent_list::types::set_properties_open(true);

    let dialog = libadwaita::PreferencesDialog::builder()
        .title(&format!("Properties - {}", truncate_name(&torrent.name, 40)))
        .content_width(650)
        .content_height(870)
        .build();

    // Kreiraj sve tabove odmah iz podataka koje već imamo
    let (info_page, info_widgets) = create_information_page_with_refs(torrent);
    let (peers_page, peers_widgets) = create_peers_page_with_refs(torrent, transmission_url);
    let (trackers_page, trackers_widgets) = create_trackers_page_with_refs(torrent, transmission_url);
    let (files_page, files_widgets) = create_files_page_with_refs(torrent, transmission_url);
    let (limits_page, _limits_widgets) = create_limits_page_with_refs(torrent, transmission_url);
    let (health_page, health_widgets) = create_health_page(torrent, transmission_url);

    dialog.add(&info_page);
    dialog.add(&peers_page);
    dialog.add(&trackers_page);
    dialog.add(&files_page);
    dialog.add(&limits_page);
    dialog.add(&health_page);

    // Keyboard navigacija
    let pages = vec![
        info_page.clone(),
        peers_page.clone(),
        trackers_page.clone(),
        files_page.clone(),
        limits_page.clone(),
        health_page.clone(),
    ];
    setup_tab_keyboard_navigation(window, dialog.downgrade(), pages);

    // Tab change instant refresh
    setup_tab_change_instant_refresh(
        &dialog,
        torrent.id,
        transmission_url.to_string(),
        info_widgets.clone(),
        peers_widgets.clone(),
        trackers_widgets.clone(),
        files_widgets.clone(),
        health_widgets.clone(),
    );

    // Resetuj flag kada se dijalog zatvori — dozvoli ponovno otvaranje
    dialog.connect_closed(|_| {
        crate::ui::torrent_list::types::set_properties_open(false);
    });

    // Meri samo vidljivi tab (vidi measure_only_visible_page) — mora pre present()
    if let Some(content) = AdwDialogExt::child(&dialog) {
        if !measure_only_visible_page(&content) {
            eprintln!("⚠️ Properties: AdwViewStack not found, all tabs will be measured");
        }
    }

    // Prikaži odmah — nema čekanja
    dialog.present(Some(window));

    // Podaci su sveži (open_torrent_properties ih je upravo preuzeo) — samo periodični
    // refresh. Ranije su pri otvaranju išla još DVA fetch-a svih detalja, a drugi je
    // ponovo pravio listu peer-ova usred animacije otvaranja.
    start_simple_refresh(
        dialog.downgrade(),
        torrent.id,
        transmission_url.to_string(),
        info_widgets,
        peers_widgets,
        trackers_widgets,
        files_widgets,
        health_widgets,
    );
}

/// AdwPreferencesDialog drži tabove u homogenom AdwViewStack-u, pa svako merenje
/// (present, frejmovi animacije otvaranja, refresh koji promeni sadržaj) meri SVE tabove,
/// i one koji se ne vide. Izmereno za torrent sa 50 peer-ova i 22 trackera:
/// present() ~63 ms → ~10 ms. Dijalog ima fiksnu veličinu (content_width/height), pa
/// izgled ostaje isti. ViewStack je unutrašnji deo dijaloga — traži se kroz stablo.
fn measure_only_visible_page(widget: &gtk::Widget) -> bool {
    if let Some(stack) = widget.downcast_ref::<libadwaita::ViewStack>() {
        stack.set_hhomogeneous(false);
        stack.set_vhomogeneous(false);
        return true;
    }
    let mut child = widget.first_child();
    while let Some(c) = child {
        if measure_only_visible_page(&c) {
            return true;
        }
        child = c.next_sibling();
    }
    false
}

fn setup_tab_change_instant_refresh(
    dialog: &libadwaita::PreferencesDialog,
    torrent_id: i32,
    transmission_url: String,
    info_widgets: super::widgets::InfoWidgets,
    peers_widgets: super::widgets::PeersWidgets,
    trackers_widgets: super::widgets::TrackersWidgets,
    files_widgets: super::widgets::FilesWidgets,
    health_widgets: super::widgets::HealthWidgets,
) {
    dialog.connect_notify_local(Some("visible-page"), move |_, _| {
        super::refresh::trigger_instant_refresh(
            torrent_id,
            transmission_url.clone(),
            info_widgets.clone(),
            peers_widgets.clone(),
            trackers_widgets.clone(),
            files_widgets.clone(),
            health_widgets.clone(),
        );
    });
}

fn setup_tab_keyboard_navigation(
    window: &libadwaita::ApplicationWindow,
    dialog_weak: gtk::glib::WeakRef<libadwaita::PreferencesDialog>,
    pages: Vec<libadwaita::PreferencesPage>,
) {
    use std::cell::Cell;
    use std::rc::Rc;

    let current_idx = Rc::new(Cell::new(0usize));
    let n = pages.len();

    let key_ctrl = gtk::EventControllerKey::new();
    key_ctrl.set_propagation_phase(gtk::PropagationPhase::Capture);

    // Ukloni controller sa window-a kada se dijalog zatvori
    let key_ctrl_weak = key_ctrl.downgrade();
    let window_weak = window.downgrade();
    if let Some(dialog) = dialog_weak.upgrade() {
        dialog.connect_closed(move |_| {
            if let (Some(window), Some(key_ctrl)) = (window_weak.upgrade(), key_ctrl_weak.upgrade()) {
                window.remove_controller(&key_ctrl);
            }
        });
    }

    key_ctrl.connect_key_pressed(move |_, keyval, _, modifiers| {
        let Some(dialog) = dialog_weak.upgrade() else {
            return gtk::glib::Propagation::Proceed;
        };

        // ESC — zatvori dijalog
        if keyval == gtk::gdk::Key::Escape {
            dialog.close();
            return gtk::glib::Propagation::Stop;
        }

        let ctrl = modifiers.contains(gtk::gdk::ModifierType::CONTROL_MASK);
        if !ctrl {
            return gtk::glib::Propagation::Proceed;
        }

        let delta: i32 = match keyval {
            gtk::gdk::Key::Page_Down | gtk::gdk::Key::KP_Page_Down => 1,
            gtk::gdk::Key::Page_Up   | gtk::gdk::Key::KP_Page_Up   => -1,
            _ => return gtk::glib::Propagation::Proceed,
        };

        let idx = current_idx.get();
        let new_idx = (idx as i32 + delta).rem_euclid(n as i32) as usize;
        current_idx.set(new_idx);
        dialog.set_visible_page(&pages[new_idx]);

        gtk::glib::Propagation::Stop
    });

    window.add_controller(key_ctrl);
}
