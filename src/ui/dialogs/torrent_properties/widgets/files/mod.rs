// Main files module - reorganized for better maintainability

pub mod wanted_stats;
pub mod file_tree;
pub mod page_layout;

// Re-export main interface functions to maintain compatibility
pub use page_layout::create_files_page_with_refs;
