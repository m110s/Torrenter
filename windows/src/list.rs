//! Lista torrenta (Linux: torrent_list/list_view.rs + row.rs + row_text.rs): sekcije,
//! kartica po torrentu (ikonica stanja, ime, podnaslov, traka napretka, dugmad),
//! meniji za filter i sortiranje, statusna traka.

use crate::fluent::{Fluent, glyph, glyph_sized, icon, s};
use crate::icons::{self, Svg};
use crate::widgets::{Tip as _, card, menu_item, menu_quick_row, menu_row};
use crate::{AppView, Connection};
use gpui_kit::component::{
    button::{Button, ButtonVariants as _},
    menu::PopupMenu,
    popover::Popover,
    spinner::Spinner,
    Sizable as _, WindowExt as _,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::rc::Rc;
use torrenter_core::live::StatusBadge;
use torrenter_core::filter::{FILTER_DOWNLOADING, FILTER_QUEUED, FILTER_SEEDING, FILTER_STOPPED, matches_filter, matches_search};
use torrenter_core::pending::{Waiting, has_pending_label};
use torrenter_core::sections::{SortCriteria, SortDirection, compare_in_list, section_rank, section_title};
use torrenter_core::transmission::TorrentInfo;
use torrenter_core::wanted::*;
use torrenter_core::{format_size, format_speed};

/// Linux .limit-indicator (#e66100, ista u obe teme)
pub const LIMIT_COLOR: u32 = 0xe66100;
/// Linux: seeders zelena, leechers plava (#2d7d32 / #1976d2)
const SEEDERS_COLOR: u32 = 0x2d7d32;
const LEECHERS_COLOR: u32 = 0x1976d2;

/// Kriterijumi sortiranja u meniju (Linux: header.rs SORT_CRITERIA)
const SORT_CRITERIA: [(SortCriteria, &str); 6] = [
    (SortCriteria::Name, "Name"),
    (SortCriteria::Progress, "Progress"),
    (SortCriteria::AddedDate, "Added Date"),
    (SortCriteria::FinishedDate, "Finished Date"),
    (SortCriteria::Size, "Size"),
    (SortCriteria::UploadRatio, "Upload Ratio"),
];

/// Element liste torrenta: zaglavlje sekcije ili red
pub enum Slot<'a> {
    Header { rank: u8, count: usize, collapsed: bool },
    Row(&'a TorrentInfo),
}

const FILTERS: [(u8, &str); 4] = [
    (FILTER_DOWNLOADING, "Downloading"),
    (FILTER_QUEUED, "Queued"),
    (FILTER_SEEDING, "Seeding"),
    (FILTER_STOPPED, "Stopped"),
];

impl AppView {
    /// Torrenti koji prolaze pretragu i filter, u redosledu liste
    pub fn visible<'a>(&'a self, cx: &App) -> Vec<&'a TorrentInfo> {
        let query = self.search.read(cx).value().to_string();
        let mut list: Vec<&TorrentInfo> = self
            .torrents
            .iter()
            .filter(|t| matches_search(&t.name, &query) && matches_filter(&self.filter, t.status, &t.labels))
            .collect();
        list.sort_by(|a, b| compare_in_list(a, b, &self.sort, &self.direction));
        list
    }

    /// Torrenti koje korisnik vidi: bez onih u sklopljenim sekcijama (↑/↓, izbor posle brisanja)
    pub fn visible_ids(&self, cx: &App) -> Vec<i32> {
        self.visible(cx).iter().filter(|t| !self.collapsed.contains(&section_rank(t))).map(|t| t.id).collect()
    }

    /// Elementi liste redom: zaglavlje svake sekcije (sa brojem torrenta), pa
    /// njeni redovi ako nije sklopljena. Indeks u ovom nizu = indeks deteta u
    /// skrolu (`ScrollHandle::scroll_to_item`).
    pub fn list_slots<'a>(&'a self, cx: &App) -> Vec<Slot<'a>> {
        let visible = self.visible(cx);
        let mut slots = Vec::with_capacity(visible.len() + 6);
        let mut i = 0;
        while i < visible.len() {
            let rank = section_rank(visible[i]);
            let end = visible[i..].iter().position(|t| section_rank(t) != rank).map_or(visible.len(), |n| i + n);
            let collapsed = self.collapsed.contains(&rank);
            slots.push(Slot::Header { rank, count: end - i, collapsed });
            if !collapsed {
                slots.extend(visible[i..end].iter().map(|t| Slot::Row(t)));
            }
            i = end;
        }
        slots
    }

    /// Mesto za `scroll_to_item`: prvi red sekcije → njeno zaglavlje (da ostane vidljivo)
    pub fn scroll_slot(&self, id: i32, cx: &App) -> Option<usize> {
        let slots = self.list_slots(cx);
        let ix = slots.iter().position(|s| matches!(s, Slot::Row(t) if t.id == id))?;
        Some(if ix > 0 && matches!(slots[ix - 1], Slot::Header { .. }) { ix - 1 } else { ix })
    }

    pub fn toggle_section(&mut self, rank: u8, cx: &mut Context<Self>) {
        if !self.collapsed.remove(&rank) {
            self.collapsed.insert(rank);
        }
        if let Ok(mut cfg) = torrenter_core::config::AppConfig::load() {
            let mut list: Vec<u8> = self.collapsed.iter().copied().collect();
            list.sort_unstable();
            cfg.collapsed_sections = list;
            let _ = cfg.save();
        }
        self.keep_selection_public(cx);
        cx.notify();
    }

    pub fn render_list(&self, f: &Fluent, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let visible = self.visible(cx);
        if visible.is_empty() {
            return self.render_placeholder(f).into_any_element();
        }
        // Tooltip reda ispod miša ne sme preko otvorenog dijaloga (dupli klik → Properties)
        let tips = !window.has_active_dialog(cx) && !self.menu_open;
        let slots = self.list_slots(cx);
        let mut rows: Vec<AnyElement> = Vec::with_capacity(slots.len());
        for (ix, slot) in slots.iter().enumerate() {
            rows.push(match slot {
                Slot::Header { rank, count, collapsed } => self.render_section_header(ix, *rank, *count, *collapsed, f, cx),
                Slot::Row(t) => {
                    let after_header = ix > 0 && matches!(slots[ix - 1], Slot::Header { .. });
                    self.render_row(t, after_header, tips, f, cx)
                }
            });
        }
        div()
            .id("torrent-list")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.list_scroll)
            .px(s(36.))
            .pt(s(12.))
            .pb(s(24.))
            .flex()
            .flex_col()
            // Sivo oko kartica je mrtvo: klikovi (i desni) su na samim karticama
            .children(rows)
            .into_any_element()
    }

    fn render_placeholder(&self, f: &Fluent) -> impl IntoElement {
        let (title, text, spinner): (&str, String, bool) = match &self.conn {
            Connection::Starting if torrenter_core::daemon::WAITING_FOR_OLD_DAEMON.load(std::sync::atomic::Ordering::SeqCst) => {
                ("Connecting to Transmission…", "Previous Transmission session is still closing…".into(), true)
            }
            Connection::Starting => ("Connecting to Transmission…", "Starting the Transmission daemon".into(), true),
            Connection::Failed(e) => ("Could Not Connect to Transmission", e.clone(), false),
            _ if !self.loaded => ("Connecting to Transmission…", String::new(), true),
            _ if !self.torrents.is_empty() => ("No Matching Torrents", "Change the search or the filter".into(), false),
            _ => ("No Torrents", "Add a torrent file or a magnet link with +".into(), false),
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(s(12.))
            .p(s(24.))
            .when(spinner, |d| d.child(Spinner::new().color(f.text2).with_size(px(32.))))
            .when(!spinner, |d| d.child(glyph_sized(icon::DOWNLOAD, 48.).text_color(f.text3)))
            .child(div().text_size(s(20.)).font_weight(FontWeight::BOLD).child(title.to_string()))
            .child(div().text_color(f.text2).text_center().child(text))
    }

    /// Zaglavlje sekcije: strelica, naziv, broj torrenta; klik sklapa / otvara sekciju
    fn render_section_header(&self, ix: usize, rank: u8, count: usize, collapsed: bool, f: &Fluent, cx: &mut Context<Self>) -> AnyElement {
        let hover = f.subtle_hover;
        div()
            .pt(s(if ix == 0 { 4. } else { 14. }))
            .flex_none()
            .child(
                div()
                    .id(("section", rank as u64))
                    .flex()
                    .items_center()
                    .gap(s(8.))
                    .px(s(8.))
                    .py(s(4.))
                    .rounded(px(4.))
                    .cursor_pointer()
                    .hover(move |d| d.bg(hover))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle_section(rank, cx)))
                    .child(glyph_sized(if collapsed { icon::CHEVRON_RIGHT } else { icon::CHEVRON_DOWN }, 10.).text_color(f.text2))
                    .child(div().text_sm().font_weight(FontWeight::BOLD).text_color(f.text2).child(section_title(rank)))
                    .child(
                        div()
                            .px(s(7.))
                            .rounded_full()
                            .bg(f.subtle_pressed)
                            .border_1()
                            .border_color(f.stroke)
                            .text_xs()
                            .text_color(f.text2)
                            .child(count.to_string()),
                    ),
            )
            .into_any_element()
    }

    fn render_row(&self, t: &TorrentInfo, after_header: bool, tips: bool, f: &Fluent, cx: &mut Context<Self>) -> AnyElement {
        let id = t.id;
        let selected = self.selected == Some(id);
        let pending = has_pending_label(&t.labels);
        let stopped = t.status == 0 && !pending;
        let progress = get_effective_progress(t).clamp(0., 1.) as f32;
        let accent = f.accent;
        let group = SharedString::from(format!("torrent-{id}"));

        let card = card(f)
            .id(("torrent", id as u64))
            .group(group.clone())
            .relative()
            .px(s(20.))
            .pt(s(12.))
            .pb(s(10.))
            .flex()
            .flex_col()
            .gap(s(6.))
            .when(selected, |d| d.border_color(accent).bg(accent.opacity(if f.dark { 0.14 } else { 0.10 })))
            .when(!selected, |d| d.hover(|s| s.bg(f.subtle_hover)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                    this.list_focus.focus(window, cx);
                    let was_selected = this.selected == Some(id);
                    this.select(id, cx);
                    // Dupli klik (ili jedan na već izabran, ako je tako podešeno) → Properties
                    // (izgled Tabs nema dijalog, pa tada klik samo bira torrent)
                    let single = this.single_click_open && this.layout == crate::layout::SidebarLayout::Classic;
                    if e.click_count >= 2 || (single && was_selected && e.click_count == 1) {
                        this.open_properties(id, crate::properties::Tab::Info, window, cx);
                    }
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                    this.list_focus.focus(window, cx);
                    this.select(id, cx);
                    this.open_torrent_menu(e.position, false, window, cx);
                }),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(s(16.))
                    // Stopiran je bleđi; boksić sa dugmadima ostaje neprovidan
                    .when(stopped, |d| d.opacity(0.65))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(s(2.))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(s(8.))
                                    .child(
                                        div()
                                            .min_w_0()
                                            .font_weight(FontWeight::BOLD)
                                            .truncate()
                                            .when(selected, |d| d.text_color(accent))
                                            .child(name_text(t, tips)),
                                    )
                                    .when_some(StatusBadge::of(t), |d, badge| d.child(render_badge(id, badge, tips, f))),
                            )
                            .child(subtitle(t, &self.waiting, f)),
                    )
                    .when(t.download_limit_enabled || t.upload_limit_enabled, |d| d.child(self.limit_button("limit", t, tips, cx))),
            )
            .child(progress_bar(progress, if stopped { f.text3 } else { accent }, f).when(stopped, |d| d.opacity(0.65)))
            .child(self.row_actions(group, t, tips, f, cx));

        div()
            .flex()
            .flex_col()
            .flex_none()
            .pt(s(if after_header { 4. } else { 8. }))
            .child(card)
            .into_any_element()
    }

    /// Limit brzine (klik → Properties › Limits); `place` razlikuje dugme u redu i u boksiću
    fn limit_button(&self, place: &'static str, t: &TorrentInfo, tips: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let id = t.id;
        div()
            .id((place, id as u64))
            .flex_none()
            .size(s(32.))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .cursor_pointer()
            .hover(|s| s.bg(rgb(LIMIT_COLOR).opacity(0.1)))
            .when(tips, |d| d.tip(format!("{}\nClick to change", speed_limit_tooltip(t))))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _, window, cx| {
                this.select(id, cx);
                this.open_properties(id, crate::properties::Tab::Limits, window, cx);
            }))
            .child(img(icons::image(Svg::SpeedLimit, rgb(LIMIT_COLOR).into())).size(s(16.)))
    }

    /// Boksić sa dugmadima (⏸ / ▶, Download Later, kanta) preko desnog kraja reda; vidi se
    /// samo dok je miš na redu (`group`), pa ime inače ima celu širinu
    fn row_actions(&self, group: SharedString, t: &TorrentInfo, tips: bool, f: &Fluent, cx: &mut Context<Self>) -> impl IntoElement {
        let id = t.id;
        let limited = t.download_limit_enabled || t.upload_limit_enabled;
        let running = t.status != 0;
        let torrent = t.clone();
        // Prečica piše samo kod izabranog torrenta, jer tasteri rade na njemu
        let key = |key: &str| if self.selected == Some(id) { format!(" ({key})") } else { String::new() };
        let play_tip = if running {
            "Stop torrent"
        } else if has_pending_label(&t.labels) {
            "Start now"
        } else {
            "Start torrent"
        };
        // Klik na dugme (ni između njih) ne bira red i ne otvara Properties
        let actions = div()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .flex()
            .items_center()
            .p(s(2.))
            .rounded(px(8.))
            .border_1()
            .border_color(f.stroke)
            .bg(f.layer_solid)
            .shadow(vec![BoxShadow::new(px(0.), px(1.), hsla(0., 0., 0., if f.dark { 0.4 } else { 0.18 })).blur_radius(px(4.))])
            .when(limited, |d| d.child(self.limit_button("limit-action", t, tips, cx)))
            // Skinut film, ili onaj koji se preuzima redom i može već da se gleda
            .when_some(torrenter_core::play::in_list(t).map(|p| p.tooltip()), |d, tip| {
                let torrent = t.clone();
                d.child(
                    Button::new(("watch", id as u64))
                        .ghost()
                        .tooltip(tip)
                        .child(img(icons::image(Svg::Watch, f.accent)).size(s(16.)))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.list_focus.focus(window, cx);
                            crate::play::play_torrent(&torrent, window, cx);
                        })),
                )
            })
            .child(
                Button::new(("play", id as u64))
                    .ghost()
                    .tooltip(format!("{play_tip}{}", key("Space")))
                    .child(glyph(if running { icon::PAUSE } else { icon::PLAY }).text_color(f.accent))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        // Fokus ne sme da ostane na dugmetu koje nestane čim se miš skloni
                        this.list_focus.focus(window, cx);
                        this.start_stop(&torrent, window, cx);
                    })),
            )
            // Stoji dok se neki drugi ne preuzme (samo dok se preuzimaju bar dva)
            .when(self.waiting.can_download_later(t), |d| {
                d.child(
                    Button::new(("later", id as u64))
                        .ghost()
                        .tooltip(format!("Download later{}\nStarts by itself when another download finishes", key("Shift+Space")))
                        .child(glyph(icon::CLOCK).text_color(f.accent))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.list_focus.focus(window, cx);
                            this.download_later(id, window, cx);
                        })),
                )
            })
            .child(
                Button::new(("delete", id as u64))
                    .ghost()
                    .tooltip("Remove torrent")
                    .child(glyph(icon::DELETE).text_color(f.critical))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.list_focus.focus(window, cx);
                        this.ask_remove(id, false, window, cx);
                    })),
            );
        div()
            .absolute()
            // Na sredini između gornje ivice kartice i trake napretka (4 px, 10 od dna)
            .top_0()
            .bottom(s(10.))
            .pb(px(4.))
            .right(s(12.))
            .flex()
            .items_center()
            .invisible()
            .group_hover(group, |s| s.visible())
            .child(actions)
    }

    /// Shift+F10 / taster Menu: isti meni ispod imena izabranog torrenta. Red se prvo
    /// doskroluje u prikaz, pa se njegovo mesto čita posle crtanja.
    pub fn open_selected_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(slot) = self.selected.and_then(|id| self.scroll_slot(id, cx)) else { return };
        self.list_scroll.scroll_to_item(slot);
        cx.notify();
        cx.on_next_frame(window, |_, window, cx| {
            cx.notify();
            cx.on_next_frame(window, |this, window, cx| {
                let slots = this.list_slots(cx);
                let row = slots.iter().position(|s| matches!(s, Slot::Row(t) if this.selected == Some(t.id)));
                if let Some(bounds) = row.and_then(|ix| this.list_scroll.bounds_for_item(ix)) {
                    let corner = bounds.bottom_left() + this.list_scroll.offset();
                    let rem = window.rem_size();
                    this.open_torrent_menu(corner + point(s(56.).to_pixels(rem), -s(14.).to_pixels(rem)), true, window, cx);
                }
            });
        });
    }

    /// Desni klik: meni za izabrani torrent (red ga je već izabrao) na mestu klika
    /// (`keyboard`: bez reda ikonica, jer se strelicama biraju samo redovi)
    pub fn open_torrent_menu(&mut self, position: Point<Pixels>, keyboard: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(t) = self.selected_torrent().cloned() else { return };
        let can_wait = self.waiting.can_download_later(&t);
        let view = cx.weak_entity();
        let menu = PopupMenu::build(window, cx, move |menu, _, _| Self::torrent_menu(view, t, can_wait, keyboard, menu));
        self.open_menu(menu, position, window, cx);
    }

    /// Meni iznad svega (torrent, tab sajta)
    pub fn open_menu(&mut self, menu: Entity<PopupMenu>, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        // Posle ovog klika GPUI fokusira listu (track_focus), pa fokus ide u meni
        // tek posle obrade događaja — inače Esc i strelice ne stižu do menija
        let focus = menu.focus_handle(cx);
        window.defer(cx, move |window, cx| focus.focus(window, cx));
        let sub = cx.subscribe_in(&menu, window, |this, menu, _: &DismissEvent, window, cx| {
            // Desni klik dok je meni otvoren: stari se zatvara posle otvaranja novog
            if this.ctx_menu.as_ref().is_some_and(|m| m.menu == *menu) {
                this.ctx_menu = None;
                this.menu_open = false;
                // Tastatura nazad u listu, osim ako je stavka već otvorila dijalog
                let moved = window.focused(cx).is_some() && !menu.focus_handle(cx).contains_focused(window, cx);
                if !moved {
                    this.list_focus.focus(window, cx);
                }
                cx.notify();
            }
        });
        self.ctx_menu = Some(CtxMenu { menu, position, _sub: sub });
        // Dok je meni otvoren, tooltip reda ne sme preko njega
        self.menu_open = true;
        cx.notify();
    }

    /// Meni desnog klika iznad svega, sa senkom kao Windows 11
    pub fn render_ctx_menu(&self, f: &Fluent, cx: &App) -> Option<AnyElement> {
        let m = self.ctx_menu.as_ref()?;
        Some(
            deferred(
                div()
                    .absolute()
                    .size_full()
                    // Lista iza menija se ne pomera točkićem (kao `context_menu`)
                    .on_scroll(|_, _, cx| cx.stop_propagation())
                    .child(
                        anchored().position(m.position).snap_to_window_with_margin(px(8.)).child(
                            div().rounded(crate::widgets::menu_radius(cx)).shadow(crate::widgets::menu_shadow(f)).child(m.menu.clone()),
                        ),
                    ),
            )
            .with_priority(1)
            .into_any_element(),
        )
    }

    /// Desni klik na torrent (Linux: context_menu.rs)
    fn torrent_menu(view: WeakEntity<AppView>, t: TorrentInfo, can_wait: bool, keyboard: bool, menu: PopupMenu) -> PopupMenu {
        let t_for_quick = t.clone();
        let qview = view.clone();
        let running = t.status != 0;
        let priority = t.bandwidth_priority;
        let playable = torrenter_core::play::in_list(&t).is_some();
        let act = move |f: fn(&mut AppView, &TorrentInfo, &mut Window, &mut Context<AppView>)| {
            let view = view.clone();
            let t = t.clone();
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                let _ = view.update(cx, |this, cx| f(this, &t, window, cx));
            }
        };
        // Gornji red ikonica kao u Windows 11 Explorer-u; ostalo su redovi sa
        // ikonicom i prečicom desno
        let qt = t_for_quick;
        let quick = move |f: fn(&mut AppView, &TorrentInfo, &mut Window, &mut Context<AppView>)| -> Rc<dyn Fn(&mut Window, &mut App)> {
            let view = qview.clone();
            let t = qt.clone();
            Rc::new(move |window: &mut Window, cx: &mut App| {
                let _ = view.update(cx, |this, cx| f(this, &t, window, cx));
            })
        };
        let quick_row = menu_quick_row(vec![
            (
                if running { icon::PAUSE } else { icon::PLAY },
                if running { "Stop (Space)" } else { "Start (Space)" },
                quick(|this, t, w, cx| this.start_stop(t, w, cx)),
            ),
            (icon::FOLDER_OPEN, "Open Folder", quick(|this, t, _, _| this.open_folder(t))),
            (icon::LINK, "Copy Magnet Link", quick(|this, t, w, cx| this.copy_magnet(t.id, w, cx))),
            (icon::DELETE, "Remove… (Delete)", quick(|this, t, w, cx| this.ask_remove(t.id, false, w, cx))),
        ]);
        let check = |on: bool| on.then_some(icon::CHECK_MARK);
        menu.min_w(px(260.))
            .map(|m| {
                if !keyboard {
                    return m.item(quick_row).separator();
                }
                let (icon, label) = if running { (icon::PAUSE, "Stop") } else { (icon::PLAY, "Start") };
                m.item(menu_row(Some(icon), label, Some("Space")).on_click(act(|this, t, w, cx| this.start_stop(t, w, cx))))
                    .item(menu_row(Some(icon::FOLDER_OPEN), "Open Folder", None).on_click(act(|this, t, _, _| this.open_folder(t))))
                    .item(menu_row(Some(icon::LINK), "Copy Magnet Link", None).on_click(act(|this, t, w, cx| this.copy_magnet(t.id, w, cx))))
                    .item(menu_row(Some(icon::DELETE), "Remove…", Some("Del")).on_click(act(|this, t, w, cx| this.ask_remove(t.id, false, w, cx))))
                    .separator()
            })
            .when(playable, |m| {
                m.item(crate::widgets::menu_svg_row(Svg::Watch, "Play").on_click(act(|_, t, w, cx| crate::play::play_torrent(t, w, cx))))
            })
            .when(can_wait, |m| {
                m.item(menu_row(Some(icon::CLOCK), "Download Later", Some("Shift+Space")).on_click(act(|this, t, w, cx| this.download_later(t.id, w, cx))))
            })
            .item(menu_row(Some(icon::VIEW_ALL), "Show Piece Map", Some("Ctrl+M")).on_click(act(|this, t, w, cx| {
                this.select(t.id, cx);
                this.open_piece_map(w, cx);
            })))
            .item(menu_row(Some(icon::SYNC), "Update Tracker", None).on_click(act(|this, t, w, cx| this.reannounce(t.id, w, cx))))
            .item(menu_row(Some(icon::HARD_DRIVE), "Verify", None).on_click(act(|this, t, w, cx| this.verify(Some(t.id), w, cx))))
            .separator()
            .item(menu_row(check(priority == 1), "High Priority", None).on_click(act(|this, t, w, cx| this.set_priority(t.id, 1, w, cx))))
            .item(menu_row(check(priority == 0), "Normal Priority", None).on_click(act(|this, t, w, cx| this.set_priority(t.id, 0, w, cx))))
            .item(menu_row(check(priority == -1), "Low Priority", None).on_click(act(|this, t, w, cx| this.set_priority(t.id, -1, w, cx))))
            .separator()
            .item(menu_row(Some(icon::INFO), "Properties", Some("Enter")).on_click(act(|this, t, w, cx| this.open_properties(t.id, crate::properties::Tab::Info, w, cx))))
            .item(menu_row(Some(icon::DELETE), "Remove with Data…", Some("Shift+Del")).on_click(act(|this, t, w, cx| this.ask_remove(t.id, true, w, cx))))
    }

    // ── Filter i sortiranje (meniji u naslovnoj traci) ─────────────────────

    /// Filter: meni sa kvačicama (više statusa odjednom; nijedan = svi).
    /// Ostaje otvoren dok se ne klikne van njega (PopupMenu se zatvara posle svakog
    /// klika). „Show All“ ima kvačicu kad nijedan status nije izabran; klik skida sve
    /// kvačice i zatvara meni.
    pub fn render_filter_button(&self, f: &Fluent, cx: &mut Context<Self>) -> impl IntoElement {
        let active = !self.filter.is_empty();
        let view = cx.weak_entity();
        Popover::new("filter-menu")
            .anchor(Anchor::TopRight)
            .shadow(crate::widgets::menu_shadow(f))
            .trigger(
                Button::new("filter")
                    .ghost()
                    .tooltip("Filter torrents")
                    .child(img(icons::image(Svg::Filter, if active { f.accent } else { f.text1 })).size(s(16.))),
            )
            .content(move |state, _, cx| {
                let f = crate::fluent::fluent(cx).clone();
                let filter = view.upgrade().map(|v| v.read(cx).filter.clone()).unwrap_or_default();
                let row = |id: SharedString, enabled: bool| {
                    div()
                        .id(id)
                        .h(s(34.))
                        .px(s(10.))
                        .flex()
                        .items_center()
                        .gap(s(12.))
                        .rounded(px(4.))
                        .text_size(s(14.))
                        .whitespace_nowrap()
                        .when(enabled, |d| d.cursor_pointer().hover(|d| d.bg(f.subtle_hover)))
                        .when(!enabled, |d| d.text_color(f.text3))
                };
                let mut list = div().min_w(s(200.)).flex().flex_col().gap(px(2.));
                for (code, label) in FILTERS {
                    let on = filter.contains(&code);
                    let view = view.clone();
                    list = list.child(
                        row(SharedString::from(format!("filter-{code}")), true)
                            .child(check_mark(on, &f))
                            .child(label)
                            .on_click(move |_, _, cx| {
                                let _ = view.update(cx, |this, cx| {
                                    if !this.filter.remove(&code) {
                                        this.filter.insert(code);
                                    }
                                    this.view_changed(cx);
                                });
                            }),
                    );
                }
                let view = view.clone();
                let popover = cx.entity();
                let _ = state;
                list.child(div().my(s(4.)).h(px(1.)).bg(f.stroke)).child(
                    row("filter-all".into(), true)
                        .child(check_mark(filter.is_empty(), &f))
                        .child("Show All")
                        .on_click(move |_, window, cx| {
                            let _ = view.update(cx, |this, cx| {
                                this.filter.clear();
                                this.view_changed(cx);
                            });
                            popover.update(cx, |state, cx| state.dismiss(window, cx));
                        }),
                )
            })
    }

    /// Sortiranje: meni sa kvačicom na izabranom kriterijumu, pa smer
    pub fn render_sort_button(&self, f: &Fluent, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (sort, direction) = (self.sort, self.direction);
        let view = cx.weak_entity();
        let trigger = Button::new("sort").ghost().tooltip("Sort torrents").child(img(icons::image(Svg::Sort, f.text1)).size(s(16.)));
        crate::widgets::shadow_dropdown("sort-menu", Anchor::TopRight, trigger, f, window, cx, move |mut menu, _, _| {
                for (criteria, label) in SORT_CRITERIA {
                    let view = view.clone();
                    menu = menu.item(menu_item(label).checked(criteria == sort).on_click(move |_, _, cx| {
                        let _ = view.update(cx, |this, cx| {
                            this.sort = criteria;
                            this.view_changed(cx);
                        });
                    }));
                }
                menu = menu.separator();
                for (dir, label) in [(SortDirection::Ascending, "Ascending"), (SortDirection::Descending, "Descending")] {
                    let view = view.clone();
                    menu = menu.item(menu_item(label).checked(dir == direction).on_click(move |_, _, cx| {
                        let _ = view.update(cx, |this, cx| {
                            this.direction = dir;
                            this.view_changed(cx);
                        });
                    }));
                }
                menu.min_w(px(200.))
            })
    }

    // ── Statusna traka ──────────────────────────────────────────────────────

    /// Limiti za sve torrente, ↓ / ↑ cele sesije, broj torrenta, veza (Linux: status_bar.rs)
    pub fn render_status_bar(&self, f: &Fluent, cx: &mut Context<Self>) -> impl IntoElement {
        let (down, up) = self.session_speeds();
        let count = self.torrents.len();
        let (conn_icon, conn_text) = match &self.conn {
            Connection::Connected => match self.busy {
                Some(quiet) => (icon::SYNC, torrenter_core::link::busy_text(quiet)),
                None => (icon::WIFI, String::new()),
            },
            Connection::Starting => (icon::SYNC, "Connecting…".into()),
            Connection::Failed(_) | Connection::Lost(_) => (icon::WARNING, "Disconnected".into()),
        };
        div()
            .flex_none()
            .h(s(44.))
            .px(s(24.))
            .flex()
            .items_center()
            .gap(s(24.))
            .text_color(f.text3)
            .child(self.render_speed_button(f, cx))
            // Pločice iznad liste već prikazuju brzine
            .when(!self.show_tiles, |d| {
                d.child(div().child(format!("↓ {}", speed(down)))).child(div().child(format!("↑ {}", speed(up))))
            })
            .child(div().flex_1())
            .child(div().min_w_0().truncate().child(if count == 1 { "1 torrent".to_string() } else { format!("{} torrents", count) }))
            .child(div().id("conn-state").when(self.busy.is_some(), |d| d.tip(torrenter_core::link::BUSY_TOOLTIP)).flex().flex_none().items_center().gap(s(6.)).child(glyph_sized(conn_icon, 14.)).when(!conn_text.is_empty(), |d| d.child(conn_text)))
    }
}

