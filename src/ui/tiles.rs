//! Pločice iznad liste, za sve torrente zajedno: Download i Upload sa grafikonom, kad je sve
//! gotovo i koliko je danas preuzeto i poslato. Dok su prikazane, bočna traka nema Session Speed, a
//! statusna traka brzine — inače bi isti brojevi pisali na tri mesta.

use std::cell::{Cell, RefCell};

use gtk::prelude::*;
use torrenter_core::history::Day;
use torrenter_core::overview::{all_done, speed_text, today, Tile};

use super::sidebar::SpeedChart;
use crate::transmission::TorrentInfo;

const CHART_HEIGHT: i32 = 20;
/// Najmanji razmak između dva broja u Today
const NUMBERS_GAP: f64 = 8.0;

struct Tiles {
    root: gtk::Box,
    download: gtk::Label,
    upload: gtk::Label,
    done: gtk::Box,
    done_value: gtk::Label,
    done_detail: gtk::Label,
    today: gtk::Box,
    /// Providan tekst: drži visinu reda i čita ga čitač ekrana
    today_value: gtk::Label,
    today_numbers: gtk::DrawingArea,
    today_chart: gtk::DrawingArea,
}

thread_local! {
    static TILES: RefCell<Option<Tiles>> = const { RefCell::new(None) };
    static SHOWN: Cell<bool> = const { Cell::new(true) };
    /// Prikazani samo kad pločica nema
    static REPLACED: RefCell<Vec<gtk::Widget>> = const { RefCell::new(Vec::new()) };
    static WEEK: RefCell<[Day; 7]> = RefCell::new([Day::default(); 7]);
}

/// Prikaz koji pločice zamenjuju (Session Speed, brzine u statusnoj traci)
pub fn register_replaced(widget: &impl IsA<gtk::Widget>) {
    widget.set_visible(!SHOWN.with(|s| s.get()));
    REPLACED.with(|r| r.borrow_mut().push(widget.clone().upcast()));
}

/// Pločica: naziv, velika vrednost, na dnu grafikon ili sitan tekst
fn tile(title: &str, icon_name: &str, bottom: &impl IsA<gtk::Widget>) -> (gtk::Box, gtk::Label) {
    let icon = gtk::Image::from_icon_name(icon_name);
    icon.set_pixel_size(14);
    icon.add_css_class("status-icon");
    let name = gtk::Label::builder().label(title).xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).build();
    name.add_css_class("caption");
    let header = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    header.append(&icon);
    header.append(&name);

    let value = gtk::Label::builder().label("—").xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).build();
    value.add_css_class("tile-value");
    value.add_css_class("numeric");

    let tile = gtk::Box::new(gtk::Orientation::Vertical, 4);
    tile.add_css_class("card");
    tile.add_css_class("overview-tile");
    tile.append(&header);
    tile.append(&value);
    tile.append(bottom);
    (tile, value)
}

fn chart_area() -> gtk::DrawingArea {
    let area = gtk::DrawingArea::builder().content_height(CHART_HEIGHT).hexpand(true).build();
    // `.accent` → color() vraća akcentnu boju
    area.add_css_class("accent");
    area
}

pub fn create_tiles(speed_chart: &SpeedChart, shown: bool) -> gtk::Box {
    let root = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    root.set_homogeneous(true);
    root.add_css_class("overview-tiles");

    let (down_chart, up_chart) = speed_chart.create_areas();
    for chart in [&down_chart, &up_chart] {
        chart.set_content_height(CHART_HEIGHT);
        chart.set_margin_start(0);
        chart.set_margin_end(0);
        chart.set_margin_bottom(0);
    }
    let (download_tile, download) = tile("Download", "go-down-symbolic", &down_chart);
    let (upload_tile, upload) = tile("Upload", "go-up-symbolic", &up_chart);

    let done_detail = gtk::Label::builder()
        .xalign(0.0)
        .yalign(1.0)
        .height_request(CHART_HEIGHT)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .build();
    done_detail.add_css_class("caption");
    done_detail.add_css_class("dim-label");
    let (done, done_value) = tile("All done in", "alarm-symbolic", &done_detail);

    let today_chart = chart_area();
    today_chart.set_draw_func(|area, cr, width, height| {
        WEEK.with(|week| draw_week(area, cr, width as f64, height as f64, &week.borrow()));
    });
    let (today, today_value) = tile("Today", "x-office-calendar-symbolic", &today_chart);
    let numbers = today_numbers(&today, &today_value);

    for tile in [&download_tile, &upload_tile, &done, &today] {
        root.append(tile);
    }
    TILES.with(|t| {
        *t.borrow_mut() = Some(Tiles {
            root: root.clone(),
            download,
            upload,
            done,
            done_value,
            done_detail,
            today,
            today_value,
            today_numbers: numbers,
            today_chart,
        })
    });
    set_shown(shown);
    root
}

