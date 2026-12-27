//! Bočna traka u izgledu Tabs: gore Properties izabranog torrenta u tabovima
//! (`properties_panel`), dole cela sesija (Session Speed, Session / Total)

use gtk::prelude::*;

use super::properties_panel::create_properties_panel;
use super::sidebar::{create_session_speed_section, SpeedChart};
use crate::utils::format_size;

/// Redovi koje osvežava `updates.rs` (Properties panel se osvežava sam)
#[derive(Clone)]
pub struct TabsWidgets {
    pub session_download_speed: libadwaita::ActionRow,
    pub session_upload_speed: libadwaita::ActionRow,
    pub session: TotalsRow,
    pub total: TotalsRow,
}

/// Jedan red statistike: preuzeto, poslato, odnos
#[derive(Clone)]
pub struct TotalsRow {
    downloaded: gtk::Label,
    uploaded: gtk::Label,
    ratio: gtk::Label,
}

impl TotalsRow {
    pub fn set(&self, downloaded: i64, uploaded: i64) {
        let ratio = if downloaded > 0 { uploaded as f64 / downloaded as f64 } else { 0.0 };
        self.downloaded.set_label(&format_size(downloaded));
        self.uploaded.set_label(&format_size(uploaded));
        self.ratio.set_label(&format!("{:.2}", ratio));
    }
}

/// Napravi stranu: tabovi (skroluje samo otvoren tab), pa sesija koja je uvek vidljiva
pub fn create_tabs_content(speed_chart: &SpeedChart) -> (libadwaita::ToolbarView, TabsWidgets) {
    let properties = gtk::Box::new(gtk::Orientation::Vertical, 0);
    properties.set_margin_start(12);
    properties.set_margin_end(12);
    properties.set_margin_top(12);
    properties.append(&create_properties_panel());

    let (speed_group, session_download_speed, session_upload_speed) =
        create_session_speed_section(speed_chart);
    let (totals, session, total) = create_totals_card();
    let session_box = gtk::Box::new(gtk::Orientation::Vertical, 12);
    session_box.set_margin_start(12);
    session_box.set_margin_end(12);
    session_box.set_margin_top(8);
    session_box.set_margin_bottom(12);
    session_box.append(&speed_group);
    session_box.append(&totals);

    let view = libadwaita::ToolbarView::new();
    view.set_content(Some(&properties));
    view.add_bottom_bar(&session_box);
    (view, TabsWidgets { session_download_speed, session_upload_speed, session, total })
}

/// Kartica na dnu sidebar-a: Session (od pokretanja aplikacije) i Total (svi torrenti u listi)
fn create_totals_card() -> (gtk::Grid, TotalsRow, TotalsRow) {
    let grid = gtk::Grid::builder()
        .row_spacing(8)
        .column_spacing(12)
        .build();
    grid.add_css_class("card");
    grid.add_css_class("fact-card");

    let add_row = |line: i32, title: &str, tooltip: &str| {
        let title = gtk::Label::builder().label(title).xalign(0.0).tooltip_text(tooltip).build();
        title.add_css_class("heading");
        grid.attach(&title, 0, line, 1, 1);

        let value = |column: i32, icon_name: &str, tooltip: &str| {
            let icon = gtk::Image::from_icon_name(icon_name);
            icon.add_css_class("status-icon");
            let label = gtk::Label::builder().xalign(0.0).build();
            label.add_css_class("numeric");
            let cell = gtk::Box::new(gtk::Orientation::Horizontal, 6);
            cell.set_hexpand(true);
            cell.set_tooltip_text(Some(tooltip));
            cell.append(&icon);
            cell.append(&label);
            grid.attach(&cell, column, line, 1, 1);
            label
        };
        let row = TotalsRow {
            downloaded: value(1, "go-down-symbolic", "Downloaded"),
            uploaded: value(2, "go-up-symbolic", "Uploaded"),
            ratio: value(3, "view-dual-symbolic", "Ratio"),
        };
        row.set(0, 0);
        row
    };
    let session = add_row(0, "Session", "Since Torrenter was started");
    let total = add_row(1, "Total", "All torrents in the list, since they were added");
    (grid, session, total)
}
