//! Add Torrent (Linux: dialogs/add_torrent.rs): torrent URL ili magnet link, ili .torrent
//! fajl (Browse files… ili prevlačenje u isprekidani okvir). Ctrl+O odmah otvara izbor
//! fajla, Ctrl+U fokusira polje za link.

use crate::AppView;
use crate::fluent::{fluent, glyph, icon, s, Fluent};
use crate::widgets::group;
use gpui_kit::component::{
    Sizable as _, WindowExt as _,
    button::{Button, ButtonVariants as _},
    checkbox::Checkbox,
    input::{Input, InputEvent, InputState},
};
use torrenter_core::transmission::AddSource;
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
    /// Pre preuzimanja izaberi fajlove (config `choose_files_on_add`)
    choose: bool,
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

impl AddForm {
    /// Linux .torrent-drop-area: isprekidan okvir, „Drag .torrent file here“, or, Browse
    fn render_drop_area(&self, f: &crate::fluent::Fluent, this: Entity<Self>, cx: &mut Context<Self>) -> impl IntoElement {
        let accent = f.accent;
        let (status, selected) = match &self.file {
            Some(p) => (format!("Selected: {}", p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()), true),
            None => ("No file selected".to_string(), false),
        };
        div()
            .id("torrent-drop-area")
            .m(s(4.))
            .min_h(s(120.))
            .p(s(16.))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(s(8.))
            .rounded(px(12.))
            .bg(f.card)
            .border(px(3.))
            .border_dashed()
            .border_color(f.text3.opacity(0.3))
            .hover(move |st| st.border_color(accent).bg(accent.opacity(0.05)))
            .drag_over::<ExternalPaths>(move |st, _, _, _| st.border_color(accent).bg(accent.opacity(0.12)))
            .can_drop(|value, _, _| value.downcast_ref::<ExternalPaths>().is_some_and(|p| dropped_torrent(p.paths()).is_some()))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                if let Some(path) = dropped_torrent(paths.paths()) {
                    this.file = Some(path);
                    cx.notify();
                }
            }))
            .child(glyph(icon::DOCUMENT).text_size(s(32.)).text_color(f.text2))
            .child(div().font_weight(FontWeight::SEMIBOLD).child("Drag .torrent file here"))
            .child(div().text_sm().text_color(f.text2).child("or"))
            .child(
                Button::new("browse")
                    .primary()
                    .label("Browse files…")
                    .on_click(move |_, window, cx| AddForm::pick_file(this.clone(), window, cx)),
            )
            .child(
                div()
                    .max_w_full()
                    .flex()
                    .items_center()
                    .gap(s(4.))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_sm()
                            .when(selected, |d| d.font_weight(FontWeight::MEDIUM))
                            .when(!selected, |d| d.text_color(f.text2))
                            .child(status),
                    )
                    .when(selected, |d| {
                        d.child(Button::new("clear-file").ghost().small().child(glyph(icon::CANCEL)).on_click(cx.listener(|this, _, _, cx| {
                            this.file = None;
                            cx.notify();
                        })))
                    }),
            )
    }
}

/// Prvi prevučen .torrent fajl (Linux prihvata samo .torrent)
fn dropped_torrent(paths: &[PathBuf]) -> Option<PathBuf> {
    paths.iter().find(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("torrent")) && p.is_file()).cloned()
}

impl AddForm {
    /// Polje za link bez sopstvenog okvira: plava ivica fokusa ide oko cele kartice
    fn render_link_card(&self, f: &Fluent, window: &Window, cx: &App) -> Div {
        let focused = self.link.read(cx).focus_handle(cx).is_focused(window);
        crate::widgets::card(f)
            .when(focused, |d| d.border_color(f.accent))
            .px(s(12.))
            .py(s(10.))
            .child(Input::new(&self.link).appearance(false).cleanable(true).prefix(glyph(icon::LINK).text_color(f.text2)))
    }
}

