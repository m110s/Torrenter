use gtk::prelude::*;

pub fn show_about_dialog(window: &libadwaita::ApplicationWindow) {
    let about_dialog = libadwaita::AboutWindow::builder()
        .application_name("Torrenter")
        .application_icon("com.example.torrenter")
        .version("0.1.0")
        .developer_name("Developer")
        .website("https://github.com/example/torrenter")
        .license_type(gtk::License::MitX11)
        .comments("A modern BitTorrent client built with GTK and Rust")
        .modal(true)
        .transient_for(window)
        .build();

    about_dialog.present();
}
