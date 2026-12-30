//! Redovi u tabovima bočne trake (peer, fajl, zbir fajlova) sa napretkom kao tankom
//! linijom ispod imena. Traka pored imena bi uzimala ~90 px širine.

use gtk::glib;
use gtk::graphene::Rect;
use gtk::prelude::*;
use gtk::subclass::prelude::*;
use libadwaita::subclass::prelude::*;
use std::cell::Cell;

/// Linija počinje ispod imena (iza ikonice), a završava se u ravni sa desnom ivicom checkbox-a
/// (fajlovi, trackeri)
const LINE_START: f32 = 46.0;
const LINE_END: f32 = 17.0;
const LINE_HEIGHT: f32 = 3.0;
const LINE_BOTTOM: f32 = 4.0;

#[derive(Default)]
struct Progress {
    /// `None` = bez linije (Properties dijalog ima traku u redu, izbor fajlova nema napredak)
    fraction: Cell<Option<f64>>,
    /// Preskočen fajl: siva umesto akcentne
    dimmed: Cell<bool>,
}

impl Progress {
    fn set(&self, widget: &impl IsA<gtk::Widget>, fraction: f64, dimmed: bool) {
        let fraction = Some(fraction.clamp(0.0, 1.0));
        if self.fraction.replace(fraction) != fraction || self.dimmed.replace(dimmed) != dimmed {
            widget.queue_draw();
        }
    }

    /// `row` = ceo red, u koordinatama widgeta koji crta
    fn draw(&self, widget: &impl IsA<gtk::Widget>, snapshot: &gtk::Snapshot, row: &Rect) {
        let Some(fraction) = self.fraction.get().map(|f| f as f32) else { return };
        let mut color = if self.dimmed.get() {
            widget.color()
        } else {
            libadwaita::StyleManager::default().accent_color_rgba()
        };
        let line = |snapshot: &gtk::Snapshot, color: &gtk::gdk::RGBA, width: f32| {
            let y = row.y() + row.height() - LINE_BOTTOM - LINE_HEIGHT;
            let rect = Rect::new(row.x() + LINE_START, y, width, LINE_HEIGHT);
            snapshot.push_rounded_clip(&gtk::gsk::RoundedRect::from_rect(rect, LINE_HEIGHT / 2.0));
            snapshot.append_color(color, &rect);
            snapshot.pop();
        };
        let full = row.width() - LINE_START - LINE_END;
        let mut track = widget.color();
        track.set_alpha(0.1);
        line(snapshot, &track, full);
        if fraction > 0.0 {
            // Gotovo je bleđe: u listi se ističu oni koji još preuzimaju
            color.set_alpha(if self.dimmed.get() { 0.3 } else if fraction >= 1.0 { 0.4 } else { 0.8 });
            line(snapshot, &color, (full * fraction).max(LINE_HEIGHT));
        }
    }
}

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct ProgressRow {
        pub(super) progress: Progress,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for ProgressRow {
        const NAME: &'static str = "TorrenterProgressRow";
        type Type = super::ProgressRow;
        type ParentType = libadwaita::ActionRow;
    }

    impl ObjectImpl for ProgressRow {}
    impl WidgetImpl for ProgressRow {
        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let row = self.obj();
            // Granice, a ne širina i visina: red ima padding
            if let Some(bounds) = row.compute_bounds(&*row) {
                self.progress.draw(&*row, snapshot, &bounds);
            }
            self.parent_snapshot(snapshot);
        }
    }
    impl ListBoxRowImpl for ProgressRow {}
    impl PreferencesRowImpl for ProgressRow {}
    impl ActionRowImpl for ProgressRow {}

    #[derive(Default)]
    pub struct ProgressHeader {
        pub(super) progress: Progress,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for ProgressHeader {
        const NAME: &'static str = "TorrenterProgressHeader";
        type Type = super::ProgressHeader;
        type ParentType = gtk::Box;
    }

    impl ObjectImpl for ProgressHeader {}
    impl WidgetImpl for ProgressHeader {
        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let header = self.obj();
            if let Some(row) = header.parent().and_then(|row| row.compute_bounds(&*header)) {
                self.progress.draw(&*header, snapshot, &row);
            }
            self.parent_snapshot(snapshot);
        }
    }
    impl BoxImpl for ProgressHeader {}
}

glib::wrapper! {
    /// AdwActionRow sa linijom napretka
    pub struct ProgressRow(ObjectSubclass<imp::ProgressRow>)
        @extends libadwaita::ActionRow, libadwaita::PreferencesRow, gtk::ListBoxRow, gtk::Widget,
        @implements gtk::Accessible, gtk::Actionable, gtk::Buildable, gtk::ConstraintTarget;
}

glib::wrapper! {
    /// Sadržaj reda u GtkListView-u (AdwActionRow tamo ne sme); linija se meri prema celom redu
    pub struct ProgressHeader(ObjectSubclass<imp::ProgressHeader>)
        @extends gtk::Box, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget, gtk::Orientable;
}

impl ProgressRow {
    pub fn new() -> Self {
        glib::Object::new()
    }

    pub fn set_progress(&self, fraction: f64, dimmed: bool) {
        self.imp().progress.set(self, fraction, dimmed);
    }
}

impl ProgressHeader {
    pub fn new() -> Self {
        glib::Object::new()
    }

    pub fn set_progress(&self, fraction: f64) {
        self.imp().progress.set(self, fraction, false);
    }
}
