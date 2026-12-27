//! Properties izabranog torrenta u bočnoj traci, izgled Tabs (Linux: ui/properties_panel):
//! Info, Peers (sa trackerima), Files, Limits. Isti `PropertiesView` kao dijalog — iste
//! radnje, drugi raspored. Podaci stižu iz osvežavanja liste (`AppView::sync_panel`), pa
//! panel nema svoj tajmer. Svaki tab popunjava visinu trake; u niskom prozoru se skroluje.

use super::*;
use crate::fluent::glyph_sized;
use crate::sidebar::{SpeedHistory, speed_bars};
use crate::density::{LINE_HEIGHT, TITLE};
use crate::widgets::{Cell, pair_row_sized, sidebar_tabs};
use torrenter_core::transmission::AltSpeed;

pub const TABS: [(char, &str); 4] =
    [(icon::INFO, "Info"), (icon::PEOPLE, "Peers"), (icon::FOLDER, "Files"), (icon::SPEED_MEDIUM, "Limits")];
pub const TAB_PEERS: usize = 1;
pub const TAB_LIMITS: usize = 3;

/// Najmanje ovoliko redova peer-ova; u niskom prozoru se skroluje ceo tab
const PEER_ROWS_MIN: usize = 3;
/// Do ovoliko trackera lista je visoka koliko treba; duža se skroluje
const TRACKER_ROWS_MAX: usize = 5;
/// Isto u niskom prozoru
const TRACKER_ROWS_LOW: usize = 3;
/// Iznad linije limita ostaje 1/8 njegove visine, za kratke skokove preko limita
const LIMIT_HEADROOM: i64 = 8;

type Limits = (Option<u32>, Option<u32>);

/// Ono što ne stiže sa torrentom: istorija brzina, globalni limiti, kornjača
pub struct Live {
    down: Vec<i64>,
    up: Vec<i64>,
    alt: Option<AltSpeed>,
    global: Limits,
    /// Limiti koji sada važe za ovaj torrent
    effective: Limits,
}

impl Live {
    pub fn new(torrent: &TorrentInfo, history: Option<&SpeedHistory>, alt: Option<AltSpeed>) -> Self {
        let global = details::global_limits(&AppConfig::load().unwrap_or_default());
        Self {
            down: history.map(|h| h.series(false)).unwrap_or_default(),
            up: history.map(|h| h.series(true)).unwrap_or_default(),
            alt,
            global,
            effective: details::effective_limits(torrent, global, alt),
        }
    }
}

pub struct Panel {
    /// Port je zajednički za sve torrente, pa ga proverava i pamti glavni prozor (port.rs)
    app: WeakEntity<crate::AppView>,
    live: Live,
    peers_scroll: ScrollHandle,
    trackers_scroll: ScrollHandle,
}

impl Panel {
    pub fn new(app: WeakEntity<crate::AppView>, live: Live) -> Self {
        Self { app, live, peers_scroll: ScrollHandle::new(), trackers_scroll: ScrollHandle::new() }
    }
}

/// Naslov i ispod njega sadržaj; sa `fill` zauzima ostatak visine taba
fn section(d: &Density, title: &str, suffix: Option<AnyElement>, fill: bool, body: impl IntoElement) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(s(d.title_gap))
        .map(|d| if fill { d.flex_auto() } else { d.flex_none() })
        .child(
            div()
                .h(s(TITLE))
                .flex_none()
                .flex()
                .items_center()
                .gap(s(4.))
                .child(div().flex_1().min_w_0().truncate().font_weight(FontWeight::BOLD).child(title.to_string()))
                .children(suffix),
        )
        .child(body)
        .into_any_element()
}

/// Ikonica, naslov i vrednost, svako u jednom redu
fn tile(symbol: impl IntoElement, title: impl Into<SharedString>, value: impl Into<SharedString>, f: &Fluent) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .px(s(12.))
        .flex()
        .items_center()
        .gap(s(12.))
        .child(div().flex_none().child(symbol))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(div().truncate().child(title.into()))
                .child(div().text_xs().text_color(f.text2).truncate().child(value.into())),
        )
}

