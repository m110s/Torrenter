//! What a page may do (Linux: site_panel/page.rs): which addresses open, which are torrents,
//! and what goes to a new tab. WebView2 waits for these answers, so they never touch the window;
//! what should happen is sent as an [`Event`].

use futures::channel::mpsc::UnboundedSender;
use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};
use torrenter_core::magnet::normalize_magnet;
use torrenter_core::sites::{self, Visit};
use torrenter_core::transmission::AddSource;

/// A torrent is added only this soon after a click or a key in the page: never by the page alone
const CLICK_COUNTS: Duration = Duration::from_secs(10);

pub type TabId = u64;

#[cfg_attr(not(windows), allow(dead_code))]
pub enum Event {
    /// Title, address, loading or history changed
    Looks(Looks),
    /// Icon of the site (PNG)
    Icon(Vec<u8>),
    Torrent(AddSource),
    /// `aside` = behind the tab it was clicked in
    OpenTab { url: String, aside: bool },
    /// The link of a new tab was a torrent or an ad: there is nothing to show in it
    Empty,
    Message(&'static str),
    Key(Key),
}

#[derive(Debug, Clone, Default)]
pub struct Looks {
    pub title: String,
    pub url: String,
    pub loading: bool,
    pub back: bool,
    pub forward: bool,
}

/// Shortcuts pressed while the page has the keyboard
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(not(windows), allow(dead_code))]
pub enum Key {
    NewTab,
    CloseTab,
    NextTab,
    PreviousTab,
    ClosePanel,
}

pub struct Page {
    pub id: TabId,
    pub only_own: Cell<bool>,
    /// Own address of the site, once its first page arrived
    home: RefCell<Option<String>>,
    /// Opened by a click in another tab, and nothing to see in it yet
    empty: Cell<bool>,
    /// Something was shown: until then the panel draws its own background
    pub arrived: Cell<bool>,
    /// Last click or key in the page; `true` = middle click or Ctrl + click
    touched: Cell<Option<(Instant, bool)>>,
    /// That click may still open a tab: one click, one tab
    may_open: Cell<bool>,
    events: UnboundedSender<(TabId, Event)>,
}

#[cfg_attr(not(windows), allow(dead_code))]
impl Page {
    /// `opener` = the page with the link that was clicked
    pub fn new(id: TabId, only_own: bool, opener: Option<&Page>, events: UnboundedSender<(TabId, Event)>) -> Self {
        Page {
            id,
            only_own: Cell::new(only_own),
            home: RefCell::new(opener.and_then(|opener| opener.home.borrow().clone())),
            empty: Cell::new(opener.is_some()),
            arrived: Cell::new(false),
            // The click counts for the new tab and no longer for the old one
            touched: Cell::new(opener.and_then(|opener| opener.touched.take()).map(|(at, _)| (at, false))),
            may_open: Cell::new(false),
            events,
        }
    }

    pub fn send(&self, event: Event) {
        let _ = self.events.unbounded_send((self.id, event));
    }

    pub fn touch(&self, aside: bool) {
        self.touched.set(Some((Instant::now(), aside)));
        self.may_open.set(true);
    }

    fn was_touched(&self) -> bool {
        self.touched.get().is_some_and(|(at, _)| at.elapsed() < CLICK_COUNTS)
    }

    /// The first byte of a page arrived: its address is final
    pub fn arrive(&self, url: &str) {
        self.empty.set(false);
        self.arrived.set(true);
        if self.home.borrow().is_none() {
            *self.home.borrow_mut() = Some(url.to_string());
        }
    }

    /// May the page go to this address? A magnet link is added, and the page stays.
    pub fn visit(&self, url: &str, frame: bool) -> bool {
        match sites::visit(url, self.home.borrow().as_deref(), self.only_own.get()) {
            Visit::Open => true,
            Visit::Magnet => {
                self.add(AddSource::Link(normalize_magnet(url)));
                false
            }
            Visit::Block => {
                if !frame {
                    println!("🛡️ Blocked a link to another site");
                    self.close_if_empty();
                }
                false
            }
        }
    }

    /// There are no other windows: after a click the page opens in a tab, an ad nowhere
    pub fn open_window(&self, url: &str, aside: Option<bool>) {
        let aside = aside.unwrap_or(self.touched.get().is_some_and(|(_, aside)| aside));
        let visit = sites::visit(url, self.home.borrow().as_deref(), self.only_own.get());
        match visit {
            Visit::Open if url.starts_with("http") && self.was_touched() && self.may_open.take() => {
                self.send(Event::OpenTab { url: url.to_string(), aside })
            }
            Visit::Magnet => self.add(AddSource::Link(normalize_magnet(url))),
            _ => println!("🛡️ Blocked a new window"),
        }
    }

    /// May this part of the page load?
    pub fn load(&self, url: &str, looks: bool) -> bool {
        match (self.only_own.get(), self.home.borrow().as_deref()) {
            (true, Some(home)) => sites::may_load(url, home, looks),
            _ => true,
        }
    }

    /// Add a torrent the user clicked on
    pub fn add(&self, source: AddSource) {
        if self.was_touched() {
            // One click, one torrent
            self.touched.set(None);
            self.send(Event::Torrent(source));
        } else {
            println!("🛡️ Ignored a torrent the page opened by itself");
        }
        self.close_if_empty();
    }

    pub fn close_if_empty(&self) {
        if self.empty.get() {
            self.send(Event::Empty);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAGNET: &str = "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567";

    fn page() -> (Page, futures::channel::mpsc::UnboundedReceiver<(TabId, Event)>) {
        let (tx, rx) = futures::channel::mpsc::unbounded();
        let page = Page::new(1, true, None, tx);
        page.arrive("https://site.org/");
        (page, rx)
    }

    #[test]
    fn one_click_one_torrent() {
        let (page, mut events) = page();
        assert!(!page.visit(MAGNET, false));
        assert!(events.try_recv().is_err(), "the page opened it by itself");
        page.touch(false);
        assert!(!page.visit(MAGNET, false) && !page.visit(MAGNET, false));
        assert!(matches!(events.try_recv(), Ok((1, Event::Torrent(_)))));
        assert!(events.try_recv().is_err());
    }

    #[test]
    fn new_windows_become_tabs() {
        let (page, mut events) = page();
        page.open_window("https://site.org/a", None);
        assert!(events.try_recv().is_err(), "no click");
        page.touch(true);
        page.open_window("https://ads.example/", None);
        assert!(events.try_recv().is_err(), "an ad");
        page.open_window("https://site.org/a", None);
        assert!(matches!(events.try_recv(), Ok((_, Event::OpenTab { aside: true, .. }))));
        page.open_window("https://site.org/b", None);
        assert!(events.try_recv().is_err(), "one click, one tab");
        let tab = Page::new(2, true, Some(&page), page.events.clone());
        tab.open_window("https://site.org/popup", None);
        assert!(events.try_recv().is_err(), "the new tab opens nothing by itself");
    }

    #[test]
    fn a_tab_with_only_a_torrent_closes() {
        let (page, mut events) = page();
        page.touch(false);
        let tab = Page::new(2, true, Some(&page), page.events.clone());
        assert!(!tab.visit(MAGNET, false));
        assert!(matches!(events.try_recv(), Ok((2, Event::Torrent(_)))));
        assert!(matches!(events.try_recv(), Ok((2, Event::Empty))));
        assert!(!page.was_touched(), "the click moved to the new tab");
    }
}
