// piece_map_panel.rs — Sliding overlay panel with torrent piece map visualization

use gtk::cairo;
use gtk::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

use crate::transmission::TorrentInfo;

// ── Widget struct ─────────────────────────────────────────────────────────────

#[derive(Clone)]
pub struct PieceMapWidgets {
    pub header_title: libadwaita::WindowTitle,
    pub stack: gtk::Stack,
    // Transfer value labels (keys are static, only values need updating)
    pub dl_label: gtk::Label,
    pub ul_label: gtk::Label,
    pub status_label: gtk::Label,
    pub progress_label: gtk::Label,
    pub peers_label: gtk::Label,
    pub seeders_label: gtk::Label,
    pub size_label: gtk::Label,
    pub downloaded_label: gtk::Label,
    pub eta_label: gtk::Label,
    pub piece_count_label: gtk::Label,
    pub drawing_area: gtk::DrawingArea,
    pub piece_scrolled: gtk::ScrolledWindow,
    /// Shared data between update function and Cairo draw func
    pub torrent_data: Rc<RefCell<Option<TorrentInfo>>>,
}

// ── Thread-local registry ─────────────────────────────────────────────────────

thread_local! {
    static PIECE_MAP_WIDGETS: RefCell<Option<PieceMapWidgets>> = const { RefCell::new(None) };
    static PIECE_MAP_SV: RefCell<Option<libadwaita::OverlaySplitView>> = const { RefCell::new(None) };
}

pub fn register_piece_map_widgets(widgets: PieceMapWidgets) {
    PIECE_MAP_WIDGETS.with(|w| {
        *w.borrow_mut() = Some(widgets);
    });
}

/// Registers the OverlaySplitView so the panel can be opened programmatically
/// (e.g. from the torrent context menu "Show Piece Map").
pub fn register_piece_map_sv(sv: libadwaita::OverlaySplitView) {
    PIECE_MAP_SV.with(|s| {
        *s.borrow_mut() = Some(sv);
    });
}

/// Opens the piece map panel for the currently selected torrent.
pub fn show_piece_map_panel() {
    PIECE_MAP_SV.with(|s| {
        if let Some(ref sv) = *s.borrow() {
            sv.set_show_sidebar(true);
        }
    });
}

/// Called from the main refresh loop to update the panel with the currently selected torrent.
pub fn update_piece_map_from_cache() {
    use crate::ui::torrent_list::types::{get_cached_torrent_info, get_selected_torrent_id};

    let selected_id = get_selected_torrent_id();
    let torrent = selected_id.and_then(get_cached_torrent_info);

    PIECE_MAP_WIDGETS.with(|w| {
        if let Some(ref widgets) = *w.borrow() {
            update_piece_map_panel(widgets, torrent.as_ref());
        }
    });
}

// ── Build ─────────────────────────────────────────────────────────────────────

