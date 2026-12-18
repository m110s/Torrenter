//! Bočna traka (Linux: sidebar.rs + updates.rs `update_sidebar`): brzine i ukupno
//! za sesiju, pa izabrani torrent — veličina, napredak, prenos, limiti, vremena.

use crate::AppView;
use crate::fluent::{Fluent, glyph, icon, s};
use crate::widgets::{Tip as _, card};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use torrenter_core::transmission::TorrentInfo;
use torrenter_core::wanted::*;
use torrenter_core::{format_duration, format_size, format_speed, format_time_ago};

/// Jedna ćelija: ikonica, naslov, vrednost (Linux: ActionRow sa prefiksom)
struct Cell {
    icon: char,
    title: &'static str,
    value: String,
    tooltip: Option<String>,
}

fn cell(icon: char, title: &'static str, value: impl Into<String>) -> Cell {
    Cell { icon, title, value: value.into(), tooltip: None }
}

impl AppView {
    pub fn render_sidebar(&self, f: &Fluent, width: Pixels, cx: &mut Context<Self>) -> impl IntoElement {
        let _ = cx;
        let (down, up) = self
            .stats
            .as_ref()
            .map(|s| (s.download_speed, s.upload_speed))
            .unwrap_or_else(|| (self.torrents.iter().map(|t| t.rate_download).sum(), self.torrents.iter().map(|t| t.rate_upload).sum()));

        // Sesija = od pokretanja aplikacije (baseline pri prvom viđenju torrenta)
        let (session_dl, session_ul) = self.torrents.iter().fold((0i64, 0i64), |(d, u), t| {
            let (d0, u0) = self.baseline.get(&t.id).copied().unwrap_or((t.downloaded_ever, t.uploaded_ever));
            (d + (t.downloaded_ever - d0).max(0), u + (t.uploaded_ever - u0).max(0))
        });
        let active = self
            .stats
            .as_ref()
            .and_then(|s| s.active_torrent_count)
            .unwrap_or_else(|| self.torrents.iter().filter(|t| t.status == 4 || t.status == 6).count() as i32);
        let ratio = if session_dl > 0 { session_ul as f64 / session_dl as f64 } else { 0.0 };

        let mut content = div()
            .flex()
            .flex_col()
            .gap(s(8.))
            .px(s(12.))
            .pt(s(20.))
            .pb(s(24.))
            .child(section(f, "Session Speed"))
            .child(pairs(f, vec![[cell(icon::CHEVRON_DOWN, "Download", format!("↓ {}", speed(down))), cell(icon::CHEVRON_UP, "Upload", format!("↑ {}", speed(up)))]]))
            .child(section(f, "Session Totals"))
            .child(pairs(
                f,
                vec![
                    [cell(icon::CHEVRON_DOWN, "Downloaded", format_size(session_dl)), cell(icon::CHEVRON_UP, "Uploaded", format_size(session_ul))],
                    [
                        cell(icon::FOLDER, "Active", if active == 1 { "1 torrent".to_string() } else { format!("{} torrents", active) }),
                        cell(icon::SYNC, "Ratio", format!("{:.2}", ratio)),
                    ],
                ],
            ))
            .child(div().my(s(12.)).h(px(1.)).bg(f.stroke))
            .child(section(f, "Selected Torrent"));

        match self.selected_torrent() {
            Some(t) => content = self.selected_sections(content, t, f),
            None => {
                content = content.child(
                    card(f)
                        .px(s(12.))
                        .py(s(16.))
                        .flex()
                        .items_center()
                        .gap(s(12.))
                        .child(glyph(icon::DOCUMENT).text_color(f.accent))
                        .child(div().text_color(f.text2).child("No torrent selected")),
                )
            }
        }

        div()
            .w(width)
            .flex_none()
            .h_full()
            .bg(f.chrome)
            .border_r_1()
            .border_color(f.stroke)
            .child(div().id("sidebar-scroll").size_full().overflow_y_scroll().child(content))
    }

