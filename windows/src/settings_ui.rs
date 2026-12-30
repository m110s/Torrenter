//! Building blocks of the Settings page, as in Windows 11 Settings (WinUI NavigationView and
//! SettingsCard): navigation with search on the left, page title and cards on the right.
//! Nothing here knows what the app does; `settings.rs` has the pages.

use crate::fluent::{Fluent, glyph, icon, s};
use crate::widgets::{Tip as _, menu_item, shadow_dropdown};
use gpui_kit::component::{
    Disableable as _, Sizable as _,
    button::Button,
    scroll::ScrollableElement as _,
    switch::Switch,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::rc::Rc;
use std::time::Duration;

/// From this window width the navigation has labels and the search field; below it is only icons
const WIDE: f32 = 820.;
/// Windows Settings: cards do not get wider than this
const CONTENT_WIDTH: f32 = 1000.;

pub fn is_wide(window: &Window) -> bool {
    f32::from(window.viewport_size().width) >= WIDE
}

// ── Cards ────────────────────────────────────────────────────────────────────

/// One option: icon, title, description, its control at the right end. `below`: a wide control
/// under the title. `subs`: options that belong to this one, in the same card.
pub struct Card {
    icon: Option<AnyElement>,
    title: SharedString,
    description: Option<SharedString>,
    error: Option<SharedString>,
    /// More words the search finds it by
    keywords: &'static str,
    control: Option<AnyElement>,
    below: Option<AnyElement>,
    subs: Vec<Card>,
    enabled: bool,
}

impl Card {
    pub fn new(icon: impl IntoElement, title: impl Into<SharedString>) -> Self {
        Self { icon: Some(icon.into_any_element()), ..Self::plain(title) }
    }

    /// Without an icon: `sub` of another card, or a line of a `compact` section
    pub fn plain(title: impl Into<SharedString>) -> Self {
        Self {
            icon: None,
            title: title.into(),
            description: None,
            error: None,
            keywords: "",
            control: None,
            below: None,
            subs: Vec::new(),
            enabled: true,
        }
    }

    pub fn with_icon(mut self, icon: impl IntoElement) -> Self {
        self.icon = Some(icon.into_any_element());
        self
    }

    pub fn about(mut self, text: impl Into<SharedString>) -> Self {
        self.description = Some(text.into());
        self
    }

    pub fn error(mut self, text: Option<String>) -> Self {
        self.error = text.map(Into::into);
        self
    }

    pub fn keywords(mut self, words: &'static str) -> Self {
        self.keywords = words;
        self
    }

    pub fn control(mut self, control: impl IntoElement) -> Self {
        self.control = Some(control.into_any_element());
        self
    }

    pub fn below(mut self, below: impl IntoElement) -> Self {
        self.below = Some(below.into_any_element());
        self
    }

    pub fn sub(mut self, card: Card) -> Self {
        self.subs.push(card);
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Every word of the search (lower case) is somewhere in the texts
    fn matches(&self, words: &[String], section: &str) -> bool {
        let mut text = format!("{section} {} {} {}", self.title, self.description.as_deref().unwrap_or_default(), self.keywords);
        for sub in &self.subs {
            text.push_str(&format!(" {} {} {}", sub.title, sub.description.as_deref().unwrap_or_default(), sub.keywords));
        }
        let text = text.to_lowercase();
        words.iter().all(|w| text.contains(w.as_str()))
    }

    fn row(self, f: &Fluent, sub: bool) -> Div {
        // Under the title of the card: padding, icon, gap
        let indent = s(16. + 16. + 16.);
        div()
            .when(!self.enabled, |d| d.opacity(0.5))
            .child(
                div()
                    .min_h(s(if sub { 48. } else { 64. }))
                    .py(s(10.))
                    .pr(s(16.))
                    .flex()
                    .items_center()
                    .gap(s(16.))
                    .map(|d| if sub { d.pl(indent) } else { d.pl(s(16.)) })
                    .when_some(self.icon, |d, icon| {
                        d.child(div().flex_none().size(s(16.)).flex().items_center().justify_center().text_color(f.text1).child(icon))
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(1.))
                            .child(div().child(self.title))
                            .when_some(self.description, |d, text| d.child(div().text_xs().text_color(f.text2).child(text)))
                            .when_some(self.error, |d, text| d.child(div().text_xs().text_color(f.critical).child(text))),
                    )
                    .when_some(self.control, |d, control| d.child(div().flex_none().child(control))),
            )
            .when_some(self.below, |d, below| d.child(div().pl(indent).pr(s(16.)).pb(s(16.)).child(below)))
    }

    fn render(mut self, f: &Fluent) -> AnyElement {
        let subs = std::mem::take(&mut self.subs);
        surface(f)
            .child(self.row(f, false))
            .children(subs.into_iter().map(|sub| div().border_t_1().border_color(f.divider).child(sub.row(f, true))))
            .into_any_element()
    }
}

fn surface(f: &Fluent) -> Div {
    div().rounded(px(6.)).border_1().border_color(f.stroke).bg(f.card).overflow_hidden()
}

/// Cards with a heading
pub struct Section {
    title: SharedString,
    cards: Vec<Card>,
    compact: bool,
}

impl Section {
    /// `title` may be empty
    pub fn new(title: impl Into<SharedString>, cards: Vec<Card>) -> Self {
        Self { title: title.into(), cards, compact: false }
    }

    /// Low lines in one card (a list to read, no options)
    pub fn compact(title: impl Into<SharedString>, cards: Vec<Card>) -> Self {
        Self { compact: true, ..Self::new(title, cards) }
    }

    /// Only the cards the search finds; `page` goes in front of the title
    pub fn found(mut self, query: &str, page: &str) -> Option<Self> {
        let words: Vec<String> = query.to_lowercase().split_whitespace().map(str::to_string).collect();
        let place = if self.title.is_empty() { page.to_string() } else { format!("{page} › {}", self.title) };
        self.cards.retain(|c| c.matches(&words, &place));
        self.title = place.into();
        (!self.cards.is_empty()).then_some(self)
    }

    pub fn render(self, f: &Fluent) -> AnyElement {
        let body = if self.compact {
            surface(f)
                .children(self.cards.into_iter().enumerate().map(|(i, card)| {
                    div()
                        .when(i > 0, |d| d.border_t_1().border_color(f.divider))
                        .min_h(s(40.))
                        .px(s(16.))
                        .flex()
                        .items_center()
                        .gap(s(12.))
                        .child(div().flex_1().min_w_0().child(card.title))
                        .when_some(card.control, |d, control| d.child(control))
                }))
                .into_any_element()
        } else {
            div().flex().flex_col().gap(s(4.)).children(self.cards.into_iter().map(|c| c.render(f))).into_any_element()
        };
        div()
            .flex()
            .flex_col()
            .gap(s(8.))
            .when(!self.title.is_empty(), |d| d.child(div().font_weight(FontWeight::SEMIBOLD).child(self.title)))
            .child(body)
            .into_any_element()
    }
}

/// A line above the cards when something concerns the whole page (WinUI InfoBar)
pub fn info_bar(f: &Fluent, text: impl Into<SharedString>, action: Option<AnyElement>) -> AnyElement {
    surface(f)
        .bg(f.attention_bg)
        .min_h(s(48.))
        .px(s(16.))
        .py(s(8.))
        .flex()
        .items_center()
        .gap(s(16.))
        .child(glyph(icon::INFO))
        .child(div().flex_1().min_w_0().child(text.into()))
        .when_some(action, |d, action| d.child(action))
        .into_any_element()
}

// ── Controls ─────────────────────────────────────────────────────────────────

/// Switch with its state in words, as in Windows Settings
pub fn switch(
    id: &'static str,
    on: bool,
    enabled: bool,
    f: &Fluent,
    on_change: impl Fn(&bool, &mut Window, &mut App) + 'static,
) -> Div {
    div()
        .flex()
        .items_center()
        .gap(s(12.))
        .child(div().text_color(f.text1).child(if on { "On" } else { "Off" }))
        .child(Switch::new(id).checked(on).disabled(!enabled).on_click(on_change))
}

/// One of several values: button with an arrow that opens a menu. `current` outside
/// `options` (set in another program) is shown as `other`.
#[allow(clippy::too_many_arguments)]
pub fn choice(
    id: &'static str,
    options: Vec<SharedString>,
    current: Option<usize>,
    other: impl Into<SharedString>,
    enabled: bool,
    f: &Fluent,
    window: &mut Window,
    cx: &mut App,
    on_select: impl Fn(usize, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let label = current.and_then(|ix| options.get(ix).cloned()).unwrap_or(other.into());
    let trigger = Button::new(id).disabled(!enabled).child(
        div()
            .min_w(s(110.))
            .flex()
            .items_center()
            .justify_between()
            .gap(s(12.))
            .text_base()
            .font_weight(FontWeight::NORMAL)
            .child(label)
            .child(crate::fluent::glyph_sized(icon::CHEVRON_DOWN, 10.).text_color(f.text2)),
    );
    let on_select = Rc::new(on_select);
    shadow_dropdown(format!("{id}-menu"), Anchor::TopRight, trigger, f, window, cx, move |mut menu, _, _| {
        menu = menu.min_w(px(150.));
        for (ix, label) in options.iter().enumerate() {
            let on_select = on_select.clone();
            menu = menu.item(menu_item(label.clone()).checked(current == Some(ix)).on_click(move |_, window, cx| on_select(ix, window, cx)));
        }
        menu
    })
    .into_any_element()
}

/// Plain button at the end of a card
pub fn button(id: &'static str, label: impl Into<SharedString>) -> Button {
    Button::new(id).label(label).min_w(s(96.)).with_size(gpui_kit::component::Size::Medium)
}

// ── Pictures (theme, layout) ─────────────────────────────────────────────────

#[derive(Clone, Copy, PartialEq)]
pub enum Picture {
    Light,
    Dark,
    /// Half light, half dark: as Windows is set
    System,
    /// Sidebar with groups of values; colors of the current theme
    SidebarGroups,
    /// Sidebar with tabs
    SidebarTabs,
}

const PICTURE_W: f32 = 132.;
const PICTURE_H: f32 = 78.;

/// Options as small drawings of the window; the selected one has an accent frame
pub fn pictures(
    id: &'static str,
    options: &[(Picture, &'static str)],
    selected: usize,
    f: &Fluent,
    on_select: impl Fn(usize, &mut Window, &mut App) + 'static,
) -> Div {
    let on_select = Rc::new(on_select);
    div().flex().flex_wrap().gap(s(12.)).children(options.iter().enumerate().map(|(ix, (picture, label))| {
        let on_select = on_select.clone();
        let is_sel = ix == selected;
        let hover = f.subtle_hover;
        div()
            .id((id, ix))
            .flex_none()
            .p(s(5.))
            .rounded(px(8.))
            .border_2()
            .border_color(if is_sel { f.accent } else { f.stroke })
            .cursor_pointer()
            .when(!is_sel, |d| d.hover(move |d| d.bg(hover)))
            .on_click(move |_, window, cx| on_select(ix, window, cx))
            .child(draw(*picture, f))
            .child(
                div()
                    .pt(s(6.))
                    .pb(s(2.))
                    .text_center()
                    .text_sm()
                    .when(is_sel, |d| d.font_weight(FontWeight::SEMIBOLD))
                    .child(*label),
            )
    }))
}

fn draw(picture: Picture, f: &Fluent) -> Div {
    let frame = div().relative().w(s(PICTURE_W)).h(s(PICTURE_H)).rounded(px(4.)).overflow_hidden().border_1().border_color(f.stroke);
    match picture {
        Picture::Light => frame.child(small_window(false, false, false)),
        Picture::Dark => frame.child(small_window(true, false, false)),
        Picture::System => frame.child(small_window(false, false, false)).child(
            div()
                .absolute()
                .left(s(PICTURE_W / 2.))
                .top_0()
                .w(s(PICTURE_W / 2.))
                .h_full()
                .overflow_hidden()
                .child(div().absolute().left(s(-PICTURE_W / 2.)).top_0().child(small_window(true, false, false))),
        ),
        Picture::SidebarGroups => frame.child(small_window(f.dark, true, false)),
        Picture::SidebarTabs => frame.child(small_window(f.dark, true, true)),
    }
}

/// The app's window in a few lines: sidebar, list, a button
fn small_window(dark: bool, sidebar: bool, tabs: bool) -> Div {
    let color = |light: u32, night: u32| -> Hsla { rgb(if dark { night } else { light }).into() };
    let (chrome, sheet, line, strong, accent) = (
        color(0xececec, 0x1c1c1c),
        color(0xfcfcfc, 0x2f2f2f),
        color(0xc4c4c4, 0x5e5e5e),
        color(0x7a7a7a, 0xb0b0b0),
        color(0x005fb8, 0x60cdff),
    );
    let bar = |w: f32, color: Hsla| div().flex_none().w(s(w)).h(s(3.)).rounded_full().bg(color);
    let lines = |widths: &[f32]| div().flex().flex_col().gap(s(4.)).children(widths.iter().map(|w| bar(*w, line)));
    let rail_w = if sidebar { 50. } else { 32. };
    let rail = div().flex_none().w(s(rail_w)).h_full().p(s(6.)).flex().flex_col().gap(s(5.));
    let rail = if !sidebar {
        rail.child(bar(20., strong)).child(lines(&[16., 18., 13.]))
    } else if tabs {
        rail.child(div().flex().gap(s(3.)).child(bar(7.25, accent)).children((0..3).map(|_| bar(7.25, line))))
            .child(div().mt(s(1.)).flex_1().rounded(px(3.)).bg(sheet).p(s(5.)).child(lines(&[26., 20., 24., 16., 22.])))
    } else {
        rail.children((0..3).map(|_| div().flex_1().rounded(px(3.)).bg(sheet).p(s(4.)).child(lines(&[16., 26.]))))
    };
    let list_w = PICTURE_W - rail_w - 6. - 14.;
    div().w(s(PICTURE_W)).h(s(PICTURE_H)).bg(chrome).flex().child(rail).child(
        div().flex_1().h_full().pt(s(6.)).pr(s(6.)).child(
            div()
                .size_full()
                .rounded_t(px(4.))
                .bg(sheet)
                .p(s(7.))
                .flex()
                .flex_col()
                .gap(s(6.))
                .child(bar(list_w * 0.6, strong))
                .child(bar(list_w, accent.opacity(0.45)))
                .child(bar(list_w * 0.7, line))
                .child(bar(list_w * 0.85, line))
                .child(div().mt(s(3.)).self_end().w(s(18.)).h(s(8.)).rounded_full().bg(accent)),
        ),
    )
}

// ── The page around them ─────────────────────────────────────────────────────

pub struct NavItem {
    pub icon: char,
    pub label: &'static str,
    /// A line above it
    pub separated: bool,
}

pub struct Shell<'a> {
    pub nav: &'a [NavItem],
    /// `None` while searching
    pub selected: Option<usize>,
    /// The search field
    pub search: AnyElement,
    pub title: SharedString,
    pub body: Vec<AnyElement>,
    pub scroll: &'a ScrollHandle,
}

impl Shell<'_> {
    pub fn render(self, f: &Fluent, window: &Window, on_select: impl Fn(usize, &mut Window, &mut App) + 'static) -> Div {
        let wide = is_wide(window);
        let on_select = Rc::new(on_select);
        let selected = self.selected;
        let mut search = Some(self.search);
        let nav = div()
            .id("settings-nav")
            .flex_none()
            .w(s(if wide { 250. } else { 56. }))
            .h_full()
            .overflow_y_scroll()
            .px(s(8.))
            .pt(s(8.))
            .pb(s(8.))
            .flex()
            .flex_col()
            .gap(s(3.))
            .when(wide, |d| d.child(div().px(s(4.)).pb(s(12.)).children(search.take())))
            .children(self.nav.iter().enumerate().map(|(ix, item)| {
                let on_select = on_select.clone();
                let is_sel = selected == Some(ix);
                let (hover, pressed) = (f.subtle_hover, f.subtle_pressed);
                div()
                    .flex_none()
                    .when(item.separated, |d| d.mt(s(5.)).pt(s(8.)).border_t_1().border_color(f.divider))
                    .child(
                        div()
                            .id(("settings-page", ix))
                            .relative()
                            .h(s(38.))
                            .px(s(12.))
                            .flex()
                            .items_center()
                            .gap(s(14.))
                            .rounded(px(5.))
                            .cursor_pointer()
                            .when(is_sel, |d| d.bg(pressed))
                            .hover(move |d| d.bg(hover))
                            .when(is_sel, |d| {
                                d.child(
                                    div().absolute().left_0().top_0().bottom_0().flex().items_center().child(
                                        div().w(px(3.)).rounded_full().bg(f.accent).with_animation(
                                            ("settings-pill", ix),
                                            Animation::new(Duration::from_millis(167)).with_easing(ease_out_quint()),
                                            |d, delta| d.h(s(4. + 13. * delta)),
                                        ),
                                    ),
                                )
                            })
                            .child(glyph(item.icon))
                            .when(wide, |d| d.child(div().flex_1().min_w_0().truncate().child(item.label)))
                            .when(!wide, |d| d.tip(item.label))
                            .on_click(move |_, window, cx| on_select(ix, window, cx)),
                    )
            }));
        // A new page rises into its place (WinUI entrance transition)
        let key: SharedString = format!("settings-body-{}", selected.map_or("search".into(), |ix| ix.to_string())).into();
        let side = s(if wide { 36. } else { 20. });
        let page = div()
            .flex_1()
            .min_w_0()
            .h_full()
            .rounded_tl(px(8.))
            .border_t_1()
            .border_l_1()
            .border_color(f.stroke)
            .bg(f.layer)
            .relative()
            .child(
                div()
                    .id(key.clone())
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(self.scroll)
                    .child(
                        div()
                            .w_full()
                            .max_w(s(CONTENT_WIDTH + 72.))
                            .px(side)
                            .pt(s(26.))
                            .pb(s(32.))
                            .flex()
                            .flex_col()
                            .gap(s(22.))
                            .children(search)
                            .child(
                                div()
                                    .text_size(s(26.))
                                    .line_height(relative(1.25))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(self.title),
                            )
                            .children(self.body)
                            .with_animation(
                                key,
                                Animation::new(Duration::from_millis(220)).with_easing(ease_out_quint()),
                                |d, delta| d.opacity(delta).pt(s(26. + 14. * (1. - delta))),
                            ),
                    ),
            )
            .vertical_scrollbar(self.scroll);
        div().size_full().flex().child(nav).child(page)
    }
}
