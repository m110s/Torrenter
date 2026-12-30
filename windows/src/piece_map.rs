//! Piece map (Ctrl+M; Linux: ui/piece_map_panel.rs) — panel s desne strane preko cele
//! aplikacije, i preko title bar-a (kao Rename panel u MKV Processor-u): prenos
//! izabranog torrenta i mapa delova (preuzet = accent, nedostaje = sivo).
//! Zatvara se dugmetom Close, klikom van panela, Ctrl+M ili dugmetom u title bar-u.
//!
//! Delovi (`pieces`, veliki base64) se NIKAD ne traže u periodičnom fetch-u liste —
//! samo ovde, za izabrani torrent, na 3 s i samo dok je panel otvoren.

use crate::fluent::{Fluent, glyph, icon, s};
use crate::widgets::Tip as _;
use crate::{AppView, HEADER_HEIGHT, rpc};
use base64::Engine as _;
use gpui_kit::component::TitleBar;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::time::Duration;
use torrenter_core::transmission::TorrentInfo;
use torrenter_core::wanted::FINISHED;
use torrenter_core::{details, format_size, format_speed, truncate_chars};

const REFRESH_INTERVAL: Duration = Duration::from_secs(3);
/// Linux: 500 px
const PANEL_WIDTH: f32 = 500.;
/// Kao Rename u MKV Processor-u: ulaz ease-out, izlaz brži i ubrzava
const OPEN_DURATION: Duration = Duration::from_millis(250);
const CLOSE_DURATION: Duration = Duration::from_millis(170);
const SQUARE: f32 = 8.;
const STEP: f32 = 9.;

/// Bitfield delova jednog torrenta
pub struct Pieces {
    id: i32,
    bits: Vec<u8>,
    count: usize,
    size: i64,
}

impl Pieces {
    fn done(&self, i: usize) -> bool {
        self.bits.get(i / 8).is_some_and(|b| (b >> (7 - i % 8)) & 1 == 1)
    }
}

impl AppView {
    pub fn toggle_piece_map(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings.is_some() {
            return;
        }
        if self.pieces_tx.is_some() {
            self.close_piece_map(cx);
        } else {
            self.open_piece_map(window, cx);
        }
    }

