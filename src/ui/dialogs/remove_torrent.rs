use gtk::prelude::*;
use libadwaita::prelude::*;

use crate::{get_transmission_client, update_client_session_id};

pub fn show_remove_dialog(
    window: &gtk::Window,
    torrent_id: i32,
    _torrent_name: &str,
    pre_select_delete_data: bool,
) {
    let dialog = libadwaita::AlertDialog::builder()
        .heading("Remove Torrent?")
        .body("Once removed, continuing the transfer will require the torrent file or magnet link.")
        .build();

    let content_box = gtk::Box::new(gtk::Orientation::Vertical, 12);
    content_box.set_margin_top(12);
    content_box.set_margin_bottom(12);
    content_box.set_margin_start(12);
    content_box.set_margin_end(12);

    // Checkbox umesto SwitchRow
    let remove_data_check = gtk::CheckButton::builder()
        .label("Remove downloaded data as well")
        .active(pre_select_delete_data)
        .build();
    content_box.append(&remove_data_check);

    dialog.set_extra_child(Some(&content_box));
    dialog.add_response("cancel", "Cancel");
    dialog.add_response("remove", "Remove");
    dialog.set_response_appearance("remove", libadwaita::ResponseAppearance::Destructive);
    // Enter potvrđuje brisanje, Escape otkazuje
    dialog.set_default_response(Some("remove"));
    dialog.set_close_response("cancel");

    dialog.connect_response(None, move |dialog, response| {
        if response == "remove" {
            let delete_data = remove_data_check.is_active();

            // RPC na TOKIO_RUNTIME (reqwest traži Tokio reactor), refresh na GTK threadu
            gtk::glib::spawn_future_local(async move {
                crate::run_on_tokio(async move {
                    let transmission_url = crate::config::transmission_url();
                    if let Ok(mut client) = get_transmission_client(&transmission_url) {
                        if let Err(e) = client.remove_torrent(torrent_id, delete_data).await {
                            eprintln!("❌ Failed to remove torrent {}: {}", torrent_id, e);
                        }
                        if let Some(session_id) = &client.session_id {
                            update_client_session_id(&transmission_url, session_id.clone());
                        }
                    }
                })
                .await;

                // Trigger immediate UI refresh (already on main thread)
                crate::ui::torrent_list::trigger_immediate_refresh();
            });
        }
        dialog.close();
    });

    dialog.present(Some(window));
}
