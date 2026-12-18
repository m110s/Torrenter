//! Izbor fajlova pre preuzimanja (ideja: „torrent_choice“ iz rustyfiles): torrent se
//! doda zaustavljen (`add_paused`), ovde se u stablu foldera sa trostanim kvadratićima
//! bira šta se preuzima, pa **Download** isključi ostale fajlove i pokrene torrent.
//! **Cancel** (i zatvaranje dijaloga) ukloni torrent — kao da nije ni dodat.
//!
//! Magnet nema spisak fajlova dok metadata ne stigne od peer-ova; do tada dijalog
//! čeka (sa procentom), a Download pokreće ceo torrent. Torrent sa jednim fajlom
//! nema šta da se bira: pokreće se odmah, bez dijaloga.

use crate::AppView;
use crate::fluent::{Fluent, fluent, glyph, glyph_sized, icon, s};
use crate::rpc;
use gpui_kit::component::{
    Disableable as _, Sizable as _, WindowExt as _,
    button::{Button, ButtonVariants as _},
    checkbox::Checkbox,
    spinner::Spinner,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::collections::HashSet;
use std::time::Duration;
use torrenter_core::file_tree::{Check, FileTree, FolderNode, file_name};
use torrenter_core::format_size;

/// Do ovoliko fajlova stablo se otvara celo; veće samo prvi nivo
const EXPAND_ALL_UP_TO: usize = 300;

pub struct ChooseFiles {
    view: WeakEntity<AppView>,
    id: i32,
    name: String,
    metadata: f64,
    tree: Option<FileTree>,
    /// Otvoreni folderi (putanja u odnosu na koren torrenta)
    expanded: HashSet<String>,
    /// Download ili Cancel je već urađen — zatvaranje dijaloga ništa ne briše
    done: bool,
    _poll: Task<()>,
}

impl ChooseFiles {
    fn new(view: WeakEntity<AppView>, id: i32, name: String, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let poll = cx.spawn_in(window, async move |this, cx| {
            loop {
                let info = rpc::call(move |mut c| async move {
                    let r = c.get_file_list(id).await;
                    (c, r)
                })
                .await;
                let Ok(keep) = this.update_in(cx, |this, window, cx| this.apply(info, window, cx)) else { break };
                if !keep {
                    break;
                }
                cx.background_executor().timer(Duration::from_millis(800)).await;
            }
        });
        Self { view, id, name, metadata: 0., tree: None, expanded: HashSet::new(), done: false, _poll: poll }
    }

    /// Rezultat provere; false = ne proveravaj više
    fn apply(&mut self, info: Result<Option<torrenter_core::transmission::TorrentInfo>, String>, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let t = match info {
            Ok(Some(t)) => t,
            // Torrent je uklonjen spolja — nema šta da se bira
            Ok(None) => {
                self.done = true;
                window.close_dialog(cx);
                return false;
            }
            Err(_) => return true,
        };
        if !t.name.is_empty() {
            self.name = t.name.clone();
        }
        self.metadata = t.metadata_percent_complete;
        let files = t.files.as_ref().map_or(0, |f| f.len());
        if files == 0 {
            cx.notify();
            return true;
        }
        if files == 1 {
            // Jedan fajl: nema izbora — preuzmi odmah
            self.download(window, cx);
            return false;
        }
        let tree = FileTree::from_torrent(&t);
        let all = tree.file_count() <= EXPAND_ALL_UP_TO;
        let mut expanded = HashSet::new();
        collect_folders(tree.display_root(), all, true, &mut expanded);
        self.expanded = expanded;
        self.tree = Some(tree);
        cx.notify();
        false
    }

    fn download(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.done || self.tree.as_ref().is_some_and(|t| t.total_wanted() == 0) {
            return;
        }
        self.done = true;
        let id = self.id;
        let skipped: Vec<usize> = self.tree.as_ref().map_or_else(Vec::new, |t| (0..t.file_count()).filter(|&i| !t.wanted[i]).collect());
        let _ = self.view.update(cx, |this, cx| {
            this.run_action(
                "Start torrent",
                rpc::call(move |mut c| async move {
                    let mut r = Ok(());
                    if !skipped.is_empty() {
                        r = c.set_files_wanted(id, skipped, false).await;
                    }
                    if r.is_ok() {
                        r = c.set_torrent_action(id, "torrent-start").await;
                    }
                    (c, r)
                }),
                window,
                cx,
            );
        });
        window.close_dialog(cx);
    }

    /// Ukloni torrent koji je dodat samo zbog izbora (podaci još ne postoje)
    fn cancel(&mut self, window: &mut Window, cx: &mut App) {
        if self.done {
            return;
        }
        self.done = true;
        let id = self.id;
        let _ = self.view.update(cx, |this, cx| {
            this.run_action(
                "Remove torrent",
                rpc::call(move |mut c| async move {
                    let r = c.remove_torrent(id, false).await;
                    (c, r)
                }),
                window,
                cx,
            );
        });
    }

    fn render_tree(&self, tree: &FileTree, f: &Fluent, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut rows = Vec::new();
        let root = tree.display_root();
        self.push_folder_content(root, 0, tree, f, cx, &mut rows);
        rows
    }

    fn push_folder_content(&self, node: &FolderNode, depth: usize, tree: &FileTree, f: &Fluent, cx: &mut Context<Self>, rows: &mut Vec<AnyElement>) {
        for folder in &node.folders {
            let open = self.expanded.contains(&folder.path);
            let check = tree.check(&folder.all_files);
            let st = tree.stats(&folder.all_files);
            let (path, path2, indices) = (folder.path.clone(), folder.path.clone(), folder.all_files.clone());
            let hover = f.subtle_hover;
            rows.push(
                tree_row(depth)
                    .id(SharedString::from(format!("choose-folder-{}", folder.path)))
                    .cursor_pointer()
                    .hover(move |d| d.bg(hover))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.expanded.remove(&path) {
                            this.expanded.insert(path.clone());
                        }
                        cx.notify();
                    }))
                    .child(glyph_sized(if open { icon::CHEVRON_DOWN } else { icon::CHEVRON_RIGHT }, 10.).text_color(f.text2).w(s(12.)))
                    .child(
                        div().on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()).child(
                            Checkbox::new(SharedString::from(format!("choose-folder-check-{}", path2)))
                                .checked(check == Check::All)
                                .indeterminate(check == Check::Some)
                                .on_click(cx.listener(move |this, _: &bool, _, cx| {
                                    cx.stop_propagation();
                                    if let Some(tree) = &mut this.tree {
                                        tree.toggle_folder(&indices);
                                    }
                                    cx.notify();
                                })),
                        ),
                    )
                    .child(glyph(icon::FOLDER).text_color(f.accent))
                    .child(div().flex_1().min_w_0().truncate().child(folder.name.clone()))
                    .child(
                        div()
                            .flex_none()
                            .text_xs()
                            .text_color(f.text2)
                            .child(format!("{} of {}  •  {}", st.wanted_count, files_text(st.file_count), format_size(st.wanted_size))),
                    )
                    .into_any_element(),
            );
            if open {
                self.push_folder_content(folder, depth + 1, tree, f, cx, rows);
            }
        }
        for &i in &node.files {
            let name = file_name(&tree.names[i]).to_string();
            let (ch, color) = crate::properties::file_icon(&name, f);
            let wanted = tree.wanted[i];
            rows.push(
                tree_row(depth)
                    .id(("choose-file", i as u64))
                    .child(div().w(s(12.)))
                    .child(Checkbox::new(("choose-file-check", i as u64)).checked(wanted).on_click(cx.listener(move |this, _: &bool, _, cx| {
                        if let Some(tree) = &mut this.tree {
                            // Ovde sme i poslednji: bez ijednog fajla Download je onemogućen
                            let value = !tree.wanted[i];
                            tree.set_wanted(&[i], value);
                        }
                        cx.notify();
                    })))
                    .child(glyph(ch).text_color(color))
                    .child(div().flex_1().min_w_0().truncate().when(!wanted, |d| d.text_color(f.text3)).child(name))
                    .child(div().flex_none().text_xs().text_color(f.text2).child(format_size(tree.lengths[i])))
                    .into_any_element(),
            );
        }
    }
}

