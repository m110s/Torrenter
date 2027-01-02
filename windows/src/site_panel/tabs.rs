//! The contents of the panel: title bar, tabs and the page (Linux: site_panel/tabs.rs). A page
//! is opened when its tab is shown for the first time, so pinned tabs cost nothing until then.

use super::page::{Event, Key, Looks, Page, TabId};
use super::web::{self, Place, View};
use super::{Panel, change_config};
use crate::fluent::{Fluent, fluent, glyph, glyph_sized, icon, s};
use crate::icons::{self, Svg};
use crate::widgets::{Tip as _, menu_item};
use crate::{AppView, HEADER_HEIGHT, title_bar_button};
use gpui_kit::component::menu::PopupMenu;
use gpui_kit::component::notification::Notification;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{Sizable as _, TitleBar, WindowExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use torrenter_core::sites::{self, Open, Site, Tab};

const STRIP_HEIGHT: f32 = 40.;

pub struct SiteTab {
    pub page: Rc<Page>,
    /// `Site::url`
    pub site: String,
    name: String,
    looks: Looks,
    icon: Option<Arc<Image>>,
    /// Opens when the tab is shown for the first time
    waiting: Option<String>,
    /// Pinned: the page it was pinned on
    pub pin: Option<Tab>,
    pub view: Option<Rc<View>>,
}

/// Tab being dragged
#[derive(Clone)]
struct DraggedTab {
    id: TabId,
    title: SharedString,
}

impl Render for DraggedTab {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let f = fluent(cx).clone();
        div()
            .max_w(s(200.))
            .px(s(12.))
            .py(s(6.))
            .rounded(px(6.))
            .bg(f.card)
            .border_1()
            .border_color(f.stroke)
            .shadow_md()
            .font_family(crate::fluent::ui_font())
            .text_color(f.text1)
            .truncate()
            .child(self.title.clone())
    }
}

/// Icon of a site, kept so that a pinned tab has it before its page opens
fn icon_file(site: &str) -> PathBuf {
    let name = Site::parse(site).map(|site| site.name()).unwrap_or_default();
    sites::data_dir().join("icons").join(format!("{}.png", name.replace(':', "_")))
}

impl SiteTab {
    pub fn url(&self) -> String {
        let shown = Some(&self.looks.url).filter(|url| url.starts_with("http"));
        self.waiting.as_ref().or(shown).unwrap_or(&self.site).clone()
    }

    fn title(&self) -> String {
        if self.looks.title.is_empty() { self.name.clone() } else { self.looks.title.clone() }
    }

    fn describe(&self) -> Tab {
        Tab { site: self.site.clone(), url: self.url(), title: self.title() }
    }
}

impl Panel {
    pub fn current(&self) -> Option<&SiteTab> {
        self.tabs.iter().find(|tab| tab.page.id == self.shown)
    }

    pub fn view(&self) -> Option<&Rc<View>> {
        self.current()?.view.as_ref()
    }

    fn tab(&mut self, id: TabId) -> Option<&mut SiteTab> {
        self.tabs.iter_mut().find(|tab| tab.page.id == id)
    }

    pub fn open_tabs(&self) -> Vec<Open> {
        self.tabs.iter().map(|tab| Open { tab: tab.describe(), pin: tab.pin.clone(), shown: tab.page.id == self.shown }).collect()
    }

    /// Tab at the end, or behind the one with the link that was clicked
    pub fn add(&mut self, site: &Site, url: &str, title: &str, opener: Option<TabId>) -> TabId {
        let id = self.next_id;
        self.next_id += 1;
        let after = opener.and_then(|opener| self.tabs.iter().position(|tab| tab.page.id == opener));
        let page = Page::new(id, site.only_own, after.map(|at| &*self.tabs[at].page), self.events.clone());
        let tab = SiteTab {
            page: Rc::new(page),
            site: site.url.clone(),
            name: site.name(),
            looks: Looks { title: title.to_string(), ..Default::default() },
            icon: std::fs::read(icon_file(&site.url)).ok().map(|png| Arc::new(Image::from_bytes(ImageFormat::Png, png))),
            waiting: Some(url.to_string()),
            pin: None,
            view: None,
        };
        // Not between the pinned ones
        let pinned = self.tabs.iter().filter(|tab| tab.pin.is_some()).count();
        self.tabs.insert(after.map_or(self.tabs.len(), |at| (at + 1).max(pinned)), tab);
        id
    }

