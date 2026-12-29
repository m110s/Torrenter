//! Keyboard Shortcuts (Linux: sidebar.rs `show_shortcuts_window`, AdwShortcutsDialog).
//! Isti odeljci i nazivi kao na Linux-u, ali samo prečice koje Windows verzija
//! zaista ima. Naslov odeljka + kartica sa redovima, tasteri kao `Kbd`.

use crate::fluent::{fluent, s};
use crate::widgets::group;
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::kbd::Kbd;
use gpui_kit::*;

/// Taster(i) jedne radnje: GPUI zapis (`ctrl-shift-a`) ili oznaka (`↑ ↓`)
enum Keys {
    /// Jedna ili više prečica za istu radnju („ili“)
    Strokes(&'static [&'static str]),
    Label(&'static str),
}

const SECTIONS: &[(&str, &[(&str, Keys)])] = &[
    (
        "General",
        &[
            ("Add Torrent File", Keys::Strokes(&["ctrl-o"])),
            ("Add Magnet Link", Keys::Strokes(&["ctrl-u"])),
            ("Search", Keys::Strokes(&["ctrl-f"])),
            ("Preferences", Keys::Strokes(&["ctrl-,"])),
            ("Piece Map", Keys::Strokes(&["ctrl-m"])),
            ("Keyboard Shortcuts", Keys::Strokes(&["ctrl-?"])),
            ("Quit", Keys::Strokes(&["ctrl-q"])),
        ],
    ),
    (
        "Torrent List",
        &[
            ("Navigate Up / Down", Keys::Label("↑ ↓")),
            ("Properties", Keys::Strokes(&["enter"])),
            ("Stop / Start", Keys::Strokes(&["space"])),
            ("Download Later", Keys::Strokes(&["shift-space"])),
            ("Torrent Menu", Keys::Strokes(&["shift-f10"])),
            ("Remove Torrent", Keys::Strokes(&["delete"])),
            ("Remove Torrent and Data", Keys::Strokes(&["shift-delete"])),
        ],
    ),
    (
        "Properties",
        &[
            ("Next Tab", Keys::Strokes(&["ctrl-pagedown"])),
            ("Previous Tab", Keys::Strokes(&["ctrl-pageup"])),
        ],
    ),
];

fn keys(keys: &Keys) -> Div {
    let row = div().flex_none().flex().items_center().gap(s(6.));
    match keys {
        Keys::Label(text) => row.child(Kbd::label(*text)),
        Keys::Strokes(strokes) => row.children(strokes.iter().filter_map(|k| Keystroke::parse(k).ok()).map(Kbd::new)),
    }
}

pub fn open(window: &mut Window, cx: &mut App) {
    window.open_dialog(cx, move |dialog, window, cx| {
        let f = fluent(cx).clone();
        // Kao Preferences: visok koliko prozor dozvoljava, telo se skroluje
        let height = (f32::from(window.viewport_size().height) - 150.).max(320.);
        let sections = SECTIONS.iter().map(|(title, items)| {
            let rows = items
                .iter()
                .map(|(label, k)| {
                    div()
                        .min_h(s(40.))
                        .pl(s(12.))
                        .pr(s(8.))
                        .flex()
                        .items_center()
                        .gap(s(12.))
                        .child(div().flex_1().min_w_0().child(*label))
                        .child(keys(k))
                        .into_any_element()
                })
                .collect();
            group(&f, title, None, None, rows, true)
        });
        dialog
            .bg(f.card)
            .title("Keyboard Shortcuts")
            .w(px(560.))
            .child(
                div()
                    .id("shortcuts-scroll")
                    .max_h(px(height))
                    .overflow_y_scroll()
                    .font_family(crate::fluent::ui_font())
                    .child(div().flex().flex_col().gap(s(24.)).pt(s(8.)).pb(s(12.)).children(sections)),
            )
    });
}