impl Render for ChooseFiles {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let f = fluent(cx).clone();
        let header = div()
            .flex()
            .items_center()
            .gap(s(12.))
            .child(glyph(icon::DOCUMENT).text_color(f.accent))
            .child(div().flex_1().min_w_0().font_weight(FontWeight::BOLD).truncate().child(if self.name.is_empty() { "Torrent".to_string() } else { self.name.clone() }));

        let Some(tree) = &self.tree else {
            // Magnet: spisak fajlova stiže sa metadata od peer-ova
            return div()
                .flex()
                .flex_col()
                .gap(s(16.))
                .pt(s(8.))
                .child(header)
                .child(
                    crate::widgets::card(&f)
                        .h(s(160.))
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap(s(12.))
                        .child(Spinner::new().color(f.text2).with_size(px(28.)))
                        .child(div().text_color(f.text2).child(format!("Getting the file list from peers… {:.0}%", self.metadata * 100.)))
                        .child(div().text_xs().text_color(f.text3).child("Download starts the whole torrent without waiting")),
                )
                .into_any_element();
        };

        let total = tree.stats(&(0..tree.file_count()).collect::<Vec<_>>());
        let rows = self.render_tree(tree, &f, cx);
        div()
            .flex()
            .flex_col()
            .gap(s(12.))
            .pt(s(8.))
            .child(header)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(s(8.))
                    .child(div().flex_1().text_sm().text_color(f.text2).child(format!(
                        "{} of {}  •  {}",
                        total.wanted_count,
                        files_text(total.file_count),
                        format_size(total.wanted_size)
                    )))
                    .child(Button::new("choose-all").label("Select All").small().ghost().on_click(cx.listener(|this, _, _, cx| {
                        if let Some(tree) = &mut this.tree {
                            tree.select_all();
                        }
                        cx.notify();
                    })))
                    .child(Button::new("choose-none").label("Select None").small().ghost().on_click(cx.listener(|this, _, _, cx| {
                        if let Some(tree) = &mut this.tree {
                            tree.select_none();
                        }
                        cx.notify();
                    }))),
            )
            .child(
                crate::widgets::card(&f)
                    .overflow_hidden()
                    .child(div().id("choose-files-list").max_h(s(380.)).overflow_y_scroll().py(s(4.)).children(rows)),
            )
            .into_any_element()
    }
}

