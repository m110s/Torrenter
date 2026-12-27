// sidebar.rs — zaglavlje bočne trake i izgled Classic (izgled Tabs: sidebar_tabs.rs,
// prebacivanje: sidebar_layout.rs)

use gtk::prelude::*;
use libadwaita::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

use super::dialogs::add_torrent::show_add_dialog;
use super::inline_row_list;
use super::sidebar_tabs::{create_tabs_content, TabsWidgets};
use super::sidebar_layout::SidebarLayout;
use crate::config::AppConfig;

pub fn show_shortcuts_window(window: &libadwaita::ApplicationWindow) {
    let dialog = libadwaita::ShortcutsDialog::new();

    // Mora da prati set_accels_for_action u window.rs (setup_actions)
    let general_section = libadwaita::ShortcutsSection::new(Some("General"));
    general_section.add(libadwaita::ShortcutsItem::new("Add Torrent File", "<ctrl>o"));
    general_section.add(libadwaita::ShortcutsItem::new("Add Magnet Link", "<ctrl>u"));
    general_section.add(libadwaita::ShortcutsItem::new("Preferences", "<ctrl>comma"));
    general_section.add(libadwaita::ShortcutsItem::new("Keyboard Shortcuts", "<ctrl>question"));
    general_section.add(libadwaita::ShortcutsItem::new("Main Menu", "F10"));
    general_section.add(libadwaita::ShortcutsItem::new("Quit", "<ctrl>q"));
    dialog.add(general_section);

    // Torrent List sekcija
    let list_section = libadwaita::ShortcutsSection::new(Some("Torrent List"));
    list_section.add(libadwaita::ShortcutsItem::new("Navigate Up", "Up"));
    list_section.add(libadwaita::ShortcutsItem::new("Navigate Down", "Down"));
    list_section.add(libadwaita::ShortcutsItem::new("Open Properties", "Return"));
    list_section.add(libadwaita::ShortcutsItem::new("Toggle Piece Map", "<ctrl>m"));
    list_section.add(libadwaita::ShortcutsItem::new("Remove Torrent", "Delete"));
    list_section.add(libadwaita::ShortcutsItem::new("Remove Torrent and Data", "<shift>Delete"));
    dialog.add(list_section);

    // Properties Dialog sekcija
    let props_section = libadwaita::ShortcutsSection::new(Some("Properties"));
    props_section.add(libadwaita::ShortcutsItem::new("Next Tab", "<ctrl>Page_Down"));
    props_section.add(libadwaita::ShortcutsItem::new("Previous Tab", "<ctrl>Page_Up"));
    props_section.add(libadwaita::ShortcutsItem::new("Close Dialog", "Escape"));
    dialog.add(props_section);

    dialog.present(Some(window));
}

/// Glavni (hamburger) meni — isti u normalnom i collapsed header-u.
/// Standardni `gio::Menu`: prečice (set_accels_for_action u window.rs) se same prikazuju desno.
pub fn create_main_menu_button() -> gtk::MenuButton {
    let menu = gtk::gio::Menu::new();

    let add = gtk::gio::Menu::new();
    add.append(Some("Add Torrent _File…"), Some("app.add-file"));
    add.append(Some("Add _Magnet Link…"), Some("app.add-magnet"));
    menu.append_section(None, &add);

    let connection = gtk::gio::Menu::new();
    connection.append(Some("_Reconnect"), Some("app.reconnect"));
    menu.append_section(None, &connection);

    let app_section = gtk::gio::Menu::new();
    app_section.append(Some("_Preferences"), Some("app.settings"));
    app_section.append(Some("_Keyboard Shortcuts"), Some("app.shortcuts"));
    app_section.append(Some("_About Torrenter"), Some("app.about"));
    menu.append_section(None, &app_section);

    let quit = gtk::gio::Menu::new();
    quit.append(Some("_Quit"), Some("app.quit"));
    menu.append_section(None, &quit);

    let menu_button = gtk::MenuButton::builder()
        .icon_name("open-menu-symbolic")
        .tooltip_text("Main menu")
        .menu_model(&menu)
        .primary(true) // F10 otvara meni
        .build();

    // Sakrij tooltip dok je meni otvoren
    if let Some(popover) = menu_button.popover() {
        let menu_button_weak = menu_button.downgrade();
        popover.connect_visible_notify(move |popover| {
            if let Some(btn) = menu_button_weak.upgrade() {
                btn.set_has_tooltip(!popover.is_visible());
            }
        });
    }

    menu_button
}