/// Kvačica bez okvira kao u meniju Windows 11 Explorer-a (prazno mesto kad nije izabrano,
/// da se natpisi poravnaju)
fn check_mark(on: bool, f: &Fluent) -> Div {
    div()
        .w(s(16.))
        .flex_none()
        .flex()
        .justify_center()
        .when(on, |d| d.child(glyph(icon::CHECK_MARK).text_color(f.text1)))
}

fn speed(bytes: i64) -> String {
    if bytes == 0 { "0".into() } else { format_speed(bytes) }
}

/// Oznaka stanja pored imena (kao „Suspended“ u Argus-u) — samo za stanja koja
/// zahtevaju pažnju, a ne vide se iz sekcije: greška, provera, metadata, zastoj
fn render_badge(id: i32, badge: StatusBadge, tips: bool, f: &Fluent) -> impl IntoElement {
    let (text, tip) = (badge.label(), badge.tooltip());
    let (color, bg): (Hsla, Hsla) = match badge {
        StatusBadge::Error(_) => (f.critical, f.critical.opacity(0.1)),
        StatusBadge::Metadata(_) => (f.accent, f.accent.opacity(0.1)),
        StatusBadge::Verifying | StatusBadge::Stalled => (f.text2, f.subtle_pressed),
    };
    div()
        .id(("badge", id as u64))
        .flex_none()
        .px(s(7.))
        .rounded_full()
        .border_1()
        .border_color(color.opacity(0.35))
        .bg(bg)
        .text_xs()
        .text_color(color)
        .when(tips, |d| d.tip(tip))
        .child(text)
}