fn files_text(n: usize) -> String {
    if n == 1 { "1 file".to_string() } else { format!("{} files", n) }
}

fn tree_row(depth: usize) -> Div {
    div().min_h(s(36.)).pl(s(12. + 20. * depth as f32)).pr(s(12.)).flex().items_center().gap(s(10.))
}

/// Folderi koji se otvaraju na početku: svi (malo fajlova) ili samo prvi nivo
fn collect_folders(node: &FolderNode, all: bool, top: bool, out: &mut HashSet<String>) {
    for folder in &node.folders {
        if all || top {
            out.insert(folder.path.clone());
        }
        if all {
            collect_folders(folder, all, false, out);
        }
    }
}

/// Dijalog za torrent koji je upravo dodat zaustavljen
pub fn open(view: WeakEntity<AppView>, id: i32, name: String, window: &mut Window, cx: &mut App) {
    let chooser = cx.new(|cx| ChooseFiles::new(view, id, name, window, cx));
    window.open_dialog(cx, move |dialog, _, cx| {
        let f = fluent(cx).clone();
        let (c_cancel, c_ok, c_close) = (chooser.clone(), chooser.clone(), chooser.clone());
        let can_download = chooser.read(cx).tree.as_ref().is_none_or(|t| t.total_wanted() > 0);
        dialog
            .bg(f.chrome_solid)
            .title("Choose Files")
            .w(px(620.))
            .overlay_closable(false)
            .child(chooser.clone())
            .footer(
                div()
                    .w_full()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(Button::new("choose-cancel").label("Cancel").min_w(px(96.)).on_click(move |_, window, cx| {
                        c_cancel.update(cx, |this, cx| this.cancel(window, cx));
                        window.close_dialog(cx);
                    }))
                    .child(
                        Button::new("choose-ok")
                            .label("Download")
                            .primary()
                            .min_w(px(96.))
                            .disabled(!can_download)
                            .on_click(move |_, window, cx| c_ok.update(cx, |this, cx| this.download(window, cx))),
                    ),
            )
            // Esc / X: kao Cancel (torrent je dodat samo zbog ovog izbora)
            .on_close(move |_, window, cx| c_close.update(cx, |this, cx| this.cancel(window, cx)))
    });
}
