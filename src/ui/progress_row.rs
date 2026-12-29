//! Redovi u tabovima bočne trake (peer, fajl, zbir fajlova) čija je podloga ujedno i napredak:
//! blaga akcentna boja od leve ivice. Traka pored imena bi uzimala ~90 px širine.

use gtk::glib;
use gtk::graphene::Rect;
use gtk::prelude::*;
use gtk::subclass::prelude::*;
use libadwaita::subclass::prelude::*;
use std::cell::Cell;

/// Providnost podloge (Windows: `TINT` u properties.rs). Gotovo (100 %) je upola bleđe: lista sa
/// mnogo seeder-a bi inače izgledala kao da je sva izabrana.
const TINT: f32 = 0.14;

#[derive(Default)]
struct Progress {
    fraction: Cell<f64>,
    /// Preskočen fajl: siva umesto akcentne
    dimmed: Cell<bool>,
}

impl Progress {
    fn set(&self, widget: &impl IsA<gtk::Widget>, fraction: f64, dimmed: bool) {
        let fraction = fraction.clamp(0.0, 1.0);
        if self.fraction.replace(fraction) != fraction || self.dimmed.replace(dimmed) != dimmed {
            widget.queue_draw();
        }
    }

    /// `row` = ceo red, u koordinatama widgeta koji crta
    fn draw(&self, widget: &impl IsA<gtk::Widget>, snapshot: &gtk::Snapshot, row: &Rect) {
        let fraction = self.fraction.get() as f32;
        let mut color = if self.dimmed.get() {
            widget.color()
        } else {
            libadwaita::StyleManager::default().accent_color_rgba()
        };
        color.set_alpha(if self.dimmed.get() || fraction >= 1.0 { TINT / 2.0 } else { TINT });
        snapshot.append_color(&color, &Rect::new(row.x(), row.y(), row.width() * fraction, row.height()));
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
    /// AdwActionRow sa napretkom u podlozi (lista mora da seče sadržaj na zaobljene uglove)
    pub struct ProgressRow(ObjectSubclass<imp::ProgressRow>)
        @extends libadwaita::ActionRow, libadwaita::PreferencesRow, gtk::ListBoxRow, gtk::Widget,
        @implements gtk::Accessible, gtk::Actionable, gtk::Buildable, gtk::ConstraintTarget;
}

glib::wrapper! {
    /// Sadržaj reda u GtkListView-u (AdwActionRow tamo ne sme); boji ceo red, i preko svojih margina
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
