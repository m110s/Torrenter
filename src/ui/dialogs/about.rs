use libadwaita::prelude::*;

pub fn show_about_dialog(window: &libadwaita::ApplicationWindow) {
    let about_dialog = libadwaita::AboutDialog::builder()
        .application_name("Torrenter")
        .application_icon(crate::APP_ID)
        .version(env!("CARGO_PKG_VERSION"))
        .copyright("© 2025–2026")
        .developers(vec!["Milos".to_string(), "Claude.ai".to_string()])
        .website("https://github.com/m110s/Torrenter")
        .issue_url("https://github.com/m110s/Torrenter/issues")
        .license_type(gtk::License::Gpl30)
        .comments("A modern BitTorrent client built with GTK and Rust")
        .build();

    // Neke ideje za izgled i ponašanje (lista, svojstva torenta, gašenje) preuzete su iz Fragments-a.
    about_dialog.add_acknowledgement_section(
        Some("Inspired by"),
        &["Fragments by Felix Häcker https://apps.gnome.org/Fragments/"],
    );

    // Tabela IP → zemlja (Peers); licenca CC BY 4.0 traži navođenje sa linkom
    about_dialog.add_acknowledgement_section(Some("Country flags of peers"), &["IP Geolocation by DB-IP https://db-ip.com"]);

    about_dialog.present(Some(window));
}
