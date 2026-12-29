//! Bočna traka (Linux: sidebar.rs + updates.rs `update_sidebar`): brzine i ukupno
//! za sesiju, pa izabrani torrent — veličina, napredak, prenos, limiti, vremena. To je izgled
//! Classic; u izgledu Tabs gore su Properties u tabovima (`properties/panel.rs`), dole sesija.

use crate::AppView;
use crate::density::{Density, LINE_HEIGHT, TITLE};
use crate::fluent::{Fluent, glyph, glyph_sized, icon, s};
use crate::layout::SidebarLayout;
use crate::properties::panel::{TABS, chart_card};
use crate::widgets::{Tip as _, card, cell, eta_cell, pair_row, pair_row_sized, pairs, sidebar_tabs};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use torrenter_core::transmission::TorrentInfo;
use torrenter_core::wanted::*;
use torrenter_core::{format_duration, format_size, format_speed, format_time_ago};

pub use torrenter_core::live::{SPEED_SAMPLES, SpeedHistory};

/// Classic: visina kartice Torrent Speed (Linux: `CLASSIC_HEIGHT` u speed_chart.rs)
const CHART_CARD: f32 = 126.;

impl AppView {
    /// ↓ / ↑ cele sesije (session-stats, ili zbir torrenta dok ih nema)
    pub fn session_speeds(&self) -> (i64, i64) {
        self.stats
            .as_ref()
            .map(|s| (s.download_speed, s.upload_speed))
            .unwrap_or_else(|| (self.torrents.iter().map(|t| t.rate_download).sum(), self.torrents.iter().map(|t| t.rate_upload).sum()))
    }

    pub fn render_sidebar(&self, f: &Fluent, width: Pixels, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        if self.layout == SidebarLayout::Tabs {
            return self.render_tabs_sidebar(f, width, window, cx).into_any_element();
        }
        let (down, up) = self.session_speeds();
        let (session_dl, session_ul) = self.session_totals();
        let active = self
            .stats
            .as_ref()
            .and_then(|s| s.active_torrent_count)
            .unwrap_or_else(|| self.torrents.iter().filter(|t| t.status == 4 || t.status == 6).count() as i32);
        let ratio = if session_dl > 0 { session_ul as f64 / session_dl as f64 } else { 0.0 };

        let mut content = div()
            .flex()
            .flex_col()
            .gap(s(8.))
            .px(s(12.))
            .pt(s(20.))
            .pb(s(24.))
            .when(!self.show_tiles, |d| d.child(section(f, "Session Speed")).child(self.speed_card(f, down, up, None)))
            .child(section(f, "Session Totals"))
            .child(pairs(
                f,
                vec![
                    [cell(icon::CHEVRON_DOWN, "Downloaded", format_size(session_dl)), cell(icon::CHEVRON_UP, "Uploaded", format_size(session_ul))],
                    [
                        cell(icon::FOLDER, "Active", if active == 1 { "1 torrent".to_string() } else { format!("{} torrents", active) }),
                        cell(icon::SYNC, "Ratio", format!("{:.2}", ratio)),
                    ],
                ],
            ))
            .child(div().my(s(12.)).h(px(1.)).bg(f.stroke))
            .child(section(f, "Selected Torrent"));

        match self.selected_torrent() {
            Some(t) => content = self.selected_sections(content, t, cx.weak_entity(), f),
            None => {
                content = content.child(
                    card(f)
                        .px(s(12.))
                        .py(s(16.))
                        .flex()
                        .items_center()
                        .gap(s(12.))
                        .child(glyph(icon::DOCUMENT).text_color(f.accent))
                        .child(div().text_color(f.text2).child("No torrent selected")),
                )
            }
        }

        div()
            .w(width)
            .flex_none()
            .h_full()
            .bg(f.chrome)
            .border_r_1()
            .border_color(f.stroke)
            .child(div().id("sidebar-scroll").size_full().overflow_y_scroll().child(content))
            .into_any_element()
    }

    /// Sesija = od pokretanja aplikacije (baseline pri prvom viđenju torrenta)
    fn session_totals(&self) -> (i64, i64) {
        self.torrents.iter().fold((0i64, 0i64), |(d, u), t| {
            let (d0, u0) = self.baseline.get(&t.id).copied().unwrap_or((t.downloaded_ever, t.uploaded_ever));
            (d + (t.downloaded_ever - d0).max(0), u + (t.uploaded_ever - u0).max(0))
        })
    }

    /// Izgled Tabs: Properties izabranog torrenta, ispod njih cela sesija (uvek vidljiva)
    fn render_tabs_sidebar(&self, f: &Fluent, width: Pixels, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (down, up) = self.session_speeds();
        let d = Density::of(window);
        let session = div()
            .flex_none()
            .flex()
            .flex_col()
            .gap(s(d.title_gap))
            .px(s(12.))
            .pt(s(d.top))
            .pb(s(d.bottom))
            .line_height(relative(LINE_HEIGHT))
            .when(!self.show_tiles, |session| {
                session
                    .child(div().h(s(TITLE)).flex_none().font_weight(FontWeight::BOLD).child("Session Speed"))
                    .child(self.speed_card(f, down, up, Some(d.row())))
            })
            .child(self.totals_card(f));
        let properties = match &self.panel {
            Some(panel) => panel.clone().into_any_element(),
            None => self.empty_panel(f, cx),
        };
        div()
            .w(width)
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .bg(f.chrome)
            .border_r_1()
            .border_color(f.stroke)
            .child(div().flex_1().min_h_0().child(properties))
            .child(session)
    }