impl Render for AddForm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let f = fluent(cx).clone();
        let this = cx.entity();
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
                vec![self.render_link_card(&f, window, cx).into_any_element()],
                false,
            ))
            .child(group(
                &f,
                "From Torrent File",
                Some("Select a .torrent file or drag and drop it below"),
                None,
                vec![self.render_drop_area(&f, this, cx).into_any_element()],
                false,
            ))
            .child(
                Checkbox::new("add-choose-files")
                    .label("Choose files before downloading")
                    .tooltip("A .torrent file is added stopped and you pick its files first; Cancel removes it.\nMagnet links start right away.")
                    .checked(self.choose)
                    .on_click(cx.listener(|this, checked: &bool, _, cx| {
                        this.choose = *checked;
                        if let Ok(mut cfg) = torrenter_core::config::AppConfig::load() {
                            cfg.choose_files_on_add = *checked;
                            let _ = cfg.save();
                        }
                        cx.notify();
                    })),
            )
    }
}

pub fn open(view: WeakEntity<AppView>, initial: Initial, window: &mut Window, cx: &mut App) {
    let link_value = match &initial {
        Initial::Link(l) => l.clone(),
        _ => String::new(),
    };
    let form = cx.new(|cx| {
        let link = cx.new(|cx| InputState::new(window, cx).placeholder("Torrent URL or Magnet Link").default_value(link_value));
        // Okvir kartice prati fokus polja
        cx.subscribe(&link, |_, _, e: &InputEvent, cx| {
            if matches!(e, InputEvent::Focus | InputEvent::Blur) {
                cx.notify();
            }
        })
        .detach();
        AddForm {
            link,
            file: match &initial {
                Initial::File(p) => Some(p.clone()),
                _ => None,
            },
            choose: torrenter_core::config::AppConfig::load().map(|c| c.choose_files_on_add).unwrap_or(true),
        }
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
            // Kao Properties / Preferences: siva podloga, svetlije površine (Windows Settings)
            .bg(f.chrome_solid)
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
        match std::fs::read(&path) {
            Ok(bytes) => {
                use base64::Engine as _;
                let data = base64::prelude::BASE64_STANDARD.encode(bytes);
                let _ = view.update(cx, |this, cx| this.add_torrent(AddSource::Metainfo(data), window, cx));
            }
            Err(e) => crate::widgets::notify(
                gpui_kit::component::notification::Notification::error(format!("Could not read {}: {}", path.display(), e)),
                true,
                window,
                cx,
            ),
        }
        return true;
    }
    if link.is_empty() {
        return false;
    }
    let link = torrenter_core::magnet::normalize_magnet(&link);
    let _ = view.update(cx, |this, cx| this.add_torrent(AddSource::Link(link), window, cx));
    true
}

impl AppView {
    /// Dodaj torrent. Uz „Choose files before downloading“ se .torrent fajl dodaje
    /// zaustavljen i otvara izbor fajlova (`choose_files`); magnet link i isključena
    /// opcija → odmah počinje preuzimanje.
    pub fn add_torrent(&mut self, source: AddSource, window: &mut Window, cx: &mut Context<Self>) {
        let choose = torrenter_core::config::AppConfig::load().map(|c| c.choose_files_on_add).unwrap_or(true);
        // Magnet: spisak fajlova stiže tek sa metadata (često minutima) → odmah preuzimanje
        if !choose || source.is_magnet() {
            self.run_action(
                "Add torrent",
                crate::rpc::call(move |mut c| async move {
                    let r = match &source {
                        AddSource::Metainfo(data) => c.add_torrent_file(data).await,
                        AddSource::Link(link) => c.add_magnet(link, None).await,
                    };
                    (c, r)
                }),
                window,
                cx,
            );
            return;
        }
        cx.spawn_in(window, async move |this, cx| {
            let result = crate::rpc::call(move |mut c| async move {
                let r = c.add_paused(&source).await;
                (c, r)
            })
            .await;
            let _ = this.update_in(cx, |this, window, cx| {
                use gpui_kit::component::notification::Notification;
                match result {
                    Ok(added) if added.duplicate => {
                        crate::widgets::notify(Notification::info(format!("\"{}\" is already in the list", added.name)), false, window, cx);
                    }
                    Ok(added) => {
                        this.refresh();
                        crate::choose_files::open(cx.entity().downgrade(), added.id, added.name, window, cx);
                    }
                    Err(e) => crate::widgets::notify(Notification::error(format!("Add torrent: {}", e)), true, window, cx),
                }
            });
        })
        .detach();
    }
}
