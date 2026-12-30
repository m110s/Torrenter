// Import sub-modules
mod context_menu;
pub mod refresh; // CHANGED: made public
mod list_view;
mod sections;
mod row;
mod row_text;
pub mod types;
mod updates;
mod wanted_files;

// Re-export main functions
pub use updates::start_torrent_updates;
pub use updates::trigger_immediate_refresh;
pub use updates::trigger_sidebar_refresh;
pub use updates::apply_view_change;
pub use updates::{
    mark_daemon_result, mark_daemon_starting, register_connection_banner, register_list_placeholder,
};
pub use types::{cached_torrents, set_filter_state};
pub use list_view::{create_torrent_list, move_selection, open_selected_menu, select_torrent};
pub use row::{download_later, toggle_start_stop};

