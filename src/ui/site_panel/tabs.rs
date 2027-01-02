//! The contents of the panel: header bar, tabs and the pages in them. A page is opened when its
//! tab is shown for the first time, so pinned tabs cost nothing until they are used.

use gtk::prelude::*;
use libadwaita::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use super::page::Page;
use super::{app_config, cache_dir, data_dir, open_in_browser, save, webkit, MIN_PANEL};
use torrenter_core::sites::{self, Site, Tab};

pub struct Tabs {
    pub session: webkit::Session,
    view: libadwaita::TabView,
    pages: RefCell<Vec<(libadwaita::TabPage, Rc<Page>)>>,
    title: libadwaita::Bin,
    back: gtk::Button,
    forward: gtk::Button,
    shield: gtk::ToggleButton,
    pin: gtk::ToggleButton,
    /// Tab under the open menu
    menu_tab: RefCell<Option<libadwaita::TabPage>>,
    /// The last tab was closed: the next time the panel starts anew
    forget: Cell<bool>,
}

/// An open tab, to open it again
#[derive(Clone)]
pub struct Left {
    pub tab: Tab,
    pub pin: Option<Tab>,
    pub shown: bool,
}

fn icon_button(icon: &str, tip: &str) -> gtk::Button {
    gtk::Button::builder().icon_name(icon).tooltip_text(tip).focus_on_click(false).build()
}

fn site(url: &str) -> Option<Site> {
    app_config()?.borrow().sites.iter().find(|site| site.url == url).cloned()
}

impl Tabs {
    /// The panel with these tabs (at least one)
    pub fn new(open: Vec<Left>) -> (Rc<Self>, gtk::Widget) {
        let toggle = |icon: &str, class: &str| {
            gtk::ToggleButton::builder().icon_name(icon).focus_on_click(false).css_classes([class]).build()
        };
        let tabs = Rc::new(Tabs {
            session: webkit::Session::new(&data_dir(), &cache_dir()),
            view: libadwaita::TabView::new(),
            pages: RefCell::default(),
            title: libadwaita::Bin::new(),
            back: icon_button("go-previous-symbolic", "Back"),
            forward: icon_button("go-next-symbolic", "Forward"),
            shield: toggle("torrenter-shield-symbolic", "site-shield"),
            pin: toggle("torrenter-pin-symbolic", "site-pin"),
            menu_tab: RefCell::default(),
            forget: Cell::new(false),
        });
        let widget = tabs.build();
        for left in &open {
            let Some(site) = site(&left.tab.site) else { continue };
            let (tab, page) = tabs.add(site, &left.tab.url, &left.tab.title, None);
            if left.pin.is_some() {
                *page.pin.borrow_mut() = left.pin.clone();
                tabs.view.set_page_pinned(&tab, true);
            }
            if left.shown {
                tabs.view.set_selected_page(&tab);
            }
        }
        tabs.connect();
        tabs.show_current();
        (tabs, widget)
    }

