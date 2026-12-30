//! Trackeri na dnu Peers taba: broj, ⟳ i ＋ u zaglavlju, a brisanje u svakom redu
//! (`ui/tracker_list.rs`)

use gtk::prelude::*;
use libadwaita::prelude::*;

use crate::transmission::TorrentInfo;
use crate::ui::tracker_list::TrackerList;

pub fn create_trackers_group(torrent: &TorrentInfo) -> (libadwaita::PreferencesGroup, TrackerList) {
    let summary = gtk::Label::new(None);
    summary.add_css_class("dim-label");
    let list = TrackerList::new(torrent, true, {
        let summary = summary.clone();
        move |torrent| summary.set_label(&torrenter_core::details::tracker_summary(torrent))
    });
    list.widget().add_css_class("inline-row-list");
    list.widget().add_css_class("tracker-list");

    let button = |icon: &str, tooltip: &str, action: fn(&TrackerList)| {
        let button = gtk::Button::builder()
            .css_classes(["flat", "circular", "action-button"])
            .icon_name(icon)
            .valign(gtk::Align::Center)
            .tooltip_text(tooltip)
            .build();
        let list = list.clone();
        button.connect_clicked(move |_| action(&list));
        button
    };
    let header = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    header.append(&summary);
    header.append(&button("view-refresh-symbolic", "Force announce to all trackers", TrackerList::announce));
    header.append(&button("list-add-symbolic", "Add tracker", TrackerList::show_add_dialog));

    let scrolled = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .propagate_natural_height(true)
        .child(list.widget())
        .build();
    let card = gtk::Box::new(gtk::Orientation::Vertical, 0);
    card.add_css_class("card");
    card.append(&scrolled);
    list.update(torrent); // visina i vidljivost kartice, sad kad je lista u njoj

    let group = libadwaita::PreferencesGroup::builder().title("Trackers").header_suffix(&header).build();
    group.add(&card);
    (group, list)
}
