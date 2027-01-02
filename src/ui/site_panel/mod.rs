//! Torrent sites next to the list: the globe in the header bar opens the site in a panel on the
//! right side of the window, as high as the window. The window grows by the width of the panel, so
//! the list keeps its size; a maximized window is shared. A click on a magnet link or a torrent
//! file adds the torrent. Closing the panel ends the processes of the page.
//!
//! What a page may load is decided in `torrenter_core::sites`; the sites are in Preferences.

mod slide;
mod webkit;

use gtk::prelude::*;
use libadwaita::prelude::*;
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use super::window::{app_config, show_app_toast};
use base64::Engine;
use torrenter_core::sites::{self, Received, Site, Visit};
use torrenter_core::transmission::AddSource;

/// Narrowest list (the width the window had as its minimum) and panel
pub const MIN_LIST: i32 = 700;
const MIN_PANEL: i32 = 420;
/// A torrent is added only this soon after a click or a key in the page: never by the page alone
const CLICK_COUNTS: Duration = Duration::from_secs(10);

struct Host {
    window: libadwaita::ApplicationWindow,
    /// [the whole window as it was | the site]
    paned: gtk::Paned,
    list: libadwaita::BreakpointBin,
    /// Header bars above the list: the window buttons move to the panel while it is open
    headers: Vec<libadwaita::HeaderBar>,
}

struct Panel {
    page: Rc<Page>,
    widget: slide::Slide,
    /// How much wider the window became
    grown: i32,
}

struct Page {
    view: webkit::View,
    site: RefCell<Site>,
    /// Own address of the site, once its first page arrived
    home: RefCell<Option<String>>,
    /// Last click or key in the page
    touched: Cell<Option<Instant>>,
    /// The next download was recognized as a torrent file
    torrent_coming: Cell<bool>,
    title: libadwaita::Bin,
    shield: gtk::ToggleButton,
    /// Ends with the page
    _session: webkit::Session,
}

thread_local! {
    static HOST: RefCell<Option<Host>> = const { RefCell::new(None) };
    static PANEL: RefCell<Option<Panel>> = const { RefCell::new(None) };
    /// The slide in progress, if any
    static MOVING: RefCell<Option<libadwaita::SpringAnimation>> = const { RefCell::new(None) };
    static BUTTONS: RefCell<Vec<gtk::ToggleButton>> = const { RefCell::new(Vec::new()) };
    /// Page each site was left on (until Torrenter quits)
    static LEFT_ON: RefCell<std::collections::HashMap<String, String>> = RefCell::default();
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
/// a hidden window) both run at once.
fn slide(step: impl Fn(f64) + 'static, done: impl FnOnce() + 'static) {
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
    animation.play();
}

fn is_moving() -> bool {
    MOVING.with(|m| m.borrow().is_some())
}

pub fn toggle() {
    if is_open() {
        close();
    } else if is_moving() {
        // Still closing
    } else if let Some(config) = app_config() {
        let site = {
            let config = config.borrow();
            config.sites.iter().find(|s| s.url == config.last_site).or(config.sites.first()).cloned()
        };
        if let Some(site) = site {
            open(site);
        }
    }
    update_buttons();
}

fn open(site: Site) {
    if !webkit::load() {
        show_app_toast("WebKitGTK is not installed, so the site opens in your browser");
        return open_in_browser(&site.url);
    }
    let Some(config) = app_config() else { return };
    let page = Page::new(site);
    let widget = slide::Slide::new(&page.build());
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
            } else {
                paned.set_position(width - now);
            }
        };
        (grown, step)
    }) else {
        return;
    };
    PANEL.with(|p| *p.borrow_mut() = Some(Panel { page: page.clone(), widget: widget.clone(), grown }));
    slide(step, move || widget.release());
    page.start();
}

