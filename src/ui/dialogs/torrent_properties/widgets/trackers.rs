//! Properties › Trackers: ponovo pitaj, dodaj, a brisanje je u svakom redu (`ui/tracker_list.rs`)

use gtk::prelude::*;
use libadwaita::prelude::*;

use crate::transmission::TorrentInfo;
use crate::ui::tracker_list::TrackerList;

pub fn create_trackers_page(torrent: &TorrentInfo) -> (libadwaita::PreferencesPage, TrackerList) {
    let title_row = libadwaita::ActionRow::builder()
        .subtitle("Real-time tracker status - auto-refreshing every 3 seconds")
        .build();
    let list = TrackerList::new(torrent, false, {
        let title_row = title_row.clone();
        move |torrent| {
            let count = torrenter_core::details::trackers(torrent).len();
            title_row.set_title(&format!("Tracker List ({count} total)"));
        }
    });
    list.widget().add_css_class("boxed-list");

    let page = libadwaita::PreferencesPage::builder()
        .title("Trackers")
        .icon_name("network-server-symbolic")
        .css_classes(["accent-tab"])
        .build();

    let update_row = libadwaita::ActionRow::builder()
        .title("Update Tracker")
        .subtitle("Force announce to all trackers")
        .build();
    let update_button = gtk::Button::builder()
        .css_classes(["flat", "circular", "action-button"])
        .icon_name("view-refresh-symbolic")
        .valign(gtk::Align::Center)
        .tooltip_text("Update")
        .build();
    update_button.connect_clicked({
        let list = list.clone();
        move |_| list.announce()
    });
    update_row.add_suffix(&update_button);
    let actions = libadwaita::PreferencesGroup::builder().title("Tracker Actions").build();
    actions.add(&update_row);
    page.add(&actions);

    let scrolled = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .min_content_height(400)
        .max_content_height(600)
        .css_classes(["card", "scrolled-list"])
        .child(list.widget())
        .build();
    let add_button = gtk::Button::builder()
        .css_classes(["tracker-button", "add"])
        .label("Add Tracker")
        .width_request(150)
        .height_request(40)
        .halign(gtk::Align::Start)
        .margin_start(12)
        .margin_top(8)
        .margin_bottom(8)
        .build();
    add_button.connect_clicked({
        let list = list.clone();
        move |_| list.show_add_dialog()
    });

    let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
    content.append(&crate::ui::inline_row_list(&title_row));
    content.append(&scrolled);
    content.append(&add_button);
    let group = libadwaita::PreferencesGroup::builder()
        .title("Tracker List")
        .description("Announce URLs for this torrent")
        .build();
    group.add(&content);
    page.add(&group);
    (page, list)
}
