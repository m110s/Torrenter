//! Dva izgleda bočne trake, menjaju se uživo u Preferences ili dugmetom u zaglavlju iznad liste:
//!
//! - **Classic** — pregled sesije i izabranog torrenta; Properties se otvaraju u dijalogu
//!   (`dialogs/torrent_properties`)
//! - **Tabs** — Properties izabranog torrenta stalno u tabovima (`properties_panel`),
//!   dole brzina i statistika sesije
//!
//! Lista, veza sa Transmission-om i svi ostali delovi prozora su isti. Oba izgleda su
//! napravljena pri startu (strane jednog GtkStack-a), pa prebacivanje samo menja stranu,
//! širinu trake i širinu prozora na kojoj se traka sklapa.

use gtk::prelude::*;
use std::cell::{Cell, RefCell};

use super::properties_panel;

pub use torrenter_core::layout::SidebarLayout;

/// Najmanja i najveća širina bočne trake (iste: ne menja se sa sadržajem ni sa prozorom).
/// Classic 372: „210 seed • 14 leech“ staje u pola širine i sa podrazumevanim GNOME fontom
/// (Adwaita Sans 11). Tabs 400: dve kolone u Info tabu; uže od toga se sa tim fontom
/// lome natpisi („Download Speed“, opis kornjače u Limits).
fn sidebar_width(layout: SidebarLayout) -> (f64, f64) {
    match layout {
        SidebarLayout::Classic => (372.0, 372.0),
        SidebarLayout::Tabs => (400.0, 400.0),
    }
}

/// Uslov pod kojim se bočna traka sklapa
pub fn collapse_condition(layout: SidebarLayout) -> libadwaita::BreakpointCondition {
    libadwaita::BreakpointCondition::new_length(
        libadwaita::BreakpointConditionLengthType::MaxWidth,
        layout.collapse_width().into(),
        libadwaita::LengthUnit::Sp,
    )
}

/// Koliko frejmova se čeka da se prozor proširi (posle toga: ne može)
const WINDOW_RESIZE_FRAMES: u32 = 20;

struct Parts {
    /// Strane "classic" i "tabs"
    stack: gtk::Stack,
    split_view: libadwaita::OverlaySplitView,
    breakpoint: libadwaita::Breakpoint,
}

thread_local! {
    static CURRENT: Cell<SidebarLayout> = const { Cell::new(SidebarLayout::Classic) };
    static PARTS: RefCell<Option<Parts>> = const { RefCell::new(None) };
    /// Dugme postoji u oba zaglavlja (običnom i sklopljenom)
    static BUTTONS: RefCell<Vec<gtk::Button>> = const { RefCell::new(Vec::new()) };
    /// Preferences › Layout button in the header bar
    static BUTTON_SHOWN: Cell<bool> = const { Cell::new(true) };
}

/// Trenutni izgled (samo sa GTK main threada)
pub fn current() -> SidebarLayout {
    CURRENT.get()
}

/// Izgled iz config-a — pre pravljenja prozora
pub fn init(config: &torrenter_core::config::AppConfig) {
    CURRENT.set(SidebarLayout::from_config(&config.sidebar_layout));
    BUTTON_SHOWN.set(config.show_layout_button);
}

/// Prikaži ili sakrij dugme u oba zaglavlja
pub fn set_button_shown(shown: bool) {
    BUTTON_SHOWN.set(shown);
    BUTTONS.with(|b| b.borrow().iter().for_each(|button| button.set_visible(shown)));
}

/// Delovi prozora koje prebacivanje menja (window.rs, jednom)
pub fn register(
    stack: &gtk::Stack,
    split_view: &libadwaita::OverlaySplitView,
    breakpoint: &libadwaita::Breakpoint,
) {
    PARTS.with(|p| {
        *p.borrow_mut() = Some(Parts {
            stack: stack.clone(),
            split_view: split_view.clone(),
            breakpoint: breakpoint.clone(),
        })
    });
    apply();
}

/// Dugme u zaglavlju: piše trenutni izgled, klik prebacuje na drugi
pub fn switch_button() -> gtk::Button {
    // Kao oznaka engine-a u MKV Processor-u, samo veći font (mere: .layout-switch); ista
    // širina za oba natpisa (da se dugme ne menja pri kliku)
    let label = gtk::Label::builder().width_chars(9).build();
    let button = gtk::Button::builder()
        .child(&label)
        .focus_on_click(false)
        .visible(BUTTON_SHOWN.get())
        .build();
    button.add_css_class("layout-switch");
    button.connect_clicked(|_| set_layout(current().other()));
    update_button(&button);
    BUTTONS.with(|b| b.borrow_mut().push(button.clone()));
    button
}

