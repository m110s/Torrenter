//! Preferences › General › Torrent Sites

use gtk::prelude::*;
use libadwaita::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

use super::{app_config, save, sites_changed};
use torrenter_core::sites::Site;

/// Preferences › General: the sites and a field for a new one
pub fn sites_group() -> libadwaita::PreferencesGroup {
    let group = libadwaita::PreferencesGroup::builder()
        .title("Torrent Sites")
        .description("The globe in the header bar opens them next to the list")
        .build();
    let entry = libadwaita::EntryRow::builder().title("Add a site, e.g. example.org").show_apply_button(true).build();
    let rows: Rc<RefCell<Vec<libadwaita::ActionRow>>> = Rc::default();
    fill(&group, &entry, &rows);

    let weak_group = group.downgrade();
    entry.connect_changed(|entry| entry.remove_css_class("error"));
    entry.connect_apply(move |entry| {
        let (Some(group), Some(config)) = (weak_group.upgrade(), app_config()) else { return };
        let Some(site) = Site::parse(&entry.text()) else {
            entry.add_css_class("error");
            return;
        };
        if !config.borrow().sites.iter().any(|s| s.url == site.url) {
            config.borrow_mut().sites.push(site);
            save(&config);
            sites_changed();
            fill(&group, entry, &rows);
        }
        // Emptying the field is not a change to confirm
        entry.set_show_apply_button(false);
        entry.set_text("");
        entry.set_show_apply_button(true);
    });
    group
}

fn fill(group: &libadwaita::PreferencesGroup, entry: &libadwaita::EntryRow, rows: &Rc<RefCell<Vec<libadwaita::ActionRow>>>) {
    rows.borrow_mut().drain(..).for_each(|row| group.remove(&row));
    if entry.parent().is_some() {
        group.remove(entry);
    }
    for site in app_config().map(|c| c.borrow().sites.clone()).unwrap_or_default() {
        let row = libadwaita::ActionRow::builder().title(site.name()).title_lines(1).build();
        let remove = gtk::Button::builder()
            .icon_name("user-trash-symbolic")
            .valign(gtk::Align::Center)
            .css_classes(["flat", "circular", "row-button", "tracker-delete"])
            .build();
        remove.update_property(&[gtk::accessible::Property::Label("Remove this site")]);
        let (group_weak, entry_weak, rows_weak) = (group.downgrade(), entry.downgrade(), Rc::downgrade(rows));
        remove.connect_clicked(move |_| {
            let Some(config) = app_config() else { return };
            config.borrow_mut().sites.retain(|s| s.url != site.url);
            save(&config);
            sites_changed();
            if let (Some(group), Some(entry), Some(rows)) = (group_weak.upgrade(), entry_weak.upgrade(), rows_weak.upgrade()) {
                fill(&group, &entry, &rows);
            }
        });
        row.add_suffix(&remove);
        group.add(&row);
        rows.borrow_mut().push(row);
    }
    group.add(entry);
}