/// Struktura koja drži reference na sve widgete u sidebar-u za ažuriranje
#[derive(Clone)]
pub struct SidebarWidgets {
    // Session Speed
    pub session_download_speed: libadwaita::ActionRow,
    pub session_upload_speed: libadwaita::ActionRow,
    /// Zajednički za oba izgleda
    pub speed_chart: SpeedChart,

    /// Izgled Tabs (vidi sidebar_layout.rs); sva ostala polja su Classic
    pub tabs: TabsWidgets,

    // Session Totals
    pub session_downloaded: libadwaita::ActionRow,
    pub session_uploaded: libadwaita::ActionRow,
    pub session_active: libadwaita::ActionRow,
    pub session_ratio: libadwaita::ActionRow,

    // Torrent Info
    pub torrent_file: libadwaita::ActionRow,
    pub torrent_size: libadwaita::ActionRow,
    pub torrent_progress: libadwaita::ActionRow,

    // Torrent Transfer
    pub torrent_download_speed: libadwaita::ActionRow,
    pub torrent_upload_speed: libadwaita::ActionRow,
    pub torrent_session_dl: libadwaita::ActionRow,
    pub torrent_session_ul: libadwaita::ActionRow,
    pub torrent_total_dl: libadwaita::ActionRow,
    pub torrent_total_ul: libadwaita::ActionRow,
    pub torrent_ratio: libadwaita::ActionRow,
    pub torrent_time: libadwaita::ActionRow,

    // Torrent Speed Limits
    pub torrent_speed_dl: libadwaita::ActionRow,
    pub torrent_speed_ul: libadwaita::ActionRow,

    // Torrent Timeline
    pub torrent_added: libadwaita::ActionRow,
    pub torrent_started: libadwaita::ActionRow,
    pub torrent_eta: libadwaita::ActionRow,
    pub torrent_active: libadwaita::ActionRow,
}

/// Bočna traka: zaglavlje i ispod njega GtkStack sa oba izgleda (Classic, Tabs).
/// Vraća (NavigationPage, GtkStack, SidebarWidgets)
pub fn create_sidebar(
    window: &libadwaita::ApplicationWindow,
    config: Rc<RefCell<AppConfig>>,
    piece_map_sv: libadwaita::OverlaySplitView,
) -> (libadwaita::NavigationPage, gtk::Stack, SidebarWidgets) {
    // Sidebar ToolbarView
    let toolbar_view = libadwaita::ToolbarView::new();

    // Sidebar Header Bar
    let header_bar = create_sidebar_header(window, config, piece_map_sv);
    toolbar_view.add_top_bar(&header_bar);

    // Classic (skroluje cela strana)
    let scrolled = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vscrollbar_policy(gtk::PolicyType::Automatic)
        .vexpand(true)
        .build();

    let speed_chart = SpeedChart::new();
    let (tabs, tabs_widgets) = create_tabs_content(&speed_chart);
    let (content, widgets) = create_classic_content(speed_chart, tabs_widgets);
    scrolled.set_child(Some(&content));

    let stack = gtk::Stack::builder()
        .transition_type(gtk::StackTransitionType::Crossfade)
        // Širinu određuje samo prikazan izgled (Tabs je širi)
        .hhomogeneous(false)
        .vhomogeneous(false)
        .build();
    stack.add_named(&scrolled, Some(SidebarLayout::Classic.key()));
    stack.add_named(&tabs, Some(SidebarLayout::Tabs.key()));
    toolbar_view.set_content(Some(&stack));

    // Wrap in NavigationPage
    let nav_page = libadwaita::NavigationPage::builder()
        .title("Torrenter")
        .child(&toolbar_view)
        .build();

    (nav_page, stack, widgets)
}

