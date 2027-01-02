//! Keyboard Shortcuts (Linux: sidebar.rs `show_shortcuts_window`, AdwShortcutsDialog).
//! Isti odeljci i nazivi kao na Linux-u, ali samo prečice koje Windows verzija
//! zaista ima. Naslov odeljka + kartica sa redovima, tasteri kao `Kbd`.

use crate::settings_ui::{KeySection, Keys, SETTINGS_KEYS, Section, shortcut_sections};

const SECTIONS: &[KeySection] = &[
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
        "Torrent Sites",
        &[
            ("Open or Close the Site", Keys::Strokes(&["ctrl-b"])),
            ("New Tab", Keys::Strokes(&["ctrl-t"])),
            ("Close Tab", Keys::Strokes(&["ctrl-w"])),
            ("Next Tab", Keys::Strokes(&["ctrl-tab"])),
            ("Open a Link in a New Tab", Keys::Label("Ctrl + click")),
        ],
    ),
    (
        "Properties",
        &[
            ("Next Tab", Keys::Strokes(&["ctrl-pagedown"])),
            ("Previous Tab", Keys::Strokes(&["ctrl-pageup"])),
        ],
    ),
    SETTINGS_KEYS,
];

/// Settings › Keyboard shortcuts
pub fn sections() -> Vec<Section> {
    shortcut_sections(SECTIONS)
}