/// Kartica sa redovima od po dve pločice
fn tiles(d: &Density, f: &Fluent, rows: Vec<[Cell; 2]>) -> Div {
    let count = rows.len();
    card(f).overflow_hidden().children(
        rows.into_iter().enumerate().map(|(i, r)| pair_row_sized(f, r, d.row()).when(i + 1 < count, |d| d.border_b_1().border_color(f.divider))),
    )
}

fn divided(d: Div, f: &Fluent) -> Div {
    d.border_b_1().border_color(f.divider)
}

fn kbs(limit: Option<u32>) -> String {
    limit.map_or("Unlimited".to_string(), |l| format!("{} KB/s", l))
}

impl PropertiesView {
    pub fn torrent_id(&self) -> i32 {
        self.id
    }

    pub fn tab(&self) -> usize {
        self.tab
    }

    pub fn update_panel(&mut self, torrent: TorrentInfo, live: Live, cx: &mut Context<Self>) {
        if torrent.download_dir != self.torrent.download_dir {
            self.free_space = None;
        }
        if let Some(panel) = &mut self.panel {
            panel.live = live;
        }
        if let Some(dir) = self.apply(Ok(Some(torrent)), cx) {
            self.load_free_space(dir, cx);
        }
    }

    pub(super) fn load_free_space(&mut self, dir: String, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let space = rpc::call(move |mut c| async move {
                let r = c.free_space(&dir).await;
                (c, r)
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                this.free_space = space.ok();
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn render_panel(&mut self, f: &Fluent, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let this = cx.entity().downgrade();
        let d = &Density::of(window);
        let page = match self.tab {
            0 => self.panel_info(d, f),
            1 => self.panel_peers(d, f, window, cx),
            2 => self.panel_files(d, f, window, cx),
            _ => self.panel_limits(d, f, window, cx),
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .line_height(relative(LINE_HEIGHT))
            .child(sidebar_tabs("panel-tabs", f, &TABS, self.tab, move |ix, _, cx| {
                let _ = this.update(cx, |this, cx| this.set_tab(ix, cx));
            }))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .id(("panel-page", self.tab))
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&self.page_scroll)
                            .child(
                                div()
                                    .min_h_full()
                                    .flex()
                                    .flex_col()
                                    // Bez grafikona nema ko da popuni ostatak: ide između kartica
                                    .when(d.chart.is_none(), |page| page.justify_between())
                                    .gap(s(d.gap))
                                    .px(s(12.))
                                    .pt(s(d.top))
                                    .pb(s(d.bottom))
                                    .children(page),
                            ),
                    )
                    .vertical_scrollbar(&self.page_scroll),
            )
            .into_any_element()
    }

    /// Brzina ovog torrenta u poslednjem minutu; popunjava ostatak visine. Sa `limits` je
    /// skala prema limitu, a on je isprekidana linija uvek na istom mestu. U vrlo niskom
    /// prozoru ga nema (`Density::chart`).
    fn speed_chart(&self, limits: Option<Limits>, d: &Density, f: &Fluent) -> Option<AnyElement> {
        let live = &self.panel.as_ref()?.live;
        let height = d.chart?;
        let column = |title: &'static str, series: &[i64], limit: Option<Option<u32>>| {
            let peak = series.iter().copied().max().unwrap_or(0);
            let value = match limit {
                Some(Some(limit)) => format!("Limit {} KB/s", limit),
                Some(None) => "No limit".to_string(),
                None => format!("Peak {}", format_speed(peak)),
            };
            // Transmission: 1 KB = 1000 B
            let limit = limit.flatten().filter(|l| *l > 0).map(|l| l as i64 * 1000);
            let scale = limit.map_or(peak, |l| l + l / LIMIT_HEADROOM);
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(s(d.title_gap.min(8.)))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(s(6.))
                        .text_xs()
                        .child(div().flex_1().font_weight(FontWeight::BOLD).child(title))
                        .child(div().flex_none().text_color(f.text2).child(value)),
                )
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .min_h_0()
                        // Tanke linije na četvrtinama — kartica nije prazna ni bez prenosa
                        .children((0..4).map(|i| {
                            div().absolute().left_0().right_0().top(relative(i as f32 / 4.)).h(px(1.)).bg(f.accent.opacity(0.12))
                        }))
                        .child(div().absolute().inset_0().child(speed_bars(series, scale, f)))
                        // Isprekidana linija od crtica (GPUI ne crta `border_dashed` na elementu bez visine)
                        .children(limit.map(|limit| {
                            div()
                                .absolute()
                                .left_0()
                                .right_0()
                                .top(relative(1. - limit as f32 / scale as f32))
                                .h(px(2.))
                                .overflow_hidden()
                                .flex()
                                .gap(px(3.))
                                .children((0..60).map(|_| div().flex_none().w(px(5.)).h_full().bg(rgb(LIMIT_COLOR))))
                        })),
                )
        };
        let chart = card(f)
            .id("torrent-chart")
            .tip("Speed of this torrent in the last minute")
            .flex_auto()
            .min_h(s(height))
            .p(s(if height < 80. { 8. } else { 12. }))
            .flex()
            .gap(s(20.))
            .child(column("Download", &live.down, limits.map(|l| l.0)))
            .child(column("Upload", &live.up, limits.map(|l| l.1)));
        Some(section(d, "Torrent Speed", None, true, chart))
    }

    // ── Info ────────────────────────────────────────────────────────────────

    fn panel_info(&self, d: &Density, f: &Fluent) -> Vec<AnyElement> {
        let t = &self.torrent;
        let stats = calculate_wanted_files_stats(t);
        let wanted = should_show_wanted_size(t);
        let progress = get_effective_progress(t);
        let size = |wanted_bytes: i64, all: i64| if wanted { format!("{} ✴️", format_size(wanted_bytes)) } else { format_size(all) };

        // Problem se ispisuje umesto foldera (on je i u Files tabu), pa raspored ostaje isti
        let location = t.download_dir.clone().unwrap_or_else(|| "Unknown".into());
        let (symbol, color, text, text_color) = match details::problem(t) {
            Some((title, text, true)) => (icon::ERROR, f.critical, format!("{}: {}", title, text), f.critical),
            Some((title, text, false)) => (icon::WARNING, rgb(LIMIT_COLOR).into(), format!("{}: {}", title, text), rgb(LIMIT_COLOR).into()),
            None => (icon::FOLDER, f.accent, location.clone(), f.text2),
        };
        let tooltip = if text == location { format!("{}\n{}", t.name, location) } else { format!("{}\n{}\n\n{}", t.name, location, text) };
        let name = divided(div().flex().h(d.row()).flex_none(), f).child(
            div()
                .id("panel-name")
                .tip(tooltip)
                .flex_1()
                .min_w_0()
                .px(s(12.))
                .flex()
                .items_center()
                .gap(s(12.))
                .child(glyph(symbol).text_color(color))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(div().truncate().child(t.name.clone()))
                        .child(div().text_xs().text_color(text_color).truncate().child(text)),
                ),
        );

        let ratio = t.upload_ratio.filter(|r| *r >= 0.0).unwrap_or(if stats.wanted_downloaded > 0 {
            t.uploaded_ever as f64 / stats.wanted_downloaded as f64
        } else {
            0.0
        });
        let started_at = t.start_date.filter(|d| *d > 0);
        let (started, started_text) = if progress >= 1.0 {
            ("Completed", t.done_date.filter(|d| *d > 0).map_or_else(|| "Recently".to_string(), format_time_ago))
        } else {
            ("Started", started_at.filter(|_| t.status != 0).map_or_else(|| "Not started".to_string(), format_time_ago))
        };
        let unknown = || "Unknown".to_string();

        let mut page: Vec<AnyElement> = self.speed_chart(None, d, f).into_iter().collect();
        page.extend([
            section(
                d,
                "General",
                None,
                false,
                card(f)
                    .overflow_hidden()
                    .child(name)
                    .child(divided(
                        pair_row_sized(
                            f,
                            [
                                cell(status_icon(t.status), "Status", details::status_text(t.status)),
                                cell(icon::DOWNLOAD, "Progress", format!("{:.1}% complete", progress * 100.0)),
                            ],
                            d.row(),
                        ),
                        f,
                    ))
                    .child(pair_row_sized(
                        f,
                        [cell(icon::HARD_DRIVE, "Size", size(stats.wanted_total_size, t.total_size)), cell(icon::CLOCK, "ETA", self.eta_text())],
                        d.row(),
                    )),
            ),
            section(
                d,
                "Transfer",
                None,
                false,
                tiles(
                    d,
                    f,
                    vec![
                        [
                            cell(icon::CHEVRON_DOWN, "Download Speed", format_speed(t.rate_download)),
                            cell(icon::CHEVRON_UP, "Upload Speed", format_speed(t.rate_upload)),
                        ],
                        [
                            cell(icon::DOWNLOAD, "Downloaded", size(stats.wanted_downloaded, t.downloaded_ever)),
                            cell(icon::UPLOAD, "Uploaded", format_size(t.uploaded_ever)),
                        ],
                        [cell(icon::SYNC, "Share Ratio", format!("{:.2}", ratio)), cell(icon::LOCK, "Private", if t.is_private { "Yes 🔒" } else { "No" })],
                    ],
                ),
            ),
            section(
                d,
                "Timeline",
                None,
                false,
                tiles(
                    d,
                    f,
                    vec![
                        [
                            cell(icon::CALENDAR, "Added", t.added_date.or(t.date_created).filter(|d| *d > 0).map_or_else(unknown, format_time_ago)),
                            cell(icon::PLAY, started, started_text),
                        ],
                        [
                            cell(icon::CLOCK, "Session Time", started_at.map_or_else(unknown, |d| format_duration(crate::now() - d))),
                            cell(icon::SETTINGS, "Active Time", t.seconds_downloading.map_or_else(unknown, format_duration)),
                        ],
                    ],
                ),
            ),
        ]);
        page
    }

    // ── Peers ───────────────────────────────────────────────────────────────

    fn panel_peers(&self, d: &Density, f: &Fluent, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let peers = details::peers(&self.torrent);
        let a = details::analyze_peers(&self.torrent);
        let seeders = peers.iter().filter(|p| p.is_seeder()).count();
        let count = |value: String, caption: &'static str, tip: &'static str| {
            div()
                .id(caption)
                .tip(tip)
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(2.))
                .child(div().font_weight(FontWeight::BOLD).child(value))
                .child(div().text_xs().text_color(f.text2).truncate().child(caption))
        };
        let counts = card(f)
            .flex_none()
            .py(s(d.gap.min(12.)))
            .px(s(12.))
            .flex()
            .flex_col()
            .gap(s(d.gap.min(12.)))
            .child(div().flex().children([
                count(peers.len().to_string(), "Connected", "Peers this torrent is connected to"),
                count(seeders.to_string(), "Seeders", "Connected peers that have all the data"),
                count((peers.len() - seeders).to_string(), "Leechers", "Connected peers that are still downloading"),
                count(a.encrypted.to_string(), "Encrypted", "Peers with an encrypted connection"),
            ]))
            .child(div().flex().children([
                count(a.downloading.to_string(), "Downloading", "Peers we are downloading from"),
                count(details::choking_text(&a), "Choking us", "Peers that refuse to send us data right now"),
                count(a.via_dht.to_string(), "Via DHT", "Peers found through DHT"),
                count(a.via_pex.to_string(), "Via PEX", "Peers found through peer exchange"),
            ]));
        let list = self.peer_list(peers, d, f, window);
        vec![
            section(d, "Peers", self.port_button(f, cx), true, div().flex_auto().flex().flex_col().gap(s(d.gap.min(12.))).child(counts).child(list)),
            self.panel_trackers(d, f, window, cx),
        ]
    }

    /// "Port 51413 open ✅" u zaglavlju: od porta zavisi ko može da se poveže. Klik proverava.
    fn port_button(&self, f: &Fluent, cx: &App) -> Option<AnyElement> {
        let app = self.panel.as_ref()?.app.clone();
        let (text, tooltip) = app.read_with(cx, |app, _| (app.port.text(), app.port.tooltip())).ok()?;
        let hover = f.subtle_hover;
        Some(
            div()
                .id("panel-port")
                .flex_none()
                .px(s(6.))
                .rounded(px(4.))
                .text_color(f.text2)
                .cursor_pointer()
                .hover(move |d| d.bg(hover))
                .tip(tooltip)
                .on_click(move |_, _, cx| {
                    let _ = app.update(cx, |app, cx| app.check_port(cx));
                })
                .child(text)
                .into_any_element(),
        )
    }

    /// Lista peer-ova zauzima preostalu visinu i skroluje se sama. Redovi se rastegnu za po
    /// koji piksel, tako da ceo broj redova popuni karticu (poslednji nije presečen).
    fn peer_list(&self, peers: Vec<details::Peer>, d: &Density, f: &Fluent, window: &mut Window) -> AnyElement {
        if peers.is_empty() {
            return card(f)
                .flex_auto()
                .min_h(s(150.))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(s(6.))
                .child(glyph_sized(icon::PEOPLE, 40.).text_color(f.text3))
                .child(div().font_weight(FontWeight::BOLD).child("No active peers"))
                .child(div().text_color(f.text2).child("This torrent is not connected to any peers"))
                .into_any_element();
        }
        let Some(panel) = &self.panel else { return div().into_any_element() };
        let scale = f32::from(window.rem_size()) / 14.;
        let base = d.row * scale;
        let height = f32::from(panel.peers_scroll.bounds().size.height);
        if height <= 0. {
            // Visina kartice je poznata tek posle prvog crtanja
            window.request_animation_frame();
        }
        let row_height = if height >= base { height / (height / base).floor() } else { base };
        let last = peers.len() - 1;
        let fills = peers.len() as f32 * row_height >= height - 1.;
        let rows = peers.into_iter().enumerate().map(|(i, p)| {
            let seeder = p.is_seeder();
            let progress = if seeder { format!("{} Complete", p.circle()) } else { format!("{} {:.1}%", p.circle(), p.progress * 100.0) };
            div()
                .id(("panel-peer", i))
                .tip(format!("{}\n{}", p.address, p.client_name))
                .h(px(row_height))
                .flex_none()
                .px(s(12.))
                .flex()
                .items_center()
                .gap(s(12.))
                .when(i < last || !fills, |d| d.border_b_1().border_color(f.divider))
                .child(glyph(if seeder { icon::UPLOAD } else { icon::DOWNLOAD }).text_color(f.accent))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(div().truncate().child(format!(
                            "{} {} {}",
                            torrenter_core::countries::get_country_flag(&p.address),
                            details::short_address(&p.address),
                            p.client_name
                        )))
                        .child(div().text_xs().text_color(f.text2).truncate().child(format!(
                            "{} • ↓ {} • ↑ {}",
                            progress,
                            format_speed(p.rate_to_client),
                            format_speed(p.rate_to_peer)
                        ))),
                )
                .child(div().w(s(80.)).flex_none().child(bar(p.progress as f32, if seeder { f.success } else { f.accent }, f)))
        });
        // Sadržaj je `absolute`, da broj peer-ova ne bi razvlačio karticu
        let min_height = base * (last + 1).min(PEER_ROWS_MIN) as f32;
        card(f)
            .relative()
            .flex_auto()
            .min_h(px(min_height + 2.))
            .overflow_hidden()
            .child(
                div()
                    .id("panel-peers")
                    .absolute()
                    .inset_0()
                    .overflow_y_scroll()
                    .track_scroll(&panel.peers_scroll)
                    .child(div().flex().flex_col().children(rows)),
            )
            .vertical_scrollbar(&panel.peers_scroll)
            .into_any_element()
    }

    fn panel_trackers(&self, d: &Density, f: &Fluent, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let trackers = details::trackers(&self.torrent);
        let working = trackers.iter().filter(|t| t.working).count();
        let summary = match &self.tracker_busy {
            Some(text) => text.clone(),
            None if trackers.is_empty() => "No trackers".to_string(),
            None => format!("{} of {} working", working, trackers.len()),
        };
        let selected = trackers.iter().filter(|t| self.trackers_selected.contains(&t.id)).count();
        let tool = |id: &'static str, symbol: char, color: Hsla, tip: &'static str| {
            Button::new(id).ghost().tooltip(tip).child(glyph(symbol).text_color(color))
        };
        let can_remove = selected > 0 && self.tracker_busy.is_none();
        let suffix = div()
            .flex()
            .items_center()
            .child(div().mr(s(4.)).text_color(f.text2).child(summary))
            .child(
                tool("panel-reannounce", icon::REFRESH, f.accent, "Force announce to all trackers")
                    .on_click(cx.listener(|this, _, window, cx| this.reannounce(window, cx))),
            )
            .child(
                tool("panel-add-tracker", icon::ADD, f.accent, "Add tracker")
                    .on_click(cx.listener(|this, _, window, cx| this.toggle_add_tracker(window, cx))),
            )
            .child(
                tool("panel-remove-tracker", icon::DELETE, if can_remove { f.critical } else { f.critical.opacity(0.35) }, "Remove selected trackers")
                    .disabled(!can_remove)
                    .on_click(cx.listener(|this, _, window, cx| this.remove_trackers(window, cx))),
            );

        let count = trackers.len();
        let tracker_rows = if d.chart.is_some() { TRACKER_ROWS_MAX } else { TRACKER_ROWS_LOW };
        let mut body = card(f).overflow_hidden();
        if self.adding_tracker {
            body = body.child(self.add_tracker_row(f, window, cx).when(count > 0, |d| d.border_b_1().border_color(f.divider)));
        }
        if count > 0 {
            let rows = trackers.iter().enumerate().map(|(i, t)| {
                self.tracker_row(t, false, f, window, cx).when(i + 1 < count, |d| d.border_b_1().border_color(f.divider))
            });
            let list = div().flex().flex_col().children(rows);
            body = body.child(match &self.panel {
                Some(panel) if count > tracker_rows => div()
                    .relative()
                    .h(s(d.row * tracker_rows as f32))
                    .child(div().id("panel-trackers").size_full().overflow_y_scroll().track_scroll(&panel.trackers_scroll).child(list))
                    .vertical_scrollbar(&panel.trackers_scroll)
                    .into_any_element(),
                _ => list.into_any_element(),
            });
        }
        // Bez trackera nema ni prazne kartice; „No trackers“ piše u zaglavlju
        let body = if count > 0 || self.adding_tracker { body.into_any_element() } else { div().into_any_element() };
        section(d, "Trackers", Some(suffix.into_any_element()), false, body)
    }

    // ── Files ───────────────────────────────────────────────────────────────

    fn panel_files(&self, d: &Density, f: &Fluent, window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let location = section(d, "Download Location", None, false, card(f).overflow_hidden().child(self.location_row(f, window)));
        let Some(tree) = &self.tree else {
            return vec![
                location,
                section(
                    d,
                    "File List",
                    None,
                    true,
                    card(f).flex_auto().child(self.row(window).child(row_title(
                        f,
                        "No Files Available",
                        Some("File information is not yet available"),
                    ))),
                ),
            ];
        };
        let all: Vec<usize> = (0..tree.file_count()).collect();
        let total = tree.stats(&all);
        let partial = total.wanted_count < total.file_count;
        let summary = tile(
            glyph(icon::FOLDER).text_color(f.accent),
            format!("Size: {}{} • {:.1}% complete", format_size(total.wanted_size), if partial { " ✴️" } else { "" }, total.progress() * 100.0),
            format!("Downloaded: {}{}", format_size(total.wanted_completed), if partial { " of wanted files" } else { "" }),
            f,
        )
        .h(d.row())
        .child(div().w(s(80.)).flex_none().child(bar(total.progress() as f32, f.accent, f)));

        let (title, description, suffix, rows) = self.file_rows(tree, f, window, cx);
        let count = rows.len();
        let list = div()
            .flex_auto()
            .flex()
            .flex_col()
            .gap(s(d.title_gap))
            .children(description.map(|text| div().mt(s(-d.title_gap)).text_xs().text_color(f.text2).truncate().child(text)))
            .child(
                card(f)
                    .flex_auto()
                    .overflow_hidden()
                    .children(rows.into_iter().enumerate().map(|(i, r)| div().when(i + 1 < count, |d| d.border_b_1().border_color(f.divider)).child(r))),
            );
        vec![
            location,
            section(d, "File Controls", None, false, self.file_controls(tree, cx)),
            section(d, "File Summary", None, false, card(f).overflow_hidden().child(summary)),
            section(d, &title, suffix, true, list),
        ]
    }

    // ── Limits ──────────────────────────────────────────────────────────────

    fn panel_limits(&self, d: &Density, f: &Fluent, window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(live) = self.panel.as_ref().map(|p| &p.live) else { return Vec::new() };
        let turtle = |limit: Option<u32>| match (live.alt, limit) {
            (Some(alt), Some(limit)) => format!("{} KB/s • {}", limit, if alt.enabled { "On" } else { "Off" }),
            _ => "Unknown".to_string(),
        };
        let turtle_icon = || img(icons::image(Svg::Turtle, f.accent)).size(s(16.));
        let rows = self.limit_rows(f, s(110.), window, cx);
        let count = rows.len();
        let mut page: Vec<AnyElement> = self.speed_chart(Some(live.effective), d, f).into_iter().collect();
        page.extend([
            section(
                d,
                "Torrent Speed Limits",
                None,
                false,
                card(f)
                    .overflow_hidden()
                    .children(rows.into_iter().enumerate().map(|(i, r)| div().when(i + 1 < count, |d| d.border_b_1().border_color(f.divider)).child(r))),
            ),
            section(
                d,
                "Global Speed Limits",
                None,
                false,
                card(f)
                    .overflow_hidden()
                    .child(divided(
                        pair_row_sized(
                            f,
                            [cell(icon::CHEVRON_DOWN, "Download", kbs(live.global.0)), cell(icon::CHEVRON_UP, "Upload", kbs(live.global.1))],
                            d.row(),
                        ),
                        f,
                    ))
                    .child(
                        div()
                            .h(d.row())
                            .flex_none()
                            .flex()
                            .child(tile(turtle_icon(), "Turtle Download", turtle(live.alt.map(|a| a.down)), f))
                            .child(tile(turtle_icon(), "Turtle Upload", turtle(live.alt.map(|a| a.up)), f)),
                    ),
            ),
            section(
                d,
                "Legend",
                None,
                false,
                card(f)
                    .overflow_hidden()
                    .child(divided(
                        div().h(d.row()).flex_none().flex().child(tile(
                            img(icons::image(Svg::SpeedLimit, rgb(LIMIT_COLOR).into())).size(s(16.)),
                            "Speed limit active",
                            "In the list, when this torrent has its own limit",
                            f,
                        )),
                        f,
                    ))
                    .child(div().h(d.row()).flex_none().flex().child(tile(turtle_icon(), "Turtle mode", "In the status bar, slower limits for all torrents", f))),
            ),
        ]);
        page
    }
}

fn status_icon(status: i32) -> char {
    match status {
        0 => icon::PAUSE,
        1 | 2 => icon::REFRESH,
        3 | 5 => icon::CLOCK,
        4 => icon::DOWNLOAD,
        6 => icon::UPLOAD,
        _ => icon::INFO,
    }
}