    pub fn open_piece_map(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.pieces_tx.is_some() {
            self.pieces_changed();
            return;
        }
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<()>();
        self.pieces_tx = Some(tx);
        self.piece_map_closing = false;
        self.piece_map_anim += 1;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| loop {
            let Ok(selected) = this.read_with(cx, |this, _| this.selected) else { break };
            if let Some(id) = selected {
                let result = rpc::call(move |mut c| async move {
                    let r = match tokio::time::timeout(Duration::from_secs(10), c.get_torrent_pieces(id)).await {
                        Ok(r) => r,
                        Err(_) => Err(anyhow::anyhow!("Transmission did not respond within 10 s")),
                    };
                    (c, r)
                })
                .await;
                let pieces = match result {
                    Ok(Some((b64, count, size))) => Some(Pieces {
                        id,
                        bits: base64::engine::general_purpose::STANDARD.decode(b64).unwrap_or_default(),
                        count: count.max(0) as usize,
                        size,
                    }),
                    Ok(None) => None,
                    Err(e) => {
                        eprintln!("⚠️ Pieces fetch failed: {}", e);
                        None
                    }
                };
                if let Some(pieces) = pieces {
                    let Ok(()) = this.update(cx, |this, cx| {
                        this.pieces = Some(pieces);
                        cx.notify();
                    }) else {
                        break;
                    };
                }
            }
            let closed = {
                let timer = cx.background_executor().timer(REFRESH_INTERVAL);
                let trigger = rx.recv();
                futures::pin_mut!(timer, trigger);
                matches!(futures::future::select(timer, trigger).await, futures::future::Either::Right((None, _)))
            };
            if closed {
                break;
            }
            while rx.try_recv().is_ok() {}
        })
        .detach();
    }

    pub fn close_piece_map(&mut self, cx: &mut Context<Self>) {
        if self.pieces_tx.is_none() {
            return;
        }
        // Zatvoren kanal završava petlju
        self.pieces_tx = None;
        self.piece_map_closing = true;
        self.piece_map_anim += 1;
        let anim = self.piece_map_anim;
        cx.notify();
        // Posle animacije panel više ne treba crtati (osim ako je u međuvremenu ponovo otvoren)
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(CLOSE_DURATION).await;
            this.update(cx, |this, cx| {
                if this.piece_map_anim == anim {
                    this.piece_map_closing = false;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Izabran drugi torrent: delovi odmah, ne posle 3 s
    pub fn pieces_changed(&self) {
        if let Some(tx) = &self.pieces_tx {
            let _ = tx.send(());
        }
    }

    pub fn render_piece_map(&self, f: &Fluent, cx: &mut Context<Self>) -> AnyElement {
        if self.pieces_tx.is_none() && !self.piece_map_closing {
            return div().into_any_element();
        }
        let torrent = self.selected_torrent();
        let title = torrent.map(|t| truncate_chars(&t.name, 61)).unwrap_or_else(|| "Select a torrent".into());
        // Header je TitleBar bez dugmadi prozora (samo pomeranje prozora), kao Rename u
        // MKV Processor-u; panel pokriva dugmad prozora — ✕ bi zatvorio celu aplikaciju,
        // zato crveno „Close“ (Linux .close-panel-btn). Naslov je preklop centriran na
        // ceo panel.
        let header = div()
            .relative()
            .flex_none()
            .child(
                TitleBar::new()
                    .window_controls(false)
                    .pl_0()
                    .h(s(HEADER_HEIGHT))
                    .bg(f.chrome_solid)
                    .border_color(f.stroke),
            )
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .px(s(88.))
                    .child(
                        div()
                            .min_w_0()
                            .text_base()
                            .font_weight(FontWeight::BOLD)
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(title),
                    ),
            )
            .child(
                // Reaguje na mouse down: u Windows title bar-u otpuštanje „pojede“ sistem
                div()
                    .id("close-piece-map")
                    .tip("Close panel")
                    .absolute()
                    .right(s(8.))
                    .top(s(8.))
                    .h(s(HEADER_HEIGHT - 16.))
                    .px(s(12.))
                    .flex()
                    .items_center()
                    .rounded(px(4.))
                    .cursor_pointer()
                    .hover(|st| st.bg(f.critical.opacity(0.1)))
                    .text_color(f.critical)
                    .font_weight(FontWeight::BOLD)
                    .child("Close")
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            this.close_piece_map(cx);
                        }),
                    ),
            );
        let body = match torrent {
            None => div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(s(12.))
                .px(s(24.))
                .child(glyph(icon::VIEW_ALL).text_size(s(64.)).text_color(f.text3))
                .child(div().text_xl().font_weight(FontWeight::BOLD).child("No Torrent Selected"))
                .child(div().text_color(f.text2).text_center().child("Select a torrent from the list to view its piece map"))
                .into_any_element(),
            Some(t) => {
                let pieces = self.pieces.as_ref().filter(|p| p.id == t.id);
                div()
                    .id("piece-map-content")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(s(16.))
                            .px(s(16.))
                            .py(s(12.))
                            .child(div().font_weight(FontWeight::BOLD).child("Transfer"))
                            .child(transfer(t, pieces, f))
                            .child(div().font_weight(FontWeight::BOLD).child("Piece Map"))
                            .child(
                                div()
                                    .mx(s(8.))
                                    .p(px(4.))
                                    .rounded(px(12.))
                                    .bg(f.card)
                                    .border_1()
                                    .border_color(f.stroke)
                                    .child(match pieces {
                                        Some(p) if p.count > 0 => piece_canvas(p, f).into_any_element(),
                                        // Magnet bez metapodataka: broj delova još nije poznat
                                        _ => div()
                                            .h(s(200.))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .text_color(f.text2)
                                            .child(if pieces.is_some() { "Waiting for metadata…" } else { "Loading…" })
                                            .into_any_element(),
                                    }),
                            ),
                    )
                    .into_any_element()
            }
        };
        // Panel klizi s desne ivice, zatamnjenje prati isti tok
        let open = self.pieces_tx.is_some();
        let animation = if open {
            Animation::new(OPEN_DURATION).with_easing(ease_out_quint())
        } else {
            Animation::new(CLOSE_DURATION).with_easing(|t: f32| t * t * t)
        };
        let progress = move |delta: f32| if open { delta } else { 1. - delta };
        div()
            .absolute()
            .inset_0()
            .child(
                // Klik van panela zatvara (Linux: OverlaySplitView zatamni sadržaj);
                // occlude: ispod je title bar — klik zatvara panel, ne pomera prozor
                div()
                    .id("piece-map-shade")
                    .absolute()
                    .inset_0()
                    .when(open, |d| {
                        d.occlude().on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                this.close_piece_map(cx);
                            }),
                        )
                    })
                    .with_animation(
                        ElementId::NamedInteger("piece-map-shade".into(), self.piece_map_anim),
                        animation.clone(),
                        move |d, delta| d.bg(gpui_kit::black().opacity(0.25 * progress(delta))),
                    ),
            )
            .child(
                div()
                    .id("piece-map-panel")
                    .when(open, |d| d.occlude())
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .w(px(PANEL_WIDTH))
                    .flex()
                    .flex_col()
                    .bg(f.layer_solid)
                    .border_l_1()
                    .border_color(f.stroke)
                    .shadow_lg()
                    .child(header)
                    .child(body)
                    .with_animation(
                        ElementId::NamedInteger("piece-map-panel".into(), self.piece_map_anim),
                        animation,
                        move |d, delta| d.right(px(-PANEL_WIDTH * (1. - progress(delta)))),
                    ),
            )
            .into_any_element()
    }
}