/// Creates the sidebar header bar with Add button, title, and menu
fn create_sidebar_header(
    window: &libadwaita::ApplicationWindow,
    config: Rc<RefCell<AppConfig>>,
    piece_map_sv: libadwaita::OverlaySplitView,
) -> libadwaita::HeaderBar {
    let header_bar = libadwaita::HeaderBar::new();

    // Add button (left)
    let add_button = gtk::Button::builder()
        .icon_name("list-add-symbolic")
        .tooltip_text("Add torrent")
        .build();

    add_button.connect_clicked({
        let window = window.clone();
        let config = config.clone();
        let add_button = add_button.clone();
        move |_| {
            add_button.set_has_tooltip(false);
            let dialog = show_add_dialog(&window, config.clone());
            dialog.connect_closed({
                let add_button = add_button.clone();
                move |_| {
                    add_button.set_has_tooltip(true);
                }
            });
        }
    });

    header_bar.pack_start(&add_button);

    // Piece map toggle button (lijevo, pored Add)
    let piece_map_btn = gtk::ToggleButton::builder()
        .icon_name("view-grid-symbolic")
        .tooltip_text("Show piece map")
        .build();

    piece_map_sv.bind_property("show-sidebar", &piece_map_btn, "active")
        .flags(gtk::glib::BindingFlags::BIDIRECTIONAL | gtk::glib::BindingFlags::SYNC_CREATE)
        .build();

    piece_map_sv.connect_notify_local(Some("show-sidebar"), {
        let piece_map_btn = piece_map_btn.clone();
        move |sv, _| {
            piece_map_btn.set_has_tooltip(!sv.shows_sidebar());
        }
    });

    header_bar.pack_start(&piece_map_btn);

    // Hamburger menu button (right)
    let menu_button = create_main_menu_button();
    header_bar.pack_end(&menu_button);

    header_bar
}

/// Izgled Classic: Session Speed, Session Totals i podaci izabranog torrenta
fn create_classic_content(speed_chart: SpeedChart, tabs: TabsWidgets) -> (gtk::Box, SidebarWidgets) {
    let content_box = gtk::Box::new(gtk::Orientation::Vertical, 8);
    content_box.set_margin_start(12);
    content_box.set_margin_end(12);
    content_box.set_margin_top(24); // Poravnaj sa "Downloading" u main area
    content_box.set_margin_bottom(8);

    // 1. Session Speed Section
    let (speed_section, session_download_speed, session_upload_speed) =
        create_session_speed_section(&speed_chart);
    content_box.append(&speed_section);

    // 2. Session Statistics Section
    let (stats_section, session_downloaded, session_uploaded, session_active, session_ratio) =
        create_session_statistics_section();
    content_box.append(&stats_section);

    // 3. Torrent Statistics Section
    let (torrent_section, torrent_file, torrent_size, torrent_progress) =
        create_torrent_statistics_section();
    content_box.append(&torrent_section);

    // 4. Transfer Statistics Section (za selektovani torrent)
    let (
        transfer_section,
        torrent_download_speed,
        torrent_upload_speed,
        torrent_session_dl,
        torrent_session_ul,
        torrent_total_dl,
        torrent_total_ul,
        torrent_ratio,
        torrent_time,
    ) = create_transfer_statistics_section();
    content_box.append(&transfer_section);

    // 5. Torrent Speed Limits Section
    let (speed_limits_section, torrent_speed_dl, torrent_speed_ul) =
        create_torrent_speed_limits_section();
    content_box.append(&speed_limits_section);

    // 6. Timeline Section (za selektovani torrent)
    let (timeline_section, torrent_added, torrent_started, torrent_eta, torrent_active) =
        create_timeline_section();
    content_box.append(&timeline_section);

    let widgets = SidebarWidgets {
        session_download_speed,
        session_upload_speed,
        speed_chart,
        tabs,
        session_downloaded,
        session_uploaded,
        session_active,
        session_ratio,
        torrent_file,
        torrent_size,
        torrent_progress,
        torrent_download_speed,
        torrent_upload_speed,
        torrent_session_dl,
        torrent_session_ul,
        torrent_total_dl,
        torrent_total_ul,
        torrent_ratio,
        torrent_time,
        torrent_speed_dl,
        torrent_speed_ul,
        torrent_added,
        torrent_started,
        torrent_eta,
        torrent_active,
    };

    (content_box, widgets)
}

