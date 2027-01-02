// sidebar.rs — zaglavlje bočne trake i izgled Classic (izgled Tabs: sidebar_tabs.rs,
// prebacivanje: sidebar_layout.rs)

use gtk::prelude::*;
use libadwaita::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

use torrenter_core::why::{CONNECTED_TIP, SWARM_TIP};

use super::properties_panel::widgets::facts::{pair, tile};
use super::properties_panel::widgets::speed_chart::TorrentSpeedChart;
use super::dialogs::add_torrent::show_add_dialog;
use super::inline_row_list;
use super::sidebar_tabs::{create_tabs_content, TabsWidgets};
use super::totals_card::TotalsCard;
use super::sidebar_layout::SidebarLayout;
use crate::config::AppConfig;

pub fn show_shortcuts_window(window: &libadwaita::ApplicationWindow) {
    let dialog = libadwaita::ShortcutsDialog::new();

    // Mora da prati set_accels_for_action u window.rs (setup_actions)
    let general_section = libadwaita::ShortcutsSection::new(Some("General"));
    general_section.add(libadwaita::ShortcutsItem::new("Add Torrent File", "<ctrl>o"));
    general_section.add(libadwaita::ShortcutsItem::new("Add Magnet Link", "<ctrl>u"));
    general_section.add(libadwaita::ShortcutsItem::new("Open or Close the Torrent Site", "<ctrl>b"));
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
    list_section.add(libadwaita::ShortcutsItem::new("Stop / Start", "space"));
    list_section.add(libadwaita::ShortcutsItem::new("Download Later", "<shift>space"));
    list_section.add(libadwaita::ShortcutsItem::new("Torrent Menu", "<shift>F10 Menu"));
    list_section.add(libadwaita::ShortcutsItem::new("Toggle Piece Map", "<ctrl>m"));
    list_section.add(libadwaita::ShortcutsItem::new("Remove Torrent", "Delete"));
    list_section.add(libadwaita::ShortcutsItem::new("Remove Torrent and Data", "<shift>Delete"));
    dialog.add(list_section);

    // Panel sa sajtom (ui/site_panel)
    let site_section = libadwaita::ShortcutsSection::new(Some("Torrent Sites"));
    site_section.add(libadwaita::ShortcutsItem::new("New Tab", "<ctrl>t"));
    site_section.add(libadwaita::ShortcutsItem::new("Close Tab", "<ctrl>w"));
    site_section.add(libadwaita::ShortcutsItem::new("Next Tab", "<ctrl>Tab"));
    site_section.add(libadwaita::ShortcutsItem::new("Open a Link in a New Tab", "<ctrl>Pointer_Button1"));
    dialog.add(site_section);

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
    connection.append(Some("_Verify All…"), Some("app.verify-all"));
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

    // Totals
    pub totals: TotalsCard,

    pub selected: SelectedWidgets,
}