/// Creates the piece map panel widget tree.
/// Panel se zatvara dugmetom "Close", klikom van panela, Ctrl+M ili toggle dugmetom.
pub fn build_piece_map_panel(
    split_view: &libadwaita::OverlaySplitView,
) -> (libadwaita::ToolbarView, PieceMapWidgets) {
    let toolbar_view = libadwaita::ToolbarView::new();

    // ── Header bar ─────────────────────────────────────────────────────────────
    // Bez dugmadi prozora: panel prekriva desni ugao, pa bi X zatvarao celu aplikaciju
    let header_bar = libadwaita::HeaderBar::new();
    header_bar.set_show_end_title_buttons(false);
    header_bar.set_show_start_title_buttons(false);
    let header_title = libadwaita::WindowTitle::new("Select a torrent", "");
    header_bar.set_title_widget(Some(&header_title));

    // "Close" zatvara samo panel (isti stil kao u Flacsmith-u)
    let close_btn = gtk::Button::with_label("Close");
    close_btn.add_css_class("flat");
    close_btn.add_css_class("close-panel-btn");
    close_btn.set_tooltip_text(Some("Close panel"));
    close_btn.connect_clicked({
        let split_view = split_view.clone();
        move |_| split_view.set_show_sidebar(false)
    });
    header_bar.pack_end(&close_btn);

    toolbar_view.add_top_bar(&header_bar);

    // ── Stack: empty state / content ──────────────────────────────────────────
    let stack = gtk::Stack::new();
    stack.set_transition_type(gtk::StackTransitionType::Crossfade);
    stack.set_transition_duration(150);
    stack.set_vexpand(true);

    // Empty state
    let empty_page = libadwaita::StatusPage::builder()
        .title("No Torrent Selected")
        .description("Select a torrent from the list to view its piece map")
        .icon_name("view-grid-symbolic")
        .vexpand(true)
        .build();
    stack.add_named(&empty_page, Some("empty"));

    // ── Content scrolled area ─────────────────────────────────────────────────
    let scrolled = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vscrollbar_policy(gtk::PolicyType::Automatic)
        .vexpand(true)
        .build();

    let content_box = gtk::Box::new(gtk::Orientation::Vertical, 16);
    content_box.set_margin_start(16);
    content_box.set_margin_end(16);
    content_box.set_margin_top(12);
    content_box.set_margin_bottom(12);

    // ── Transfer info — plain labels, no card background ─────────────────────
    let transfer_section = gtk::Box::new(gtk::Orientation::Vertical, 8);

    let section_title = gtk::Label::builder()
        .label("Transfer")
        .halign(gtk::Align::Start)
        .build();
    section_title.add_css_class("heading");
    transfer_section.append(&section_title);

    // Two-column layout: left grid + right grid
    let cols = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    cols.set_homogeneous(true);

    let left_grid = make_info_grid();
    let right_grid = make_info_grid();

    // Left column: Download, Status, Peers, Size, ETA
    let dl_label = add_info_row(&left_grid, 0, "↓ Download");
    let status_label = add_info_row(&left_grid, 1, "Status");
    let peers_label = add_info_row(&left_grid, 2, "Peers");
    let size_label = add_info_row(&left_grid, 3, "Size");
    let eta_label = add_info_row(&left_grid, 4, "ETA");

    // Right column: Upload, Progress, Seeders, Downloaded, Pieces
    let ul_label = add_info_row(&right_grid, 0, "↑ Upload");
    let progress_label = add_info_row(&right_grid, 1, "Progress");
    let seeders_label = add_info_row(&right_grid, 2, "Seeders");
    let downloaded_label = add_info_row(&right_grid, 3, "Downloaded");
    let piece_count_label = add_info_row(&right_grid, 4, "Pieces");

    cols.append(&left_grid);
    cols.append(&right_grid);
    transfer_section.append(&cols);
    content_box.append(&transfer_section);

    // ── Piece map — Frame (card+view) sa ScrolledWindow unutra ───────────────
    let pieces_section = gtk::Box::new(gtk::Orientation::Vertical, 8);

    let pieces_title = gtk::Label::builder()
        .label("Piece Map")
        .halign(gtk::Align::Start)
        .build();
    pieces_title.add_css_class("heading");
    pieces_section.append(&pieces_title);

    let torrent_data: Rc<RefCell<Option<TorrentInfo>>> = Rc::new(RefCell::new(None));

    let drawing_area = gtk::DrawingArea::new();
    drawing_area.set_hexpand(true);
    drawing_area.set_content_height(200);

    let torrent_data_draw = torrent_data.clone();
    drawing_area.set_draw_func(move |area, ctx, _w, _h| {
        let borrow = torrent_data_draw.borrow();
        if let Some(ref torrent) = *borrow {
            draw_piece_map(area, ctx, torrent);
        }
    });

    // ScrolledWindow prati prirodnu visinu drawing area (koliko pieces ima)
    // Spoljni scrolled window skroluje ako prelazi prozor
    let piece_scrolled = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vscrollbar_policy(gtk::PolicyType::Never)
        .propagate_natural_height(true)
        .child(&drawing_area)
        .build();

    let piece_frame = gtk::Frame::new(None);
    piece_frame.add_css_class("view");
    piece_frame.add_css_class("card");
    piece_frame.set_margin_start(8);
    piece_frame.set_margin_end(8);
    piece_frame.set_child(Some(&piece_scrolled));

    pieces_section.append(&piece_frame);
    content_box.append(&pieces_section);

    scrolled.set_child(Some(&content_box));
    stack.add_named(&scrolled, Some("content"));
    toolbar_view.set_content(Some(&stack));

    let widgets = PieceMapWidgets {
        header_title,
        stack,
        dl_label,
        ul_label,
        status_label,
        progress_label,
        peers_label,
        seeders_label,
        size_label,
        downloaded_label,
        eta_label,
        piece_count_label,
        drawing_area,
        piece_scrolled,
        torrent_data,
    };

    (toolbar_view, widgets)
}

