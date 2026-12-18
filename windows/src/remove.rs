//! Remove Torrent? (Linux: dialogs/remove_torrent.rs): „Remove downloaded data as well“,
//! Enter = Remove, Esc = Cancel. Delete otvara bez podataka, Shift+Delete sa podacima.

use crate::AppView;
use crate::fluent::fluent;
use gpui_kit::component::{WindowExt as _, button::ButtonVariant, checkbox::Checkbox};
use gpui_kit::*;
use std::cell::Cell;
use std::rc::Rc;

pub fn open(view: WeakEntity<AppView>, id: i32, with_data: bool, window: &mut Window, cx: &mut App) {
    let delete_data = Rc::new(Cell::new(with_data));
    window.open_alert_dialog(cx, move |alert, _, cx| {
        let f = fluent(cx).clone();
        let (toggle, ok) = (delete_data.clone(), delete_data.clone());
        let view = view.clone();
        alert
            .bg(f.card)
            .confirm()
            .title("Remove Torrent?")
            .description("Once removed, continuing the transfer will require the torrent file or magnet link.")
            .child(
                div().pt_2().child(
                    Checkbox::new("remove-data")
                        .label("Remove downloaded data as well")
                        .checked(delete_data.get())
                        .on_click(move |on: &bool, window, _| {
                            toggle.set(*on);
                            window.refresh();
                        }),
                ),
            )
            .ok_text("Remove")
            .ok_variant(ButtonVariant::Danger)
            .on_ok(move |_, window, cx| {
                let delete = ok.get();
                let _ = view.update(cx, |this, cx| {
                    this.run_action(
                        "Remove torrent",
                        crate::rpc::call(move |mut c| async move {
                            let r = c.remove_torrent(id, delete).await;
                            (c, r)
                        }),
                        window,
                        cx,
                    );
                });
                true
            })
    });
}
