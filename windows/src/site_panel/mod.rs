//! Torrent sites next to the list (Linux: ui/site_panel): the globe in the title bar opens the
//! site in a panel on the right side of the window, as high as the window. The window grows by
//! the width of the panel, so the list keeps its size; a maximized window is shared. A click on
//! a magnet link or a torrent file adds the torrent. Closing the panel ends the browser.
//!
//! What a page may load is decided in `torrenter_core::sites`; the sites are in Settings.

mod page;
mod tabs;
mod web;

use crate::AppView;
use crate::split_view::{SPRING_DURATION, spring};
use crate::window_state::{self, Grow};
use futures::StreamExt as _;
use futures::channel::mpsc::{UnboundedSender, unbounded};
use gpui_kit::component::WindowExt as _;
#[cfg(windows)]
use gpui_kit::component::notification::Notification;
use gpui_kit::*;
use page::{Event, TabId};
pub use page::Key;
use std::rc::Rc;
use std::time::{Duration, Instant};
use tabs::SiteTab;
use torrenter_core::config::AppConfig;
use torrenter_core::sites::{self, Open, Site};

/// Narrowest list (the width the window has as its minimum) and panel
const MIN_LIST: f32 = window_state::MIN_WIDTH;
const MIN_PANEL: f32 = 420.;
/// The window gets its new size a little later than it is asked for
const RESIZE_TIMEOUT: Duration = Duration::from_millis(250);

/// The sites of the user and what was open
#[derive(Default)]
pub struct SitePanel {
    pub sites: Vec<Site>,
    panel: Option<Panel>,
    /// Tabs that were open when the panel was closed (until Torrenter quits)
    left: Vec<Open>,
    /// A dialog, a menu or a notification is above the page
    covered: bool,
}

struct Panel {
    tabs: Vec<SiteTab>,
    shown: TabId,
    next_id: TabId,
    host: Option<Rc<web::Host>>,
    events: UnboundedSender<(TabId, Event)>,
    /// Width of the list; the panel has the rest of the window
    list_width: f32,
    /// How much wider the window became (0 = it is shared)
    grown: f32,
    /// Left edge of the window before and after that, when it had to move to stay on the screen
    moved: Option<(i32, i32)>,
    slide: Option<Slide>,
    dragging: bool,
    /// Tab that gets the keyboard when its page is ready: the one before it had it
    keyboard: Option<TabId>,
}

/// The panel moves in or out. It keeps its full width and comes out from behind the list, so
/// the page is not laid out again in every frame.
struct Slide {
    start: Instant,
    /// Width of the list (a shared window)
    from: f32,
    to: f32,
    /// Size of the window (otherwise)
    grow: Option<Grow>,
    full: f32,
    closing: bool,
}

impl SitePanel {
    pub fn load(cfg: &AppConfig) -> Self {
        Self { sites: cfg.sites.clone(), ..Default::default() }
    }

    pub fn is_open(&self) -> bool {
        self.panel.as_ref().is_some_and(|panel| !panel.closing())
    }
}

impl Panel {
    fn closing(&self) -> bool {
        self.slide.as_ref().is_some_and(|slide| slide.closing)
    }
}

fn change_config(change: impl FnOnce(&mut AppConfig)) {
    if let Ok(mut cfg) = AppConfig::load() {
        change(&mut cfg);
        if let Err(e) = cfg.save() {
            eprintln!("❌ Failed to save config: {}", e);
        }
    }
}

fn viewport(window: &Window) -> f32 {
    f32::from(window.viewport_size().width)
}

impl AppView {
    /// Is there anything of the panel next to the list? Settings cover the whole window.
    pub fn site_panel_visible(&self) -> bool {
        self.site_panel.panel.is_some() && self.settings.is_none()
    }

    /// Width of the window without the panel: everything else is laid out in it
    pub fn list_area(&self, window: &Window) -> f32 {
        if self.settings.is_some() { viewport(window) } else { self.list_edge(window) }
    }

    /// Where the panel begins (also while Settings cover it)
    fn list_edge(&self, window: &Window) -> f32 {
        let width = viewport(window);
        match &self.site_panel.panel {
            Some(panel) if panel.slide.is_some() => panel.list_width.min(width),
            Some(panel) => panel.list_width.min((width - MIN_PANEL).max(MIN_LIST)).min(width),
            None => width,
        }
    }

    /// Make the list this wide without taking from the panel (the window grows by the same)
    pub fn set_list_width(&mut self, width: f32) {
        if let Some(panel) = &mut self.site_panel.panel {
            panel.list_width = width;
        }
    }

    /// The size to open with next time: without the panel, which is closed at the start
    pub fn bounds_without_panel(&self, window: &Window) -> WindowBounds {
        let mut bounds = window.window_bounds();
        if let Some(panel) = self.site_panel.panel.as_ref().filter(|panel| panel.grown > 0.) {
            match &mut bounds {
                WindowBounds::Windowed(b) => b.size.width = px(self.list_edge(window)),
                WindowBounds::Maximized(b) | WindowBounds::Fullscreen(b) => b.size.width -= px(panel.grown),
            }
        }
        bounds
    }

