//! Keyboard Shortcuts (Linux: sidebar.rs `show_shortcuts_window`, AdwShortcutsDialog).
//! Isti odeljci i nazivi kao na Linux-u, ali samo prečice koje Windows verzija
//! zaista ima. Naslov odeljka + kartica sa redovima, tasteri kao `Kbd`.

use crate::fluent::s;
use crate::settings_ui::{Card, Section};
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
            ("Settings", Keys::Strokes(&["ctrl-,"])),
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
    ("Settings", &[("Next / Previous Page", Keys::Strokes(&["ctrl-pagedown", "ctrl-pageup"])), ("Close", Keys::Strokes(&["escape"]))]),
];

fn keys(keys: &Keys) -> Div {
    let row = div().flex_none().flex().items_center().gap(s(6.));
    match keys {
        Keys::Label(text) => row.child(Kbd::label(*text)),
        Keys::Strokes(strokes) => row.children(strokes.iter().filter_map(|k| Keystroke::parse(k).ok()).map(Kbd::new)),
    }
}

/// Settings › Keyboard shortcuts
pub fn sections() -> Vec<Section> {
    let cards = |items: &[(&'static str, Keys)]| items.iter().map(|(label, k)| Card::plain(*label).control(keys(k))).collect();
    SECTIONS.iter().map(|(title, items)| Section::compact(*title, cards(items))).collect()
}
