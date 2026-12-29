//! Grafikon brzine izabranog torrenta (poslednji minut), u Info i Limits tabu. Stoji prvi i
//! rasteže se, pa svi tabovi imaju istu visinu.
//!
//! Istorija se vodi za sve torrente u listi — grafikon je pun čim se torrent izabere.

use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use torrenter_core::live::SpeedHistory;
use torrenter_core::overview::speed_text;

use crate::transmission::TorrentInfo;
use crate::utils::format_speed;

thread_local! {
    static HISTORY: RefCell<HashMap<i32, SpeedHistory>> = RefCell::default();
}

/// Novi uzorak za svaki torrent (updates.rs, posle svakog osvežavanja liste)
pub fn record_torrent_speeds(torrents: &[TorrentInfo]) {
    HISTORY.with_borrow_mut(|history| {
        history.retain(|id, _| torrents.iter().any(|t| t.id == *id));
        for t in torrents {
            history.entry(t.id).or_default().push(t.rate_download, t.rate_upload);
        }
    });
}

fn series(id: i32, upload: bool) -> Vec<i64> {
    HISTORY.with_borrow(|h| h.get(&id).map_or_else(Vec::new, |h| h.series(upload)))
}

/// Od ove visine iznad stubića stoji i trenutna brzina krupnim slovima, kao na pločicama iznad
/// liste. Leži preko površine sa stubićima, pa ne menja najmanju visinu taba.
const BIG_SPEED_HEIGHT: f64 = 58.0;
/// Razmak između krupne brzine i stubića
const BIG_SPEED_GAP: f64 = 6.0;

/// Iznad linije limita ostaje 1/8 njegove visine, za kratke skokove preko limita
const LIMIT_HEADROOM: i64 = 8;

/// Jedna kolona: natpis, vrednost i stubići
#[derive(Clone)]
struct Column {
    root: gtk::Box,
    value: gtk::Label,
    /// Trenutna brzina krupnim slovima (`BIG_SPEED_HEIGHT`)
    speed: gtk::Label,
    area: gtk::DrawingArea,
    /// Limit u B/s (isprekidana linija)
    limit: Rc<Cell<Option<i64>>>,
}

impl Column {
    fn new(title: &str, torrent_id: i32, upload: bool) -> Self {
        let title = gtk::Label::builder().label(title).xalign(0.0).hexpand(true).build();
        title.add_css_class("caption-heading");
        let value = gtk::Label::new(None);
        value.add_css_class("caption");
        value.add_css_class("dim-label");
        value.add_css_class("numeric");
        let header = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        header.append(&title);
        header.append(&value);

        let speed = gtk::Label::builder().halign(gtk::Align::Start).valign(gtk::Align::Start).can_target(false).build();
        speed.add_css_class("tile-value");
        speed.add_css_class("numeric");

        let limit: Rc<Cell<Option<i64>>> = Rc::default();
        let area = gtk::DrawingArea::builder().content_height(16).vexpand(true).build();
        // `.accent` → color() vraća akcentnu boju (svetla i tamna tema)
        area.add_css_class("accent");
        area.set_draw_func({
            let limit = limit.clone();
            let speed = speed.clone();
            move |area, cr, width, height| {
                let (width, mut height) = (width as f64, height as f64);
                let series = series(torrent_id, upload);
                if height >= BIG_SPEED_HEIGHT {
                    let used = speed.height() as f64 + BIG_SPEED_GAP;
                    cr.translate(0.0, used);
                    height -= used;
                }
                let peak = series.iter().copied().max().unwrap_or(0);
                // Sa limitom je visina merena samo prema njemu: linija je uvek na istom mestu, malo
                // ispod vrha, i vidi se koliko je brzina daleko od nje. Brzina preko limita (npr.
                // pre nego što je smanjen) staje na vrhu, iznad linije.
                let limit = limit.get().filter(|&l| l > 0);
                draw_grid(area, cr, width, height);
                let scale = limit.map_or(peak, |l| l + l / LIMIT_HEADROOM);
                crate::ui::sidebar::draw_speed_bars(area, cr, width, height, &series, scale);
                if let Some(limit) = limit {
                    let y = (height - 1.0) * (1.0 - limit as f64 / scale as f64) + 1.0;
                    // Ista narandžasta kao ikonica limita (.limit-indicator, #e66100)
                    cr.set_source_rgb(0.902, 0.38, 0.0);
                    cr.set_line_width(1.5);
                    cr.set_dash(&[5.0, 3.0], 0.0);
                    cr.move_to(0.0, y);
                    cr.line_to(width, y);
                    let _ = cr.stroke();
                }
            }
        });

        // Providnost, a ne vidljivost: raspored se ne sme menjati usred merenja
        area.connect_resize({
            let speed = speed.clone();
            move |_, _, height| speed.set_opacity(if height as f64 >= BIG_SPEED_HEIGHT { 1.0 } else { 0.0 })
        });
        let chart = gtk::Overlay::builder().child(&area).build();
        chart.add_overlay(&speed);

        let root = gtk::Box::new(gtk::Orientation::Vertical, 8);
        root.append(&header);
        root.append(&chart);
        Self { root, value, speed, area, limit }
    }
}

/// Tanke vodoravne linije na četvrtinama — kartica nije prazna ni kad nema prenosa
fn draw_grid(area: &gtk::DrawingArea, cr: &gtk::cairo::Context, width: f64, height: f64) {
    let color = area.color();
    cr.set_source_rgba(color.red() as f64, color.green() as f64, color.blue() as f64, 0.12);
    for i in 0..4 {
        cr.rectangle(0.0, ((height - 1.0) * i as f64 / 4.0).round(), width, 1.0);
    }
    let _ = cr.fill();
}

#[derive(Clone)]
pub struct TorrentSpeedChart {
    pub root: gtk::Box,
    torrent_id: i32,
    down: Column,
    up: Column,
}

impl TorrentSpeedChart {
    pub fn new(torrent_id: i32) -> Self {
        let down = Column::new("Download", torrent_id, false);
        let up = Column::new("Upload", torrent_id, true);
        let root = gtk::Box::new(gtk::Orientation::Horizontal, 20);
        root.set_homogeneous(true);
        root.set_vexpand(true);
        root.add_css_class("card");
        root.add_css_class("fact-card");
        root.set_tooltip_text(Some("Speed of this torrent in the last minute"));
        root.append(&down.root);
        root.append(&up.root);
        Self { root, torrent_id, down, up }
    }

    fn update_speed(&self) {
        for (column, upload) in [(&self.down, false), (&self.up, true)] {
            column.speed.set_label(&speed_text(series(self.torrent_id, upload).last().copied().unwrap_or(0)));
            column.area.queue_draw();
        }
    }

    /// Uz natpis stoji najveća brzina u poslednjem minutu
    pub fn update_peak(&self) {
        for (column, upload) in [(&self.down, false), (&self.up, true)] {
            let peak = series(self.torrent_id, upload).into_iter().max().unwrap_or(0);
            column.value.set_label(&format!("Peak {}", format_speed(peak)));
        }
        self.update_speed();
    }

    /// Uz natpis stoji limit koji sada važi (KB/s), a na grafikonu linija
    pub fn update_limits(&self, down: Option<u32>, up: Option<u32>) {
        for (column, limit) in [(&self.down, down), (&self.up, up)] {
            column.limit.set(limit.map(|l| l as i64 * 1000)); // Transmission: 1 KB = 1000 B
            column.value.set_label(&match limit {
                Some(limit) => format!("Limit {} KB/s", limit),
                None => "No limit".to_string(),
            });
        }
        self.update_speed();
    }
}