/// Dve kolone ključ / vrednost (Linux: dva gtk::Grid-a, bez kartice)
fn transfer(t: &TorrentInfo, pieces: Option<&Pieces>, f: &Fluent) -> Div {
    let (peers, seeders) = t.peers.as_ref().map_or((0, 0), |peers| {
        let seeders = peers.iter().filter(|p| p.get("progress").and_then(|v| v.as_f64()).unwrap_or(0.0) >= 1.0).count();
        (peers.len(), seeders)
    });
    let piece_info = pieces.filter(|p| p.count > 0).map_or("—".to_string(), |p| format!("{} × {}", p.count, format_size(p.size)));
    let finished = t.percent_done >= 1.0;
    let left = [
        ("↓ Download", format_speed(t.rate_download)),
        ("Status", details::status_text(t.status).to_string()),
        ("Peers", peers.to_string()),
        ("Size", format_size(t.total_size)),
        ("ETA", if finished { FINISHED.to_string() } else { eta(t.eta) }),
    ];
    let right = [
        ("↑ Upload", format_speed(t.rate_upload)),
        ("Progress", format!("{:.1}%", t.percent_done * 100.0)),
        ("Seeders", format!("{} of {}", seeders, peers)),
        ("Downloaded", format_size(t.downloaded_ever)),
        ("Pieces", piece_info),
    ];
    let column = |rows: [(&str, String); 5]| {
        div().flex_1().flex().flex_col().gap(s(6.)).children(rows.into_iter().map(|(key, value)| {
            let green = finished && key == "ETA";
            div()
                .flex()
                .gap(s(12.))
                .child(div().w(s(92.)).flex_none().text_color(f.text2).child(key.to_string()))
                .child(div().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().when(green, |d| d.text_color(f.success)).child(value))
        }))
    };
    div().flex().child(column(left)).child(column(right))
}

fn eta(eta: Option<i64>) -> String {
    match eta {
        Some(secs) if secs > 0 => torrenter_core::wanted::format_eta(secs),
        _ => "—".to_string(),
    }
}

/// Kvadratići 8 px sa razmakom 1 px, centrirani; visina prema broju delova.
/// Širina je poznata (panel je fiksne širine), pa i visina pre crtanja.
fn piece_canvas(p: &Pieces, f: &Fluent) -> impl IntoElement {
    // Panel − padding sadržaja (2×16) − margine kartice (2×8) − padding (2×4) − ivica (2×1)
    let width = PANEL_WIDTH - 32. * f.scale - 16. * f.scale - 8. - 2.;
    let cols = ((width / STEP).floor() as usize).max(1);
    let rows = p.count.div_ceil(cols).max(1);
    let height = rows as f32 * STEP;
    let done_color = f.accent;
    let missing_color = hsla(0., 0., 0.4, 0.4);
    let bits = p.bits.clone();
    let count = p.count;
    let pieces = Pieces { id: p.id, bits, count, size: p.size };
    canvas(
        move |_, _, _| pieces,
        move |bounds, pieces, window, _| {
            // Isti broj kolona kao za visinu, centrirano u stvarnoj širini
            let x0 = ((f32::from(bounds.size.width) - cols as f32 * STEP) / 2.).floor();
            for i in 0..pieces.count {
                let x = bounds.origin.x + px(x0 + (i % cols) as f32 * STEP);
                let y = bounds.origin.y + px((i / cols) as f32 * STEP);
                let color = if pieces.done(i) { done_color } else { missing_color };
                window.paint_quad(fill(Bounds::new(point(x, y), size(px(SQUARE), px(SQUARE))), color));
            }
        },
    )
    .w_full()
    .h(px(height))
}
