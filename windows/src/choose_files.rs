//! Izbor fajlova pre preuzimanja (ideja: „torrent_choice“ iz rustyfiles). Dijalog samo
//! prikazuje događaje i šalje jednu odluku; sve sa daemonom radi `torrenter_core::choose`
//! (tu piše i kako magnet dolazi do spiska fajlova) — isto kao Linux.
//!
//! U stablu foldera sa trostanim kvadratićima se bira šta se preuzima, pa **Download**
//! isključi ostale fajlove i pokrene torrent. **Cancel** (i zatvaranje dijaloga) ukloni
//! torrent — kao da nije ni dodat. Magnet čeka da neko pošalje spisak; Download tada
//! dodaje ceo torrent.

use crate::AppView;
use crate::fluent::{Fluent, fluent, glyph, glyph_sized, icon, s};
use gpui_kit::component::{
    Disableable as _, Sizable as _, WindowExt as _,
    button::{Button, ButtonVariants as _},
    checkbox::Checkbox,
    notification::Notification,
    spinner::Spinner,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::collections::HashSet;
use tokio::sync::oneshot;
use torrenter_core::choose::{self, Decision, Event};
use torrenter_core::file_tree::{Check, FileTree, FolderNode, file_name};
use torrenter_core::format_size;
use torrenter_core::transmission::{AddSource, TorrentInfo};

/// Do ovoliko fajlova stablo se otvara celo; veće samo prvi nivo
const EXPAND_ALL_UP_TO: usize = 300;

pub struct ChooseFiles {
    name: String,
    /// Dok nema spiska: koliko ga je stiglo (0–1) i da li se predugo čeka
    percent: f64,
    slow: bool,
    tree: Option<FileTree>,
    /// Folder za preuzimanje (prazan dok ga daemon ne javi) i slobodno mesto u njemu
    dir: String,
    free: Option<i64>,
    /// Folder koji je korisnik izabrao (None = podrazumevani)
    chosen: Option<String>,
    /// Otvoreni folderi (putanja u odnosu na koren torrenta)
    expanded: HashSet<String>,
    /// None = odluka je već poslata (ili više nije potrebna)
    decision: Option<oneshot::Sender<Decision>>,
}

/// Dodaj torrent i otvori dijalog; petlja živi do kraja posla u `choose::run`
pub fn add(source: AddSource, window: &mut Window, cx: &mut Context<AppView>) {
    let (event_tx, mut events) = tokio::sync::mpsc::unbounded_channel();
    let (decision_tx, decision_rx) = oneshot::channel();
    crate::rpc::RUNTIME.spawn(choose::run(torrenter_core::config::transmission_url(), source, event_tx, decision_rx));

    cx.spawn_in(window, async move |this, cx| {
        let mut decision_tx = Some(decision_tx);
        let mut chooser: Option<Entity<ChooseFiles>> = None;
        while let Some(event) = events.recv().await {
            let alive = this.update_in(cx, |this, window, cx| match event {
                Event::Added { name } => {
                    if let Some(tx) = decision_tx.take() {
                        chooser = Some(open(name, tx, window, cx));
                    }
                }
                Event::Folder { dir, free } => {
                    if let Some(c) = &chooser {
                        c.update(cx, |c, cx| {
                            (c.dir, c.free) = (dir, free);
                            cx.notify();
                        });
                    }
                }
                Event::Duplicate { name } => {
                    crate::widgets::notify(Notification::info(format!("\"{}\" is already in the list", name)), false, window, cx);
                }
                Event::Waiting { percent, slow } => {
                    if let Some(c) = &chooser {
                        c.update(cx, |c, cx| {
                            if (c.percent, c.slow) != (percent, slow) {
                                (c.percent, c.slow) = (percent, slow);
                                cx.notify();
                            }
                        });
                    }
                }
                Event::Files(torrent) => {
                    if let Some(c) = &chooser {
                        c.update(cx, |c, cx| c.show_files(&torrent, cx));
                    }
                }
                Event::Gone => close(&chooser, window, cx),
                Event::Failed(e) => {
                    eprintln!("❌ Add torrent: {}", e);
                    close(&chooser, window, cx);
                    crate::widgets::notify(Notification::error(format!("Add torrent: {}", e)), true, window, cx);
                }
                Event::Changed => this.refresh(),
            });
            if alive.is_err() {
                break;
            }
        }
    })
    .detach();
}

/// Zatvori dijalog ako još čeka odluku (posle nje je već zatvoren)
fn close(chooser: &Option<Entity<ChooseFiles>>, window: &mut Window, cx: &mut Context<AppView>) {
    if let Some(c) = chooser {
        if c.update(cx, |c, _| c.decision.take()).is_some() {
            window.close_dialog(cx);
        }
    }
}

impl ChooseFiles {
    fn show_files(&mut self, t: &TorrentInfo, cx: &mut Context<Self>) {
        self.name = t.name.clone();
        let tree = FileTree::from_torrent(t);
        let all = tree.file_count() <= EXPAND_ALL_UP_TO;
        let mut expanded = HashSet::new();
        collect_folders(tree.display_root(), all, true, &mut expanded);
        self.expanded = expanded;
        self.tree = Some(tree);
        cx.notify();
    }

    fn download(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.tree.as_ref().is_some_and(|t| t.total_wanted() == 0) {
            return;
        }
        let skipped: Vec<usize> = self.tree.as_ref().map_or_else(Vec::new, |t| (0..t.file_count()).filter(|&i| !t.wanted[i]).collect());
        if let Some(tx) = self.decision.take() {
            let _ = tx.send(Decision::Download { skipped, folder: self.chosen.clone() });
            window.close_dialog(cx);
        }
    }

    fn pick_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let start = std::path::PathBuf::from(&self.dir);
        cx.spawn_in(window, async move |this, cx| {
            let picked = cx
                .background_spawn(async move {
                    let mut dialog = rfd::FileDialog::new().set_title("Select Download Folder");
                    if start.is_dir() {
                        dialog = dialog.set_directory(start);
                    }
                    dialog.pick_folder()
                })
                .await;
            let Some(path) = picked else { return };
            let dir = path.to_string_lossy().into_owned();
            let _ = this.update(cx, |this, cx| {
                (this.dir, this.free, this.chosen) = (dir.clone(), None, Some(dir.clone()));
                cx.notify();
            });
            let free = crate::rpc::run(choose::free_space(torrenter_core::config::transmission_url(), dir.clone())).await.flatten();
            let _ = this.update(cx, |this, cx| {
                if this.dir == dir {
                    this.free = free;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Kartica sa folderom, slobodnim mestom i Change…
    fn render_folder(&self, needed: i64, f: &Fluent, cx: &mut Context<Self>) -> Div {
        let (space, fits) = choose::space_text(self.free, needed);
        crate::widgets::card(f)
            .min_h(s(60.))
            .px(s(12.))
            .py(s(8.))
            .flex()
            .items_center()
            .gap(s(12.))
            .child(glyph(icon::FOLDER).text_color(f.accent))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().child(if self.dir.is_empty() { "Download Folder".to_string() } else { self.dir.clone() }))
                    .when(!self.dir.is_empty(), |d| d.child(div().text_xs().text_color(if fits { f.text2 } else { f.critical }).child(space))),
            )
            .when(choose::can_change_folder(&torrenter_core::config::transmission_url()), |d| {
                d.child(
                    Button::new("choose-folder")
                        .label("Change…")
                        .min_w(px(96.))
                        .on_click(cx.listener(|this, _, window, cx| this.pick_folder(window, cx))),
                )
            })
    }

    /// Ukloni torrent koji je dodat samo zbog izbora
    fn cancel(&mut self) {
        if let Some(tx) = self.decision.take() {
            let _ = tx.send(Decision::Cancel);
        }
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
            // Magnet: spisak fajlova stiže od peer-ova
            let (title, text) = choose::waiting_text(self.percent, self.slow);
            return div()
                .flex()
                .flex_col()
                .gap(s(16.))
                .pt(s(8.))
                .child(header)
                .child(self.render_folder(0, &f, cx))
                .child(
                    crate::widgets::card(&f)
                        .h(s(160.))
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap(s(12.))
                        .child(Spinner::new().color(f.text2).with_size(px(28.)))
                        .child(div().text_color(f.text1).child(title))
                        .children(text.lines().map(|line| div().text_xs().text_color(f.text2).child(line.to_string())).collect::<Vec<_>>()),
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
            .child(self.render_folder(total.wanted_size, &f, cx))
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
                    // Jedan fajl: vidi se šta je, ali nema šta da se bira
                    .when(tree.file_count() > 1, |d| d.child(Button::new("choose-all").label("Select All").min_w(px(96.)).on_click(cx.listener(|this, _, _, cx| {
                        if let Some(tree) = &mut this.tree {
                            tree.select_all();
                        }
                        cx.notify();
                    })))
                    .child(Button::new("choose-none").label("Select None").min_w(px(96.)).on_click(cx.listener(|this, _, _, cx| {
                        if let Some(tree) = &mut this.tree {
                            tree.select_none();
                        }
                        cx.notify();
                    })))),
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

/// Dijalog za torrent koji je upravo dodat
fn open(name: String, decision: oneshot::Sender<Decision>, window: &mut Window, cx: &mut App) -> Entity<ChooseFiles> {
    let chooser = cx.new(|_| ChooseFiles { name, percent: 0., slow: false, tree: None, dir: String::new(), free: None, chosen: None, expanded: HashSet::new(), decision: Some(decision) });
    let shown = chooser.clone();
    window.open_dialog(cx, move |dialog, _, cx| {
        let f = fluent(cx).clone();
        let (c_cancel, c_ok, c_close) = (chooser.clone(), chooser.clone(), chooser.clone());
        let state = chooser.read(cx);
        let can_download = state.tree.as_ref().is_none_or(|t| t.total_wanted() > 0);
        let label = choose::download_label(state.tree.is_some(), state.slow);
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
                        c_cancel.update(cx, |this, _| this.cancel());
                        window.close_dialog(cx);
                    }))
                    .child(
                        Button::new("choose-ok")
                            .label(label)
                            .primary()
                            .min_w(px(96.))
                            .disabled(!can_download)
                            .on_click(move |_, window, cx| c_ok.update(cx, |this, cx| this.download(window, cx))),
                    ),
            )
            // Esc / X: kao Cancel (torrent je dodat samo zbog ovog izbora)
            .on_close(move |_, _, cx| c_close.update(cx, |this, _| this.cancel()))
    });
    shown
}
