//! Speed limits as the speed menu shows them: a slider with notches, text such as "3 MB/s"
//! or "No limit", and a typed value. Values are KB/s like in the settings and in the daemon
//! (Transmission counts 1 KB = 1000 B); `None` = no limit.

use crate::config::AppConfig;
use crate::transmission::AltSpeed;

/// Highest value the menu accepts (KB/s)
pub const MAX: u32 = 999_999;

/// Slider positions closer than this to a notch snap to it
const SNAP: f64 = 0.08;

/// Notches of a slider, evenly spaced, with logarithmic steps between them
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scale {
    pub notches: &'static [u32],
    /// One more notch at the end: "No limit"
    pub unlimited: bool,
}

pub const DOWNLOAD: Scale = Scale { notches: &[500, 1000, 2000, 5000, 10_000, 20_000], unlimited: true };
pub const UPLOAD: Scale = Scale { notches: &[100, 250, 500, 1000, 2000, 5000], unlimited: true };
/// The turtle has no "no limit": 0 in the daemon would stop the traffic
pub const TURTLE: Scale = Scale { notches: &[25, 50, 100, 250, 500, 1000, 2000], unlimited: false };

impl Scale {
    /// Position of the last notch (the first one is 0)
    pub fn end(&self) -> f64 {
        (self.notches.len() - 1 + self.unlimited as usize) as f64
    }

    /// Labels under the notches, first to last
    pub fn labels(&self) -> Vec<String> {
        self.notches
            .iter()
            .map(|n| short(*n))
            .chain(self.unlimited.then(|| "∞".to_string()))
            .collect()
    }

    pub fn position(&self, limit: Option<u32>) -> f64 {
        let last = self.notches.len() - 1;
        let Some(limit) = limit else { return self.end() };
        if limit <= self.notches[0] {
            return 0.;
        }
        for i in 0..last {
            let (low, high) = (self.notches[i] as f64, self.notches[i + 1] as f64);
            if limit as f64 <= high {
                return i as f64 + (limit as f64 / low).ln() / (high / low).ln();
            }
        }
        last as f64
    }

    pub fn limit_at(&self, position: f64) -> Option<u32> {
        let last = self.notches.len() - 1;
        let position = position.clamp(0., self.end());
        let nearest = position.round();
        let position = if (position - nearest).abs() < SNAP { nearest } else { position };
        if position >= last as f64 {
            return if self.unlimited && position > last as f64 + 0.5 { None } else { Some(self.notches[last]) };
        }
        let i = position.floor() as usize;
        let (low, high) = (self.notches[i] as f64, self.notches[i + 1] as f64);
        Some(two_digits(low * (high / low).powf(position - i as f64)))
    }
}

/// 3127 → 3100: more digits would only flicker while dragging
fn two_digits(value: f64) -> u32 {
    let step = 10f64.powf(value.log10().floor() - 1.).max(1.);
    ((value / step).round() * step) as u32
}

/// "3 MB/s", "2.5 MB/s", "500 KB/s"
pub fn text(limit: u32) -> String {
    if limit >= 1000 {
        let mb = format!("{:.2}", limit as f64 / 1000.);
        format!("{} MB/s", mb.trim_end_matches('0').trim_end_matches('.'))
    } else {
        format!("{limit} KB/s")
    }
}

pub fn text_or_none(limit: Option<u32>) -> String {
    limit.map_or_else(|| "No limit".to_string(), text)
}

/// Text under a notch: "500 K", "2 M"
fn short(limit: u32) -> String {
    if limit >= 1000 { format!("{} M", limit / 1000) } else { format!("{limit} K") }
}

