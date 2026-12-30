pub mod progress_row;
pub mod data_object;
pub mod dialogs;
pub mod header;
pub mod piece_map_panel;
pub mod fixes;
pub mod port_status;
pub mod properties_panel;
pub mod sidebar;
pub mod sidebar_tabs;
pub mod totals_card;
pub mod sidebar_layout;
pub mod status_bar;
pub mod tiles;
pub mod torrent_list;
pub mod tracker_list;
pub mod speed_menu;
pub mod seed_goal;
pub mod why_row;
pub mod window;

pub use window::build_ui;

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
