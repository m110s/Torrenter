//! Kartica Session / Total (oba izgleda bočne trake): dve kolone kao Torrent Speed, u svakoj
//! naziv i odnos, a ispod preuzeto i poslato krupnim slovima.

use gtk::prelude::*;
use torrenter_core::details::ratio_text;

use crate::utils::format_size;

#[derive(Clone)]
struct Column {
    root: gtk::Box,
    ratio: gtk::Label,
    downloaded: gtk::Label,
    uploaded: gtk::Label,
}

impl Column {
    fn new(title: &str, tooltip: &str) -> Self {
        let title = gtk::Label::builder().label(title).xalign(0.0).hexpand(true).build();
        title.add_css_class("caption-heading");
        let ratio = gtk::Label::builder().tooltip_text("Uploaded / downloaded").build();
        ratio.add_css_class("caption");
        ratio.add_css_class("dim-label");
        ratio.add_css_class("numeric");
        let header = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        header.append(&title);
        header.append(&ratio);

        let root = gtk::Box::new(gtk::Orientation::Vertical, 8);
        root.set_tooltip_text(Some(tooltip));
        root.append(&header);
        let line = |icon_name: &str, tooltip: &str| {
            let icon = gtk::Image::from_icon_name(icon_name);
            icon.set_pixel_size(14);
            icon.add_css_class("status-icon");
            let value = gtk::Label::builder().xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).build();
            value.add_css_class("tile-value");
            value.add_css_class("numeric");
            let line = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            line.set_tooltip_text(Some(tooltip));
            line.append(&icon);
            line.append(&value);
            root.append(&line);
            value
        };
        let downloaded = line("go-down-symbolic", "Downloaded");
        let uploaded = line("go-up-symbolic", "Uploaded");
        Self { root, ratio, downloaded, uploaded }
    }

    fn set(&self, (downloaded, uploaded): (i64, i64)) {
        self.ratio.set_label(&ratio_text(downloaded, uploaded));
        self.downloaded.set_label(&format_size(downloaded));
        self.uploaded.set_label(&format_size(uploaded));
    }
}

#[derive(Clone)]
pub struct TotalsCard {
    pub root: gtk::Box,
    session: Column,
    total: Column,
}

impl TotalsCard {
    pub fn new() -> Self {
        let session = Column::new("Session", "Since Torrenter was started");
        let total = Column::new("Total", "All torrents in the list, since they were added");
        let root = gtk::Box::new(gtk::Orientation::Horizontal, 20);
        root.set_homogeneous(true);
        root.add_css_class("card");
        root.add_css_class("totals-card");
        root.append(&session.root);
        root.append(&total.root);
        let card = Self { root, session, total };
        card.set((0, 0), (0, 0));
        card
    }

    /// (preuzeto, poslato) od pokretanja aplikacije i za sve torrente u listi
    pub fn set(&self, session: (i64, i64), total: (i64, i64)) {
        self.session.set(session);
        self.total.set(total);
    }
}
