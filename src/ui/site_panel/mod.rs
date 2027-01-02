//! Torrent sites next to the list: the globe in the header bar opens the site in a panel on the
//! right side of the window, as high as the window. The window grows by the width of the panel, so
//! the list keeps its size; a maximized window is shared. A click on a magnet link or a torrent
//! file adds the torrent. Closing the panel ends the processes of the page.
//!
//! What a page may load is decided in `torrenter_core::sites`; the sites are in Preferences.

mod page;
mod preferences;
mod slide;
mod tabs;
mod webkit;

pub use preferences::sites_group;

use gtk::prelude::*;
use libadwaita::prelude::*;
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use super::window::{app_config, show_app_toast};
use tabs::{Left, Tabs};
use torrenter_core::sites::Tab;

/// Narrowest list (the width the window had as its minimum) and panel
pub const MIN_LIST: i32 = 700;
const MIN_PANEL: i32 = 420;
/// Frames before the panel starts to slide in
const OPEN_WAITS: u32 = 4;

struct Host {
    window: libadwaita::ApplicationWindow,
    /// [the whole window as it was | the site]
    paned: gtk::Paned,
    list: libadwaita::BreakpointBin,
    /// Header bars above the list: the window buttons move to the panel while it is open
    headers: Vec<libadwaita::HeaderBar>,
}

struct Panel {
    tabs: Rc<Tabs>,
    widget: slide::Slide,
    /// How much wider the window became
    grown: i32,
}

thread_local! {
    static HOST: RefCell<Option<Host>> = const { RefCell::new(None) };
    static PANEL: RefCell<Option<Panel>> = const { RefCell::new(None) };
    /// The slide in progress, if any
    static MOVING: RefCell<Option<libadwaita::SpringAnimation>> = const { RefCell::new(None) };
    static BUTTONS: RefCell<Vec<gtk::ToggleButton>> = const { RefCell::new(Vec::new()) };
    /// Tabs that were open when the panel was closed (until Torrenter quits)
    static LEFT: RefCell<Vec<Left>> = const { RefCell::new(Vec::new()) };
}

/// Put the contents of the window on the left side; the right side is empty until a site opens
pub fn wrap(
    window: &libadwaita::ApplicationWindow,
    content: &impl IsA<gtk::Widget>,
    headers: &[&libadwaita::HeaderBar],
) -> (gtk::Paned, libadwaita::BreakpointBin) {
    // Breakpoints follow the width of this part, not of the window with the site
    let list = libadwaita::BreakpointBin::new();
    list.set_size_request(MIN_LIST, 1);
    list.set_child(Some(content));
    let paned = gtk::Paned::builder()
        .orientation(gtk::Orientation::Horizontal)
        .start_child(&list)
        .resize_start_child(false)
        .shrink_start_child(false)
        .shrink_end_child(false)
        .build();

    // Keys belong to the page while it has the focus; a click on the list takes them back
    let click = gtk::GestureClick::builder().button(0).propagation_phase(gtk::PropagationPhase::Capture).build();
    let weak = window.downgrade();
    click.connect_pressed(move |_, _, _, _| {
        if let Some(window) = weak.upgrade().filter(|_| has_focus()) {
            gtk::prelude::GtkWindowExt::set_focus(&window, gtk::Widget::NONE);
        }
    });
    list.add_controller(click);

    HOST.with(|h| {
        *h.borrow_mut() = Some(Host {
            window: window.clone(),
            paned: paned.clone(),
            list: list.clone(),
            headers: headers.iter().map(|&header| header.clone()).collect(),
        })
    });
    (paned, list)
}

/// The globe, for both header bars; hidden while there are no sites
pub fn globe_button() -> gtk::ToggleButton {
    let button = gtk::ToggleButton::builder()
        .icon_name("torrenter-globe-symbolic")
        .focus_on_click(false)
        .visible(app_config().is_some_and(|c| !c.borrow().sites.is_empty()))
        .build();
    button.connect_clicked(|_| toggle());
    BUTTONS.with(|b| b.borrow_mut().push(button.clone()));
    update_buttons();
    button
}

