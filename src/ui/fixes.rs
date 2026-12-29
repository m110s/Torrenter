//! „What to fix“ (core `fixes`): dugme sa trouglom i brojem u zaglavlju, vidljivo samo kad ima
//! šta da se popravi, i lista problema sa dugmadima koja pomažu.

use std::cell::RefCell;

use gtk::prelude::*;
use torrenter_core::fixes::{self, Action, Problem, Step};

use crate::transmission::TorrentInfo;

const WIDTH: i32 = 430;
const MAX_HEIGHT: i32 = 520;

struct FixButton {
    button: gtk::MenuButton,
    count: gtk::Label,
    list: gtk::Box,
}

thread_local! {
    /// Po jedno dugme u normalnom i u sklopljenom zaglavlju
    static BUTTONS: RefCell<Vec<FixButton>> = const { RefCell::new(Vec::new()) };
    static SHOWN: RefCell<Vec<Problem>> = const { RefCell::new(Vec::new()) };
}

pub fn fix_button() -> gtk::MenuButton {
    let count = gtk::Label::new(None);
    count.add_css_class("numeric");
    let content = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    content.append(&gtk::Image::from_icon_name("dialog-warning-symbolic"));
    content.append(&count);

    let list = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let scrolled = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .propagate_natural_height(true)
        .max_content_height(MAX_HEIGHT)
        .width_request(WIDTH)
        .child(&list)
        .build();
    let popover = gtk::Popover::builder().child(&scrolled).build();
    let button = gtk::MenuButton::builder().child(&content).popover(&popover).tooltip_text("What to fix").has_frame(false).visible(false).build();
    button.add_css_class("fix-button");
    BUTTONS.with_borrow_mut(|b| b.push(FixButton { button: button.clone(), count, list }));
    button
}

/// Posle svakog osvežavanja liste; widgeti se prave ponovo samo kad se nešto promeni
pub fn update(torrents: &[TorrentInfo]) {
    let hidden = crate::ui::window::app_config().map(|c| c.borrow().hidden_problems.clone()).unwrap_or_default();
    let problems = fixes::current(torrents, crate::ui::port_status::state().status, &hidden);
    if SHOWN.with_borrow(|shown| *shown == problems) {
        return;
    }
    let serious = problems.iter().any(|p| p.kind.is_serious());
    BUTTONS.with_borrow(|buttons| {
        for FixButton { button, count, list } in buttons {
            if problems.is_empty() {
                button.popdown();
            }
            button.set_visible(!problems.is_empty());
            count.set_label(&problems.len().to_string());
            if serious {
                button.add_css_class("serious");
            } else {
                button.remove_css_class("serious");
            }
            while let Some(child) = list.first_child() {
                list.remove(&child);
            }
            let heading = gtk::Label::builder().label("What to fix").xalign(0.0).margin_start(12).margin_top(8).margin_bottom(4).build();
            heading.add_css_class("title-4");
            list.append(&heading);
            for (i, problem) in problems.iter().enumerate() {
                if i > 0 {
                    list.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
                }
                list.append(&problem_row(problem, button));
            }
        }
    });
    SHOWN.set(problems);
}

fn wrapped(text: &str) -> gtk::Label {
    gtk::Label::builder().label(text).xalign(0.0).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).build()
}

fn problem_row(problem: &Problem, button: &gtk::MenuButton) -> gtk::Box {
    let (icon, class) = if problem.kind.is_serious() {
        ("dialog-error-symbolic", "error")
    } else {
        ("dialog-warning-symbolic", "warning")
    };
    let icon = gtk::Image::builder().icon_name(icon).valign(gtk::Align::Start).margin_top(2).build();
    icon.add_css_class(class);

    let texts = gtk::Box::new(gtk::Orientation::Vertical, 3);
    texts.set_hexpand(true);
    let title = wrapped(&problem.title);
    title.add_css_class("heading");
    texts.append(&title);
    let text = wrapped(&problem.text);
    text.add_css_class("dim-label");
    texts.append(&text);

    let actions = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    actions.set_margin_top(5);
    actions.add_css_class("fix-actions");
    for action in &problem.actions {
        actions.append(&action_button(action, button));
    }
    if let Some(since) = &problem.since {
        let since = gtk::Label::builder().label(since).hexpand(true).halign(gtk::Align::End).build();
        since.add_css_class("dim-label");
        since.add_css_class("caption");
        actions.append(&since);
    }
    texts.append(&actions);

    let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    row.set_margin_start(12);
    row.set_margin_end(12);
    row.set_margin_top(10);
    row.set_margin_bottom(10);
    row.append(&icon);
    row.append(&texts);
    row.set_tooltip_text(Some(&problem.tooltip));
    row
}

fn action_button(action: &Action, menu: &gtk::MenuButton) -> gtk::Button {
    let button = gtk::Button::builder().label(&action.label).tooltip_text(action.tooltip).build();
    let step = action.step.clone();
    let menu = menu.downgrade();
    button.connect_clicked(move |button| {
        let window = button.root().and_downcast::<libadwaita::ApplicationWindow>();
        // Ovi koraci vode na drugo mesto u prozoru
        if matches!(step, Step::ShowTorrent(_) | Step::OpenFolder(_)) {
            if let Some(menu) = menu.upgrade() {
                menu.popdown();
            }
        }
        run(&step, window);
    });
    button
}

fn run(step: &Step, window: Option<libadwaita::ApplicationWindow>) {
    match step {
        Step::Rpc(calls, done) => crate::ui::why_row::torrent_rpcs(calls.clone(), *done),
        Step::PortForwarding => {
            crate::ui::why_row::torrent_rpc(
                "session-set",
                serde_json::json!({ "port-forwarding-enabled": true }),
                Some("Port forwarding is on, checking the port…"),
            );
            crate::ui::port_status::check_soon();
        }
        Step::CheckPort => crate::ui::port_status::check(),
        Step::ShowTorrent(id) => crate::ui::torrent_list::select_torrent(*id),
        Step::OpenFolder(dir) => {
            if let Some(window) = window {
                crate::utils::open_folder(Some(window.upcast_ref()), std::path::Path::new(dir));
            }
        }
        Step::Hide(keys) => {
            if let Some(config) = crate::ui::window::app_config() {
                let mut config = config.borrow_mut();
                config.hidden_problems.extend(keys.iter().cloned());
                if let Err(e) = config.save() {
                    eprintln!("⚠️ Could not save the settings: {e}");
                }
            }
            crate::ui::torrent_list::trigger_immediate_refresh();
        }
    }
}
