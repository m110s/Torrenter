// Main files module - reorganized for better maintainability

pub mod wanted_stats;
pub mod file_operations; 
pub mod bulk_controls;
pub mod file_list;
pub mod page_layout;

// Re-export main interface functions to maintain compatibility
pub use page_layout::create_files_page_with_refs;
pub use file_operations::{should_force_refresh, trigger_sort_refresh, should_sort_force_refresh};