fn update_button(button: &gtk::Button) {
    let layout = current();
    if let Some(label) = button.child().and_downcast::<gtk::Label>() {
        label.set_label(layout.title());
    }
    button.set_tooltip_text(Some(&layout.tooltip()));
}

/// Prebaci na ovaj izgled; važi odmah i pamti se
pub fn set_layout(layout: SidebarLayout) {
    if layout == current() {
        return;
    }
    CURRENT.set(layout);
    println!("🔄 Sidebar layout → {}", layout.key());

    if let Some(config) = super::window::app_config() {
        config.borrow_mut().sidebar_layout = layout.key().to_string();
        if let Err(e) = config.borrow().save() {
            eprintln!("❌ Failed to save config: {}", e);
        }
    }

    // Tabovi odmah dobijaju podatke iz poslednjeg osvežavanja, a sveži stižu za njima
    refresh_panel();
    apply();
    super::torrent_list::trigger_immediate_refresh();

    fit_window(layout);
}

/// Preuzak prozor proširi taman toliko da bočna traka stoji pored liste. Maksimizovan ili
/// popločan prozor (i ekran uži od toga) ne može da se širi — traka se tada otvori preko liste.
fn fit_window(layout: SidebarLayout) {
    let Some((split_view, breakpoint)) = PARTS.with(|p| {
        p.borrow().as_ref().map(|p| (p.split_view.clone(), p.breakpoint.clone()))
    }) else {
        return;
    };
    let Some(window) = split_view.root().and_downcast::<gtk::Window>() else { return };
    let needed = libadwaita::LengthUnit::Sp
        .to_px(layout.collapse_width().into(), Some(&split_view.settings()))
        .floor() as i32
        + 1;
    // Uz otvoren sajt (ui/site_panel) širi se samo deo sa listom
    let with_site = super::site_panel::widen_list(needed);
    if !with_site && window.width() < needed && !window.is_maximized() && !window.is_fullscreen() {
        window.set_default_size(needed, window.height());
    }

    // Nova širina stiže tek posle nekoliko frejmova; prelom se menja za njom, da se traka
    // u međuvremenu ne bi sklopila pa opet otvorila
    let frames = Cell::new(0);
    split_view.add_tick_callback(move |split_view, _| {
        if current() != layout {
            return gtk::glib::ControlFlow::Break;
        }
        frames.set(frames.get() + 1);
        if frames.get() < WINDOW_RESIZE_FRAMES && window.width() < needed {
            return gtk::glib::ControlFlow::Continue;
        }
        breakpoint.set_condition(Some(&collapse_condition(layout)));
        // Uslov se primenjuje u sledećem rasporedu prozora
        let split_view = split_view.clone();
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(100), move || {
            if current() == layout && split_view.is_collapsed() {
                split_view.set_show_sidebar(true);
            }
        });
        gtk::glib::ControlFlow::Break
    });
}

fn apply() {
    let layout = current();
    PARTS.with(|p| {
        if let Some(parts) = p.borrow().as_ref() {
            parts.stack.set_visible_child_name(layout.key());
            let (min, max) = sidebar_width(layout);
            // Najmanja nikad ne sme da pređe najveću, ni na trenutak
            parts.split_view.set_min_sidebar_width(min.min(parts.split_view.max_sidebar_width()));
            parts.split_view.set_max_sidebar_width(max);
            parts.split_view.set_min_sidebar_width(min);
        }
    });
    BUTTONS.with(|b| b.borrow().iter().for_each(update_button));
}

/// Properties tabovi za izabrani torrent, iz poslednjih podataka liste
pub fn refresh_panel() {
    if current() != SidebarLayout::Tabs {
        return;
    }
    let selected = super::torrent_list::types::get_selected_torrent_id()
        .and_then(super::torrent_list::types::get_cached_torrent_info);
    properties_panel::update_properties_panel(selected.as_ref());
}

/// Dupli klik, Enter, context meni › Properties: dijalog (Classic) ili tabovi (Tabs)
pub fn open_properties(window: &libadwaita::ApplicationWindow, torrent_id: i32) {
    match current() {
        SidebarLayout::Classic => {
            super::dialogs::torrent_properties::open_torrent_properties(window, torrent_id)
        }
        SidebarLayout::Tabs => properties_panel::open_torrent_properties(torrent_id),
    }
}

/// Klik na ikonicu limita u listi: Properties › Limits
pub fn open_limits(window: &libadwaita::ApplicationWindow, torrent_id: i32) {
    use super::dialogs::torrent_properties::{open_torrent_properties_on, PropertiesTab};
    match current() {
        SidebarLayout::Classic => open_torrent_properties_on(window, torrent_id, PropertiesTab::Limits),
        SidebarLayout::Tabs => properties_panel::open_torrent_limits(torrent_id),
    }
}
