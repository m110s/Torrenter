// Utility helper funkcije za torrent properties dialog

pub use super::countries::get_country_flag;

pub fn format_time_ago(timestamp: i64) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;
        
    let diff = now - timestamp;
    
    if diff < 60 {
        format!("{} sec ago", diff)
    } else if diff < 3600 {
        format!("{} min ago", diff / 60)
    } else if diff < 86400 {
        format!("{} hours ago", diff / 3600)
    } else if diff < 604800 { // 7 days
        format!("{} days ago", diff / 86400)
    } else if diff < 2592000 { // 30 days
        format!("{} weeks ago", diff / 604800)
    } else {
        format!("{} months ago", diff / 2592000)
    }
}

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
pub fn format_eta(eta_seconds: i64) -> String {
    if eta_seconds < 0 {
        "Unknown".to_string()
    } else if eta_seconds == 0 {
        "Complete".to_string()
    } else if eta_seconds < 60 {
        format!("{}s", eta_seconds)
    } else if eta_seconds < 3600 {
        format!("{}m", eta_seconds / 60)
    } else if eta_seconds < 86400 {
        format!("{}h {}m", eta_seconds / 3600, (eta_seconds % 3600) / 60)
    } else {
        format!("{}d {}h", eta_seconds / 86400, (eta_seconds % 86400) / 3600)
    }
}

pub fn extract_tracker_domain(url: &str) -> String {
    if let Some(start) = url.find("://") {
        let after_protocol = &url[start + 3..];
        if let Some(end) = after_protocol.find('/') {
            after_protocol[..end].to_string()
        } else if let Some(end) = after_protocol.find(':') {
            after_protocol[..end].to_string()
        } else {
            after_protocol.to_string()
        }
    } else {
        url.to_string()
    }
}

pub fn extract_filename(path: &str) -> String {
    if let Some(last_slash) = path.rfind('/') {
        path[last_slash + 1..].to_string()
    } else {
        path.to_string()
    }
}

pub fn get_file_extension(filename: &str) -> &str {
    if let Some(dot_pos) = filename.rfind('.') {
        &filename[dot_pos + 1..]
    } else {
        ""
    }
}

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