/// Kartica Session Speed (oba izgleda): Download i Upload u jednom redu, ispod njih grafikoni
pub fn create_session_speed_section(
    speed_chart: &SpeedChart,
) -> (libadwaita::PreferencesGroup, libadwaita::ActionRow, libadwaita::ActionRow) {
    let speed_group = libadwaita::PreferencesGroup::new();
    speed_group.set_title("Session Speed");

    // Container za dva ActionRow-a u jednom redu
    let speeds_container = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    speeds_container.set_homogeneous(true);
    speeds_container.set_margin_start(0);
    speeds_container.set_margin_end(0);

    // Download Speed
    let download_speed_row = libadwaita::ActionRow::builder()
        .title("Download")
        .subtitle("↓ 0 B/s")
        .build();
    let dl_icon = gtk::Image::from_icon_name("go-down-symbolic");
    dl_icon.set_pixel_size(20);
    dl_icon.add_css_class("status-icon");
    download_speed_row.add_prefix(&dl_icon);

    // Upload Speed
    let upload_speed_row = libadwaita::ActionRow::builder()
        .title("Upload")
        .subtitle("↑ 0 B/s")
        .build();
    let ul_icon = gtk::Image::from_icon_name("go-up-symbolic");
    ul_icon.set_pixel_size(20);
    ul_icon.add_css_class("status-icon");
    upload_speed_row.add_prefix(&ul_icon);

    speeds_container.append(&inline_row_list(&download_speed_row));
    speeds_container.append(&inline_row_list(&upload_speed_row));

    // Grafikon za poslednji minut, ispod svake kolone
    let (down_chart, up_chart) = speed_chart.create_areas();
    let charts = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    charts.set_homogeneous(true);
    charts.append(&down_chart);
    charts.append(&up_chart);

    let column = gtk::Box::new(gtk::Orientation::Vertical, 0);
    column.append(&speeds_container);
    column.append(&charts);

    // Wrap u ActionRow
    let speeds_main_row = libadwaita::ActionRow::new();
    speeds_main_row.set_child(Some(&column));
    speed_group.add(&speeds_main_row);

    (speed_group, download_speed_row, upload_speed_row)
}

/// Stubići brzine cele sesije za poslednji minut (ideja iz Argus-a), ispod
/// Download i Upload u kartici Session Speed. Skala = najveća brzina u tom minutu.
/// Jedna istorija, a grafikoni postoje u oba izgleda bočne trake.
#[derive(Clone, Default)]
pub struct SpeedChart {
    /// (grafikon, da li je Upload)
    areas: Rc<RefCell<Vec<(gtk::DrawingArea, bool)>>>,
    history: Rc<RefCell<torrenter_core::live::SpeedHistory>>,
}

impl SpeedChart {
    fn new() -> Self {
        Self::default()
    }

    /// Par grafikona (Download, Upload) nad istom istorijom
    fn create_areas(&self) -> (gtk::DrawingArea, gtk::DrawingArea) {
        let make = |upload: bool| {
            let area = gtk::DrawingArea::new();
            area.set_content_height(28);
            area.set_hexpand(true);
            area.set_margin_start(12);
            area.set_margin_end(12);
            area.set_margin_bottom(10);
            // `.accent` → color() vraća akcentnu boju (svetla i tamna tema)
            area.add_css_class("accent");
            let history = self.history.clone();
            area.set_draw_func(move |area, cr, width, height| {
                let series = history.borrow().series(upload);
                let peak = series.iter().copied().max().unwrap_or(0);
                draw_speed_bars(area, cr, width as f64, height as f64, &series, peak);
            });
            self.areas.borrow_mut().push((area.clone(), upload));
            area
        };
        (make(false), make(true))
    }

    /// Novi uzorak posle svakog osvežavanja liste
    pub fn push(&self, down: i64, up: i64) {
        self.history.borrow_mut().push(down, up);
        for (area, upload) in self.areas.borrow().iter() {
            let peak = self.history.borrow().series(*upload).into_iter().max().unwrap_or(0);
            area.set_tooltip_text(Some(&format!(
                "Last minute · peak {} {}",
                if *upload { "↑" } else { "↓" },
                crate::utils::formatting::format_speed(peak)
            )));
            area.queue_draw();
        }
    }
}