/// Classic: podaci izabranog torrenta
#[derive(Clone)]
pub struct SelectedWidgets {
    pub file: super::why_row::WhyRow,
    pub chart: TorrentSpeedChart,
    pub progress: libadwaita::ActionRow,
    pub eta: libadwaita::ActionRow,
    pub connected: libadwaita::ActionRow,
    pub swarm: libadwaita::ActionRow,
    pub session_dl: libadwaita::ActionRow,
    pub session_ul: libadwaita::ActionRow,
    pub total_dl: libadwaita::ActionRow,
    pub total_ul: libadwaita::ActionRow,
    pub ratio: libadwaita::ActionRow,
    pub priority: libadwaita::ActionRow,
    pub limit_dl: libadwaita::ActionRow,
    pub limit_ul: libadwaita::ActionRow,
    pub added: libadwaita::ActionRow,
    pub started: libadwaita::ActionRow,
    pub last_active: libadwaita::ActionRow,
    pub active_time: libadwaita::ActionRow,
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

/// Izgled Classic: Session Speed, Session / Total i podaci izabranog torrenta
fn create_classic_content(speed_chart: SpeedChart, tabs: TabsWidgets) -> (gtk::Box, SidebarWidgets) {
    let content_box = gtk::Box::new(gtk::Orientation::Vertical, 8);
    content_box.set_margin_start(12);
    content_box.set_margin_end(12);
    // Naslov (red od 34 px) u ravni sa gornjom ivicom pločica iznad liste
    content_box.set_margin_top(4);
    content_box.set_margin_bottom(8);

    // 1. Session Speed Section
    let (speed_section, session_download_speed, session_upload_speed) =
        create_session_speed_section(&speed_chart);
    content_box.append(&speed_section);

    // 2. Session i Total
    let totals = TotalsCard::new();
    let totals_group = libadwaita::PreferencesGroup::builder().title("Totals").build();
    totals_group.add(&totals.root);
    content_box.append(&totals_group);

    // 3. Izabrani torrent
    let (selected_section, selected) = create_selected_torrent_section();
    content_box.append(&selected_section);

    let widgets = SidebarWidgets {
        session_download_speed,
        session_upload_speed,
        speed_chart,
        tabs,
        totals,
        selected,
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

    super::tiles::register_replaced(&speed_group);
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
    pub fn create_areas(&self) -> (gtk::DrawingArea, gtk::DrawingArea) {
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

/// Izabrani torrent: ime, brzina i sve što bi se inače tražilo po Properties tabovima
fn create_selected_torrent_section() -> (gtk::Box, SelectedWidgets) {
    let container = gtk::Box::new(gtk::Orientation::Vertical, 8);
    let separator = gtk::Separator::new(gtk::Orientation::Horizontal);
    separator.set_margin_top(8);
    separator.set_margin_bottom(4);
    separator.set_opacity(0.7);
    container.append(&separator);

    let add_group = |title: &str, rows: &[&gtk::Widget]| {
        let group = libadwaita::PreferencesGroup::builder().title(title).build();
        rows.iter().for_each(|row| group.add(*row));
        container.append(&group);
    };

    let file = super::why_row::WhyRow::new("text-x-generic-symbolic", true);
    file.clear();
    add_group("Selected Torrent", &[file.row.upcast_ref()]);

    let chart = TorrentSpeedChart::fixed();
    add_group("Torrent Speed", &[chart.root.upcast_ref()]);

    let progress = tile("Progress", "view-continuous-symbolic");
    let eta = tile("ETA", "alarm-symbolic");
    let connected = tile("Connected", "network-workgroup-symbolic");
    connected.set_tooltip_text(Some(CONNECTED_TIP));
    let swarm = tile("Swarm", "system-users-symbolic");
    swarm.set_tooltip_text(Some(SWARM_TIP));
    add_group("Torrent Info", &[pair(&progress, &eta).upcast_ref(), pair(&connected, &swarm).upcast_ref()]);

    let session_dl = tile("Session DL", "go-down-symbolic");
    let session_ul = tile("Session UL", "go-up-symbolic");
    let total_dl = tile("Total DL", "go-down-symbolic");
    let total_ul = tile("Total UL", "go-up-symbolic");
    let ratio = tile("Ratio", "view-dual-symbolic");
    let priority = tile("Priority", "torrenter-priority-symbolic");
    let limit_dl = tile("Limit DL", "go-down-symbolic");
    let limit_ul = tile("Limit UL", "go-up-symbolic");
    add_group(
        "Torrent Transfer",
        &[
            pair(&session_dl, &session_ul).upcast_ref(),
            pair(&total_dl, &total_ul).upcast_ref(),
            pair(&ratio, &priority).upcast_ref(),
            pair(&limit_dl, &limit_ul).upcast_ref(),
        ],
    );

    let added = tile("Added", "document-new-symbolic");
    let started = tile("Started", "media-playback-start-symbolic");
    let last_active = tile("Last Active", "document-open-recent-symbolic");
    last_active.set_tooltip_text(Some("When data was last downloaded or uploaded"));
    let active_time = tile("Active Time", "applications-system-symbolic");
    add_group("Torrent Timeline", &[pair(&added, &started).upcast_ref(), pair(&last_active, &active_time).upcast_ref()]);

    let widgets = SelectedWidgets {
        file,
        chart,
        progress,
        eta,
        connected,
        swarm,
        session_dl,
        session_ul,
        total_dl,
        total_ul,
        ratio,
        priority,
        limit_dl,
        limit_ul,
        added,
        started,
        last_active,
        active_time,
    };
    (container, widgets)
}
