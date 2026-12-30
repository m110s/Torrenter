//! About Torrenter (Linux: dialogs/about.rs, AdwAboutDialog): ikonica, ime, verzija,
//! opis, autori, licenca, „Inspired by“ Fragments i BoltTorrent. Windows instalacija nosi
//! transmission-daemon (bin\), pa je naveden sa svojom licencom (licenses\).

use crate::fluent::{Fluent, glyph, icon};
use crate::settings_ui::{Card, Section, about_card, links};
use gpui_kit::*;
use std::sync::Arc;

const NAME: &str = "Torrenter";
const COMMENTS: &str = "A simple BitTorrent client powered by Transmission";
const DEVELOPERS: &str = "Milos, Claude.ai";
const COPYRIGHT: &str = "© 2024–2026";
const WEBSITE: &[(&str, &str)] = &[("github.com/m110s/Torrenter", "https://github.com/m110s/Torrenter")];
const LICENSE: &[(&str, &str)] = &[("GNU GPL v3.0", "https://www.gnu.org/licenses/gpl-3.0.html")];
/// Uz Windows verziju (installer: bin\ i licenses\)
const BUNDLED: &[(&str, &str)] = &[("transmissionbt.com (GPL v2 / v3)", "https://transmissionbt.com")];
/// Linux About › Acknowledgements
const INSPIRED_BY: &[(&str, &str)] = &[
    ("Fragments by Felix Häcker", "https://apps.gnome.org/Fragments/"),
    ("BoltTorrent by Piwqust", "https://github.com/Piwqust/BoltTorrent"),
];
/// Tabela IP → zemlja (Peers); licenca CC BY 4.0 traži navođenje sa linkom
const COUNTRIES_BY: &[(&str, &str)] = &[("IP Geolocation by DB-IP", "https://db-ip.com")];

fn app_icon() -> Arc<Image> {
    crate::icons::image(crate::icons::Svg::App, gpui_kit::black())
}

/// Settings › About
pub fn sections(f: &Fluent) -> Vec<Section> {
    let name = about_card(app_icon(), NAME, env!("CARGO_PKG_VERSION"), COMMENTS, f);
    vec![
        Section::new(
            "",
            vec![
                name,
                Card::new(glyph(icon::GLOBE), "Website").about("Source code, new versions, reporting problems").control(links("website", WEBSITE)),
                Card::new(glyph(icon::CONTACT), "Developers").about(DEVELOPERS),
                Card::new(glyph(icon::DOCUMENT), "License").about(COPYRIGHT).control(links("license", LICENSE)),
            ],
        ),
        Section::new(
            "Thanks to",
            vec![
                Card::new(glyph(icon::DOWNLOAD), "Transmission").about("Does the downloading; comes with Torrenter").control(links("bundled", BUNDLED)),
                Card::new(glyph(icon::LIGHTBULB), "Inspired by").control(links("inspired", INSPIRED_BY)),
                Card::new(glyph(icon::FLAG), "Countries of peers").control(links("countries", COUNTRIES_BY)),
            ],
        ),
    ]
}
