//! Bočna traka u izgledu Tabs: gore Properties izabranog torrenta u tabovima
//! (`properties_panel`), dole cela sesija (Session Speed, Session / Total)

use gtk::prelude::*;

use super::properties_panel::create_properties_panel;
use super::sidebar::{create_session_speed_section, SpeedChart};
use super::totals_card::TotalsCard;

/// Redovi koje osvežava `updates.rs` (Properties panel se osvežava sam)
#[derive(Clone)]
pub struct TabsWidgets {
    pub session_download_speed: libadwaita::ActionRow,
    pub session_upload_speed: libadwaita::ActionRow,
    pub totals: TotalsCard,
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
    let totals = TotalsCard::new();
    let session_box = gtk::Box::new(gtk::Orientation::Vertical, 12);
    session_box.set_margin_start(12);
    session_box.set_margin_end(12);
    session_box.set_margin_top(8);
    session_box.set_margin_bottom(12);
    session_box.append(&speed_group);
    session_box.append(&totals.root);

    let view = libadwaita::ToolbarView::new();
    view.set_content(Some(&properties));
    view.add_bottom_bar(&session_box);
    (view, TabsWidgets { session_download_speed, session_upload_speed, totals })
}
