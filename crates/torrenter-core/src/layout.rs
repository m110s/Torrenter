//! The two sidebar layouts, switched live in the settings or with the button in the header
//! above the list, which can be hidden (`AppConfig::show_layout_button`)
//! (the same in the GTK and the Windows version).

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SidebarLayout {
    /// Session and selected torrent summary; Properties open in a dialog
    Classic,
    /// Properties of the selected torrent always in sidebar tabs, the session below them
    Tabs,
}

impl SidebarLayout {
    pub fn from_config(value: &str) -> Self {
        // "details": the first name of this layout
        if value == SidebarLayout::Tabs.key() || value == "details" {
            SidebarLayout::Tabs
        } else {
            SidebarLayout::Classic
        }
    }

    /// Value in config.json (`AppConfig::sidebar_layout`)
    pub fn key(self) -> &'static str {
        match self {
            SidebarLayout::Classic => "classic",
            SidebarLayout::Tabs => "tabs",
        }
    }

    /// Label on the button
    pub fn title(self) -> &'static str {
        match self {
            SidebarLayout::Classic => "Classic",
            SidebarLayout::Tabs => "Tabs",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            SidebarLayout::Classic => "session and torrent summary, properties in a dialog",
            SidebarLayout::Tabs => "torrent properties in sidebar tabs",
        }
    }

    pub fn other(self) -> Self {
        match self {
            SidebarLayout::Classic => SidebarLayout::Tabs,
            SidebarLayout::Tabs => SidebarLayout::Classic,
        }
    }

    /// Tooltip of the button
    pub fn tooltip(self) -> String {
        let other = self.other();
        format!("Sidebar: {}\nClick for {} — {}", self.title(), other.title(), other.description())
    }

    /// In a window this wide or narrower the sidebar and the list do not fit side by side
    pub fn collapse_width(self) -> f32 {
        match self {
            SidebarLayout::Classic => 972.,
            SidebarLayout::Tabs => 1000.,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::SidebarLayout::{self, *};

    #[test]
    fn config_values() {
        for layout in [Classic, Tabs] {
            assert_eq!(SidebarLayout::from_config(layout.key()), layout);
            assert_eq!(layout.other().other(), layout);
        }
        assert_eq!(SidebarLayout::from_config("details"), Tabs);
        assert_eq!(SidebarLayout::from_config(""), Classic);
    }
}