/// `peak` = brzina koja odgovara punoj visini
pub fn draw_speed_bars(
    area: &gtk::DrawingArea,
    cr: &gtk::cairo::Context,
    width: f64,
    height: f64,
    series: &[i64],
    peak: i64,
) {
    use torrenter_core::live::SPEED_SAMPLES;
    let color = area.color();
    let (r, g, b) = (color.red() as f64, color.green() as f64, color.blue() as f64);
    // Osnovna linija
    cr.set_source_rgba(r, g, b, 0.18);
    cr.rectangle(0.0, height - 1.0, width, 1.0);
    let _ = cr.fill();

    if peak <= 0 {
        return;
    }
    let gap = 2.0;
    let step = (width + gap) / SPEED_SAMPLES as f64;
    let bar_w = (step - gap).max(1.0);
    let pad = SPEED_SAMPLES.saturating_sub(series.len());
    cr.set_source_rgba(r, g, b, 0.85);
    for (i, &v) in series.iter().enumerate() {
        if v <= 0 {
            continue;
        }
        // Najmanje 2px, da se i spor prenos vidi
        let h = ((height - 1.0) * (v as f64 / peak as f64).min(1.0)).max(2.0);
        cr.rectangle((pad + i) as f64 * step, height - 1.0 - h, bar_w, h);
    }
    let _ = cr.fill();
}

/// Creates Session Statistics section with 4 fields in 2x2 grid
fn create_session_statistics_section() -> (
    gtk::Widget,
    libadwaita::ActionRow,
    libadwaita::ActionRow,
    libadwaita::ActionRow,
    libadwaita::ActionRow,
) {
    let stats_group = libadwaita::PreferencesGroup::new();
    stats_group.set_title("Session Totals");

    // Red 1: Downloaded | Uploaded
    let transfer_container = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    transfer_container.set_homogeneous(true);
    transfer_container.set_margin_start(0);
    transfer_container.set_margin_end(0);

    let downloaded_row = libadwaita::ActionRow::builder()
        .title("Downloaded")
        .subtitle("0 B")
        .build();
    let dl_icon = gtk::Image::from_icon_name("go-down-symbolic");
    dl_icon.set_pixel_size(20);
    dl_icon.add_css_class("status-icon");
    downloaded_row.add_prefix(&dl_icon);

    let uploaded_row = libadwaita::ActionRow::builder()
        .title("Uploaded")
        .subtitle("0 B")
        .build();
    let ul_icon = gtk::Image::from_icon_name("go-up-symbolic");
    ul_icon.set_pixel_size(20);
    ul_icon.add_css_class("status-icon");
    uploaded_row.add_prefix(&ul_icon);

    transfer_container.append(&inline_row_list(&downloaded_row));
    transfer_container.append(&inline_row_list(&uploaded_row));

    let transfer_main_row = libadwaita::ActionRow::new();
    transfer_main_row.set_child(Some(&transfer_container));
    stats_group.add(&transfer_main_row);

    // Red 2: Active Torrents | Ratio
    let activity_container = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    activity_container.set_homogeneous(true);
    activity_container.set_margin_start(0);
    activity_container.set_margin_end(0);

    let active_row = libadwaita::ActionRow::builder()
        .title("Active")
        .subtitle("0 torrents")
        .build();
    let active_icon = gtk::Image::from_icon_name("folder-symbolic");
    active_icon.set_pixel_size(20);
    active_icon.add_css_class("status-icon");
    active_row.add_prefix(&active_icon);

    let ratio_row = libadwaita::ActionRow::builder()
        .title("Ratio")
        .subtitle("0.00")
        .build();
    let ratio_icon = gtk::Image::from_icon_name("view-dual-symbolic");
    ratio_icon.set_pixel_size(20);
    ratio_icon.add_css_class("status-icon");
    ratio_row.add_prefix(&ratio_icon);

    activity_container.append(&inline_row_list(&active_row));
    activity_container.append(&inline_row_list(&ratio_row));

    let activity_main_row = libadwaita::ActionRow::new();
    activity_main_row.set_child(Some(&activity_container));
    stats_group.add(&activity_main_row);

    (
        stats_group.upcast(),
        downloaded_row,
        uploaded_row,
        active_row,
        ratio_row,
    )
}