// ── Update ────────────────────────────────────────────────────────────────────

pub fn update_piece_map_panel(widgets: &PieceMapWidgets, torrent: Option<&TorrentInfo>) {
    let Some(t) = torrent else {
        widgets.stack.set_visible_child_name("empty");
        widgets.header_title.set_title("Select a torrent");
        return;
    };

    widgets.stack.set_visible_child_name("content");

    let short_name = crate::utils::truncate_chars(&t.name, 61);
    widgets.header_title.set_title(&short_name);

    widgets
        .dl_label
        .set_text(&crate::utils::format_speed(t.rate_download));
    widgets
        .ul_label
        .set_text(&crate::utils::format_speed(t.rate_upload));

    widgets.status_label.set_text(status_str(t.status));

    widgets
        .progress_label
        .set_text(&format!("{:.1}%", t.percent_done * 100.0));

    let (peer_count, seeders) = if let Some(peers) = &t.peers {
        let seeders = peers.iter().filter(|p| {
            p.get("progress").and_then(|v| v.as_f64()).unwrap_or(0.0) >= 1.0
        }).count();
        (peers.len(), seeders)
    } else {
        (0, 0)
    };
    widgets.peers_label.set_text(&format!("{}", peer_count));
    widgets.seeders_label.set_text(&format!("{} of {}", seeders, peer_count));

    widgets
        .size_label
        .set_text(&crate::utils::format_size(t.total_size));

    widgets
        .downloaded_label
        .set_text(&crate::utils::format_size(t.downloaded_ever));

    if t.percent_done >= 1.0 {
        widgets.eta_label.set_text(crate::ui::FINISHED);
        widgets.eta_label.add_css_class("eta-finished");
    } else {
        widgets.eta_label.set_text(&format_eta(t.eta));
        widgets.eta_label.remove_css_class("eta-finished");
    }

    // Preserve pieces/pieceCount/pieceSize from previous fetch — bulk cache never contains these
    let mut t_with_pieces = t.clone();
    if t_with_pieces.pieces.is_none() {
        if let Some(ref existing) = *widgets.torrent_data.borrow() {
            if existing.id == t.id {
                t_with_pieces.pieces = existing.pieces.clone();
                if t_with_pieces.piece_count == 0 { t_with_pieces.piece_count = existing.piece_count; }
                if t_with_pieces.piece_size == 0 { t_with_pieces.piece_size = existing.piece_size; }
            }
        }
    }

    let piece_info = if t_with_pieces.piece_count > 0 {
        format!(
            "{} × {}",
            t_with_pieces.piece_count,
            crate::utils::format_size(t_with_pieces.piece_size)
        )
    } else {
        "—".to_string()
    };
    widgets.piece_count_label.set_text(&piece_info);

    let piece_count = t_with_pieces.piece_count;
    *widgets.torrent_data.borrow_mut() = Some(t_with_pieces);
    update_drawing_height(&widgets.drawing_area, &widgets.piece_scrolled, piece_count as usize);
    widgets.drawing_area.queue_draw();
}

// ── Cairo draw function ───────────────────────────────────────────────────────

