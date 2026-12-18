//! Add Torrent (Linux: dialogs/add_torrent.rs): torrent URL ili magnet link, ili .torrent
//! fajl (Browse files…). Ctrl+O odmah otvara izbor fajla, Ctrl+U fokusira polje za link.

use crate::AppView;
use crate::fluent::{fluent, glyph, icon, s};
use crate::widgets::group;
use gpui_kit::component::{
    WindowExt as _,
    button::{Button, ButtonVariants as _},
    input::{Input, InputState},
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::path::PathBuf;

pub enum Initial {
    Empty,
    /// Odmah izbor fajla (Ctrl+O, Add Torrent File…)
    Browse,
    Link(String),
    File(PathBuf),
}

pub struct AddForm {
    link: Entity<InputState>,
    file: Option<PathBuf>,
}

impl AddForm {
    fn pick_file(this: Entity<Self>, window: &mut Window, cx: &mut App) {
        let start = torrenter_core::config::AppConfig::load().ok().map(|c| c.download_dir);
        window
            .spawn(cx, async move |cx| {
                let picked = cx
                    .background_spawn(async move {
                        let mut d = rfd::FileDialog::new().set_title("Select torrent file").add_filter("Torrent files", &["torrent"]);
                        if let Some(dir) = start.filter(|d| d.is_dir()) {
                            d = d.set_directory(dir);
                        }
                        d.pick_file()
                    })
                    .await;
                if let Some(path) = picked {
                    let _ = this.update(cx, |form, cx| {
                        form.file = Some(path);
                        cx.notify();
                    });
                }
            })
            .detach();
    }
}

impl Render for AddForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let f = fluent(cx).clone();
        let this = cx.entity();
        let file_text = match &self.file {
            Some(p) => format!("Selected: {}", p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()),
            None => "No file selected".to_string(),
        };
        div()
            .flex()
            .flex_col()
            .gap(s(24.))
            .pt(s(8.))
            .child(group(
                &f,
                "From URL or Magnet Link",
                Some("Paste a torrent URL or magnet link below"),
                None,
                vec![div().p(s(4.)).child(Input::new(&self.link).cleanable(true).prefix(glyph(icon::LINK).text_color(f.text2))).into_any_element()],
                false,
            ))
            .child(group(
                &f,
                "From Torrent File",
                Some("Select a .torrent file"),
                None,
                vec![div()
                    .flex()
                    .items_center()
                    .gap(s(12.))
                    .child(
                        Button::new("browse")
                            .label("Browse files…")
                            .on_click(move |_, window, cx| AddForm::pick_file(this.clone(), window, cx)),
                    )
                    .child(div().flex_1().min_w_0().truncate().text_color(f.text2).child(file_text))
                    .when(self.file.is_some(), |d| {
                        d.child(Button::new("clear-file").ghost().child(glyph(icon::CANCEL)).on_click(cx.listener(|this, _, _, cx| {
                            this.file = None;
                            cx.notify();
                        })))
                    })
                    .into_any_element()],
                false,
            ))
    }
}

pub fn open(view: WeakEntity<AppView>, initial: Initial, window: &mut Window, cx: &mut App) {
    let link_value = match &initial {
        Initial::Link(l) => l.clone(),
        _ => String::new(),
    };
    let form = cx.new(|cx| AddForm {
        link: cx.new(|cx| InputState::new(window, cx).placeholder("Torrent URL or Magnet Link").default_value(link_value)),
        file: match &initial {
            Initial::File(p) => Some(p.clone()),
            _ => None,
        },
    });
    if matches!(initial, Initial::Empty | Initial::Link(_)) {
        let link = form.read(cx).link.clone();
        window.defer(cx, move |window, cx| link.update(cx, |input, cx| input.focus(window, cx)));
    }
    if matches!(initial, Initial::Browse) {
        AddForm::pick_file(form.clone(), window, cx);
    }

    window.open_dialog(cx, move |dialog, _, cx| {
        let f = fluent(cx).clone();
        let (form_ok, form_cancel) = (form.clone(), form.clone());
        let view = view.clone();
        let _ = form_cancel;
        dialog
            .bg(f.card)
            .title("Add Torrent")
            .w(px(520.))
            .child(form.clone())
            .footer(
                div()
                    .w_full()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(Button::new("add-cancel").label("Cancel").min_w(px(96.)).on_click(|_, window, cx| window.close_dialog(cx)))
                    .child({
                        let view = view.clone();
                        let form = form_ok.clone();
                        Button::new("add-ok").label("Add").primary().min_w(px(96.)).on_click(move |_, window, cx| {
                            if submit(&view, &form, window, cx) {
                                window.close_dialog(cx);
                            }
                        })
                    }),
            )
            .on_ok(move |_, window, cx| submit(&view, &form_ok, window, cx))
    });
}

/// Dodaj; false = nema šta (dijalog ostaje otvoren)
fn submit(view: &WeakEntity<AppView>, form: &Entity<AddForm>, window: &mut Window, cx: &mut App) -> bool {
    let (link, file) = {
        let form = form.read(cx);
        (form.link.read(cx).value().trim().to_string(), form.file.clone())
    };
    if let Some(path) = file {
        let result = std::fs::read(&path).map_err(|e| e.to_string());
        let _ = view.update(cx, |this, cx| match result {
            Ok(bytes) => {
                use base64::Engine as _;
                let data = base64::prelude::BASE64_STANDARD.encode(bytes);
                this.run_action(
                    "Add torrent",
                    crate::rpc::call(move |mut c| async move {
                        let r = c.add_torrent_file(&data).await;
                        (c, r)
                    }),
                    window,
                    cx,
                );
            }
            Err(e) => window.push_notification(
                gpui_kit::component::notification::Notification::error(format!("Could not read {}: {}", path.display(), e)),
                cx,
            ),
        });
        return true;
    }
    if link.is_empty() {
        return false;
    }
    let link = torrenter_core::magnet::normalize_magnet(&link);
    let _ = view.update(cx, |this, cx| {
        this.run_action(
            "Add torrent",
            crate::rpc::call(move |mut c| async move {
                let r = if link.starts_with("magnet:") { c.add_magnet(&link, None).await } else { c.add_torrent_url(&link).await };
                (c, r)
            }),
            window,
            cx,
        );
    });
    true
}