/// Creates Torrent Statistics section with selected torrent info
fn create_torrent_statistics_section() -> (
    gtk::Widget,
    libadwaita::ActionRow,
    libadwaita::ActionRow,
    libadwaita::ActionRow,
) {
    let container = gtk::Box::new(gtk::Orientation::Vertical, 8);
    container.set_margin_top(8);

    // Horizontalna linija separator
    let separator = gtk::Separator::new(gtk::Orientation::Horizontal);
    separator.set_margin_top(8);
    separator.set_margin_bottom(12);
    separator.set_opacity(0.7);
    container.append(&separator);

    // 1. Torrent Name - zasebna grupa sa naslovom sekcije
    let file_group = libadwaita::PreferencesGroup::new();
    file_group.set_title("Selected Torrent");

    let file_info_row = libadwaita::ActionRow::builder()
        .title("No torrent selected")
        .title_lines(1) // Automatsko skraćivanje u 1 red
        .build();
    file_info_row.set_tooltip_text(Some("No torrent selected"));

    let file_icon = gtk::Image::from_icon_name("text-x-generic-symbolic");
    file_icon.set_pixel_size(20);
    file_icon.add_css_class("status-icon");
    file_info_row.add_prefix(&file_icon);
    file_group.add(&file_info_row);

    container.append(&file_group);

    // 2. Torrent Info - Size | Progress
    let size_progress_group = libadwaita::PreferencesGroup::new();
    size_progress_group.set_title("Torrent Info");

    let size_progress_container = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    size_progress_container.set_homogeneous(true);
    size_progress_container.set_margin_start(0);
    size_progress_container.set_margin_end(0);

    let size_row = libadwaita::ActionRow::builder()
        .title("Size")
        .subtitle("0 B")
        .build();
    let size_icon = gtk::Image::from_icon_name("drive-harddisk-symbolic");
    size_icon.set_pixel_size(20);
    size_icon.add_css_class("status-icon");
    size_row.add_prefix(&size_icon);

    let progress_row = libadwaita::ActionRow::builder()
        .title("Progress")
        .subtitle("0%")
        .build();
    let progress_icon = gtk::Image::from_icon_name("view-continuous-symbolic");
    progress_icon.set_pixel_size(20);
    progress_icon.add_css_class("status-icon");
    progress_row.add_prefix(&progress_icon);

    size_progress_container.append(&inline_row_list(&size_row));
    size_progress_container.append(&inline_row_list(&progress_row));

    let size_progress_main_row = libadwaita::ActionRow::new();
    size_progress_main_row.set_child(Some(&size_progress_container));
    size_progress_group.add(&size_progress_main_row);

    container.append(&size_progress_group);

    (container.upcast(), file_info_row, size_row, progress_row)
}