    fn save_pins(&self) {
        let pins: Vec<Tab> = self.tabs.iter().filter_map(|tab| tab.pin.clone()).collect();
        change_config(|c| c.pinned_tabs = pins);
    }
}

impl AppView {
    fn site_tabs(&self) -> &[SiteTab] {
        self.site_panel.panel.as_ref().map_or(&[], |panel| &panel.tabs)
    }

    pub fn site_event(&mut self, id: TabId, event: Event, window: &mut Window, cx: &mut Context<Self>) {
        let Some(panel) = self.site_panel.panel.as_mut().filter(|panel| !panel.closing()) else { return };
        match event {
            Event::Looks(looks) => {
                if let Some(tab) = panel.tab(id) {
                    tab.looks = looks;
                }
            }
            Event::Icon(png) => {
                if let Some(tab) = panel.tab(id) {
                    let file = icon_file(&tab.site);
                    let _ = file.parent().map(std::fs::create_dir_all);
                    let _ = std::fs::write(file, &png);
                    tab.icon = Some(Arc::new(Image::from_bytes(ImageFormat::Png, png)));
                }
            }
            Event::Torrent(source) => {
                if !window.has_active_dialog(cx) {
                    self.add_torrent(source, window, cx);
                }
            }
            Event::OpenTab { url, aside } => {
                let Some(site) = panel.tab(id).map(|tab| tab.site.clone()) else { return };
                let Some(site) = self.site_panel.sites.iter().find(|s| s.url == site) else { return };
                let tab = panel.add(site, &url, "", Some(id));
                if aside { self.load_site_tab(tab, window, cx) } else { self.show_site_tab(tab, window, cx) }
            }
            Event::Empty => self.remove_site_tab(id, window, cx),
            Event::Message(text) => crate::widgets::notify(Notification::info(text), false, window, cx),
            Event::Key(key) => self.site_key(key, window, cx),
        }
        cx.notify();
    }

    pub fn site_key(&mut self, key: Key, window: &mut Window, cx: &mut Context<Self>) {
        if !self.site_panel.is_open() || self.settings.is_some() || window.has_active_dialog(cx) {
            return;
        }
        match key {
            Key::NewTab => self.new_site_tab(window, cx),
            Key::CloseTab => {
                let current = self.site_panel.panel.as_ref().and_then(Panel::current);
                // A pinned tab stays until it is unpinned
                if let Some(id) = current.filter(|tab| tab.pin.is_none()).map(|tab| tab.page.id) {
                    self.remove_site_tab(id, window, cx);
                }
            }
            Key::NextTab | Key::PreviousTab => {
                let Some(panel) = &self.site_panel.panel else { return };
                let count = panel.tabs.len();
                let at = panel.tabs.iter().position(|tab| tab.page.id == panel.shown).unwrap_or(0);
                let next = (at + if key == Key::NextTab { 1 } else { count - 1 }) % count;
                let id = panel.tabs[next].page.id;
                self.show_site_tab(id, window, cx);
            }
            Key::ClosePanel => self.close_site_panel(window, cx),
        }
    }

    pub fn show_site_tab(&mut self, id: TabId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(panel) = &mut self.site_panel.panel else { return };
        let before = (panel.shown != id).then(|| panel.view().cloned()).flatten();
        let typing = before.is_some() && panel.host.as_ref().is_some_and(|host| host.has_keyboard());
        panel.shown = id;
        panel.keyboard = None;
        match panel.view() {
            Some(view) => {
                view.show(true);
                if typing {
                    view.focus();
                }
            }
            // Until the page is there the window has it, or the shortcuts would go nowhere
            None if typing => {
                panel.keyboard = Some(id);
                web::focus_main(window);
            }
            None => {}
        }
        if let Some(view) = before {
            view.show(false);
        }
        if let Some(site) = panel.current().map(|tab| tab.site.clone()) {
            change_config(|c| c.last_site = site);
        }
        self.load_site_tab(id, window, cx);
        cx.notify();
    }

