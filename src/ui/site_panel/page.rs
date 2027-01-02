//! One page (the contents of a tab): what it may open, and what happens with its torrents

use gtk::prelude::*;
use libadwaita::prelude::AdwApplicationWindowExt;
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};

use super::tabs::Tabs;
use super::{cache_dir, show_app_toast, webkit, window};
use base64::Engine;
use torrenter_core::sites::{self, Received, Site, Visit};
use torrenter_core::transmission::AddSource;

/// A torrent is added only this soon after a click or a key in the page: never by the page alone
const CLICK_COUNTS: Duration = Duration::from_secs(10);

pub struct Page {
    pub view: webkit::View,
    pub widget: gtk::Overlay,
    pub site: RefCell<Site>,
    /// Pinned: the page it was pinned on
    pub pin: RefCell<Option<sites::Tab>>,
    /// Opens when the tab is shown for the first time
    waiting: RefCell<Option<String>>,
    /// Own address of the site, once its first page arrived
    home: RefCell<Option<String>>,
    /// Opened by a click in another tab, and nothing to see in it yet
    empty: Cell<bool>,
    /// Last click or key in the page
    touched: Cell<Option<Instant>>,
    /// The next download was recognized as a torrent file
    torrent_coming: Cell<bool>,
    tabs: Weak<Tabs>,
}

impl Page {
    /// `opener` = the page with the link that was clicked
    pub fn new(tabs: &Rc<Tabs>, site: Site, url: &str, opener: Option<&Rc<Page>>) -> Rc<Self> {
        let view = webkit::View::new(&tabs.session, &cache_dir().join("rules"));
        let widget = gtk::Overlay::builder().child(&view.widget).build();
        let page = Rc::new(Page {
            view,
            widget,
            site: RefCell::new(site),
            pin: RefCell::new(None),
            waiting: RefCell::new(Some(url.to_string())),
            home: RefCell::new(opener.and_then(|opener| opener.home.borrow().clone())),
            empty: Cell::new(opener.is_some()),
            // The click counts for the new tab and no longer for the old one
            touched: Cell::new(opener.and_then(|opener| opener.touched.take())),
            torrent_coming: Cell::new(false),
            tabs: Rc::downgrade(tabs),
        });
        page.build();
        page.connect();
        page
    }