/// Creates Transfer Statistics section for selected torrent
#[allow(clippy::type_complexity)]
fn create_transfer_statistics_section() -> (
    gtk::Widget,
    libadwaita::ActionRow,
    libadwaita::ActionRow,
    libadwaita::ActionRow,
    libadwaita::ActionRow,
    libadwaita::ActionRow,
    libadwaita::ActionRow,
    libadwaita::ActionRow,
    libadwaita::ActionRow,
) {
    let transfer_group = libadwaita::PreferencesGroup::new();
    transfer_group.set_title("Torrent Transfer");

    // Red 1: Download | Upload (trenutna brzina tog torrenta)
    let speed_container = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    speed_container.set_homogeneous(true);
    speed_container.set_margin_start(0);
    speed_container.set_margin_end(0);

    let download_speed_row = libadwaita::ActionRow::builder()
        .title("Download")
        .subtitle("↓ 0 B/s")
        .build();
    let dl_speed_icon = gtk::Image::from_icon_name("go-down-symbolic");
    dl_speed_icon.set_pixel_size(20);
    dl_speed_icon.add_css_class("status-icon");
    download_speed_row.add_prefix(&dl_speed_icon);

    let upload_speed_row = libadwaita::ActionRow::builder()
        .title("Upload")
        .subtitle("↑ 0 B/s")
        .build();
    let ul_speed_icon = gtk::Image::from_icon_name("go-up-symbolic");
    ul_speed_icon.set_pixel_size(20);
    ul_speed_icon.add_css_class("status-icon");
    upload_speed_row.add_prefix(&ul_speed_icon);

    speed_container.append(&inline_row_list(&download_speed_row));
    speed_container.append(&inline_row_list(&upload_speed_row));

    let speed_main_row = libadwaita::ActionRow::new();
    speed_main_row.set_child(Some(&speed_container));
    transfer_group.add(&speed_main_row);

    // Red 2: Session DL | Session UL (preuzeto/poslato u tekućoj sesiji za taj torrent)
    let session_container = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    session_container.set_homogeneous(true);
    session_container.set_margin_start(0);
    session_container.set_margin_end(0);

    let session_dl_row = libadwaita::ActionRow::builder()
        .title("Session DL")
        .subtitle("0 B")
        .build();
    let session_dl_icon = gtk::Image::from_icon_name("go-down-symbolic");
    session_dl_icon.set_pixel_size(20);
    session_dl_icon.add_css_class("status-icon");
    session_dl_row.add_prefix(&session_dl_icon);

    let session_ul_row = libadwaita::ActionRow::builder()
        .title("Session UL")
        .subtitle("0 B")
        .build();
    let session_ul_icon = gtk::Image::from_icon_name("go-up-symbolic");
    session_ul_icon.set_pixel_size(20);
    session_ul_icon.add_css_class("status-icon");
    session_ul_row.add_prefix(&session_ul_icon);

    session_container.append(&inline_row_list(&session_dl_row));
    session_container.append(&inline_row_list(&session_ul_row));

    let session_main_row = libadwaita::ActionRow::new();
    session_main_row.set_child(Some(&session_container));
    transfer_group.add(&session_main_row);

    // Red 3: Total DL | Total UL (ukupno preuzeto/poslato za taj torrent all-time)
    let total_container = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    total_container.set_homogeneous(true);
    total_container.set_margin_start(0);
    total_container.set_margin_end(0);

    let total_dl_row = libadwaita::ActionRow::builder()
        .title("Total DL")
        .subtitle("0 B")
        .build();
    let total_dl_icon = gtk::Image::from_icon_name("go-down-symbolic");
    total_dl_icon.set_pixel_size(20);
    total_dl_icon.add_css_class("status-icon");
    total_dl_row.add_prefix(&total_dl_icon);

    let total_ul_row = libadwaita::ActionRow::builder()
        .title("Total UL")
        .subtitle("0 B")
        .build();
    let total_ul_icon = gtk::Image::from_icon_name("go-up-symbolic");
    total_ul_icon.set_pixel_size(20);
    total_ul_icon.add_css_class("status-icon");
    total_ul_row.add_prefix(&total_ul_icon);

    total_container.append(&inline_row_list(&total_dl_row));
    total_container.append(&inline_row_list(&total_ul_row));

    let total_main_row = libadwaita::ActionRow::new();
    total_main_row.set_child(Some(&total_container));
    transfer_group.add(&total_main_row);

    // Red 4: Ratio | Time
    let ratio_time_container = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    ratio_time_container.set_homogeneous(true);
    ratio_time_container.set_margin_start(0);
    ratio_time_container.set_margin_end(0);

    let ratio_row = libadwaita::ActionRow::builder()
        .title("Ratio")
        .subtitle("0.00")
        .build();
    let ratio_icon = gtk::Image::from_icon_name("view-dual-symbolic");
    ratio_icon.set_pixel_size(20);
    ratio_icon.add_css_class("status-icon");
    ratio_row.add_prefix(&ratio_icon);

    let time_row = libadwaita::ActionRow::builder()
        .title("Time")
        .subtitle("0:00:00")
        .build();
    let time_icon = gtk::Image::from_icon_name("preferences-system-time-symbolic");
    time_icon.set_pixel_size(20);
    time_icon.add_css_class("status-icon");
    time_row.add_prefix(&time_icon);

    ratio_time_container.append(&inline_row_list(&ratio_row));
    ratio_time_container.append(&inline_row_list(&time_row));

    let ratio_time_main_row = libadwaita::ActionRow::new();
    ratio_time_main_row.set_child(Some(&ratio_time_container));
    transfer_group.add(&ratio_time_main_row);

    (
        transfer_group.upcast(),
        download_speed_row,
        upload_speed_row,
        session_dl_row,
        session_ul_row,
        total_dl_row,
        total_ul_row,
        ratio_row,
        time_row,
    )
}

