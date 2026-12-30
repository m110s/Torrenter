pub fn format_size(bytes: i64) -> String {
    const UNITS: &[&str] = &["B", "KB", "MB", "GB", "TB"];
    
    if bytes == 0 {
        return "0 B".to_string();
    }
    
    let bytes = bytes as f64;
    let base = 1024.0f64;
    let exp = (bytes.ln() / base.ln()).floor() as usize;
    let exp = exp.min(UNITS.len() - 1);
    
    let value = bytes / base.powi(exp as i32);
    
    if exp == 0 {
        format!("{} {}", value as i64, UNITS[exp])
    } else {
        format!("{:.1} {}", value, UNITS[exp])
    }
}

/// For narrow places: a decimal only below 10 ("1.2 GB", "34 GB")
pub fn format_size_short(bytes: i64) -> String {
    let text = format_size(bytes);
    match text.split_once(' ').map(|(value, unit)| (value.parse::<f64>(), unit)) {
        Some((Ok(value), unit)) if value >= 9.95 => format!("{value:.0} {unit}"),
        _ => text,
    }
}

pub fn format_speed(bytes_per_second: i64) -> String {
    if bytes_per_second == 0 {
        return "0".to_string();
    }
    
    format!("{}/s", format_size(bytes_per_second))
}

#[allow(dead_code)]
pub fn format_duration(seconds: i64) -> String {
    if seconds < 60 {
        format!("{}s", seconds)
    } else if seconds < 3600 {
        let minutes = seconds / 60;
        let secs = seconds % 60;
        if secs == 0 {
            format!("{}m", minutes)
        } else {
            format!("{}m {}s", minutes, secs)
        }
    } else if seconds < 86400 {
        let hours = seconds / 3600;
        let minutes = (seconds % 3600) / 60;
        if minutes == 0 {
            format!("{}h", hours)
        } else {
            format!("{}h {}m", hours, minutes)
        }
    } else {
        let days = seconds / 86400;
        let hours = (seconds % 86400) / 3600;
        if hours == 0 {
            format!("{}d", days)
        } else {
            format!("{}d {}h", days, hours)
        }
    }
}

/// "2h ago", for narrow places
pub fn format_time_ago_short(timestamp: i64) -> String {
    let diff = crate::clock::now() - timestamp;
    match diff {
        ..60 => "Just now".to_string(),
        60..3600 => format!("{}m ago", diff / 60),
        3600..86_400 => format!("{}h ago", diff / 3600),
        86_400..2_592_000 => format!("{}d ago", diff / 86_400),
        2_592_000..31_536_000 => format!("{}mo ago", diff / 2_592_000),
        _ => format!("{}y ago", diff / 31_536_000),
    }
}

#[allow(dead_code)]
pub fn format_time_ago(timestamp: i64) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;
    
    let diff = now - timestamp;
    
    if diff < 60 {
        "Just now".to_string()
    } else if diff < 3600 {
        let minutes = diff / 60;
        if minutes == 1 {
            "1 minute ago".to_string()
        } else {
            format!("{} minutes ago", minutes)
        }
    } else if diff < 86400 {
        let hours = diff / 3600;
        if hours == 1 {
            "1 hour ago".to_string()
        } else {
            format!("{} hours ago", hours)
        }
    } else if diff < 2592000 { // 30 days
        let days = diff / 86400;
        if days == 1 {
            "1 day ago".to_string()
        } else {
            format!("{} days ago", days)
        }
    } else if diff < 31536000 { // 365 days
        let months = diff / 2592000;
        if months == 1 {
            "1 month ago".to_string()
        } else {
            format!("{} months ago", months)
        }
    } else {
        let years = diff / 31536000;
        if years == 1 {
            "1 year ago".to_string()
        } else {
            format!("{} years ago", years)
        }
    }
}
