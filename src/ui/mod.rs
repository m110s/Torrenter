pub mod progress_row;
pub mod content_card;
pub mod data_object;
pub mod dialogs;
pub mod header;
pub mod piece_map_panel;
pub mod play;
pub mod fixes;
pub mod port_status;
pub mod properties_panel;
pub mod sidebar;
pub mod sidebar_tabs;
pub mod totals_card;
pub mod sidebar_layout;
pub mod site_panel;
pub mod status_bar;
pub mod layout_picker;
pub mod theme_picker;
pub mod tiles;
pub mod torrent_list;
pub mod tracker_list;
pub mod speed_menu;
pub mod seed_goal;
pub mod why_row;
pub mod window;

pub use window::build_ui;

/// Napomena, upozorenje, greška: sopstvene ikonice (u nekim temama su blede ili dvobojne)
pub const NOTE_ICON: &str = "torrenter-note-symbolic";
pub const WARNING_ICON: &str = "torrenter-warning-symbolic";
pub const ERROR_ICON: &str = "torrenter-error-symbolic";

/// AdwActionRow sme da stoji samo u GtkListBox-u (inače libadwaita upozorava
/// "AdwActionRow placed into GtkBox"). Za redove koji stoje u običnom Box-u (dva polja
/// jedno pored drugog, naslovni red iznad liste…) svaki red dobija sopstveni prozirni
/// ListBox (CSS .inline-row-list — bez pozadine liste, bez padding-a, bez selekcije).
pub fn inline_row_list(row: &libadwaita::ActionRow) -> gtk::ListBox {
    use gtk::prelude::*;
    let list = gtk::ListBox::new();
    list.set_selection_mode(gtk::SelectionMode::None);
    list.add_css_class("inline-row-list");
    list.append(row);
    list
}

/// Tooltip samo kad se tekst promeni: inače bi osvežavanje na 2 s diralo otvoren tooltip
pub fn set_tooltip(widget: &impl gtk::prelude::IsA<gtk::Widget>, text: Option<&str>) {
    use gtk::prelude::*;
    if widget.tooltip_text().as_deref() != text {
        widget.set_tooltip_text(text);
    }
}

/// Tačkica stanja ispred teksta (trackeri, port, Health); `None` = bez nje.
/// Crta je CSS (`.status-dot`), jer je znak ● u svakom fontu druge veličine.
pub fn set_status_dot(widget: &impl gtk::prelude::IsA<gtk::Widget>, dot: Option<torrenter_core::health::Dot>) {
    use gtk::prelude::*;
    use torrenter_core::health::Dot;
    for (class, on) in [
        ("status-dot", dot.is_some()),
        ("dot-ok", dot == Some(Dot::Good)),
        ("dot-warning", dot == Some(Dot::Warning)),
        ("dot-bad", dot == Some(Dot::Bad)),
    ] {
        if on {
            widget.add_css_class(class);
        } else {
            widget.remove_css_class(class);
        }
    }
}

/// Pločica čiji i naslov zavisi od podataka: ("Connected: 3", "2 seed • 1 leech")
pub fn set_tile(row: &libadwaita::ActionRow, (title, text): (String, String)) {
    use libadwaita::prelude::*;
    row.set_title(&title);
    row.set_subtitle(&text);
}

/// Tekst za ETA kad je preuzimanje završeno (zeleno — CSS .eta-finished)
pub use torrenter_core::wanted::FINISHED;

/// Upisuje ETA u red; završeno preuzimanje = zeleno „Finished“ (Transmission tada javlja -1)
pub fn set_eta(row: &libadwaita::ActionRow, finished: bool, eta: &str) {
    use gtk::prelude::*;
    use libadwaita::prelude::*;
    if finished {
        row.add_css_class("eta-finished");
        row.set_subtitle(FINISHED);
    } else {
        row.remove_css_class("eta-finished");
        row.set_subtitle(eta);
    }
}