    pub fn toggle_site_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match &self.site_panel.panel {
            Some(panel) if panel.closing() => {}
            Some(_) if self.settings.is_some() => {}
            Some(_) => self.close_site_panel(window, cx),
            None => self.open_site_panel(window, cx),
        }
    }

    fn open_site_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Ok(cfg) = AppConfig::load() else { return };
        let open = sites::to_open(&cfg, std::mem::take(&mut self.site_panel.left));
        let Some(shown) = open.iter().position(|open| open.shown) else { return };

        let width = viewport(window);
        let fixed = window.is_maximized() || window.is_fullscreen();
        let want = (cfg.site_panel_width as f32).max(MIN_PANEL);
        let room = if fixed { 0. } else { window_state::room_to_grow(window, cx) };
        let grown = if room >= MIN_PANEL { want.min(room).floor() } else { 0. };
        let to = if grown > 0. { width } else { (width - want).max(MIN_LIST).min(width) };
        let grow = (grown > 0.).then(|| Grow::new(window, grown, None)).flatten();
        let moved = grow.as_ref().and_then(Grow::moves);
        let full = if grown > 0. { grown } else { width - to };

        let (events, mut received) = unbounded();
        let mut panel = Panel {
            tabs: Vec::new(),
            shown: 0,
            next_id: 1,
            host: None,
            events,
            list_width: width,
            grown,
            moved,
            slide: Some(Slide { start: Instant::now(), from: width, to, grow, full, closing: false }),
            dragging: false,
            keyboard: None,
        };
        for open in open {
            let Some(site) = cfg.sites.iter().find(|site| site.url == open.tab.site) else { continue };
            let id = panel.add(site, &open.tab.url, &open.tab.title, None);
            panel.tabs.last_mut().expect("just added").pin = open.pin;
            debug_assert_eq!(id as usize, panel.tabs.len());
        }
        panel.shown = panel.tabs[shown].page.id;
        self.site_panel.panel = Some(panel);
        cx.notify();

        cx.spawn_in(window, async move |this, cx| {
            while let Some((id, event)) = received.next().await {
                if this.update_in(cx, |this, window, cx| this.site_event(id, event, window, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();

        let main = window_state::handle(window);
        cx.spawn_in(window, async move |this, cx| {
            let ready = web::warm_up();
            // Starting the browser takes the time the slide needs for its frames
            while this.read_with(cx, |this, _| this.site_panel.panel.as_ref().is_some_and(|p| p.slide.is_some())).unwrap_or(false) {
                cx.background_executor().timer(Duration::from_millis(15)).await;
            }
            ready.await;
            let host = web::Host::start(main).await;
            let _ = this.update_in(cx, |this, window, cx| this.host_started(host, window, cx));
        })
        .detach();
    }

    fn host_started(&mut self, host: Result<web::Host, web::Error>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(panel) = self.site_panel.panel.as_mut().filter(|panel| panel.host.is_none()) else { return };
        match host {
            Ok(host) => {
                host.show(self.settings.is_none());
                panel.host = Some(Rc::new(host));
                let shown = panel.shown;
                self.show_site_tab(shown, window, cx);
            }
            #[cfg(windows)]
            Err(web::Error::Missing) => {
                let url = panel.current().map(|tab| tab.url()).unwrap_or_default();
                let note = "Microsoft Edge WebView2 is not installed, so the site opens in your browser";
                crate::widgets::notify(Notification::info(note), false, window, cx);
                cx.open_url(&url);
                self.close_site_panel(window, cx);
            }
            #[cfg(windows)]
            Err(web::Error::Failed(e)) => {
                eprintln!("❌ WebView2: {}", e);
                crate::widgets::notify(Notification::error(format!("The site cannot open: {}", e)), true, window, cx);
                self.close_site_panel(window, cx);
            }
            #[cfg(not(windows))]
            Err(_) => {}
        }
    }

    pub fn close_site_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let list = self.list_edge(window);
        let width = viewport(window);
        let Some(panel) = self.site_panel.panel.as_mut().filter(|panel| !panel.closing()) else { return };
        self.site_panel.left = panel.open_tabs();
        let opening = panel.slide.take();
        let wide = width - list;
        if opening.is_none() && wide >= MIN_PANEL {
            change_config(|c| c.site_panel_width = wide.round() as i32);
        }
        // Closed while it was still opening: it goes back from where it is
        let full = opening.map_or(wide, |slide| slide.full);
        let shrinks = panel.grown > 0. && !window.is_maximized() && !window.is_fullscreen();
        let grow = shrinks.then(|| Grow::new(window, -wide, panel.moved)).flatten();
        panel.list_width = list;
        let to = if grow.is_some() { list } else { width };
        panel.slide = Some(Slide { start: Instant::now(), from: list, to, grow, full, closing: true });
        web::focus_main(window);
        // Settings keep it (a site was removed there)
        if self.settings.is_none() {
            self.list_focus.focus(window, cx);
        }
        cx.notify();
    }

    /// Without the slide: the window goes away
    pub fn close_site_panel_now(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_site_panel(window, cx);
        if let Some(panel) = self.site_panel.panel.take() {
            if let Some(grow) = panel.slide.as_ref().and_then(|slide| slide.grow.as_ref()) {
                grow.apply(1., window, cx);
            }
            end(panel, cx);
        }
    }

    /// The step of the slide for this frame (from render)
    pub fn sync_site_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let width = viewport(window);
        let Some(panel) = &mut self.site_panel.panel else { return };
        if let Some(slide) = &panel.slide {
            let time = slide.start.elapsed();
            let part = if time >= SPRING_DURATION { 1. } else { spring(time.as_secs_f32()) };
            panel.list_width = slide.from + (slide.to - slide.from) * part;
            let mut arrived = part >= 1.;
            if let Some(grow) = &slide.grow {
                grow.apply(part, window, cx);
                let there = (width - grow.target()).abs() < 1.5;
                arrived &= there || time > SPRING_DURATION + RESIZE_TIMEOUT;
            }
            if !arrived {
                window.request_animation_frame();
            } else if slide.closing {
                if let Some(panel) = self.site_panel.panel.take() {
                    end(panel, cx);
                }
            } else {
                panel.slide = None;
            }
        }
        self.cover_site(window, cx);
    }

    /// Clicks on what is above the page do not go to the page
    fn cover_site(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(host) = self.site_panel.panel.as_ref().and_then(|panel| panel.host.clone()) else { return };
        let notes = window.notifications(cx).len();
        let mut covered = window.has_active_dialog(cx) || self.ctx_menu.is_some();
        if notes > 0 {
            // They come and go at the top right; the page does not tell about the pointer
            let scale = window.scale_factor();
            covered |= host.cursor().is_some_and(|(x, y)| {
                let (x, y) = (x as f32 / scale, y as f32 / scale);
                x > viewport(window) - 420. && y < 60. + 110. * notes as f32
            });
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(Duration::from_millis(80)).await;
                let _ = this.update(cx, |_, cx| cx.notify());
            })
            .detach();
        }
        if covered != self.site_panel.covered {
            self.site_panel.covered = covered;
            // After this frame: Windows answers with messages to the same window
            cx.spawn(async move |_, _| host.enable(!covered)).detach();
        }
    }

    /// Settings added or removed a site
    pub fn sites_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Ok(cfg) = AppConfig::load() else { return };
        self.site_panel.sites = cfg.sites.clone();
        let known = |url: &str| cfg.sites.iter().any(|site| site.url == url);
        change_config(|c| c.pinned_tabs.retain(|tab| known(&tab.site)));
        self.site_panel.left.retain(|open| known(&open.tab.site));
        if let Some(panel) = &self.site_panel.panel {
            let gone: Vec<TabId> = panel.tabs.iter().filter(|tab| !known(&tab.site)).map(|tab| tab.page.id).collect();
            if gone.len() == panel.tabs.len() {
                self.close_site_panel(window, cx);
                self.site_panel.left.clear();
            } else {
                gone.into_iter().for_each(|id| self.remove_site_tab(id, window, cx));
            }
        }
        if cfg.sites.is_empty() {
            // Nothing of the sites stays behind: cookies, logins, cache
            cx.spawn(async move |_, cx| {
                // The browser lets go of its files a while after the last page
                for _ in 0..20 {
                    cx.background_executor().timer(Duration::from_secs(1)).await;
                    if AppConfig::load().is_ok_and(|cfg| !cfg.sites.is_empty()) {
                        return;
                    }
                    let _ = std::fs::remove_dir_all(sites::cache_dir());
                    if std::fs::remove_dir_all(sites::data_dir()).is_ok() || !sites::data_dir().exists() {
                        return;
                    }
                }
            })
            .detach();
        }
        cx.notify();
    }

    pub fn site_panel_moved(&self) {
        if let Some(view) = self.site_panel.panel.as_ref().and_then(Panel::view) {
            view.moved();
        }
    }

    pub fn site_panel_dark(&self, dark: bool) {
        for view in self.site_panel.panel.iter().flat_map(|panel| &panel.tabs).filter_map(|tab| tab.view.as_ref()) {
            view.set_dark(dark);
        }
    }
}

/// End the pages and then the browser, outside of the frame being drawn
fn end(panel: Panel, cx: &mut Context<AppView>) {
    cx.spawn(async move |_, _| {
        let Panel { tabs, host, .. } = panel;
        drop(tabs);
        drop(host);
    })
    .detach();
}