    /// Nijedan torrent nije izabran: isti tabovi, poruka na sredini
    fn empty_panel(&self, f: &Fluent, cx: &mut Context<Self>) -> AnyElement {
        let this = cx.weak_entity();
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(sidebar_tabs("panel-tabs", f, &TABS, self.panel_tab, move |ix, _, cx| {
                let _ = this.update(cx, |this, cx| this.set_panel_tab(ix, cx));
            }))
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(s(8.))
                    .child(glyph_sized(icon::DOCUMENT, 48.).text_color(f.text3))
                    .child(div().text_base().font_weight(FontWeight::BOLD).child("No Selection"))
                    .child(div().text_color(f.text2).child("Select a torrent to view its properties")),
            )
            .into_any_element()
    }

    /// Session (od pokretanja aplikacije) i Total (svi torrenti u listi): preuzeto, poslato, odnos
    fn totals_card(&self, f: &Fluent) -> impl IntoElement {
        let total = self.torrents.iter().fold((0, 0), |(d, u), t| (d + t.downloaded_ever, u + t.uploaded_ever));
        let line = |title: &'static str, tip: &'static str, (down, up): (i64, i64)| {
            let ratio = if down > 0 { up as f64 / down as f64 } else { 0.0 };
            let value = |symbol: char, text: String| {
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(s(6.))
                    .child(glyph_sized(symbol, 14.).text_color(f.accent))
                    .child(div().truncate().child(text))
            };
            div()
                .id(title)
                .tip(tip)
                .h(s(20.))
                .flex()
                .items_center()
                .gap(s(8.))
                .child(div().w(s(58.)).flex_none().font_weight(FontWeight::BOLD).child(title))
                .child(value(icon::CHEVRON_DOWN, format_size(down)))
                .child(value(icon::CHEVRON_UP, format_size(up)))
                .child(value(icon::SYNC, format!("{:.2}", ratio)))
        };
        card(f)
            .px(s(12.))
            .py(s(10.))
            .flex()
            .flex_col()
            .gap(s(8.))
            .child(line("Session", "Since Torrenter was started", self.session_totals()))
            .child(line("Total", "All torrents in the list, since they were added", total))
    }

    /// Session Speed: ↓ / ↑ i ispod svake stubići za poslednji minut (kao Argus
    /// grafikoni, ali od običnih kutija — bez putanja i tekstura)
    fn speed_card(&self, f: &Fluent, down: i64, up: i64, row_height: Option<Rems>) -> impl IntoElement {
        let column = |upload: bool| {
            let series = self.speed_hist.series(upload);
            let peak = series.iter().copied().max().unwrap_or(0);
            let tip = if peak > 0 {
                format!("Last minute · peak {} {}", if upload { "↑" } else { "↓" }, format_speed(peak))
            } else {
                "Last minute · no transfer".to_string()
            };
            div()
                .id(if upload { "speed-chart-up" } else { "speed-chart-down" })
                .flex_1()
                .min_w_0()
                .px(s(12.))
                .pb(s(10.))
                .tip(tip)
                .child(speed_chart(&series, peak, f))
        };
        let speeds = [cell(icon::CHEVRON_DOWN, "Download", format!("↓ {}", speed(down))), cell(icon::CHEVRON_UP, "Upload", format!("↑ {}", speed(up)))];
        card(f)
            .overflow_hidden()
            .child(match row_height {
                Some(height) => pair_row_sized(f, speeds, height),
                None => pair_row(f, speeds),
            })
            .child(div().flex().child(column(false)).child(column(true)))
    }

    fn selected_sections(&self, content: Div, t: &TorrentInfo, app: WeakEntity<Self>, f: &Fluent) -> Div {
        let wanted = should_show_wanted_size(t);
        let stats = calculate_wanted_files_stats(t);
        let (size, progress) = if wanted {
            (format!("{} ✴️", format_size(stats.wanted_total_size)), stats.wanted_progress)
        } else {
            (format_size(t.total_size), t.percent_done)
        };
        let mut size_cell = cell(icon::HARD_DRIVE, "Size", size);
        if wanted {
            size_cell.tooltip = Some(format!("Wanted files only\nFull torrent: {}", format_size(t.total_size)));
        }

        let (d0, u0) = self.baseline.get(&t.id).copied().unwrap_or((t.downloaded_ever, t.uploaded_ever));
        let ratio = t.upload_ratio.unwrap_or(if t.downloaded_ever > 0 { t.uploaded_ever as f64 / t.downloaded_ever as f64 } else { 0.0 });
        let ratio = if ratio < 0.0 { 0.0 } else { ratio };
        let limit = |enabled: bool, value: u32| if enabled { format!("{} KB/s", value) } else { "Unlimited".to_string() };

        let added = t.added_date.filter(|d| *d > 0).map(format_time_ago).unwrap_or_else(|| "Unknown".into());
        // Torrent pokrenut pre aplikacije: vreme pokretanja aplikacije (kao Linux)
        let started = if t.status == 0 {
            "Not started".to_string()
        } else {
            t.start_date.filter(|d| *d > 0).map(|d| format_time_ago(d.max(self.app_start))).unwrap_or_else(|| "—".into())
        };
        let finished = t.status == 6 || get_effective_progress(t) >= 1.0;
        let eta = if t.status == 4 {
            t.eta.map_or_else(|| get_eta_info_with_wanted_support(t), torrenter_core::why::eta_text)
        } else {
            "—".to_string()
        };
        let active = t.activity_date.filter(|d| *d > 0).map(format_time_ago).unwrap_or_else(|| "—".into());

        let history = self.torrent_hist.get(&t.id);
        let [down, up] = [false, true].map(|upload| history.map(|h| h.series(upload)).unwrap_or_default());

        content
            .child(
                card(f)
                    .py(s(9.))
                    .flex()
                    .child(crate::why::why_row(t, self.why_slow(t), icon::DOCUMENT, true, app, f)),
            )
            .child(section(f, "Torrent Speed"))
            .child(chart_card([&down, &up], None, true, 8., f).h(s(CHART_CARD)).p(s(12.)))
            .child(section(f, "Torrent Info"))
            .child(pairs(f, vec![[size_cell, cell(icon::DOWNLOAD, "Progress", format!("{:.1}%", progress * 100.0))]]))
            .child(section(f, "Torrent Transfer"))
            .child(pairs(
                f,
                vec![
                    [
                        cell(icon::CHEVRON_DOWN, "Session DL", format_size((t.downloaded_ever - d0).max(0))),
                        cell(icon::CHEVRON_UP, "Session UL", format_size((t.uploaded_ever - u0).max(0))),
                    ],
                    [cell(icon::CHEVRON_DOWN, "Total DL", format_size(t.downloaded_ever)), cell(icon::CHEVRON_UP, "Total UL", format_size(t.uploaded_ever))],
                    [
                        cell(icon::SYNC, "Ratio", format!("{:.2}", ratio)),
                        cell(icon::CLOCK, "Time", t.seconds_downloading.map(format_duration).unwrap_or_else(|| "—".into())),
                    ],
                ],
            ))
            .child(section(f, "Torrent Speed Limits"))
            .child(pairs(
                f,
                vec![[
                    cell(icon::CHEVRON_DOWN, "Download", limit(t.download_limit_enabled, t.download_limit)),
                    cell(icon::CHEVRON_UP, "Upload", limit(t.upload_limit_enabled, t.upload_limit)),
                ]],
            ))
            .child(section(f, "Torrent Timeline"))
            .child(pairs(
                f,
                vec![
                    [cell(icon::CALENDAR, "Added", added), cell(icon::PLAY, "Started", started)],
                    [eta_cell(finished, eta), cell(icon::SYNC, "Active", active)],
                ],
            ))
    }
}