/// Podnaslov reda (Linux: row_text::subtitle_markup): napredak, veličina, brzine,
/// seeders / leechers, ETA, prioritet, šta čeka
fn subtitle(t: &TorrentInfo, waiting: &Waiting, f: &Fluent) -> Div {
    let pending = has_pending_label(&t.labels);
    let effective = get_effective_progress(t);
    let progress = (effective * 100.0) as u32;
    let size = if should_show_wanted_size(t) {
        format!("{} ✴️", format_size(calculate_wanted_files_stats(t).wanted_total_size))
    } else {
        format_size(t.total_size)
    };
    let dot = || div().text_color(f.text3).child("•");
    let priority = match t.bandwidth_priority {
        1 => "H",
        -1 => "L",
        _ => "N",
    };
    let peers = |d: Div| match peer_counts(t) {
        Some((seed, leech)) if seed + leech > 0 => d.child(dot()).child(
            div()
                .flex()
                .gap(s(4.))
                .font_weight(FontWeight::BOLD)
                .child(div().text_color(rgb(SEEDERS_COLOR)).child(format!("∙{seed}")))
                .child(div().text_color(rgb(LEECHERS_COLOR)).child(format!("∙{leech}"))),
        ),
        _ => d.child(dot()).child("no peers"),
    };
    let mut d = div()
        .flex()
        .items_center()
        .gap(s(6.))
        .text_xs()
        .text_color(f.text2)
        .overflow_hidden()
        .whitespace_nowrap()
        .child(div().flex().items_center().gap(s(4.)).child(progress_dot(effective, f)).child(format!("{}% of {}", progress, size)));
    let active_dl = t.status == 4 && (t.rate_download > 0 || t.rate_upload > 0);
    let active_ul = t.status == 6 && t.rate_upload > 0;
    if active_dl {
        d = d
            .child(dot())
            .child(format!("↓ {}", speed(t.rate_download)))
            .child(dot())
            .child(format!("↑ {}", speed(t.rate_upload)));
        d = peers(d).child(dot()).child(get_eta_info_with_wanted_support(t));
    } else if active_ul {
        d = d.child(dot()).child(format!("↑ {}", speed(t.rate_upload)));
        d = peers(d);
    } else if t.status == 6 {
        // Seed bez saobraćaja: preuzimanje je gotovo
        d = d.child(dot()).child(div().text_color(f.success).font_weight(FontWeight::BOLD).child(FINISHED)).child(dot()).child(torrenter_core::details::last_upload(t));
    } else if t.status == 0 && pending {
        d = d.child(dot()).child(div().text_color(f.accent).font_weight(FontWeight::BOLD).child(waiting.text(t.id)));
    } else {
        let status = match t.status {
            0 => "Stopped",
            3 => "Download queued",
            4 => "Downloading",
            5 => "Seed queued",
            _ => "Unknown",
        };
        let verify = torrenter_core::details::verify_text(t);
        d = d.child(dot()).child(verify.unwrap_or_else(|| status.to_string()));
    }
    d.child(dot()).child(priority)
}

