//! Kartica Content u Files tabu: od čega se torrent sastoji (video, zvuk, titlovi…) i koliko je
//! od svakog preuzeto (Linux: ui/content_card.rs). Računa `torrenter_core::content`.

use crate::fluent::{Fluent, s};
use crate::widgets::{Tip as _, card};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use torrenter_core::content::{Content, Part};

const BAR_HEIGHT: f32 = 8.;
/// Deo koji još nije preuzet
const MISSING: f32 = 0.22;

fn color(part: &Part, f: &Fluent) -> Hsla {
    part.color.map_or(f.accent, |hex| rgb(hex).into())
}

pub fn content_card(content: &Content, f: &Fluent) -> Stateful<Div> {
    let star = content.partial().then(|| torrenter_core::wanted::star_text(content.wanted, content.files));
    let last = content.parts.len().saturating_sub(1);
    let round = px(BAR_HEIGHT / 2.);
    let bar = div().flex().gap(px(2.)).h(s(BAR_HEIGHT)).w_full().children(content.parts.iter().enumerate().map(|(i, part)| {
        let color = color(part, f);
        let progress = part.progress();
        // Ivice trake su zaobljene na prvom i poslednjem delu (GPUI ne seče sadržaj po luku)
        let ends = |d: Div, right: bool| d.when(i == 0, |d| d.rounded_l(round)).when(i == last && right, |d| d.rounded_r(round));
        let done = div().h_full().w(relative(progress)).bg(color);
        ends(div().h_full().w(relative(part.width)).bg(color.opacity(MISSING)), true).child(ends(done, progress >= 1.))
    }));
    let legend = div().flex().flex_wrap().gap_x(s(14.)).gap_y(s(4.)).text_xs().children(content.parts.iter().map(|part| {
        let (label, value) = content.legend(part);
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(s(5.))
            .child(div().size(s(8.)).rounded(px(2.5)).bg(color(part, f)))
            .child(label)
            .child(div().text_color(f.text2).child(value))
    }));
    card(f)
        .id("content")
        .tip_opt(star)
        .p(s(12.))
        .flex()
        .flex_col()
        .gap(s(8.))
        .child(
            div()
                .flex()
                .gap(s(8.))
                .child(div().flex_1().min_w_0().truncate().font_weight(FontWeight::BOLD).child(content.title()))
                .child(div().flex_none().text_color(f.text2).child(content.files_text())),
        )
        .child(bar)
        .when(!content.parts.is_empty(), |d| d.child(legend))
}