    /// Run with the tabs, as long as they exist
    fn with(self: &Rc<Self>, run: fn(&Rc<Self>)) -> impl Fn() + Clone + 'static {
        let weak = Rc::downgrade(self);
        move || {
            if let Some(tabs) = weak.upgrade() {
                run(&tabs);
            }
        }
    }

    fn build(self: &Rc<Self>) -> gtk::Widget {
        // On the left: on the right are the buttons of the window
        let close_button = icon_button("sidebar-show-right-symbolic", "Close the panel");
        close_button.connect_clicked(|_| super::close());
        let reload = icon_button("view-refresh-symbolic", "Reload");
        let browser = icon_button("adw-external-link-symbolic", "Open in your browser");
        let add = icon_button("tab-new-symbolic", "New tab");
        for (button, run) in [
            (&self.back, (|tabs| tabs.on_page(|page| page.view.back())) as fn(&Rc<Self>)),
            (&self.forward, |tabs| tabs.on_page(|page| page.view.forward())),
            (&reload, |tabs| tabs.on_page(|page| page.view.reload())),
            (&browser, |tabs| tabs.on_page(|page| open_in_browser(&page.url()))),
            (&add, |tabs| tabs.open_new()),
        ] {
            let run = self.with(run);
            button.connect_clicked(move |_| run());
        }
        let run = self.with(|tabs| tabs.set_only_own(tabs.shield.is_active()));
        self.shield.connect_clicked(move |_| run());
        let run = self.with(|tabs| {
            if let Some(tab) = tabs.view.selected_page() {
                tabs.set_pinned(&tab, tabs.pin.is_active());
            }
        });
        self.pin.connect_clicked(move |_| run());

        let header = libadwaita::HeaderBar::builder().show_start_title_buttons(false).title_widget(&self.title).build();
        header.pack_start(&close_button);
        header.pack_start(&self.back);
        header.pack_start(&self.forward);
        header.pack_start(&reload);
        header.pack_end(&browser);
        header.pack_end(&self.shield);

        // Always there, also for a single tab: the pin and the new tab live in it
        let end = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        for button in [self.pin.upcast_ref::<gtk::Widget>(), add.upcast_ref()] {
            button.add_css_class("flat");
            end.append(button);
        }
        let bar = libadwaita::TabBar::builder().view(&self.view).autohide(false).end_action_widget(&end).build();
        self.view.set_default_icon(&gtk::gio::ThemedIcon::new("torrenter-globe-symbolic"));
        // Alt + number stays with the page
        use libadwaita::TabViewShortcuts as Keys;
        self.view.set_shortcuts(
            Keys::CONTROL_TAB | Keys::CONTROL_SHIFT_TAB | Keys::CONTROL_PAGE_UP | Keys::CONTROL_PAGE_DOWN,
        );
        self.view.set_vexpand(true);

        let toolbar = libadwaita::ToolbarView::builder().content(&self.view).width_request(MIN_PANEL).build();
        toolbar.add_top_bar(&header);
        toolbar.add_top_bar(&bar);
        self.add_menu(&toolbar);

        let keys = gtk::EventControllerKey::builder().propagation_phase(gtk::PropagationPhase::Capture).build();
        let (new, close) = (self.with(|tabs| tabs.open_new()), self.with(|tabs| tabs.close_current()));
        keys.connect_key_pressed(move |_, key, _, modifiers| {
            use gtk::gdk::{Key, ModifierType};
            if modifiers & (ModifierType::CONTROL_MASK | ModifierType::SHIFT_MASK | ModifierType::ALT_MASK)
                != ModifierType::CONTROL_MASK
            {
                return gtk::glib::Propagation::Proceed;
            }
            match key {
                Key::t | Key::T => new(),
                Key::w | Key::W => close(),
                _ => return gtk::glib::Propagation::Proceed,
            }
            gtk::glib::Propagation::Stop
        });
        toolbar.add_controller(keys);
        toolbar.upcast()
    }

    fn connect(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        self.session.on_download(move |download| {
            let Some(tabs) = weak.upgrade() else { return };
            let page = tabs.pages.borrow().iter().map(|(_, page)| page.clone()).find(|page| download.is_from(&page.view));
            if let Some(page) = page {
                page.receive_download(download);
            }
        });
        let run = self.with(|tabs| tabs.show_current());
        self.view.connect_selected_page_notify(move |_| run());
        let run = self.with(|tabs| tabs.save_pins());
        self.view.connect_page_reordered(move |_, _, _| run());
        // Closing the last tab closes the panel
        let weak = Rc::downgrade(self);
        self.view.connect_close_page(move |view, tab| {
            let last = view.n_pages() == 1;
            view.close_page_finish(tab, !last);
            if let Some(tabs) = weak.upgrade().filter(|_| last) {
                tabs.forget.set(true);
                gtk::glib::idle_add_local_once(super::close);
            }
            gtk::glib::Propagation::Stop
        });
        let weak = Rc::downgrade(self);
        self.view.connect_page_detached(move |view, tab, _| {
            // A tab that is dragged comes back
            let Some(tabs) = weak.upgrade().filter(|_| !view.is_transferring_page()) else { return };
            let found = tabs.pages.borrow().iter().position(|(own, _)| own == tab);
            if let Some(index) = found {
                let (_, page) = tabs.pages.borrow_mut().remove(index);
                page.view.end();
            }
        });
    }

    /// Menu of a tab (right click)
    fn add_menu(self: &Rc<Self>, widget: &impl IsA<gtk::Widget>) {
        let menu = gtk::gio::Menu::new();
        let actions = gtk::gio::SimpleActionGroup::new();
        let items: [(&str, &str, fn(&Rc<Self>, &libadwaita::TabPage)); 5] = [
            ("pin", "Pin Tab", |tabs, tab| tabs.set_pinned(tab, true)),
            ("unpin", "Unpin Tab", |tabs, tab| tabs.set_pinned(tab, false)),
            ("back", "Back to the Pinned Page", |tabs, tab| {
                if let Some(page) = tabs.page_of(tab) {
                    tabs.view.set_selected_page(tab);
                    page.go_to_pinned();
                }
            }),
            ("close", "Close Tab", |tabs, tab| tabs.view.close_page(tab)),
            ("close-others", "Close Other Tabs", |tabs, tab| tabs.view.close_other_pages(tab)),
        ];
        for (name, label, run) in items {
            let item = gtk::gio::MenuItem::new(Some(label), Some(&format!("site-tab.{name}")));
            item.set_attribute_value("hidden-when", Some(&"action-disabled".to_variant()));
            menu.append_item(&item);
            let action = gtk::gio::SimpleAction::new(name, None);
            let weak = Rc::downgrade(self);
            action.connect_activate(move |_, _| {
                let Some(tabs) = weak.upgrade() else { return };
                let tab = tabs.menu_tab.borrow().clone();
                if let Some(tab) = tab {
                    run(&tabs, &tab);
                }
            });
            actions.add_action(&action);
        }
        widget.insert_action_group("site-tab", Some(&actions));
        self.view.set_menu_model(Some(&menu));
        let weak = Rc::downgrade(self);
        self.view.connect_setup_menu(move |view, tab| {
            // None = the menu is closed; its action runs after that
            let (Some(tabs), Some(tab)) = (weak.upgrade(), tab) else { return };
            *tabs.menu_tab.borrow_mut() = Some(tab.clone());
            let pinned = tab.is_pinned();
            let others = (0..view.n_pages()).map(|i| view.nth_page(i)).any(|other| !other.is_pinned() && &other != tab);
            for (name, enabled) in
                [("pin", !pinned), ("unpin", pinned), ("back", pinned), ("close", !pinned), ("close-others", others)]
            {
                if let Some(action) = actions.lookup_action(name).and_downcast::<gtk::gio::SimpleAction>() {
                    action.set_enabled(enabled);
                }
            }
        });
    }

    fn add(self: &Rc<Self>, site: Site, url: &str, title: &str, opener: Option<&Rc<Page>>) -> (libadwaita::TabPage, Rc<Page>) {
        let name = site.name();
        let page = Page::new(self, site, url, opener);
        let parent = opener.and_then(|opener| self.tab_of(opener));
        let tab = self.view.add_page(&page.widget, parent.as_ref());
        tab.set_title(if title.is_empty() { &name } else { title });
        self.pages.borrow_mut().push((tab.clone(), page.clone()));

        let weak_tab = tab.downgrade();
        self.session.icon(url, move |icon| {
            if let Some(tab) = weak_tab.upgrade().filter(|tab| tab.icon().is_none()) {
                tab.set_icon(Some(&icon));
            }
        });
        let (weak_tab, weak_page) = (tab.downgrade(), Rc::downgrade(&page));
        page.view.on_looks_change(move || {
            let (Some(tab), Some(page)) = (weak_tab.upgrade(), weak_page.upgrade()) else { return };
            tab.set_loading(page.view.is_loading());
            if let Some(title) = page.view.title() {
                tab.set_title(&title);
            }
            if let Some(icon) = page.view.icon() {
                tab.set_icon(Some(&icon));
            }
        });
        let run = self.with(|tabs| tabs.update_history());
        page.view.on_history_change(run);
        (tab, page)
    }

    fn page_of(&self, tab: &libadwaita::TabPage) -> Option<Rc<Page>> {
        self.pages.borrow().iter().find(|(own, _)| own == tab).map(|(_, page)| page.clone())
    }

    fn tab_of(&self, page: &Rc<Page>) -> Option<libadwaita::TabPage> {
        self.pages.borrow().iter().find(|(_, own)| Rc::ptr_eq(own, page)).map(|(tab, _)| tab.clone())
    }

    /// Tabs in the order they are shown
    fn in_order(&self) -> Vec<(libadwaita::TabPage, Rc<Page>)> {
        (0..self.view.n_pages())
            .map(|i| self.view.nth_page(i))
            .filter_map(|tab| self.page_of(&tab).map(|page| (tab, page)))
            .collect()
    }

    fn current(&self) -> Option<Rc<Page>> {
        self.view.selected_page().and_then(|tab| self.page_of(&tab))
    }

    fn on_page(&self, run: fn(&Rc<Page>)) {
        if let Some(page) = self.current() {
            run(&page);
        }
    }

    /// Another tab is shown
    fn show_current(self: &Rc<Self>) {
        let Some(page) = self.current() else { return };
        page.load();
        if let Some(config) = app_config() {
            config.borrow_mut().last_site = page.site.borrow().url.clone();
        }
        self.update_history();
        self.update_buttons();
        self.show_title();
    }

    fn update_history(&self) {
        let (back, forward) = self.current().map_or((false, false), |page| page.view.can_go());
        self.back.set_sensitive(back);
        self.forward.set_sensitive(forward);
    }

    fn update_buttons(&self) {
        let only_own = self.current().is_some_and(|page| page.site.borrow().only_own);
        self.shield.set_active(only_own);
        self.shield.set_tooltip_text(Some(sites::shield_tip(only_own)));
        let pinned = self.view.selected_page().is_some_and(|tab| tab.is_pinned());
        self.pin.set_active(pinned);
        self.pin.set_tooltip_text(Some(if pinned { "Unpin this tab" } else { "Pin this tab, so it is always here" }));
    }

    /// Name of the site, or a list of them when there are more
    pub fn show_title(self: &Rc<Self>) {
        let Some(page) = self.current() else { return };
        let all = app_config().map(|c| c.borrow().sites.clone()).unwrap_or_default();
        if all.len() < 2 {
            let title = libadwaita::WindowTitle::new(&page.site.borrow().name(), "");
            return self.title.set_child(Some(&title));
        }
        let names: Vec<String> = all.iter().map(Site::name).collect();
        let list = gtk::DropDown::from_strings(&names.iter().map(String::as_str).collect::<Vec<_>>());
        list.add_css_class("flat");
        list.set_tooltip_text(Some("Choose a site"));
        list.set_selected(all.iter().position(|s| s.url == page.site.borrow().url).unwrap_or(0) as u32);
        let weak = Rc::downgrade(self);
        list.connect_selected_notify(move |list| {
            if let (Some(tabs), Some(site)) = (weak.upgrade(), all.get(list.selected() as usize)) {
                let url = site.url.clone();
                // The list goes away with its tab: not while it is still telling about the choice
                gtk::glib::idle_add_local_once(move || tabs.choose_site(&url));
            }
        });
        self.title.set_child(Some(&list));
    }

    /// Chosen in the title: the tab with this site, or a new one
    fn choose_site(self: &Rc<Self>, url: &str) {
        let open = self.in_order().into_iter().find(|(_, page)| page.site.borrow().url == url);
        let tab = match (open, site(url)) {
            (Some((tab, _)), _) => tab,
            (None, Some(site)) => self.add(site, url, "", None).0,
            (None, None) => return,
        };
        self.view.set_selected_page(&tab);
    }

    /// New tab with the first page of the same site
    fn open_new(self: &Rc<Self>) {
        let Some(site) = self.current().and_then(|page| site(&page.site.borrow().url)) else { return };
        let url = site.url.clone();
        let (tab, _) = self.add(site, &url, "", None);
        self.view.set_selected_page(&tab);
    }

    /// A link that was clicked in `opener`
    pub fn open_link(self: &Rc<Self>, opener: &Rc<Page>, url: &str, show: bool) {
        let site = opener.site.borrow().clone();
        let (tab, page) = self.add(site, url, "", Some(opener));
        if show {
            self.view.set_selected_page(&tab);
        } else {
            page.load();
        }
    }

    pub fn close(&self, page: &Rc<Page>) {
        if let Some(tab) = self.tab_of(page) {
            self.view.close_page(&tab);
        }
    }

    /// Ctrl+W; a pinned tab stays until it is unpinned
    fn close_current(&self) {
        if let Some(tab) = self.view.selected_page().filter(|tab| !tab.is_pinned()) {
            self.view.close_page(&tab);
        }
    }

    fn set_pinned(self: &Rc<Self>, tab: &libadwaita::TabPage, pinned: bool) {
        let Some(page) = self.page_of(tab) else { return };
        *page.pin.borrow_mut() = pinned.then(|| self.describe(tab, &page));
        self.view.set_page_pinned(tab, pinned);
        self.save_pins();
        self.update_buttons();
    }

    fn describe(&self, tab: &libadwaita::TabPage, page: &Page) -> Tab {
        Tab { site: page.site.borrow().url.clone(), url: page.url(), title: tab.title().to_string() }
    }

    fn save_pins(&self) {
        if let Some(config) = app_config() {
            let pins = self.in_order().iter().filter_map(|(_, page)| page.pin.borrow().clone()).collect();
            config.borrow_mut().pinned_tabs = pins;
            save(&config);
        }
    }

    fn set_only_own(self: &Rc<Self>, only_own: bool) {
        let Some(url) = self.current().map(|page| page.site.borrow().url.clone()) else { return };
        if let Some(config) = app_config() {
            if let Some(site) = config.borrow_mut().sites.iter_mut().find(|s| s.url == url) {
                site.only_own = only_own;
            }
            save(&config);
        }
        for (_, page) in self.in_order() {
            if page.site.borrow().url == url {
                page.set_only_own(only_own);
            }
        }
        self.update_buttons();
    }

    /// Close the tabs of sites that were removed. False = none is left.
    pub fn keep_sites(self: &Rc<Self>, sites: &[Site]) -> bool {
        let (stay, go): (Vec<_>, Vec<_>) =
            self.in_order().into_iter().partition(|(_, page)| sites.iter().any(|s| s.url == page.site.borrow().url));
        if stay.is_empty() {
            return false;
        }
        for (tab, _) in go {
            self.view.set_page_pinned(&tab, false);
            self.view.close_page(&tab);
        }
        self.show_title();
        true
    }

    /// What is open, to open it again with the panel
    pub fn left(&self) -> Vec<Left> {
        if self.forget.get() {
            return Vec::new();
        }
        let shown = self.view.selected_page();
        self.in_order()
            .iter()
            .map(|(tab, page)| Left {
                tab: self.describe(tab, page),
                pin: page.pin.borrow().clone(),
                shown: shown.as_ref() == Some(tab),
            })
            .collect()
    }

    /// End the processes of all pages
    pub fn end(&self) {
        self.pages.borrow().iter().for_each(|(_, page)| page.view.end());
    }
}