    fn selected_sections(&self, content: Div, t: &TorrentInfo, f: &Fluent) -> Div {
        let wanted = should_show_wanted_size(t);
        let stats = calculate_wanted_files_stats(t);
        let (size, progress) = if wanted {
            (format!("{} ✴️", format_size(stats.wanted_total_size)), stats.wanted_progress)
        } else {
            (format_size(t.total_size), t.percent_done)
        };
        let mut size_cell = cell(icon::HARD_DRIVE, "Size", size);
        if wanted {
            size_cell.tooltip = Some(format!("Wanted files only\nFull torrent: {}", format_size(t.total_size)));
        }

        let (d0, u0) = self.baseline.get(&t.id).copied().unwrap_or((t.downloaded_ever, t.uploaded_ever));
        let ratio = t.upload_ratio.unwrap_or(if t.downloaded_ever > 0 { t.uploaded_ever as f64 / t.downloaded_ever as f64 } else { 0.0 });
        let ratio = if ratio < 0.0 { 0.0 } else { ratio };
        let limit = |enabled: bool, value: u32| if enabled { format!("{} KB/s", value) } else { "Unlimited".to_string() };

        let added = t.added_date.filter(|d| *d > 0).map(format_time_ago).unwrap_or_else(|| "Unknown".into());
        // Torrent pokrenut pre aplikacije: vreme pokretanja aplikacije (kao Linux)
        let started = if t.status == 0 {
            "Not started".to_string()
        } else {
            t.start_date.filter(|d| *d > 0).map(|d| format_time_ago(d.max(self.app_start))).unwrap_or_else(|| "—".into())
        };
        let eta = if t.status == 6 || get_effective_progress(t) >= 1.0 {
            "Completed".to_string()
        } else if t.status == 4 {
            get_eta_info_with_wanted_support(t)
        } else {
            "—".to_string()
        };
        let active = t.activity_date.filter(|d| *d > 0).map(format_time_ago).unwrap_or_else(|| "—".into());

        content
            .child(
                card(f)
                    .id("selected-name")
                    .tip(t.name.clone())
                    .px(s(12.))
                    .py(s(16.))
                    .flex()
                    .items_center()
                    .gap(s(12.))
                    .child(glyph(icon::DOCUMENT).text_color(f.accent))
                    .child(div().flex_1().min_w_0().truncate().child(t.name.clone())),
            )
            .child(section(f, "Torrent Info"))
            .child(pairs(f, vec![[size_cell, cell(icon::DOWNLOAD, "Progress", format!("{:.1}%", progress * 100.0))]]))
            .child(section(f, "Torrent Transfer"))
            .child(pairs(
                f,
                vec![
                    [cell(icon::CHEVRON_DOWN, "Download", format!("↓ {}", speed(t.rate_download))), cell(icon::CHEVRON_UP, "Upload", format!("↑ {}", speed(t.rate_upload)))],
                    [
                        cell(icon::CHEVRON_DOWN, "Session DL", format_size((t.downloaded_ever - d0).max(0))),
                        cell(icon::CHEVRON_UP, "Session UL", format_size((t.uploaded_ever - u0).max(0))),
                    ],
                    [cell(icon::CHEVRON_DOWN, "Total DL", format_size(t.downloaded_ever)), cell(icon::CHEVRON_UP, "Total UL", format_size(t.uploaded_ever))],
                    [
                        cell(icon::SYNC, "Ratio", format!("{:.2}", ratio)),
                        cell(icon::CLOCK, "Time", t.seconds_downloading.map(format_duration).unwrap_or_else(|| "—".into())),
                    ],
                ],
            ))
            .child(section(f, "Torrent Speed Limits"))
            .child(pairs(
                f,
                vec![[
                    cell(icon::CHEVRON_DOWN, "Download", limit(t.download_limit_enabled, t.download_limit)),
                    cell(icon::CHEVRON_UP, "Upload", limit(t.upload_limit_enabled, t.upload_limit)),
                ]],
            ))
            .child(section(f, "Torrent Timeline"))
            .child(pairs(
                f,
                vec![
                    [cell(icon::CALENDAR, "Added", added), cell(icon::PLAY, "Started", started)],
                    [cell(icon::CLOCK, "ETA", eta), cell(icon::SYNC, "Active", active)],
                ],
            ))
    }
}

fn speed(bytes: i64) -> String {
    if bytes == 0 { "0".into() } else { format_speed(bytes) }
}

fn section(f: &Fluent, title: &str) -> Div {
    div().pt(s(8.)).pb(s(2.)).font_weight(FontWeight::BOLD).text_color(f.text1).child(title.to_string())
}

/// Kartica sa redovima od po dve ćelije (Linux: dva ActionRow-a jedan pored drugog)
fn pairs(f: &Fluent, rows: Vec<[Cell; 2]>) -> Div {
    let count = rows.len();
    card(f).overflow_hidden().children(rows.into_iter().enumerate().map(|(i, row)| {
        div()
            .flex()
            .when(i + 1 < count, |d| d.border_b_1().border_color(f.divider))
            .children(row.into_iter().enumerate().map(|(j, c)| {
                div()
                    .id(SharedString::from(format!("cell-{}-{}", c.title, j)))
                    .flex_1()
                    .min_w_0()
                    .px(s(12.))
                    .py(s(9.))
                    .flex()
                    .items_center()
                    .gap(s(12.))
                    .when_some(c.tooltip.clone(), |d, t| d.tip(t))
                    .child(glyph(c.icon).text_color(f.accent))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(div().truncate().child(c.title))
                            .child(div().text_xs().text_color(f.text2).truncate().child(c.value)),
                    )
            }))
    }))
}