fn speed(bytes: i64) -> String {
    if bytes == 0 { "0".into() } else { format_speed(bytes) }
}

fn section(f: &Fluent, title: &str) -> Div {
    div().pt(s(8.)).pb(s(2.)).font_weight(FontWeight::BOLD).text_color(f.text1).child(title.to_string())
}

/// Stubići brzine cele sesije (prazno → tanka linija)
fn speed_chart(series: &[i64], peak: i64, f: &Fluent) -> impl IntoElement {
    div()
        .relative()
        .h(s(28.))
        .w_full()
        .child(speed_bars(series, peak, f))
        .child(div().absolute().left_0().right_0().bottom_0().h(px(1.)).bg(f.divider))
}

/// Stubići pune visine roditelja, najnoviji desno; `peak` = brzina za punu visinu.
/// Najmanje 2 px, da se i spor prenos vidi.
pub fn speed_bars(series: &[i64], peak: i64, f: &Fluent) -> Div {
    let pad = SPEED_SAMPLES.saturating_sub(series.len());
    let bar = |value: i64| {
        let shown = peak > 0 && value > 0;
        div().flex_1().h_full().flex().flex_col().justify_end().when(shown, |d| {
            d.child(
                div()
                    .w_full()
                    .h(relative((value as f32 / peak as f32).min(1.)))
                    .min_h(px(2.))
                    .rounded_t(px(1.5))
                    .bg(f.accent.opacity(0.85)),
            )
        })
    };
    div()
        .size_full()
        .flex()
        .items_end()
        .gap(px(2.))
        .children((0..pad).map(|_| bar(0)))
        .children(series.iter().map(|&v| bar(v)))
}