/// A typed value: "3 MB", "3,5", "500 kb/s", "no limit". A number without a unit has the unit of
/// the value shown before (MB/s when that was "No limit"). `None` = not a value.
pub fn parse(typed: &str, before: Option<u32>) -> Option<Option<u32>> {
    let typed = typed.trim().to_lowercase().replace(',', ".");
    if typed.is_empty() || typed == "∞" || typed.starts_with("no") || typed.starts_with("unl") {
        return Some(None);
    }
    let digits = typed.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(typed.len());
    let number: f64 = typed[..digits].parse().ok()?;
    let factor = match typed[digits..].trim().chars().next() {
        Some('k') => 1.,
        Some('m') => 1000.,
        Some('g') => 1_000_000.,
        Some(_) => return None,
        None if before.is_some_and(|b| b < 1000) => 1.,
        None => 1000.,
    };
    let limit = (number * factor).round();
    if limit <= 0. {
        return Some(None);
    }
    Some(Some((limit.min(MAX as f64)) as u32))
}

/// Limits for all torrents that apply now (download, upload): the turtle's or the ones from
/// the settings
pub fn in_force(config: &AppConfig, turtle: Option<AltSpeed>) -> (Option<u32>, Option<u32>) {
    match turtle.filter(|t| t.enabled) {
        Some(turtle) => (Some(turtle.down), Some(turtle.up)),
        None => crate::details::global_limits(config),
    }
}

/// Writes a limit into the settings; without a limit the old value stays for the next time
pub fn store(config: &mut AppConfig, down: Option<u32>, up: Option<u32>) {
    config.download_speed_enabled = down.is_some();
    config.upload_speed_enabled = up.is_some();
    if let Some(down) = down {
        config.max_download_speed = down;
    }
    if let Some(up) = up {
        config.max_upload_speed = up;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notches_and_back() {
        for scale in [DOWNLOAD, UPLOAD, TURTLE] {
            for (i, notch) in scale.notches.iter().enumerate() {
                assert_eq!(scale.position(Some(*notch)), i as f64);
                assert_eq!(scale.limit_at(i as f64), Some(*notch));
            }
            assert_eq!(scale.labels().len() as f64, scale.end() + 1.);
        }
        assert_eq!(DOWNLOAD.limit_at(DOWNLOAD.end()), None);
        assert_eq!(DOWNLOAD.position(None), DOWNLOAD.end());
        assert_eq!(TURTLE.limit_at(TURTLE.end()), Some(2000));
        // Outside of the scale
        assert_eq!(DOWNLOAD.position(Some(10)), 0.);
        assert_eq!(DOWNLOAD.position(Some(90_000)), 5.);
    }

    #[test]
    fn between_the_notches() {
        let middle = DOWNLOAD.limit_at(0.5).unwrap();
        assert!((690..=720).contains(&middle), "{middle}");
        assert_eq!(DOWNLOAD.limit_at(2.05), Some(2000));
        let position = DOWNLOAD.position(Some(3000));
        assert_eq!(DOWNLOAD.limit_at(position), Some(3000));
    }

    #[test]
    fn texts() {
        assert_eq!(text(500), "500 KB/s");
        assert_eq!(text(3000), "3 MB/s");
        assert_eq!(text(2500), "2.5 MB/s");
        assert_eq!(text(10_000), "10 MB/s");
        assert_eq!(text_or_none(None), "No limit");
    }

    #[test]
    fn typed_values() {
        assert_eq!(parse("3", Some(5000)), Some(Some(3000)));
        assert_eq!(parse("3", None), Some(Some(3000)));
        assert_eq!(parse("300", Some(500)), Some(Some(300)));
        assert_eq!(parse("3,5 MB/s", Some(500)), Some(Some(3500)));
        assert_eq!(parse("500kb", None), Some(Some(500)));
        assert_eq!(parse("", Some(500)), Some(None));
        assert_eq!(parse("0", Some(500)), Some(None));
        assert_eq!(parse("No limit", Some(500)), Some(None));
        assert_eq!(parse("abc", None), None);
        assert_eq!(parse("3 x", None), None);
        // What the menu shows reads back as the same value
        for limit in [40, 500, 1500, 3000, 12_340] {
            assert_eq!(parse(&text(limit), None), Some(Some(limit)));
        }
    }
}
