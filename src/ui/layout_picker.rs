//! Classic / Tabs kao male slike prozora (Preferences › Appearance › Sidebar), iste kao izbor teme.

use super::theme_picker::{picture_choices, rounded, set_color, Colors, DARK, HEIGHT, LIGHT};
use gtk::cairo;
use torrenter_core::layout::SidebarLayout;

pub fn layout_picker(active: SidebarLayout, on_change: impl Fn(SidebarLayout) + 'static) -> gtk::Box {
    // Bez tooltip-a: opis je iznad slika
    let choices = [SidebarLayout::Classic, SidebarLayout::Tabs].map(|layout| (layout.key(), layout.title(), ""));
    picture_choices(&choices, active.key(), draw, move |key| on_change(SidebarLayout::from_config(key)))
}

fn draw(cr: &cairo::Context, width: f64, name: &str, accent: &gtk::gdk::RGBA) {
    let dark = libadwaita::StyleManager::default().is_dark();
    let Colors { window, sidebar, line, text, card } = if dark { DARK } else { LIGHT };
    let sheet = if dark { 0x3a3a3f } else { card };
    let bar = |x: f64, y: f64, length: f64, color: u32| {
        set_color(cr, color);
        rounded(cr, x, y, length, 3.0, 1.5);
        let _ = cr.fill();
    };
    let block = |x: f64, y: f64, width: f64, height: f64| {
        set_color(cr, sheet);
        rounded(cr, x, y, width, height, 3.5);
        let _ = cr.fill();
    };
    let accent_bar = |x: f64, y: f64, length: f64| {
        cr.set_source_rgb(accent.red().into(), accent.green().into(), accent.blue().into());
        rounded(cr, x, y, length, 3.0, 1.5);
        let _ = cr.fill();
    };

    let side = (width * 0.42).round();
    set_color(cr, window);
    let _ = cr.paint();
    set_color(cr, sidebar);
    cr.rectangle(0.0, 0.0, side, HEIGHT);
    let _ = cr.fill();

    let (left, inside) = (6.0, side - 12.0);
    if name == SidebarLayout::Tabs.key() {
        // Četiri taba, prvi izabran, pa svojstva torrenta
        let tab = (inside - 3.0 * 3.0) / 4.0;
        accent_bar(left, 8.0, tab);
        for i in 1..4 {
            bar(left + (tab + 3.0) * f64::from(i), 8.0, tab, line);
        }
        block(left, 16.0, inside, HEIGHT - 22.0);
        for (row, share) in [0.72, 0.5, 0.64, 0.42, 0.6, 0.5].into_iter().enumerate() {
            bar(left + 5.0, 22.0 + 8.5 * row as f64, (inside - 10.0) * share, line);
        }
    } else {
        // Tri kartice: sesija, torrent, prenos
        for i in 0..3 {
            let y = 6.0 + 24.0 * f64::from(i);
            block(left, y, inside, 21.0);
            bar(left + 5.0, y + 6.0, (inside - 10.0) * 0.5, line);
            bar(left + 5.0, y + 12.5, (inside - 10.0) * 0.8, line);
        }
    }

    // Lista torrenta: ime i traka napretka
    let (left, right) = (side + 8.0, width - 8.0);
    let inside = right - left;
    for (row, (title, done)) in [(0.6, 0.75), (0.45, 0.4), (0.7, 1.0)].into_iter().enumerate() {
        let y = 11.0 + 23.0 * row as f64;
        bar(left, y, inside * title, text);
        bar(left, y + 8.0, inside, line);
        accent_bar(left, y + 8.0, inside * done);
    }
}
