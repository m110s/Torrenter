use std::rc::Rc;
use std::cell::RefCell;
use gtk::prelude::*;

pub fn create_status_bar(
    dl_speed_label: Rc<RefCell<gtk::Label>>, 
    ul_speed_label: Rc<RefCell<gtk::Label>>, 
    count_label: Rc<RefCell<gtk::Label>>
) -> gtk::Widget {
    let status_box = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    status_box.set_margin_start(12);
    status_box.set_margin_end(12);
    status_box.set_margin_top(6);
    status_box.set_margin_bottom(6);
    status_box.add_css_class("toolbar");
    
    // Download speed
    let dl_label = dl_speed_label.borrow();
    dl_label.add_css_class("dim-label");
    dl_label.add_css_class("status-bar-text");
    status_box.append(&*dl_label);
    drop(dl_label);
    
    // Upload speed
    let ul_label = ul_speed_label.borrow();
    ul_label.add_css_class("dim-label");
    ul_label.add_css_class("status-bar-text");
    status_box.append(&*ul_label);
    drop(ul_label);
    
    // Spacer
    let spacer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    spacer.set_hexpand(true);
    status_box.append(&spacer);
    
    // Torrent count
    let count_lbl = count_label.borrow();
    count_lbl.add_css_class("dim-label");
    count_lbl.add_css_class("status-bar-text");
    status_box.append(&*count_lbl);
    drop(count_lbl);
    
    // Connection status
    let connection_icon = gtk::Image::from_icon_name("network-wireless-symbolic");
    connection_icon.add_css_class("dim-label");
    
    let connection_label = gtk::Label::new(Some("Connected (managed)"));
    connection_label.add_css_class("dim-label");
    connection_label.add_css_class("status-bar-text");
    
    let connection_box = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    connection_box.append(&connection_icon);
    connection_box.append(&connection_label);
    status_box.append(&connection_box);
    
    status_box.upcast()
}
