//! Zajednički delovi Properties tabova: pločice "ikonica, naziv, vrednost" u dve kolone
//! (Info, Limits) i brojevi sa natpisom ispod (Peers).

use gtk::prelude::*;
use libadwaita::prelude::*;

pub fn prefix_icon(row: &libadwaita::ActionRow, name: &str, class: &str) -> gtk::Image {
    let icon = gtk::Image::from_icon_name(name);
    icon.set_pixel_size(20);
    icon.add_css_class(class);
    row.add_prefix(&icon);
    icon
}

/// Pločica: naslov, ispod njega vrednost (`set_subtitle`)
pub fn tile(title: &str, icon_name: &str) -> libadwaita::ActionRow {
    let row = libadwaita::ActionRow::builder()
        .title(title)
        .title_lines(1)
        .subtitle_lines(1)
        .build();
    prefix_icon(&row, icon_name, "status-icon");
    row
}

/// Dve pločice jedna pored druge (kao u kartici Session Speed)
pub fn pair(left: &libadwaita::ActionRow, right: &libadwaita::ActionRow) -> libadwaita::ActionRow {
    let columns = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    columns.set_homogeneous(true);
    columns.append(&crate::ui::inline_row_list(left));
    columns.append(&crate::ui::inline_row_list(right));
    let row = libadwaita::ActionRow::new();
    row.set_child(Some(&columns));
    row
}

/// Kartica sa brojevima: podebljan broj, ispod njega sitan natpis. Elementi: (natpis, tooltip).
/// Vraća karticu i labele brojeva, istim redom.
pub fn count_card(rows: &[&[(&str, &str)]]) -> (gtk::Box, Vec<gtk::Label>) {
    let card = gtk::Box::new(gtk::Orientation::Vertical, 12);
    card.add_css_class("card");
    card.add_css_class("fact-card");
    let mut values = Vec::new();
    for tiles in rows {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        row.set_homogeneous(true);
        for (caption, tooltip) in *tiles {
            let value = gtk::Label::new(Some("0"));
            value.add_css_class("heading");
            value.add_css_class("numeric");
            let caption = gtk::Label::new(Some(caption));
            caption.add_css_class("caption");
            caption.add_css_class("dim-label");
            let tile = gtk::Box::new(gtk::Orientation::Vertical, 2);
            tile.set_tooltip_text(Some(tooltip));
            tile.append(&value);
            tile.append(&caption);
            row.append(&tile);
            values.push(value);
        }
        card.append(&row);
    }
    (card, values)
}