/// Creates Torrent Speed Limits section for selected torrent
fn create_torrent_speed_limits_section() -> (
    gtk::Widget,
    libadwaita::ActionRow,
    libadwaita::ActionRow,
) {
    let limits_group = libadwaita::PreferencesGroup::new();
    limits_group.set_title("Torrent Speed Limits");

    let limits_container = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    limits_container.set_homogeneous(true);
    limits_container.set_margin_start(0);
    limits_container.set_margin_end(0);

    let dl_row = libadwaita::ActionRow::builder()
        .title("Download")
        .subtitle("—")
        .build();
    let dl_icon = gtk::Image::from_icon_name("go-down-symbolic");
    dl_icon.set_pixel_size(20);
    dl_icon.add_css_class("status-icon");
    dl_row.add_prefix(&dl_icon);

    let ul_row = libadwaita::ActionRow::builder()
        .title("Upload")
        .subtitle("—")
        .build();
    let ul_icon = gtk::Image::from_icon_name("go-up-symbolic");
    ul_icon.set_pixel_size(20);
    ul_icon.add_css_class("status-icon");
    ul_row.add_prefix(&ul_icon);

    limits_container.append(&inline_row_list(&dl_row));
    limits_container.append(&inline_row_list(&ul_row));

    let limits_main_row = libadwaita::ActionRow::new();
    limits_main_row.set_child(Some(&limits_container));
    limits_group.add(&limits_main_row);

    (limits_group.upcast(), dl_row, ul_row)
}

/// Creates Timeline section for selected torrent (Added, Started, ETA, Active Time)
fn create_timeline_section() -> (
    gtk::Widget,
    libadwaita::ActionRow,
    libadwaita::ActionRow,
    libadwaita::ActionRow,
    libadwaita::ActionRow,
) {
    let timeline_group = libadwaita::PreferencesGroup::new();
    timeline_group.set_title("Torrent Timeline");

    // Red 1: Added | Started
    let added_started_container = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    added_started_container.set_homogeneous(true);
    added_started_container.set_margin_start(0);
    added_started_container.set_margin_end(0);

    let added_row = libadwaita::ActionRow::builder()
        .title("Added")
        .subtitle("—")
        .build();
    let added_icon = gtk::Image::from_icon_name("document-new-symbolic");
    added_icon.set_pixel_size(20);
    added_icon.add_css_class("status-icon");
    added_row.add_prefix(&added_icon);

    let started_row = libadwaita::ActionRow::builder()
        .title("Started")
        .subtitle("—")
        .build();
    let started_icon = gtk::Image::from_icon_name("media-playback-start-symbolic");
    started_icon.set_pixel_size(20);
    started_icon.add_css_class("status-icon");
    started_row.add_prefix(&started_icon);

    added_started_container.append(&inline_row_list(&added_row));
    added_started_container.append(&inline_row_list(&started_row));

    let added_started_main_row = libadwaita::ActionRow::new();
    added_started_main_row.set_child(Some(&added_started_container));
    timeline_group.add(&added_started_main_row);

    // Red 2: ETA | Active Time
    let eta_active_container = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    eta_active_container.set_homogeneous(true);
    eta_active_container.set_margin_start(0);
    eta_active_container.set_margin_end(0);

    let eta_row = libadwaita::ActionRow::builder()
        .title("ETA")
        .subtitle("—")
        .build();
    let eta_icon = gtk::Image::from_icon_name("alarm-symbolic");
    eta_icon.set_pixel_size(20);
    eta_icon.add_css_class("status-icon");
    eta_row.add_prefix(&eta_icon);

    let active_row = libadwaita::ActionRow::builder()
        .title("Active")
        .subtitle("—")
        .build();
    let active_icon = gtk::Image::from_icon_name("applications-system-symbolic");
    active_icon.set_pixel_size(20);
    active_icon.add_css_class("status-icon");
    active_row.add_prefix(&active_icon);

    eta_active_container.append(&inline_row_list(&eta_row));
    eta_active_container.append(&inline_row_list(&active_row));

    let eta_active_main_row = libadwaita::ActionRow::new();
    eta_active_main_row.set_child(Some(&eta_active_container));
    timeline_group.add(&eta_active_main_row);

    (
        timeline_group.upcast(),
        added_row,
        started_row,
        eta_row,
        active_row,
    )
}