    /// Open the page of a tab, if it is not open yet
    fn load_site_tab(&mut self, id: TabId, window: &mut Window, cx: &mut Context<Self>) {
        let dark = self.dark;
        let Some(panel) = &mut self.site_panel.panel else { return };
        // Not started yet: it loads the shown tab when it is
        let Some(host) = panel.host.clone() else { return };
        let Some(tab) = panel.tab(id) else { return };
        let (Some(url), page) = (tab.waiting.take(), tab.page.clone()) else { return };
        tab.looks.url = url.clone();
        cx.spawn_in(window, async move |this, cx| {
            let view = View::new(&host, page, dark).await;
            drop(host);
            let _ = this.update_in(cx, |this, window, cx| {
                let visible = this.settings.is_none();
                let Some(panel) = &mut this.site_panel.panel else { return };
                let shown = panel.shown == id && visible;
                let typing = panel.keyboard.take_if(|keyboard| *keyboard == id).is_some() && shown;
                let Some(tab) = panel.tab(id) else { return };
                match view {
                    Some(view) => {
                        view.show(shown);
                        view.open(&url);
                        if typing {
                            view.focus();
                        }
                        tab.view = Some(Rc::new(view));
                    }
                    None => {
                        tab.waiting = Some(url);
                        crate::widgets::notify(Notification::error("The page cannot open"), true, window, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Settings cover the window: the page must not stay above them
    pub fn show_site_page(&self, visible: bool) {
        let Some(panel) = &self.site_panel.panel else { return };
        if let Some(view) = panel.view() {
            view.show(visible);
        }
        if let Some(host) = &panel.host {
            host.show(visible);
        }
    }

    pub fn remove_site_tab(&mut self, id: TabId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(panel) = self.site_panel.panel.as_mut().filter(|panel| !panel.closing()) else { return };
        let Some(at) = panel.tabs.iter().position(|tab| tab.page.id == id) else { return };
        if panel.tabs.len() == 1 {
            // The last tab takes the panel with it, and the next time it starts anew
            self.close_site_panel(window, cx);
            self.site_panel.left.clear();
            return;
        }
        let tab = panel.tabs.remove(at);
        let next = panel.tabs[at.min(panel.tabs.len() - 1)].page.id;
        if tab.pin.is_some() {
            panel.save_pins();
        }
        if panel.shown == id {
            self.show_site_tab(next, window, cx);
        }
        cx.spawn(async move |_, _| drop(tab)).detach();
        cx.notify();
    }

    /// The first page of the same site
    fn new_site_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(panel) = &mut self.site_panel.panel else { return };
        let Some(site) = panel.current().and_then(|tab| self.site_panel.sites.iter().find(|site| site.url == tab.site)) else { return };
        let id = panel.add(site, &site.url, "", None);
        self.show_site_tab(id, window, cx);
    }

    /// Chosen in the title: the tab with this site, or a new one
    fn choose_site(&mut self, site: &Site, window: &mut Window, cx: &mut Context<Self>) {
        let Some(panel) = &mut self.site_panel.panel else { return };
        let open = panel.tabs.iter().find(|tab| tab.site == site.url).map(|tab| tab.page.id);
        let id = open.unwrap_or_else(|| panel.add(site, &site.url, "", None));
        self.show_site_tab(id, window, cx);
    }

    fn pin_site_tab(&mut self, id: TabId, pin: bool, cx: &mut Context<Self>) {
        let Some(panel) = &mut self.site_panel.panel else { return };
        let Some(at) = panel.tabs.iter().position(|tab| tab.page.id == id) else { return };
        let mut tab = panel.tabs.remove(at);
        tab.pin = pin.then(|| tab.describe());
        // The pinned ones come first
        let pinned = panel.tabs.iter().filter(|tab| tab.pin.is_some()).count();
        panel.tabs.insert(pinned, tab);
        panel.save_pins();
        cx.notify();
    }

    fn move_site_tab(&mut self, id: TabId, to: TabId, cx: &mut Context<Self>) {
        let Some(panel) = &mut self.site_panel.panel else { return };
        let at = |id: TabId| panel.tabs.iter().position(|tab| tab.page.id == id);
        let (Some(from), Some(to)) = (at(id), at(to)) else { return };
        // Pinned tabs stay among themselves
        if panel.tabs[from].pin.is_some() == panel.tabs[to].pin.is_some() {
            let tab = panel.tabs.remove(from);
            panel.tabs.insert(to, tab);
            panel.save_pins();
            cx.notify();
        }
    }

    /// The shield: for every tab of this site, and remembered
    fn toggle_shield(&mut self, cx: &mut Context<Self>) {
        let Some(panel) = &self.site_panel.panel else { return };
        let Some((site, only_own)) = panel.current().map(|tab| (tab.site.clone(), !tab.page.only_own.get())) else { return };
        for tab in panel.tabs.iter().filter(|tab| tab.site == site) {
            tab.page.only_own.set(only_own);
            if let Some(view) = &tab.view {
                view.reload();
            }
        }
        if let Some(site) = self.site_panel.sites.iter_mut().find(|s| s.url == site) {
            site.only_own = only_own;
        }
        let all = self.site_panel.sites.clone();
        change_config(|c| c.sites = all);
        cx.notify();
    }

    fn open_tab_menu(&mut self, id: TabId, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.site_tabs().iter().find(|tab| tab.page.id == id) else { return };
        let pinned = tab.pin.is_some();
        let others = self.site_tabs().iter().any(|tab| tab.pin.is_none() && tab.page.id != id);
        let view = cx.weak_entity();
        let menu = PopupMenu::build(window, cx, move |menu, _, _| {
            let item = |label: &'static str, run: fn(&mut AppView, TabId, &mut Window, &mut Context<AppView>)| {
                let view = view.clone();
                menu_item(label).on_click(move |_, window, cx| {
                    let _ = view.update(cx, |this, cx| run(this, id, window, cx));
                })
            };
            let menu = menu.min_w(px(200.));
            let menu = if pinned {
                menu.item(item("Unpin tab", |this, id, _, cx| this.pin_site_tab(id, false, cx))).item(item(
                    "Back to the pinned page",
                    |this, id, window, cx| {
                        this.show_site_tab(id, window, cx);
                        let tab = this.site_tabs().iter().find(|tab| tab.page.id == id);
                        if let Some((view, pin)) = tab.and_then(|tab| tab.view.as_ref().zip(tab.pin.as_ref())) {
                            view.open(&pin.url);
                        }
                    },
                ))
            } else {
                menu.item(item("Pin tab", |this, id, _, cx| this.pin_site_tab(id, true, cx)))
                    .item(item("Close tab", |this, id, window, cx| this.remove_site_tab(id, window, cx)))
            };
            menu.when(others, |menu| {
                menu.item(item("Close other tabs", |this, id, window, cx| {
                    let others: Vec<TabId> =
                        this.site_tabs().iter().filter(|tab| tab.pin.is_none() && tab.page.id != id).map(|tab| tab.page.id).collect();
                    others.into_iter().for_each(|id| this.remove_site_tab(id, window, cx));
                }))
            })
        });
        self.open_menu(menu, position, window, cx);
    }

    fn open_site_menu(&mut self, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let (all, view) = (self.site_panel.sites.clone(), cx.weak_entity());
        let current = self.site_panel.panel.as_ref().and_then(Panel::current).map(|tab| tab.site.clone()).unwrap_or_default();
        let menu = PopupMenu::build(window, cx, move |menu, _, _| {
            all.into_iter().fold(menu.min_w(px(180.)), |menu, site| {
                let view = view.clone();
                let item = menu_item(site.name()).checked(site.url == current);
                menu.item(item.on_click(move |_, window, cx| {
                    let _ = view.update(cx, |this, cx| this.choose_site(&site, window, cx));
                }))
            })
        });
        self.open_menu(menu, position, window, cx);
    }

    // ── Drawing ─────────────────────────────────────────────────────────────

    /// The globe, in both kinds of the title bar; hidden while there are no sites
    pub fn globe_button(&self, f: &Fluent, cx: &mut Context<Self>) -> Option<AnyElement> {
        let tip = match self.site_panel.sites.as_slice() {
            [] => return None,
            _ if self.site_panel.is_open() => "Close the site".to_string(),
            [site] => format!("Open {}", site.name()),
            _ => "Open a torrent site".to_string(),
        };
        let globe = glyph(icon::GLOBE).when(self.site_panel.is_open(), |g| g.text_color(f.accent));
        Some(title_bar_button("sites", globe, tip, cx.listener(|this, _, window, cx| this.toggle_site_panel(window, cx))))
    }

    /// Everything right of the list
    pub fn render_site_panel(&self, f: &Fluent, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let panel = self.site_panel.panel.as_ref().filter(|_| self.site_panel_visible())?;
        let tab = panel.current()?;
        let list = self.list_area(window);
        let full = panel.slide.as_ref().map(|slide| px(slide.full));
        let arrived = tab.view.is_some() && tab.page.arrived.get();
        let page = panel.host.clone().zip(tab.view.clone());
        let place = canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                let Some((host, view)) = page else { return };
                let px = |value: Pixels| (f32::from(value) * window.scale_factor()).round() as i32;
                let (left, right) = (px(bounds.left()), px(bounds.right()));
                // Behind the list while the panel slides
                let x = left.max((list * window.scale_factor()).round() as i32);
                let place = Place { x, y: px(bounds.top()), width: right - x, height: px(bounds.size.height), full: right - left };
                host.place(place);
                view.fit(place);
            },
        )
        .size_full();
        let inner = div()
            .absolute()
            .top_0()
            .bottom_0()
            .right_0()
            .map(|d| match full {
                Some(full) => d.w(full),
                None => d.left_0(),
            })
            .flex()
            .flex_col()
            .border_l_1()
            .border_color(f.stroke)
            .child(self.render_site_header(panel, tab, f, cx))
            .child(self.render_tab_strip(panel, tab, f, cx))
            // Nothing is painted over the page: it is under the window and shows through
            .child(div().flex_1().min_h_0().when(!arrived, |d| d.bg(f.layer_solid)).child(place));
        Some(
            div()
                .flex_1()
                .min_w_0()
                .h_full()
                .relative()
                .overflow_hidden()
                .child(inner)
                .when(panel.slide.is_none(), |d| d.child(self.render_site_handle(f, cx)))
                .into_any_element(),
        )
    }

    /// Left edge of the panel; dragging it gives room to the list or to the site. Only next to
    /// the title bar and the tabs: lower the page has the mouse, and there the edge belongs to
    /// the list (`render_list_handle`).
    fn render_site_handle(&self, f: &Fluent, cx: &mut Context<Self>) -> impl IntoElement {
        site_handle("site-handle", f, cx).left(px(-1.)).top_0().h(s(HEADER_HEIGHT + STRIP_HEIGHT))
    }

    /// The same edge along the list
    pub fn render_list_handle(&self, f: &Fluent, cx: &mut Context<Self>) -> Option<AnyElement> {
        let panel = self.site_panel.panel.as_ref().filter(|_| self.site_panel_visible())?;
        panel.slide.is_none().then(|| site_handle("list-handle", f, cx).right_0().top_0().bottom_0().into_any_element())
    }

    pub fn drag_site_handle(&mut self, x: Pixels, window: &Window, cx: &mut Context<Self>) {
        let widest = super::viewport(window) - super::MIN_PANEL;
        if let Some(panel) = self.site_panel.panel.as_mut().filter(|panel| panel.dragging) {
            panel.list_width = f32::from(x).min(widest).max(super::MIN_LIST);
            cx.notify();
        }
    }

    pub fn drop_site_handle(&mut self) {
        if let Some(panel) = &mut self.site_panel.panel {
            panel.dragging = false;
        }
    }

    pub fn is_dragging_site_handle(&self) -> bool {
        self.site_panel.panel.as_ref().is_some_and(|panel| panel.dragging)
    }

    fn render_site_header(&self, panel: &Panel, tab: &SiteTab, f: &Fluent, cx: &mut Context<Self>) -> Div {
        let only_own = tab.page.only_own.get();
        let on_view = |run: fn(&View)| {
            cx.listener(move |this: &mut AppView, _: &MouseDownEvent, _: &mut Window, _: &mut Context<AppView>| {
                if let Some(view) = this.site_panel.panel.as_ref().and_then(Panel::view) {
                    run(view);
                }
            })
        };
        let side = |svg: Svg| img(icons::image(svg, f.text1)).size(s(16.));
        let quiet = |ch: char, on: bool| glyph(ch).when(!on, |g| g.text_color(f.text3));
        let many = self.site_panel.sites.len() > 1;
        let title = div()
            .id("site-title")
            .min_w_0()
            .flex()
            .items_center()
            .gap(s(6.))
            .text_base()
            .font_weight(FontWeight::BOLD)
            .text_color(f.text2)
            .child(div().min_w_0().truncate().child(tab.name.clone()))
            .when(many, |d| {
                let hover = f.subtle_hover;
                d.px(s(8.))
                    .py(s(4.))
                    .rounded(px(4.))
                    .hover(move |d| d.bg(hover))
                    .tip_opt((!self.menu_open).then_some("Choose a site"))
                    .child(glyph_sized(icon::CHEVRON_DOWN, 9.))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, e: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            let below = point(e.position.x - px(60.), e.position.y + px(20.));
                            this.open_site_menu(below, window, cx);
                        }),
                    )
            });
        div().flex_none().child(
            TitleBar::new()
                .pl_0()
                .bg(f.layer)
                .h(s(HEADER_HEIGHT))
                .border_b_0()
                .child(
                    div()
                        .flex_none()
                        .h_full()
                        .flex()
                        .items_center()
                        .pl(s(6.))
                        // On the left: on the right are the buttons of the window
                        .child(title_bar_button(
                            "close-site-panel",
                            side(Svg::SidebarRight),
                            "Close the panel",
                            cx.listener(|this, _, window, cx| this.close_site_panel(window, cx)),
                        ))
                        .child(title_bar_button("site-back", quiet(icon::BACK, tab.looks.back), "Back", on_view(View::back)))
                        .child(title_bar_button("site-forward", quiet(icon::FORWARD, tab.looks.forward), "Forward", on_view(View::forward)))
                        .child(title_bar_button("site-reload", glyph(icon::REFRESH), "Reload", on_view(View::reload))),
                )
                .child(div().flex_1().min_w_0().h_full().flex().items_center().justify_center().px(s(8.)).child(title))
                .child(
                    div()
                        .flex_none()
                        .h_full()
                        .flex()
                        .items_center()
                        .pr(s(8.))
                        .child(title_bar_button(
                            "site-shield",
                            glyph(icon::SHIELD).when(only_own, |g| g.text_color(f.accent)),
                            sites::shield_tip(only_own),
                            cx.listener(|this, _, _, cx| this.toggle_shield(cx)),
                        ))
                        .child(title_bar_button(
                            "site-browser",
                            glyph(icon::OPEN_OUT),
                            "Open in your browser",
                            cx.listener(|this, _, _, cx| {
                                if let Some(tab) = this.site_panel.panel.as_ref().and_then(Panel::current) {
                                    cx.open_url(&tab.url());
                                }
                            }),
                        )),
                ),
        )
        .when(panel.slide.is_some(), |d| d.overflow_hidden())
    }

    fn render_tab_strip(&self, panel: &Panel, current: &SiteTab, f: &Fluent, cx: &mut Context<Self>) -> impl IntoElement {
        let pinned = current.pin.is_some();
        let id = current.page.id;
        let button = |id: &'static str, icon: Div, tip: &'static str| {
            let hover = f.subtle_hover;
            div()
                .id(id)
                .flex_none()
                .size(s(30.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(4.))
                .hover(move |d| d.bg(hover))
                .tip(tip)
                .child(icon)
        };
        let pin_tip = if pinned { "Unpin this tab" } else { "Pin this tab, so it is always here" };
        let pin_icon = if pinned { glyph(icon::PINNED).text_color(f.accent) } else { glyph(icon::PIN) };
        div()
            .id("site-tabs")
            .flex_none()
            .h(s(STRIP_HEIGHT))
            .px(s(6.))
            .flex()
            .items_center()
            .gap(s(4.))
            .bg(f.layer)
            .border_b_1()
            .border_color(f.stroke)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(s(4.))
                    .overflow_hidden()
                    .children(panel.tabs.iter().map(|tab| self.render_tab(tab, tab.page.id == id, f, cx))),
            )
            .child(button("site-pin", pin_icon, pin_tip).on_click(cx.listener(move |this, _, _, cx| this.pin_site_tab(id, !pinned, cx))))
            .child(button("site-new", glyph(icon::ADD), "New tab (Ctrl+T)").on_click(cx.listener(|this, _, window, cx| this.new_site_tab(window, cx))))
    }

    fn render_tab(&self, tab: &SiteTab, shown: bool, f: &Fluent, cx: &mut Context<Self>) -> AnyElement {
        let id = tab.page.id;
        let pinned = tab.pin.is_some();
        let title: SharedString = tab.title().into();
        let group = SharedString::from(format!("site-tab-{id}"));
        let (hover, drop_color) = (f.subtle_hover, f.accent.opacity(0.15));
        let picture = match &tab.icon {
            // Also while the browser is only starting
            _ if tab.looks.loading || (tab.waiting.is_none() && tab.view.is_none()) => Spinner::new().color(f.accent).with_size(px(14.)).into_any_element(),
            Some(icon) => img(icon.clone()).size(s(16.)).into_any_element(),
            None => glyph(icon::GLOBE).text_color(f.text2).into_any_element(),
        };
        div()
            .id(("site-tab", id))
            .group(group.clone())
            .h(s(30.))
            .flex()
            .items_center()
            .gap(s(8.))
            .rounded(px(6.))
            .border_1()
            .border_color(if shown { f.stroke } else { transparent_black() })
            .map(|d| if shown { d.bg(f.card) } else { d.hover(move |d| d.bg(hover)) })
            .map(|d| if pinned { d.flex_none().w(s(36.)).justify_center() } else { d.flex_1().min_w(s(48.)).max_w(s(240.)).pl(s(10.)).pr(s(4.)) })
            .tip_opt((!self.menu_open).then(|| title.clone()))
            .child(div().flex_none().w(s(16.)).flex().justify_center().child(picture))
            .when(!pinned, |d| {
                let close_hover = f.subtle_pressed;
                d.child(div().flex_1().min_w_0().truncate().text_color(if shown { f.text1 } else { f.text2 }).child(title.clone())).child(
                    div()
                        .id(("site-tab-close", id))
                        .flex_none()
                        .size(s(20.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(4.))
                        .when(!shown, |d| d.invisible().group_hover(group, |d| d.visible()))
                        .hover(move |d| d.bg(close_hover))
                        .child(glyph_sized(icon::CANCEL, 9.))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.remove_site_tab(id, window, cx);
                        })),
                )
            })
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, window, cx| this.show_site_tab(id, window, cx)))
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(move |this, _, window, cx| {
                    if !pinned {
                        this.remove_site_tab(id, window, cx);
                    }
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, e: &MouseDownEvent, window, cx| this.open_tab_menu(id, e.position, window, cx)),
            )
            .on_drag(DraggedTab { id, title }, |tab, _, _, cx| {
                let tab = tab.clone();
                cx.new(|_| tab)
            })
            .drag_over::<DraggedTab>(move |style, _, _, _| style.bg(drop_color))
            .on_drop(cx.listener(move |this, tab: &DraggedTab, _, cx| this.move_site_tab(tab.id, id, cx)))
            .into_any_element()
    }

    /// A click anywhere but on the page: the keyboard belongs to the window again
    pub fn keyboard_to_window(&self, window: &Window) {
        if self.site_panel.panel.is_some() {
            web::focus_main(window);
        }
    }
}

fn site_handle(id: &'static str, f: &Fluent, cx: &mut Context<AppView>) -> Stateful<Div> {
    let accent = f.accent;
    div()
        .id(id)
        .absolute()
        .w(px(5.))
        .cursor(CursorStyle::ResizeLeftRight)
        .hover(move |d| d.bg(accent.opacity(0.4)))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                if let Some(panel) = &mut this.site_panel.panel {
                    panel.dragging = true;
                }
                cx.notify();
            }),
        )
}