/// Prekidač u Preferences › General
pub fn set_shown(shown: bool) {
    SHOWN.with(|s| s.set(shown));
    TILES.with(|t| {
        if let Some(tiles) = t.borrow().as_ref() {
            tiles.root.set_visible(shown);
        }
    });
    REPLACED.with(|r| r.borrow().iter().for_each(|w| w.set_visible(!shown)));
}

/// Posle svakog osvežavanja liste (grafikone brzine crta `SpeedChart`)
pub fn update_tiles(torrents: &[TorrentInfo], down: i64, up: i64) {
    let week = torrenter_core::history::week();
    TILES.with(|t| {
        let tiles = t.borrow();
        let Some(tiles) = tiles.as_ref() else { return };
        tiles.download.set_label(&speed_text(down));
        tiles.upload.set_label(&speed_text(up));

        let Tile { value, detail, tooltip } = all_done(torrents);
        tiles.done_value.set_label(&value);
        tiles.done_detail.set_label(&detail);
        tiles.done.set_tooltip_text(Some(&tooltip));

        let today = today(&week);
        tiles.today_value.set_label(&format!("{}  {}", today.downloaded, today.uploaded));
        tiles.today.set_tooltip_text(Some(&today.tooltip));
        if WEEK.with(|w| w.replace(week)) != week {
            tiles.today_chart.queue_draw();
            tiles.today_numbers.queue_draw();
        }
    });
}

/// Dva broja u istom redu, preuzeto levo i poslato desno. Crtaju se: u uskoj pločici slova se
/// smanje taman koliko treba, umesto da se broj skrati.
fn today_numbers(tile: &gtk::Box, value: &gtk::Label) -> gtk::DrawingArea {
    let area = gtk::DrawingArea::new();
    area.add_css_class("tile-value-pair");
    area.add_css_class("numeric");
    area.set_draw_func(|area, cr, width, height| {
        let numbers = WEEK.with(|week| today(&week.borrow()));
        let layouts = [&numbers.downloaded, &numbers.uploaded].map(|text| area.create_pango_layout(Some(text)));
        let needed: i32 = layouts.iter().map(|l| l.pixel_size().0).sum();
        let scale = ((width as f64 - NUMBERS_GAP) / needed.max(1) as f64).min(1.0);
        let color = area.color();
        cr.set_source_rgba(color.red() as f64, color.green() as f64, color.blue() as f64, color.alpha() as f64);
        for (i, layout) in layouts.iter().enumerate() {
            let attributes = gtk::pango::AttrList::new();
            attributes.insert(gtk::pango::AttrFloat::new_scale(scale));
            layout.set_attributes(Some(&attributes));
            let (w, h) = layout.pixel_size();
            cr.move_to(if i == 0 { 0.0 } else { (width - w) as f64 }, ((height - h) as f64 / 2.0).round());
            pangocairo::functions::show_layout(cr, layout);
        }
    });
    let overlay = gtk::Overlay::new();
    tile.insert_child_after(&overlay, Some(value));
    tile.remove(value);
    value.set_opacity(0.0);
    overlay.set_child(Some(value));
    overlay.add_overlay(&area);
    area
}

/// Preuzeto i poslato zajedno, po danima; današnji stubić je pune boje
fn draw_week(area: &gtk::DrawingArea, cr: &gtk::cairo::Context, width: f64, height: f64, week: &[Day; 7]) {
    let color = area.color();
    let (r, g, b) = (color.red() as f64, color.green() as f64, color.blue() as f64);
    let gap = 4.0;
    let bar = ((width - 6.0 * gap) / 7.0).max(2.0);
    for (i, day) in week.iter().enumerate() {
        // Dan bez saobraćaja je tanka linija
        let h = (height * day.share(week)).round().max(if day.total() > 0 { 3.0 } else { 1.0 });
        cr.set_source_rgba(r, g, b, if i == 6 { 0.9 } else { 0.35 });
        cr.rectangle(i as f64 * (bar + gap), height - h, bar, h);
        let _ = cr.fill();
    }
}
