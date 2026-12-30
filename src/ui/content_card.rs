//! Kartica Content u Files tabu: od čega se torrent sastoji (video, zvuk, titlovi…) i koliko je
//! od svakog preuzeto. Računa `torrenter_core::content`, samo za izabrane fajlove (✴️).

use gtk::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

use torrenter_core::content::{Content, Kind};

const BAR_HEIGHT: i32 = 8;
const BAR_GAP: f64 = 2.0;
/// Deo koji još nije preuzet
const MISSING: f64 = 0.22;

#[derive(Clone)]
pub struct ContentCard {
    pub root: gtk::Box,
    title: gtk::Label,
    files: gtk::Label,
    bar: gtk::DrawingArea,
    legend: libadwaita::WrapBox,
    values: Rc<RefCell<Vec<(Kind, gtk::Label)>>>,
    content: Rc<RefCell<Content>>,
}

fn set_color(ctx: &gtk::cairo::Context, area: &gtk::DrawingArea, color: Option<u32>, alpha: f64) {
    let part = |shift: u32, hex: u32| f64::from(hex >> shift & 0xff) / 255.0;
    let (r, g, b) = match color {
        Some(hex) => (part(16, hex), part(8, hex), part(0, hex)),
        // `.accent` → akcentna boja (svetla i tamna tema)
        None => {
            let accent = area.color();
            (f64::from(accent.red()), f64::from(accent.green()), f64::from(accent.blue()))
        }
    };
    ctx.set_source_rgba(r, g, b, alpha);
}

fn rounded(ctx: &gtk::cairo::Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    use std::f64::consts::{FRAC_PI_2, PI};
    ctx.new_sub_path();
    ctx.arc(x + w - r, y + r, r, -FRAC_PI_2, 0.0);
    ctx.arc(x + w - r, y + h - r, r, 0.0, FRAC_PI_2);
    ctx.arc(x + r, y + h - r, r, FRAC_PI_2, PI);
    ctx.arc(x + r, y + r, r, PI, 3.0 * FRAC_PI_2);
    ctx.close_path();
}

impl ContentCard {
    pub fn new() -> Self {
        let root = gtk::Box::new(gtk::Orientation::Vertical, 10);
        root.add_css_class("card");
        root.add_css_class("fact-card");
        let content: Rc<RefCell<Content>> = Rc::default();

        let title = gtk::Label::builder().xalign(0.0).hexpand(true).ellipsize(gtk::pango::EllipsizeMode::End).build();
        title.add_css_class("heading");
        title.add_css_class("numeric");
        let files = gtk::Label::new(None);
        files.add_css_class("dim-label");
        let top = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        top.append(&title);
        top.append(&files);
        root.append(&top);

        let bar = gtk::DrawingArea::builder().content_height(BAR_HEIGHT).hexpand(true).build();
        bar.add_css_class("accent");
        bar.set_draw_func({
            let content = content.clone();
            move |area, ctx, width, height| {
                let content = content.borrow();
                let (width, height) = (f64::from(width), f64::from(height));
                rounded(ctx, 0.0, 0.0, width, height, height / 2.0);
                ctx.clip();
                let room = width - BAR_GAP * content.parts.len().saturating_sub(1) as f64;
                let mut x = 0.0;
                for part in &content.parts {
                    let w = room * f64::from(part.width);
                    for (w, alpha) in [(w, MISSING), (w * f64::from(part.progress()), 1.0)] {
                        set_color(ctx, area, part.color, alpha);
                        ctx.rectangle(x, 0.0, w, height);
                        let _ = ctx.fill();
                    }
                    x += w + BAR_GAP;
                }
            }
        });
        root.append(&bar);

        let legend = libadwaita::WrapBox::builder().child_spacing(14).line_spacing(4).build();
        root.append(&legend);
        Self { root, title, files, bar, legend, values: Rc::default(), content }
    }

    pub fn update(&self, content: Content) {
        if *self.content.borrow() == content {
            return;
        }
        self.title.set_label(&content.title());
        self.files.set_label(&content.files_text());
        let star = content.partial().then(|| torrenter_core::wanted::star_text(content.wanted, content.files));
        super::set_tooltip(&self.root, star.as_deref());

        let same = {
            let values = self.values.borrow();
            values.len() == content.parts.len() && values.iter().zip(&content.parts).all(|(v, p)| v.0 == p.kind)
        };
        if !same {
            self.fill_legend(&content);
        }
        for ((_, value), part) in self.values.borrow().iter().zip(&content.parts) {
            value.set_label(&content.legend(part).1);
        }
        self.legend.set_visible(!content.parts.is_empty());
        *self.content.borrow_mut() = content;
        self.bar.queue_draw();
    }

    fn fill_legend(&self, content: &Content) {
        while let Some(child) = self.legend.first_child() {
            self.legend.remove(&child);
        }
        let mut values = Vec::new();
        for part in &content.parts {
            let dot = gtk::DrawingArea::builder().content_width(8).content_height(8).valign(gtk::Align::Center).build();
            dot.add_css_class("accent");
            let color = part.color;
            dot.set_draw_func(move |area, ctx, width, height| {
                rounded(ctx, 0.0, 0.0, f64::from(width), f64::from(height), 2.5);
                set_color(ctx, area, color, 1.0);
                let _ = ctx.fill();
            });
            let name = gtk::Label::new(Some(part.kind.label()));
            name.add_css_class("caption");
            let value = gtk::Label::new(None);
            for class in ["caption", "dim-label", "numeric"] {
                value.add_css_class(class);
            }
            let item = gtk::Box::new(gtk::Orientation::Horizontal, 5);
            item.append(&dot);
            item.append(&name);
            item.append(&value);
            self.legend.append(&item);
            values.push((part.kind, value));
        }
        *self.values.borrow_mut() = values;
    }
}
