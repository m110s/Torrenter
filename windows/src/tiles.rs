//! Pločice iznad liste, za sve torrente zajedno (Linux: ui/tiles.rs): Download i Upload sa
//! grafikonom, kad je sve gotovo (ili šta je poslednje završeno) i koliko je danas preuzeto i poslato. Dok su prikazane, bočna traka nema
//! Session Speed, a statusna traka brzine.

use crate::AppView;
use crate::fluent::{Fluent, glyph_sized, icon, s};
use crate::sidebar::speed_bars;
use crate::widgets::{Tip as _, card};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use torrenter_core::format_speed;
use torrenter_core::history::{self, Day};
use torrenter_core::overview::{done, speed_text, today};

const CHART_HEIGHT: f32 = 20.;
const VALUE_HEIGHT: f32 = 22.;
/// Najmanji razmak između dva broja u Today
const NUMBERS_GAP: Pixels = px(8.);

impl AppView {
    pub fn set_show_tiles(&mut self, shown: bool, cx: &mut Context<Self>) {
        self.show_tiles = shown;
        crate::density::set_session_speed(!shown);
        cx.notify();
    }

    pub fn render_tiles(&self, f: &Fluent, cx: &mut Context<Self>) -> Option<Div> {
        if !self.show_tiles {
            return None;
        }
        let (down, up) = self.session_speeds();
        let speed_tile = |title: &'static str, symbol: char, arrow: &str, speed: i64, upload: bool| {
            let series = self.speed_hist.series(upload);
            let peak = series.iter().copied().max().unwrap_or(0);
            let tip = format!("Last minute · peak {} {}", arrow, format_speed(peak));
            tile(title, symbol, big(speed_text(speed)), tip, speed_bars(&series, peak, f), f)
        };
        let done = done(&self.torrents);
        let week = history::week();
        let today = today(&week);
        let detail = div().size_full().flex().items_end().child(div().text_xs().text_color(f.text2).truncate().child(done.tile.detail));
        let done_icon = if done.torrent.is_some() { icon::CHECK_MARK } else { icon::CLOCK };
        let done_tile = tile(done.title, done_icon, big(done.tile.value), done.tile.tooltip, detail, f).when_some(done.torrent, |tile, id| {
            tile.cursor_pointer()
                .hover(|d| d.border_color(f.accent))
                .on_click(cx.listener(move |this, _, window, cx| this.find_in_list(id, window, cx)))
        });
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
                .child(done_tile)
                .child(tile("Today", icon::CALENDAR, today_numbers(today.downloaded, today.uploaded), today.tooltip, week_bars(&week, f), f)),
        )
    }
}

/// Naziv, velika vrednost, na dnu grafikon ili sitan tekst
fn tile(title: &'static str, symbol: char, value: Div, tooltip: String, bottom: Div, f: &Fluent) -> Stateful<Div> {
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
        .child(value.h(s(VALUE_HEIGHT)).font_weight(FontWeight::BOLD))
        .child(div().h(s(CHART_HEIGHT)).w_full().child(bottom))
}

fn big(value: String) -> Div {
    div().text_size(s(17.)).truncate().child(value)
}

/// Dva broja u istom redu, preuzeto levo i poslato desno; u uskoj pločici slova se smanje taman
/// koliko treba, umesto da se broj skrati
fn today_numbers(downloaded: String, uploaded: String) -> Div {
    let texts = [SharedString::from(downloaded), SharedString::from(uploaded)];
    div().text_size(s(14.5)).child(
        canvas(
            move |bounds, window, _| {
                let style = window.text_style();
                let size = style.font_size.to_pixels(window.rem_size());
                let shape = |size: Pixels| {
                    texts.clone().map(|text| {
                        let run = style.to_run(text.len());
                        window.text_system().shape_line(text, size, &[run], None)
                    })
                };
                let full = shape(size);
                let scale = (bounds.size.width - NUMBERS_GAP) / (full[0].width() + full[1].width());
                if scale < 1. { shape(size * scale) } else { full }
            },
            |bounds, [downloaded, uploaded], window, cx| {
                let right = point(bounds.right() - uploaded.width(), bounds.top());
                for (line, origin) in [(downloaded, bounds.origin), (uploaded, right)] {
                    let _ = line.paint(origin, bounds.size.height, TextAlign::Left, None, window, cx);
                }
            },
        )
        .size_full(),
    )
}

/// Preuzeto i poslato zajedno, po danima; današnji stubić je pune boje
fn week_bars(week: &[Day; 7], f: &Fluent) -> Div {
    div().size_full().flex().items_end().gap(px(4.)).children(week.iter().enumerate().map(|(i, day)| {
        // Dan bez saobraćaja je tanka linija
        let least = if day.total() > 0 { 3. } else { 1. };
        div()
            .flex_1()
            .h(relative(day.share(week) as f32))
            .min_h(px(least))
            .bg(if i == 6 { f.accent } else { f.accent.opacity(0.35) })
    }))
}