fn update_buttons() {
    let open = is_open();
    let sites = app_config().map(|c| c.borrow().sites.clone()).unwrap_or_default();
    let tip = match sites.as_slice() {
        _ if open => "Close the site".to_string(),
        [site] => format!("Open {}", site.name()),
        _ => "Open a torrent site".to_string(),
    };
    BUTTONS.with(|b| {
        for button in b.borrow().iter() {
            button.set_active(open);
            button.set_visible(!sites.is_empty());
            button.set_tooltip_text(Some(&tip));
        }
    });
}

pub fn is_open() -> bool {
    PANEL.with(|p| p.borrow().is_some())
}

/// Does the page have the keyboard?
pub fn has_focus() -> bool {
    PANEL.with(|p| {
        p.borrow().as_ref().is_some_and(|panel| {
            let focus = panel.widget.root().and_then(|root| root.focus());
            focus.is_some_and(|focus| focus.is_ancestor(&panel.widget))
        })
    })
}

/// How much of the window the panel added (to save the size without it)
pub fn added_width() -> i32 {
    PANEL.with(|p| match p.borrow().as_ref() {
        // The user may have resized it in the meantime; the size behind a maximized window did not change
        Some(panel) if panel.grown > 0 && !with_host(|h| has_fixed_size(&h.window)).unwrap_or(false) => {
            let list = with_host(|h| h.list.width()).unwrap_or(0);
            (with_host(|h| h.window.width()).unwrap_or(0) - list).max(0)
        }
        Some(panel) => panel.grown,
        None => 0,
    })
}

/// Make the list at least this wide without taking from the panel. False = the window has no panel.
pub fn widen_list(needed: i32) -> bool {
    is_open()
        && with_host(|h| {
            let missing = needed - h.list.width();
            if missing > 0 && !has_fixed_size(&h.window) {
                h.window.set_default_size(h.window.width() + missing, h.window.height());
                h.paned.set_position(needed);
            }
        })
        .is_some()
}

fn with_host<T>(run: impl FnOnce(&Host) -> T) -> Option<T> {
    HOST.with(|h| h.borrow().as_ref().map(run))
}

/// Maximized, or next to another window on half of the screen: the panel shares the room
fn has_fixed_size(window: &libadwaita::ApplicationWindow) -> bool {
    let tiled = window
        .surface()
        .and_then(|surface| surface.downcast::<gtk::gdk::Toplevel>().ok())
        .is_some_and(|toplevel| toplevel.state().contains(gtk::gdk::ToplevelState::TILED));
    tiled || window.is_maximized() || window.is_fullscreen()
}

/// Call `step` with 0 → 1 in every frame, then `done`. Moves like the sidebar on the left
/// (the spring of `AdwOverlaySplitView`, about 0.3 s). Without animations in the system (or with
/// a hidden window) both run at once. `wait_frames` = start only after so many frames.
fn slide(wait_frames: u32, step: impl Fn(f64) + 'static, done: impl FnOnce() + 'static) {
    let Some(window) = with_host(|h| h.window.clone()) else { return };
    let target = libadwaita::CallbackAnimationTarget::new(step);
    let spring = libadwaita::SpringParams::new(1.0, 0.5, 500.0);
    let animation = libadwaita::SpringAnimation::new(&window, 0.0, 1.0, spring, target);
    animation.set_clamp(true);
    let done = Cell::new(Some(done));
    animation.connect_done(move |_| {
        MOVING.with(|m| m.borrow_mut().take());
        if let Some(done) = done.take() {
            done();
        }
    });
    MOVING.with(|m| *m.borrow_mut() = Some(animation.clone()));
    if wait_frames == 0 {
        return animation.play();
    }
    let left = Cell::new(wait_frames);
    window.add_tick_callback(move |_, _| {
        left.set(left.get() - 1);
        if left.get() > 0 {
            return gtk::glib::ControlFlow::Continue;
        }
        // Unless the panel was closed in the meantime
        if MOVING.with(|m| m.borrow().as_ref() == Some(&animation)) {
            animation.play();
        }
        gtk::glib::ControlFlow::Break
    });
}

