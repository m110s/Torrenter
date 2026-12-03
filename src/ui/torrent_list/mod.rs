// Import sub-modules
mod context_menu;
pub mod refresh; // CHANGED: made public
mod row_creation;
mod row_text;
mod sections;
pub mod types;
mod updates;
mod wanted_files;
mod widget_cache;

// Re-export main functions
pub use updates::start_torrent_updates;
pub use updates::trigger_immediate_refresh;
pub use updates::trigger_sidebar_refresh;
pub use updates::apply_view_change;
pub use updates::{
    mark_daemon_result, mark_daemon_starting, register_connection_banner, register_list_placeholder,
};
pub use types::set_filter_state;
pub use types::TorrentWidgetCache;

