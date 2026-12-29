//! Pločice iznad liste, za sve torrente zajedno (Linux: ui/tiles.rs): Download i Upload sa
//! grafikonom, kad je sve gotovo i koliko je preuzeto danas. Dok su prikazane, bočna traka nema
//! Session Speed, a statusna traka brzine.

use crate::AppView;
use crate::fluent::{Fluent, glyph_sized, icon, s};
use crate::sidebar::speed_bars;
use crate::widgets::{Tip as _, card};
use gpui_kit::*;
use torrenter_core::format_speed;
use torrenter_core::history::{self, Day};
use torrenter_core::overview::{all_done, speed_text, today};

const CHART_HEIGHT: f32 = 20.;

impl AppView {
    pub fn set_show_tiles(&mut self, shown: bool, cx: &mut Context<Self>) {
        self.show_tiles = shown;
        crate::density::set_session_speed(!shown);
        cx.notify();
    }

    pub fn render_tiles(&self, f: &Fluent) -> Option<Div> {
        if !self.show_tiles {
            return None;
        }
        let (down, up) = self.session_speeds();
        let speed_tile = |title: &'static str, symbol: char, arrow: &str, speed: i64, upload: bool| {
            let series = self.speed_hist.series(upload);
            let peak = series.iter().copied().max().unwrap_or(0);
            let tip = format!("Last minute · peak {} {}", arrow, format_speed(peak));
            tile(title, symbol, speed_text(speed), tip, speed_bars(&series, peak, f), f)
        };
        let done = all_done(&self.torrents);
        let week = history::week();
        let today = today(&week);
        let detail = div().size_full().flex().items_end().child(div().text_xs().text_color(f.text2).truncate().child(done.detail));
        Some(
            div()
                .flex_none()
                .flex()
                .gap(s(10.))
                .px(s(36.))
                .pt(s(12.))
                .pb(s(14.))
                .child(speed_tile("Download", icon::CHEVRON_DOWN, "↓", down, false))
                .child(speed_tile("Upload", icon::CHEVRON_UP, "↑", up, true))
                .child(tile("All done in", icon::CLOCK, done.value, done.tooltip, detail, f))
                .child(tile("Today", icon::CALENDAR, today.value, today.tooltip, week_bars(&week, f), f)),
        )
    }
}

/// Naziv, velika vrednost, na dnu grafikon ili sitan tekst
fn tile(title: &'static str, symbol: char, value: String, tooltip: String, bottom: Div, f: &Fluent) -> impl IntoElement {
    card(f)
        .id(title)
        .tip(tooltip)
        .flex_1()
        .min_w_0()
        .px(s(10.))
        .py(s(8.))
        .flex()
        .flex_col()
        .gap(s(4.))
        .line_height(relative(1.3))
        .child(
            div()
                .flex()
                .items_center()
                .gap(s(6.))
                .text_xs()
                .child(glyph_sized(symbol, 12.).text_color(f.accent))
                .child(div().flex_1().min_w_0().truncate().child(title)),
        )
        .child(div().text_size(s(17.)).font_weight(FontWeight::BOLD).truncate().child(value))
        .child(div().h(s(CHART_HEIGHT)).w_full().child(bottom))
}

/// Preuzeto po danima; današnji stubić je pune boje
fn week_bars(week: &[Day; 7], f: &Fluent) -> Div {
    let most = week.iter().map(|d| d.downloaded).max().unwrap_or(0).max(1) as f32;
    div().size_full().flex().items_end().gap(px(4.)).children(week.iter().enumerate().map(|(i, day)| {
        // Dan bez preuzimanja je tanka linija
        let least = if day.downloaded > 0 { 3. } else { 1. };
        div()
            .flex_1()
            .h(relative(day.downloaded as f32 / most))
            .min_h(px(least))
            .bg(if i == 6 { f.accent } else { f.accent.opacity(0.35) })
    }))
}
