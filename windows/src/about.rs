//! About Torrenter (Linux: dialogs/about.rs, AdwAboutDialog): ikonica, ime, verzija,
//! opis, autori, licenca, „Inspired by“ Fragments i BoltTorrent. Windows instalacija nosi
//! transmission-daemon (bin\), pa je naveden sa svojom licencom (licenses\).

use crate::fluent::{fluent, s};
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::link::Link;
use gpui_kit::*;
use std::sync::Arc;

const NAME: &str = "Torrenter";
const COMMENTS: &str = "A simple BitTorrent client powered by Transmission";
const DEVELOPERS: &str = "Milos, Claude.ai";
const COPYRIGHT: &str = "© 2024–2026";
const WEBSITE: &str = "https://github.com/m110s/Torrenter";
const LICENSE_URL: &str = "https://www.gnu.org/licenses/gpl-3.0.html";
/// Uz Windows verziju (installer: bin\ i licenses\)
const BUNDLED: &[(&str, &str, &str)] = &[("Transmission", "GPL v2 / v3", "https://transmissionbt.com")];
/// Linux About › Acknowledgements
const INSPIRED_BY: &[(&str, &str)] = &[
    ("Fragments by Felix Häcker", "https://apps.gnome.org/Fragments/"),
    ("BoltTorrent by Piwqust", "https://github.com/Piwqust/BoltTorrent"),
];
/// Tabela IP → zemlja (Peers); licenca CC BY 4.0 traži navođenje sa linkom
const COUNTRIES_BY: (&str, &str) = ("IP Geolocation by DB-IP", "https://db-ip.com");

fn icon() -> Arc<Image> {
    crate::icons::image(crate::icons::Svg::App, gpui_kit::black())
}

fn link(id: &'static str, text: &'static str, url: &'static str) -> Link {
    Link::new(id).href(url).child(text)
}

pub fn open(window: &mut Window, cx: &mut App) {
    window.open_dialog(cx, move |dialog, _, cx| {
        let f = fluent(cx).clone();
        // Red „naziv — vrednost“ u donjem delu (Credits / Legal na Linux-u)
        let info = |label: &'static str, value: AnyElement| {
            div()
                .flex()
                .gap(s(12.))
                .child(div().w(s(96.)).flex_none().text_color(f.text2).child(label))
                .child(div().flex_1().min_w_0().child(value))
        };
        let bundled = div().flex().flex_col().gap(s(4.)).children(BUNDLED.iter().enumerate().map(|(i, (name, license, url))| {
            div()
                .flex()
                .gap(s(6.))
                .child(Link::new(("bundled", i)).href(*url).child(*name))
                .child(div().text_color(f.text2).child(format!("({license})")))
        }));
        let inspired_by = div().flex().flex_col().gap(s(4.)).children(
            INSPIRED_BY.iter().enumerate().map(|(i, (name, url))| div().flex().child(Link::new(("inspired", i)).href(*url).child(*name))),
        );
        dialog
            .bg(f.card)
            .w(px(440.))
            .child(
                div()
                    .font_family(crate::fluent::ui_font())
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(s(4.))
                    .pt(s(8.))
                    .child(img(icon()).size(s(96.)).mb(s(8.)))
                    .child(div().text_xl().font_weight(FontWeight::BOLD).child(NAME))
                    .child(div().text_sm().text_color(f.text2).child(format!("Version {}", env!("CARGO_PKG_VERSION"))))
                    .child(div().mt(s(8.)).px(s(16.)).text_center().child(COMMENTS))
                    .child(div().mt(s(8.)).child(link("website", "Website", WEBSITE)))
                    .child(
                        div()
                            .mt(s(16.))
                            .pt(s(16.))
                            .w_full()
                            .border_t_1()
                            .border_color(f.divider)
                            .text_sm()
                            .flex()
                            .flex_col()
                            .gap(s(8.))
                            .child(info("Developers", DEVELOPERS.into_any_element()))
                            .child(info(
                                "License",
                                div()
                                    .flex()
                                    .gap(s(6.))
                                    .child(div().child(COPYRIGHT))
                                    .child(link("license", "GNU GPL v3.0", LICENSE_URL))
                                    .into_any_element(),
                            ))
                            .child(info("Includes", bundled.into_any_element()))
                            .child(info("Inspired by", inspired_by.into_any_element()))
                            .child(info(
                                "Peer countries",
                                Link::new("countries").href(COUNTRIES_BY.1).child(COUNTRIES_BY.0).into_any_element(),
                            )),
                    ),
            )
    });
}