fn draw_piece_map(area: &gtk::DrawingArea, ctx: &cairo::Context, torrent: &TorrentInfo) {
    let piece_count = torrent.piece_count as usize;
    if piece_count == 0 {
        return;
    }

    let pieces_bytes: Vec<u8> = match &torrent.pieces {
        Some(p) if !p.is_empty() => {
            use base64::Engine;
            base64::engine::general_purpose::STANDARD
                .decode(p)
                .unwrap_or_default()
        }
        _ => vec![],
    };

    let width = area.width() as f64;
    if width < 8.0 {
        return;
    }

    let sq = 8.0_f64;
    let gap = 1.0_f64;
    let step = sq + gap;
    let cols = ((width / step).floor() as usize).max(1);
    let x_offset = ((width - cols as f64 * step) / 2.0).floor(); // centering

    let (ar, ag, ab) = get_accent_rgb();

    for i in 0..piece_count {
        let byte_idx = i / 8;
        let bit_idx = 7 - (i % 8); // MSB first
        let is_done = if byte_idx < pieces_bytes.len() {
            (pieces_bytes[byte_idx] >> bit_idx) & 1 == 1
        } else {
            false
        };

        let col = i % cols;
        let row_idx = i / cols;
        let x = x_offset + col as f64 * step;
        let y = row_idx as f64 * step;

        if is_done {
            ctx.set_source_rgb(ar, ag, ab);
        } else {
            ctx.set_source_rgba(0.4, 0.4, 0.4, 0.4);
        }

        ctx.rectangle(x, y, sq, sq);
        let _ = ctx.fill();
    }
}

fn get_accent_rgb() -> (f64, f64, f64) {
    let temp = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    temp.add_css_class("accent");
    let color = temp.color();
    (color.red() as f64, color.green() as f64, color.blue() as f64)
}

fn update_drawing_height(area: &gtk::DrawingArea, scrolled: &gtk::ScrolledWindow, piece_count: usize) {
    if piece_count == 0 {
        area.set_content_height(50);
        scrolled.set_propagate_natural_height(true);
        scrolled.set_vexpand(false);
        scrolled.set_vscrollbar_policy(gtk::PolicyType::Never);
        return;
    }

    let sq = 8.0_f64;
    let gap = 1.0_f64;
    let step = sq + gap;

    let available = area.width() as f64;
    let width = if available > 16.0 { available } else { 402.0 };

    let cols = ((width / step).floor() as usize).max(1);
    let rows = piece_count.div_ceil(cols);
    let height = (rows as f64 * step + 4.0) as i32;

    area.set_content_height(height.max(50));

    // Ako pieces staju u panel → prirodna visina, bez scroll-a
    // Ako ne staju → vexpand + unutrašnji scroll
    let panel_height = 500; // konzervativna procena vidljive visine panela
    if height <= panel_height {
        scrolled.set_propagate_natural_height(true);
        scrolled.set_vexpand(false);
        scrolled.set_vscrollbar_policy(gtk::PolicyType::Never);
    } else {
        scrolled.set_propagate_natural_height(false);
        scrolled.set_vexpand(true);
        scrolled.set_vscrollbar_policy(gtk::PolicyType::Automatic);
    }
}

// ── Widget helpers ────────────────────────────────────────────────────────────

fn make_info_grid() -> gtk::Grid {
    let grid = gtk::Grid::new();
    grid.set_row_spacing(6);
    grid.set_column_spacing(8);
    grid.set_hexpand(true);
    grid
}

/// Adds one key-value row to `grid` at `row`. Returns the value label.
fn add_info_row(grid: &gtk::Grid, row: i32, key: &str) -> gtk::Label {
    let key_label = gtk::Label::builder()
        .label(key)
        .halign(gtk::Align::Start)
        .build();
    key_label.add_css_class("dim-label");

    let val_label = gtk::Label::builder()
        .label("—")
        .halign(gtk::Align::Start)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .hexpand(true)
        .margin_start(10)
        .build();

    grid.attach(&key_label, 0, row, 1, 1);
    grid.attach(&val_label, 1, row, 1, 1);

    val_label
}

// ── Text helpers ──────────────────────────────────────────────────────────────

fn status_str(status: i32) -> &'static str {
    match status {
        0 => "Stopped",
        1 => "Verify waiting",
        2 => "Verifying",
        3 => "Queued",
        4 => "Downloading",
        5 => "Seeding (Q)",
        6 => "Seeding",
        _ => "Unknown",
    }
}

