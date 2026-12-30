// Utility helper funkcije za torrent properties dialog

pub use torrenter_core::countries::get_country_flag;
pub use torrenter_core::format_time_ago;

// NOVA FUNKCIJA: Formatiranje duration-a u čitljiv format
pub fn format_duration(seconds: i64) -> String {
    if seconds < 60 {
        format!("{}s", seconds)
    } else if seconds < 3600 {
        format!("{}m", seconds / 60)
    } else if seconds < 86400 {
        format!("{}h {}m", seconds / 3600, (seconds % 3600) / 60)
    } else {
        format!("{}d {}h", seconds / 86400, (seconds % 86400) / 3600)
    }
}

// NOVA FUNKCIJA: Formatiranje ETA-a
/// „2h 5m • 18:42“: koliko još i kad je gotovo
pub use torrenter_core::why::eta_text as format_eta;

pub fn truncate_name(name: &str, max_len: usize) -> String {
    if name.len() <= max_len {
        name.to_string()
    } else {
        // BEZBEDNA UTF-8 truncation
        let mut truncate_at = max_len.saturating_sub(3);
        
        // Osiguraj da ne sekemo u sredini UTF-8 karaktera
        while truncate_at > 0 && !name.is_char_boundary(truncate_at) {
            truncate_at -= 1;
        }
        
        format!("{}...", &name[..truncate_at])
    }
}