    fn build(self: &Rc<Self>) {
        // Thin line over the top of the page while it loads
        let progress = gtk::ProgressBar::builder().valign(gtk::Align::Start).can_target(false).css_classes(["osd"]).build();
        let widget = &self.view.widget;
        widget.bind_property("estimated-load-progress", &progress, "fraction").build();
        widget.bind_property("is-loading", &progress, "visible").sync_create().build();
        widget.set_hexpand(true);
        widget.set_vexpand(true);
        self.widget.add_overlay(&progress);

        let keys = gtk::EventControllerKey::builder().propagation_phase(gtk::PropagationPhase::Capture).build();
        let page = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, _, _, _| {
            if let Some(page) = page.upgrade() {
                page.touched.set(Some(Instant::now()));
            }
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
    }

    fn connect(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        self.view.on_arrived(move || {
            let Some(page) = weak.upgrade() else { return };
            page.empty.set(false);
            if page.home.borrow().is_none() {
                *page.home.borrow_mut() = Some(page.view.url());
            }
        });
        let weak = Rc::downgrade(self);
        self.view.on_ask(move |asked, decision| match weak.upgrade() {
            Some(page) => page.decide(asked, decision),
            None => decision.refuse(),
        });
        let weak = Rc::downgrade(self);
        self.view.on_new_window(move |url| {
            let weak = weak.clone();
            // Not while WebKit waits for a new window
            gtk::glib::idle_add_local_once(move || {
                if let Some(page) = weak.upgrade() {
                    // Like a middle click: the page with the list stays in front
                    page.open_window(&url, true);
                }
            });
        });
        self.view.on_crash(|| show_app_toast("The page stopped working. Reload opens it again."));
    }

    /// The tab is shown: open its page, if it is not open yet
    pub fn load(self: &Rc<Self>) {
        if let Some(url) = self.waiting.take() {
            self.block_then(move |page| page.view.open(&url));
        }
    }

    pub fn url(&self) -> String {
        if let Some(url) = self.waiting.borrow().clone() {
            return url;
        }
        let url = self.view.url();
        if url.starts_with("http") { url } else { self.site.borrow().url.clone() }
    }

    pub fn go_to_pinned(self: &Rc<Self>) {
        if let Some(pin) = self.pin.borrow().as_ref() {
            self.waiting.take();
            self.view.open(&pin.url);
        }
    }

    fn decide(self: &Rc<Self>, asked: webkit::Asked, decision: webkit::Decision) {
        let home = self.home.borrow().clone();
        let only_own = self.site.borrow().only_own;
        match asked {
            webkit::Asked::Visit { url, aside } => match sites::visit(&url, home.as_deref(), only_own) {
                Visit::Open if aside && self.was_touched() => {
                    decision.refuse();
                    self.open_tab(&url, true);
                }
                Visit::Open => decision.allow(),
                Visit::Magnet => {
                    decision.refuse();
                    self.add(AddSource::Link(torrenter_core::magnet::normalize_magnet(&url)));
                }
                Visit::Block => {
                    println!("🛡️ Blocked a link to another site");
                    decision.refuse();
                    self.close_if_empty();
                }
            },
            // There are no other windows: after a click the page opens in a tab, an ad nowhere
            webkit::Asked::Window { url, aside } => {
                decision.refuse();
                self.open_window(&url, aside);
            }
            webkit::Asked::Answer { url, mime, file_name, can_show } => {
                let answer = sites::Answer { url: &url, mime: &mime, file_name: &file_name, can_show };
                match sites::receive(&answer, home.as_deref(), only_own) {
                    Received::Show => decision.allow(),
                    Received::Torrent => {
                        self.torrent_coming.set(true);
                        decision.download();
                    }
                    Received::Block => {
                        decision.refuse();
                        self.close_if_empty();
                    }
                    Received::OtherFile => {
                        decision.refuse();
                        show_app_toast("Only torrents are downloaded here. Use your browser for other files.");
                        self.close_if_empty();
                    }
                }
            }
        }
    }

    fn open_window(self: &Rc<Self>, url: &str, aside: bool) {
        let home = self.home.borrow().clone();
        match sites::visit(url, home.as_deref(), self.site.borrow().only_own) {
            Visit::Open if url.starts_with("http") && self.was_touched() => self.open_tab(url, aside),
            Visit::Magnet => self.add(AddSource::Link(torrenter_core::magnet::normalize_magnet(url))),
            _ => println!("🛡️ Blocked a new window"),
        }
    }

    fn was_touched(&self) -> bool {
        self.touched.get().is_some_and(|at| at.elapsed() < CLICK_COUNTS)
    }

    fn open_tab(self: &Rc<Self>, url: &str, aside: bool) {
        if let Some(tabs) = self.tabs.upgrade() {
            tabs.open_link(self, url, !aside);
        }
    }

    /// The link of a new tab was a torrent or an ad: there is nothing to show in it
    fn close_if_empty(self: &Rc<Self>) {
        if self.empty.get() {
            let (tabs, page) = (self.tabs.clone(), Rc::downgrade(self));
            // Not while WebKit is still asking about this very page
            gtk::glib::idle_add_local_once(move || {
                if let (Some(tabs), Some(page)) = (tabs.upgrade(), page.upgrade()) {
                    tabs.close(&page);
                }
            });
        }
    }

    /// Add a torrent the user clicked on
    fn add(self: &Rc<Self>, source: AddSource) {
        let Some(window) = window() else { return };
        if self.was_touched() && window.visible_dialog().is_none() {
            // One click, one torrent
            self.touched.set(None);
            crate::ui::dialogs::choose_files::add_torrent(&window, source);
        } else {
            println!("🛡️ Ignored a torrent the page opened by itself");
        }
        self.close_if_empty();
    }

    pub fn receive_download(self: &Rc<Self>, download: webkit::Download) {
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
            let Some(page) = page.upgrade() else { return };
            if !accepted.get() {
                return page.close_if_empty();
            }
            let data = std::fs::read(&file).unwrap_or_default();
            let _ = std::fs::remove_file(&file);
            if sites::is_torrent_data(&data) {
                page.add(AddSource::Metainfo(base64::engine::general_purpose::STANDARD.encode(data)));
            } else {
                show_app_toast("The site did not send a torrent file");
                page.close_if_empty();
            }
        });
    }

    /// The shield was clicked (in any tab of this site)
    pub fn set_only_own(self: &Rc<Self>, only_own: bool) {
        self.site.borrow_mut().only_own = only_own;
        if self.waiting.borrow().is_none() {
            self.block_then(|page| page.view.reload());
        }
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
}