/// Kružić ispred napretka, boje kao na Linuxu. Crta se jer ⚪ iz fonta ume da bude sitan
/// znak bez boje, a ostali su emoji.
fn progress_dot(progress: f64, f: &Fluent) -> Div {
    let color: Hsla = match torrenter_core::details::progress_circle(progress) {
        "🟢" => rgb(0x7cb342).into(),
        "🟠" => rgb(0xf57c00).into(),
        "🟡" => rgb(0xfdd835).into(),
        _ => f.text1.opacity(0.18),
    };
    div().flex_none().size(s(10.)).rounded_full().bg(color)
}

fn progress_bar(progress: f32, color: Hsla, f: &Fluent) -> Div {
    div()
        .w_full()
        .h(px(4.))
        .rounded_full()
        .bg(f.text1.opacity(0.1))
        .child(div().h_full().rounded_full().bg(color).w(relative(progress)))
}

fn speed_limit_tooltip(t: &TorrentInfo) -> String {
    let side = |enabled: bool, value: u32| if enabled { format!("{} KB/s", value) } else { "unlimited".to_string() };
    format!(
        "Speed limit: ↓ {} · ↑ {}",
        side(t.download_limit_enabled, t.download_limit),
        side(t.upload_limit_enabled, t.upload_limit)
    )
}

/// Ime torrenta. Tooltip (puno ime) ima samo kad je skraćeno i samo dok je miš na njemu; sve
/// ostalo o torrentu je u bočnoj traci (Linux: `connect_query_tooltip` u row.rs).
fn name_text(t: &TorrentInfo, tips: bool) -> InteractiveText {
    let name = SharedString::from(t.name.clone());
    let text = StyledText::new(name.clone());
    let layout = text.layout().clone();
    InteractiveText::new(("name", t.id as u64), text).tooltip(move |_, window, cx| {
        let shortened = layout.text() != name.as_ref();
        (tips && shortened).then(|| gpui_kit::component::tooltip::Tooltip::new(name.clone()).build(window, cx))
    })
}

/// Otvoren meni desnog klika (`AppView::ctx_menu`)
pub struct CtxMenu {
    menu: Entity<PopupMenu>,
    position: Point<Pixels>,
    _sub: Subscription,
}