fn is_moving() -> bool {
    MOVING.with(|m| m.borrow().is_some())
}

pub fn toggle() {
    if is_open() {
        close();
    } else if is_moving() {
        // Still closing
    } else {
        open();
    }
    update_buttons();
}

/// Tabs to open: as they were left, or else the pinned ones, or else the last site
fn tabs_to_open() -> Vec<Left> {
    let Some(config) = app_config() else { return Vec::new() };
    let config = config.borrow();
    let known = |left: &Left| config.sites.iter().any(|site| site.url == left.tab.site);
    let mut open: Vec<Left> = LEFT.with(|l| l.take()).into_iter().filter(known).collect();
    if open.is_empty() {
        let pinned = |pin: &Tab| Left { tab: pin.clone(), pin: Some(pin.clone()), shown: false };
        open = config.pinned_tabs.iter().map(pinned).filter(known).collect();
    }
    if open.is_empty() {
        let site = config.sites.iter().find(|s| s.url == config.last_site).or(config.sites.first());
        let first = |url: &str| Tab { site: url.to_string(), url: url.to_string(), title: String::new() };
        open = site.map(|site| Left { tab: first(&site.url), pin: None, shown: true }).into_iter().collect();
    }
    if let (false, Some(first)) = (open.iter().any(|left| left.shown), open.first_mut()) {
        first.shown = true;
    }
    open
}

fn open() {
    let open = tabs_to_open();
    let Some(shown) = open.iter().find(|left| left.shown).map(|left| left.tab.url.clone()) else { return };
    if !webkit::load() {
        show_app_toast("WebKitGTK is not installed, so the site opens in your browser");
        return open_in_browser(&shown);
    }
    let Some(config) = app_config() else { return };
    let (tabs, widget) = Tabs::new(open);
    let widget = slide::Slide::new(&widget);
    let want = config.borrow().site_panel_width.max(MIN_PANEL);
    let Some((grown, step)) = with_host(|h| {
        let (width, height) = (h.window.width(), h.window.height());
        let room = if has_fixed_size(&h.window) { 0 } else { screen_width(&h.window) - width };
        let grown = if room >= MIN_PANEL { want.min(room) } else { 0 };
        let added = if grown > 0 { grown } else { width - (width - want).max(MIN_LIST) };
        h.paned.set_position(width);
        h.paned.set_end_child(Some(&widget));
        widget.hold((added - handle_width(&h.paned)).max(MIN_PANEL));
        h.headers.iter().for_each(|header| header.set_show_end_title_buttons(false));
        let (window, paned) = (h.window.downgrade(), h.paned.downgrade());
        let step = move |part: f64| {
            let (Some(window), Some(paned)) = (window.upgrade(), paned.upgrade()) else { return };
            let now = (added as f64 * part).round() as i32;
            if grown > 0 {
                window.set_default_size(width + now, height);
                // Again: a frame without room for the line between them makes the list narrower
                paned.set_position(width);
            } else {
                paned.set_position(width - now);
            }
        };
        (grown, step)
    }) else {
        return;
    };
    PANEL.with(|p| *p.borrow_mut() = Some(Panel { tabs, widget: widget.clone(), grown }));
    // WebKit starts its processes in the first frames; the slide would jump over that
    slide(OPEN_WAITS, step, move || widget.release());
}