fn format_eta(eta: Option<i64>) -> String {
    match eta {
        Some(secs) if secs > 0 => {
            if secs < 60 {
                format!("{}s", secs)
            } else if secs < 3600 {
                format!("{}m {}s", secs / 60, secs % 60)
            } else if secs < 86400 {
                format!("{}h {}m", secs / 3600, (secs % 3600) / 60)
            } else {
                format!("{}d {}h", secs / 86400, (secs % 86400) / 3600)
            }
        }
        _ => "—".to_string(),
    }
}

// ── Pieces background refresh ─────────────────────────────────────────────────

/// Starts a 3-second timer that fetches piece data only for the selected torrent,
/// and only when the piece map panel is visible.
/// Called once from window.rs after the UI is set up.
pub fn start_pieces_refresh_timer(
    piece_map_sv: libadwaita::OverlaySplitView,
    transmission_url: String,
) {
    use crate::TOKIO_RUNTIME;
    use crate::ui::torrent_list::types::get_selected_torrent_id;

    gtk::glib::timeout_add_seconds_local(3, move || {
        // Skip entirely when panel is hidden
        if !piece_map_sv.shows_sidebar() {
            return gtk::glib::ControlFlow::Continue;
        }

        let Some(id) = get_selected_torrent_id() else {
            return gtk::glib::ControlFlow::Continue;
        };

        let url = transmission_url.clone();
        let (tx, rx) = tokio::sync::oneshot::channel::<Option<(String, i64, i64)>>();

        TOKIO_RUNTIME.spawn(async move {
            let result = async {
                let mut client = crate::get_transmission_client(&url)?;
                client.get_torrent_pieces(id).await
            }
            .await;
            let _ = tx.send(result.unwrap_or(None));
        });

        gtk::glib::spawn_future_local(async move {
            if let Ok(Some((pieces, piece_count, piece_size))) = rx.await {
                PIECE_MAP_WIDGETS.with(|w| {
                    if let Some(ref widgets) = *w.borrow() {
                        let mut borrow = widgets.torrent_data.borrow_mut();
                        if let Some(ref mut t) = *borrow {
                            t.pieces = Some(pieces);
                            t.piece_count = piece_count;
                            t.piece_size = piece_size;
                        }
                        drop(borrow);
                        update_drawing_height(&widgets.drawing_area, &widgets.piece_scrolled, piece_count as usize);
                        widgets.drawing_area.queue_draw();
                    }
                });
            }
        });

        gtk::glib::ControlFlow::Continue
    });
}

/// Jednokratni immediate fetch pieces — pozovi kad se panel otvori.
pub fn fetch_pieces_now(transmission_url: String) {
    use crate::TOKIO_RUNTIME;
    use crate::ui::torrent_list::types::get_selected_torrent_id;

    let Some(id) = get_selected_torrent_id() else { return; };
    let url = transmission_url;
    let (tx, rx) = tokio::sync::oneshot::channel::<Option<(String, i64, i64)>>();

    TOKIO_RUNTIME.spawn(async move {
        let result = async {
            let mut client = crate::get_transmission_client(&url)?;
            client.get_torrent_pieces(id).await
        }.await;
        let _ = tx.send(result.unwrap_or(None));
    });

    gtk::glib::spawn_future_local(async move {
        if let Ok(Some((pieces, piece_count, piece_size))) = rx.await {
            PIECE_MAP_WIDGETS.with(|w| {
                if let Some(ref widgets) = *w.borrow() {
                    let mut borrow = widgets.torrent_data.borrow_mut();
                    if let Some(ref mut t) = *borrow {
                        t.pieces = Some(pieces);
                        t.piece_count = piece_count;
                        t.piece_size = piece_size;
                    }
                    drop(borrow);
                    // Ažuriraj piece_count_label odmah
                    if piece_count > 0 {
                        widgets.piece_count_label.set_text(&format!(
                            "{} × {}",
                            piece_count,
                            crate::utils::format_size(piece_size)
                        ));
                    }
                    update_drawing_height(&widgets.drawing_area, &widgets.piece_scrolled, piece_count as usize);
                    widgets.drawing_area.queue_draw();
                }
            });
        }
    });
}
