pub mod data_object;
pub mod dialogs;
pub mod header;
pub mod piece_map_panel;
pub mod port_status;
pub mod properties_panel;
pub mod sidebar;
pub mod sidebar_tabs;
pub mod sidebar_layout;
pub mod status_bar;
pub mod torrent_list;
pub mod turtle_popover;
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