pub fn close() {
    let added = added_width();
    let Some(panel) = PANEL.with(|p| p.borrow_mut().take()) else { return };
    // Closed while it was still opening: it goes back from where it is
    let opening = MOVING.with(|m| m.borrow_mut().take());
    if let Some(opening) = &opening {
        opening.pause();
    }
    let site = panel.page.site.borrow().url.clone();
    let left_on = panel.page.view.url();
    if left_on.starts_with("http") {
        LEFT_ON.with(|l| l.borrow_mut().insert(site, left_on));
    }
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
    slide(step, move || {
        with_host(|h| {
            h.paned.set_end_child(gtk::Widget::NONE);
            h.headers.iter().for_each(|header| header.set_show_end_title_buttons(true));
        });
        panel.page.view.end();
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

fn open_in_browser(url: &str) {
    let window = with_host(|h| h.window.clone());
    gtk::UriLauncher::new(url).launch(window.as_ref(), gtk::gio::Cancellable::NONE, |result| {
        if let Err(e) = result {
            show_app_toast(&format!("Cannot open the browser: {}", e.message()));
        }
    });
}

/// Preferences added or removed a site
pub fn sites_changed() {
    let sites = app_config().map(|c| c.borrow().sites.clone()).unwrap_or_default();
    let current = PANEL.with(|p| p.borrow().as_ref().map(|panel| panel.page.clone()));
    if let Some(page) = current {
        if sites.iter().any(|site| site.url == page.site.borrow().url) {
            page.show_title();
        } else {
            close();
        }
    }
    if sites.is_empty() {
        // Nothing of the sites stays behind: cookies, logins, cache
        LEFT_ON.with(|l| l.borrow_mut().clear());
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

fn icon_button(icon: &str, tip: &str) -> gtk::Button {
    gtk::Button::builder().icon_name(icon).tooltip_text(tip).focus_on_click(false).build()
}

impl Page {
    fn new(site: Site) -> Rc<Self> {
        let session = webkit::Session::new(&data_dir(), &cache_dir());
        let view = webkit::View::new(&session, &cache_dir().join("rules"));
        let shield = gtk::ToggleButton::builder()
            .icon_name("torrenter-shield-symbolic")
            .focus_on_click(false)
            .active(site.only_own)
            .tooltip_text(sites::shield_tip(site.only_own))
            .css_classes(["site-shield"])
            .build();
        let page = Rc::new(Page {
            view,
            site: RefCell::new(site),
            home: RefCell::new(None),
            touched: Cell::new(None),
            torrent_coming: Cell::new(false),
            title: libadwaita::Bin::new(),
            shield,
            _session: session,
        });
        page._session.on_download({
            let page = Rc::downgrade(&page);
            move |download| {
                if let Some(page) = page.upgrade() {
                    page.receive_download(download);
                }
            }
        });
        page
    }

    fn build(self: &Rc<Self>) -> gtk::Widget {
        let weak = Rc::downgrade(self);
        let on_page = move |run: fn(&Rc<Page>)| {
            let weak = weak.clone();
            move || {
                if let Some(page) = weak.upgrade() {
                    run(&page);
                }
            }
        };

        // On the left: on the right are the buttons of the window
        let close_button = icon_button("sidebar-show-right-symbolic", "Close the site");
        close_button.connect_clicked(|_| close());

        let back = icon_button("go-previous-symbolic", "Back");
        let forward = icon_button("go-next-symbolic", "Forward");
        let reload = icon_button("view-refresh-symbolic", "Reload");
        let browser = icon_button("adw-external-link-symbolic", "Open in your browser");
        for (button, run) in [
            (&back, (|page| page.view.back()) as fn(&Rc<Page>)),
            (&forward, |page| page.view.forward()),
            (&reload, |page| page.view.reload()),
            (&browser, |page| open_in_browser(&page.view.url())),
        ] {
            let run = on_page(run);
            button.connect_clicked(move |_| run());
        }
        self.view.on_history_change({
            let (back, forward) = (back.downgrade(), forward.downgrade());
            let update = on_page(|_| ());
            let page = Rc::downgrade(self);
            move || {
                update();
                if let (Some(page), Some(back), Some(forward)) = (page.upgrade(), back.upgrade(), forward.upgrade()) {
                    let (can_back, can_forward) = page.view.can_go();
                    back.set_sensitive(can_back);
                    forward.set_sensitive(can_forward);
                }
            }
        });
        back.set_sensitive(false);
        forward.set_sensitive(false);

        self.shield.connect_clicked({
            let run = on_page(|page| page.set_only_own(page.shield.is_active()));
            move |_| run()
        });

        let header = libadwaita::HeaderBar::builder().show_start_title_buttons(false).title_widget(&self.title).build();
        header.pack_start(&close_button);
        header.pack_start(&back);
        header.pack_start(&forward);
        header.pack_start(&reload);
        header.pack_end(&browser);
        header.pack_end(&self.shield);
        self.show_title();

        // Thin line over the top of the page while it loads
        let progress = gtk::ProgressBar::builder().valign(gtk::Align::Start).can_target(false).css_classes(["osd"]).build();
        let widget = &self.view.widget;
        widget.bind_property("estimated-load-progress", &progress, "fraction").build();
        widget.bind_property("is-loading", &progress, "visible").sync_create().build();
        widget.set_hexpand(true);
        widget.set_vexpand(true);

        let keys = gtk::EventControllerKey::builder().propagation_phase(gtk::PropagationPhase::Capture).build();
        let touch = on_page(|page| page.touched.set(Some(Instant::now())));
        keys.connect_key_pressed(move |_, _, _, _| {
            touch();
            gtk::glib::Propagation::Proceed
        });
        widget.add_controller(keys);
        let clicks = gtk::GestureClick::builder().button(0).propagation_phase(gtk::PropagationPhase::Capture).build();
        let page = Rc::downgrade(self);
        clicks.connect_pressed(move |gesture, _, _, _| {
            let Some(page) = page.upgrade() else { return };
            page.touched.set(Some(Instant::now()));
            // Side buttons of the mouse
            match gesture.current_button() {
                8 => page.view.back(),
                9 => page.view.forward(),
                _ => {}
            }
        });
        widget.add_controller(clicks);

        let overlay = gtk::Overlay::builder().child(widget).build();
        overlay.add_overlay(&progress);
        let toolbar = libadwaita::ToolbarView::builder().content(&overlay).width_request(MIN_PANEL).build();
        toolbar.add_top_bar(&header);
        toolbar.upcast()
    }

    /// Connect the page and open the site
    fn start(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        self.view.on_arrived(move || {
            let Some(page) = weak.upgrade() else { return };
            if page.home.borrow().is_none() {
                *page.home.borrow_mut() = Some(page.view.url());
            }
        });
        let weak = Rc::downgrade(self);
        self.view.on_ask(move |asked, decision| match weak.upgrade() {
            Some(page) => page.decide(asked, decision),
            None => decision.refuse(),
        });
        self.view.on_crash(|| show_app_toast("The page stopped working. Reload opens it again."));

        let url = self.site.borrow().url.clone();
        let url = LEFT_ON.with(|l| l.borrow().get(&url).cloned()).unwrap_or(url);
        self.block_then(move |page| page.view.open(&url));
    }

    fn decide(self: &Rc<Self>, asked: webkit::Asked, decision: webkit::Decision) {
        let home = self.home.borrow().clone();
        let only_own = self.site.borrow().only_own;
        match asked {
            webkit::Asked::Visit(url) => match sites::visit(&url, home.as_deref(), only_own) {
                Visit::Open => decision.allow(),
                Visit::Magnet => {
                    decision.refuse();
                    self.add(AddSource::Link(torrenter_core::magnet::normalize_magnet(&url)));
                }
                Visit::Block => {
                    println!("🛡️ Blocked a link to another site");
                    decision.refuse();
                }
            },
            // There are no other windows: the page opens here, an ad nowhere
            webkit::Asked::Window(url) => {
                decision.refuse();
                match sites::visit(&url, home.as_deref(), only_own) {
                    Visit::Open if url.starts_with("http") => self.view.open(&url),
                    Visit::Magnet => self.add(AddSource::Link(torrenter_core::magnet::normalize_magnet(&url))),
                    _ => println!("🛡️ Blocked a new window"),
                }
            }
            webkit::Asked::Answer { url, mime, file_name, can_show } => {
                let answer = sites::Answer { url: &url, mime: &mime, file_name: &file_name, can_show };
                match sites::receive(&answer, home.as_deref(), only_own) {
                    Received::Show => decision.allow(),
                    Received::Torrent => {
                        self.torrent_coming.set(true);
                        decision.download();
                    }
                    Received::Block => decision.refuse(),
                    Received::OtherFile => {
                        decision.refuse();
                        show_app_toast("Only torrents are downloaded here. Use your browser for other files.");
                    }
                }
            }
        }
    }

    /// Add a torrent the user clicked on
    fn add(&self, source: AddSource) {
        let clicked = self.touched.get().is_some_and(|at| at.elapsed() < CLICK_COUNTS);
        let Some(window) = with_host(|h| h.window.clone()) else { return };
        if clicked && window.visible_dialog().is_none() {
            // One click, one torrent
            self.touched.set(None);
            super::dialogs::choose_files::add_torrent(&window, source);
        } else {
            println!("🛡️ Ignored a torrent the page opened by itself");
        }
    }

    fn receive_download(self: &Rc<Self>, download: webkit::Download) {
        static NUMBER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let number = NUMBER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let file = cache_dir().join(format!("{}-{}.torrent", std::process::id(), number));
        let known = self.torrent_coming.take();
        let accepted = Rc::new(Cell::new(false));
        download.on_name({
            let (file, accepted) = (file.clone(), accepted.clone());
            move |name| {
                accepted.set(known || sites::is_torrent_file("", name));
                if !accepted.get() {
                    show_app_toast("Only torrents are downloaded here. Use your browser for other files.");
                }
                accepted.get().then(|| file.clone())
            }
        });
        let page = Rc::downgrade(self);
        download.on_finished(move || {
            if !accepted.get() {
                return;
            }
            let data = std::fs::read(&file).unwrap_or_default();
            let _ = std::fs::remove_file(&file);
            let Some(page) = page.upgrade() else { return };
            if sites::is_torrent_data(&data) {
                page.add(AddSource::Metainfo(base64::engine::general_purpose::STANDARD.encode(data)));
            } else {
                show_app_toast("The site did not send a torrent file");
            }
        });
    }

    fn set_only_own(self: &Rc<Self>, only_own: bool) {
        self.site.borrow_mut().only_own = only_own;
        self.shield.set_tooltip_text(Some(sites::shield_tip(only_own)));
        if let Some(config) = app_config() {
            let url = self.site.borrow().url.clone();
            if let Some(site) = config.borrow_mut().sites.iter_mut().find(|s| s.url == url) {
                site.only_own = only_own;
            }
            save(&config);
        }
        self.block_then(|page| page.view.reload());
    }

    fn block_then(self: &Rc<Self>, then: impl FnOnce(&Rc<Page>) + 'static) {
        let rules = self.site.borrow().only_own.then(sites::block_rules);
        let page = Rc::downgrade(self);
        self.view.blocker.set(rules.as_deref(), move |result| {
            if let Err(e) = result {
                eprintln!("❌ The page is not filtered: {}", e);
                show_app_toast("Ads on this site are not blocked");
            }
            if let Some(page) = page.upgrade() {
                then(&page);
            }
        });
    }

    /// Name of the site, or a list of them when there are more
    fn show_title(self: &Rc<Self>) {
        let all = app_config().map(|c| c.borrow().sites.clone()).unwrap_or_default();
        let url = self.site.borrow().url.clone();
        if all.len() < 2 {
            let title = libadwaita::WindowTitle::new(&self.site.borrow().name(), "");
            return self.title.set_child(Some(&title));
        }
        let names: Vec<String> = all.iter().map(Site::name).collect();
        let list = gtk::DropDown::from_strings(&names.iter().map(String::as_str).collect::<Vec<_>>());
        list.add_css_class("flat");
        list.set_tooltip_text(Some("Choose a site"));
        list.set_selected(all.iter().position(|s| s.url == url).unwrap_or(0) as u32);
        let page = Rc::downgrade(self);
        list.connect_selected_notify(move |list| {
            if let (Some(page), Some(site)) = (page.upgrade(), all.get(list.selected() as usize)) {
                page.go_to(site.url.clone());
            }
        });
        self.title.set_child(Some(&list));
    }

    /// Another site in the same panel
    fn go_to(self: &Rc<Self>, url: String) {
        let Some(config) = app_config() else { return };
        // The shield may have changed since the list was made
        let Some(site) = config.borrow().sites.iter().find(|s| s.url == url).cloned() else { return };
        config.borrow_mut().last_site = url.clone();
        self.shield.set_active(site.only_own);
        self.shield.set_tooltip_text(Some(sites::shield_tip(site.only_own)));
        *self.site.borrow_mut() = site;
        *self.home.borrow_mut() = None;
        self.block_then(move |page| page.view.open(&url));
    }
}

/// Preferences › General: the sites and a field for a new one
pub fn sites_group() -> libadwaita::PreferencesGroup {
    let group = libadwaita::PreferencesGroup::builder()
        .title("Torrent Sites")
        .description("The globe in the header bar opens them next to the list")
        .build();
    let entry = libadwaita::EntryRow::builder().title("Add a site, e.g. example.org").show_apply_button(true).build();
    let rows: Rc<RefCell<Vec<libadwaita::ActionRow>>> = Rc::default();
    fill(&group, &entry, &rows);

    let weak_group = group.downgrade();
    entry.connect_changed(|entry| entry.remove_css_class("error"));
    entry.connect_apply(move |entry| {
        let (Some(group), Some(config)) = (weak_group.upgrade(), app_config()) else { return };
        let Some(site) = Site::parse(&entry.text()) else {
            entry.add_css_class("error");
            return;
        };
        if !config.borrow().sites.iter().any(|s| s.url == site.url) {
            config.borrow_mut().sites.push(site);
            save(&config);
            sites_changed();
            fill(&group, entry, &rows);
        }
        // Emptying the field is not a change to confirm
        entry.set_show_apply_button(false);
        entry.set_text("");
        entry.set_show_apply_button(true);
    });
    group
}

fn fill(group: &libadwaita::PreferencesGroup, entry: &libadwaita::EntryRow, rows: &Rc<RefCell<Vec<libadwaita::ActionRow>>>) {
    rows.borrow_mut().drain(..).for_each(|row| group.remove(&row));
    if entry.parent().is_some() {
        group.remove(entry);
    }
    for site in app_config().map(|c| c.borrow().sites.clone()).unwrap_or_default() {
        let row = libadwaita::ActionRow::builder().title(site.name()).title_lines(1).build();
        let remove = gtk::Button::builder()
            .icon_name("user-trash-symbolic")
            .valign(gtk::Align::Center)
            .css_classes(["flat", "circular", "row-button", "tracker-delete"])
            .build();
        remove.update_property(&[gtk::accessible::Property::Label("Remove this site")]);
        let (group_weak, entry_weak, rows_weak) = (group.downgrade(), entry.downgrade(), Rc::downgrade(rows));
        remove.connect_clicked(move |_| {
            let Some(config) = app_config() else { return };
            config.borrow_mut().sites.retain(|s| s.url != site.url);
            save(&config);
            sites_changed();
            if let (Some(group), Some(entry), Some(rows)) = (group_weak.upgrade(), entry_weak.upgrade(), rows_weak.upgrade()) {
                fill(&group, &entry, &rows);
            }
        });
        row.add_suffix(&remove);
        group.add(&row);
        rows.borrow_mut().push(row);
    }
    group.add(entry);
}