pub fn close() {
    let added = added_width();
    let Some(panel) = PANEL.with(|p| p.borrow_mut().take()) else { return };
    // Closed while it was still opening: it goes back from where it is
    let opening = MOVING.with(|m| m.borrow_mut().take());
    if let Some(opening) = &opening {
        opening.pause();
    }
    LEFT.with(|l| *l.borrow_mut() = panel.tabs.left());
    if let Some(config) = app_config() {
        // With the handle between them, as `open` counts it
        let width = with_host(|h| h.paned.width() - h.list.width()).unwrap_or(0);
        if width >= MIN_PANEL && opening.is_none() {
            config.borrow_mut().site_panel_width = width;
        }
        save(&config);
    }
    let Some(step) = with_host(|h| {
        gtk::prelude::GtkWindowExt::set_focus(&h.window, gtk::Widget::NONE);
        if opening.is_none() {
            panel.widget.hold(panel.widget.width());
        }
        let shrinks = added > 0 && !has_fixed_size(&h.window);
        let (width, height) = h.window.default_size();
        let (list, room) = (h.list.width(), h.paned.width());
        if shrinks {
            h.paned.set_position(list);
        }
        let (window, paned) = (h.window.downgrade(), h.paned.downgrade());
        move |part: f64| {
            let (Some(window), Some(paned)) = (window.upgrade(), paned.upgrade()) else { return };
            if shrinks {
                window.set_default_size((width - (added as f64 * part).round() as i32).max(MIN_LIST), height);
            } else {
                paned.set_position(list + ((room - list) as f64 * part).round() as i32);
                if part >= 1.0 && added > 0 {
                    // The size it gets when it is no longer maximized
                    window.set_default_size((width - added).max(MIN_LIST), height);
                }
            }
        }
    }) else {
        return;
    };
    slide(0, step, move || {
        with_host(|h| {
            h.paned.set_end_child(gtk::Widget::NONE);
            h.headers.iter().for_each(|header| header.set_show_end_title_buttons(true));
        });
        panel.tabs.end();
    });
    update_buttons();
}

/// Close without the slide: the window is going away
pub fn close_now() {
    close();
    let moving = MOVING.with(|m| m.borrow().clone());
    if let Some(moving) = moving {
        moving.skip();
    }
}

/// The line between the list and the panel
fn handle_width(paned: &gtk::Paned) -> i32 {
    let mut child = paned.first_child();
    while let Some(widget) = child {
        if widget.css_name() == "separator" {
            return widget.measure(gtk::Orientation::Horizontal, -1).1;
        }
        child = widget.next_sibling();
    }
    0
}

fn screen_width(window: &libadwaita::ApplicationWindow) -> i32 {
    window
        .surface()
        .and_then(|surface| surface.display().monitor_at_surface(&surface))
        .map_or(0, |monitor| monitor.geometry().width())
}

fn save(config: &Rc<RefCell<crate::config::AppConfig>>) {
    if let Err(e) = config.borrow().save() {
        eprintln!("❌ Failed to save config: {}", e);
    }
}

fn window() -> Option<libadwaita::ApplicationWindow> {
    with_host(|h| h.window.clone())
}

fn open_in_browser(url: &str) {
    gtk::UriLauncher::new(url).launch(window().as_ref(), gtk::gio::Cancellable::NONE, |result| {
        if let Err(e) = result {
            show_app_toast(&format!("Cannot open the browser: {}", e.message()));
        }
    });
}

/// Preferences added or removed a site
pub fn sites_changed() {
    let sites = app_config().map(|c| c.borrow().sites.clone()).unwrap_or_default();
    if let Some(config) = app_config() {
        config.borrow_mut().pinned_tabs.retain(|tab| sites.iter().any(|site| site.url == tab.site));
        save(&config);
    }
    let tabs = PANEL.with(|p| p.borrow().as_ref().map(|panel| panel.tabs.clone()));
    if tabs.is_some_and(|tabs| !tabs.keep_sites(&sites)) {
        close();
    }
    if sites.is_empty() {
        // Nothing of the sites stays behind: cookies, logins, cache
        LEFT.with(|l| l.borrow_mut().clear());
        gtk::glib::timeout_add_local_once(Duration::from_secs(2), || {
            if app_config().is_some_and(|c| c.borrow().sites.is_empty()) {
                let _ = std::fs::remove_dir_all(data_dir());
                let _ = std::fs::remove_dir_all(cache_dir());
            }
        });
    }
    update_buttons();
}

fn data_dir() -> PathBuf {
    dirs::data_dir().unwrap_or_else(std::env::temp_dir).join("torrenter").join("sites")
}

fn cache_dir() -> PathBuf {
    dirs::cache_dir().unwrap_or_else(std::env::temp_dir).join("torrenter").join("sites")
}
