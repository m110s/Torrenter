//! Speed limits as the speed menu shows them: a slider with notches, text such as "3 MB/s"
//! or "No limit", and a typed value. Values are KB/s like in the settings and in the daemon
//! (Transmission counts 1 KB = 1000 B); `None` = no limit.

use crate::config::AppConfig;
use crate::transmission::AltSpeed;

/// Highest value the menu accepts (KB/s)
pub const MAX: u32 = 999_999;

/// Slider positions closer than this to a notch snap to it
const SNAP: f64 = 0.08;

/// Notches of a slider, "No limit" included
const NOTCHES: usize = 7;
/// The notch that holds the current limit: two thirds of the slider
const CURRENT: usize = 4;
/// Below this there are not enough round values for the notches under the limit
const LOWEST_CENTER: u32 = 20;
/// Neighbours of the current limit are at least this many times lower or higher
const APART: f64 = 1.4;
/// With "No limit" only one notch is left above the current limit, so it goes further
const FAR_APART: f64 = 3.;

/// Notches of a slider, evenly spaced, with logarithmic steps between them
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scale {
    /// The rest of the array is empty (0)
    notches: [u32; NOTCHES],
    /// One more notch at the end: "No limit"
    pub unlimited: bool,
}

pub const DOWNLOAD: Scale = Scale { notches: [500, 1000, 2000, 5000, 10_000, 20_000, 0], unlimited: true };
pub const UPLOAD: Scale = Scale { notches: [100, 250, 500, 1000, 2000, 5000, 0], unlimited: true };
/// The turtle has no "no limit": 0 in the daemon would stop the traffic
pub const TURTLE: Scale = Scale { notches: [25, 50, 100, 250, 500, 1000, 2000], unlimited: false };

/// 1, 2, 5, 10, 20, 50, …
fn round_values() -> impl DoubleEndedIterator<Item = u32> {
    (0..7).flat_map(|power| [1, 2, 5].map(|digit| digit * 10u32.pow(power)))
}

impl Scale {
    fn notches(&self) -> &[u32] {
        let used = self.notches.iter().position(|n| *n == 0).unwrap_or(NOTCHES);
        &self.notches[..used]
    }

    /// The same kind of slider with `limit` at two thirds and round values around it.
    /// Without a limit there is nothing to centre, so it stays as it is.
    pub fn around(self, limit: Option<u32>) -> Scale {
        let Some(limit) = limit else { return self };
        let limit = limit.clamp(LOWEST_CENTER, MAX);
        let mut notches = [0; NOTCHES];
        notches[CURRENT] = limit;
        let lower = round_values().rev().filter(|v| *v as f64 * APART <= limit as f64);
        for (i, value) in (0..CURRENT).rev().zip(lower) {
            notches[i] = value;
        }
        let apart = if self.unlimited { FAR_APART } else { APART };
        let higher = round_values().filter(|v| *v as f64 >= limit as f64 * apart);
        for (i, value) in (CURRENT + 1..NOTCHES - self.unlimited as usize).zip(higher) {
            notches[i] = value;
        }
        Scale { notches, ..self }
    }

    /// The same slider when no value may be above `cap`: it ends there, with round values below.
    /// A slider that does not reach that far stays as it is.
    pub fn capped(self, cap: Option<u32>) -> Scale {
        let Some(cap) = cap.map(|c| c.max(1)).filter(|c| self.notches().iter().any(|n| n > c)) else { return self };
        let mut values: Vec<u32> = round_values().rev().filter(|v| *v as f64 * APART <= cap as f64).take(NOTCHES - 1).collect();
        if values.is_empty() {
            // Nothing below 1 KB/s, but a slider has two ends
            values.push(cap);
        }
        values.reverse();
        values.push(cap);
        let mut notches = [0; NOTCHES];
        notches[..values.len()].copy_from_slice(&values);
        Scale { notches, unlimited: false }
    }

    /// Position of the last notch (the first one is 0)
    pub fn end(&self) -> f64 {
        (self.notches().len() - 1 + self.unlimited as usize) as f64
    }

    /// Labels under the notches, first to last
    pub fn labels(&self) -> Vec<String> {
        self.notches()
            .iter()
            .map(|n| short(*n))
            .chain(self.unlimited.then(|| "∞".to_string()))
            .collect()
    }

    pub fn position(&self, limit: Option<u32>) -> f64 {
        let notches = self.notches();
        let last = notches.len() - 1;
        let Some(limit) = limit else { return self.end() };
        if limit <= notches[0] {
            return 0.;
        }
        for i in 0..last {
            let (low, high) = (notches[i] as f64, notches[i + 1] as f64);
            if limit as f64 <= high {
                return i as f64 + (limit as f64 / low).ln() / (high / low).ln();
            }
        }
        last as f64
    }

    pub fn limit_at(&self, position: f64) -> Option<u32> {
        let notches = self.notches();
        let last = notches.len() - 1;
        let position = position.clamp(0., self.end());
        let nearest = position.round();
        let position = if (position - nearest).abs() < SNAP { nearest } else { position };
        if position >= last as f64 {
            return if self.unlimited && position > last as f64 + 0.5 { None } else { Some(notches[last].min(MAX)) };
        }
        let i = position.floor() as usize;
        if position == i as f64 {
            return Some(notches[i]);
        }
        let (low, high) = (notches[i] as f64, notches[i + 1] as f64);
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
    text(limit).replace("B/s", "")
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

/// What the status bar says about the limits for all torrents
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    NoLimit,
    Limited,
    Turtle,
}

impl Mode {
    pub const ALL: [Mode; 3] = [Mode::NoLimit, Mode::Limited, Mode::Turtle];

    pub fn of(limits: (Option<u32>, Option<u32>), turtle: Option<AltSpeed>) -> Self {
        if turtle.is_some_and(|t| t.enabled) {
            Mode::Turtle
        } else if limits != (None, None) {
            Mode::Limited
        } else {
            Mode::NoLimit
        }
    }

    /// What a right-click on the button chooses: one after the other, then from the start.
    /// Without the turtle's limits (the daemon has not answered yet) she is skipped.
    pub fn next(self, turtle: Option<AltSpeed>) -> Self {
        match self {
            Mode::NoLimit => Mode::Limited,
            Mode::Limited if turtle.is_some() => Mode::Turtle,
            _ => Mode::NoLimit,
        }
    }

    pub fn text(self) -> &'static str {
        match self {
            Mode::NoLimit => "No limit",
            Mode::Limited => "Limited",
            Mode::Turtle => "Turtle",
        }
    }
}

/// Tooltip of the button in the status bar; `limits` are the ones in force
pub fn button_tip(limits: (Option<u32>, Option<u32>), turtle: Option<AltSpeed>) -> String {
    let on = turtle.is_some_and(|t| t.enabled);
    format!(
        "{}\nDownload: {}\nUpload: {}\nRight-click for {}",
        if on { "Turtle limits for all torrents" } else { "Speed limits for all torrents" },
        text_or_none(limits.0),
        text_or_none(limits.1),
        Mode::of(limits, turtle).next(turtle).text()
    )
}

/// Under the three choices of the speed menu: what the chosen one means
pub fn about(mode: Mode) -> &'static str {
    match mode {
        Mode::NoLimit => "As fast as the connection allows",
        Mode::Limited => "For all torrents together",
        Mode::Turtle => "Slower for a while, never faster than Limited",
    }
}

/// "↓ 4.2 MB/s" and "↑ 400 KB/s", or "↓ ∞" and "↑ ∞"
pub fn two_lines(limits: (Option<u32>, Option<u32>)) -> String {
    let one = |limit: Option<u32>| limit.map_or_else(|| "∞".to_string(), text);
    format!("↓ {}\n↑ {}", one(limits.0), one(limits.1))
}

/// What "Limited" stands for: the limits from the settings, also while they are off
pub fn saved(config: &AppConfig) -> (Option<u32>, Option<u32>) {
    let now = crate::details::global_limits(config);
    if now != (None, None) {
        return now;
    }
    // At least one direction, otherwise the choice would do nothing
    let (down, up) = if config.limited_before == (false, false) { (true, true) } else { config.limited_before };
    (down.then_some(config.max_download_speed.max(1)), up.then_some(config.max_upload_speed.max(1)))
}

/// The highest limits the turtle may have: what "Limited" stands for. Nobody who never used
/// "Limited" has chosen its values, so until then there is no cap; nor for a direction without
/// a limit.
pub fn turtle_cap(config: &AppConfig) -> (Option<u32>, Option<u32>) {
    let used = crate::details::global_limits(config) != (None, None) || config.limited_before != (false, false);
    if used { saved(config) } else { (None, None) }
}

/// The turtle with limits that are not above `cap`
pub fn cap_turtle(turtle: AltSpeed, cap: (Option<u32>, Option<u32>)) -> AltSpeed {
    let lower = |limit: u32, cap: Option<u32>| cap.map_or(limit, |cap| limit.min(cap.max(1)));
    AltSpeed { down: lower(turtle.down, cap.0), up: lower(turtle.up, cap.1), ..turtle }
}

/// Writes a limit into the settings; without a limit the old value stays for the next time
pub fn store(config: &mut AppConfig, down: Option<u32>, up: Option<u32>) {
    let before = (config.download_speed_enabled, config.upload_speed_enabled);
    if (down, up) == (None, None) && before != (false, false) {
        config.limited_before = before;
    }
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
            for (i, notch) in scale.notches().iter().enumerate() {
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
    fn the_limit_is_at_two_thirds() {
        for base in [DOWNLOAD, UPLOAD, TURTLE] {
            for limit in [20, 40, 137, 400, 1000, 2100, 3200, 4250, 90_000, MAX] {
                let scale = base.around(Some(limit));
                assert!(scale.notches().windows(2).all(|n| n[0] > 0 && n[0] < n[1]), "{scale:?}");
                assert_eq!(scale.position(Some(limit)) / scale.end(), 2. / 3.);
                assert_eq!(scale.limit_at(scale.position(Some(limit))), Some(limit));
            }
            assert_eq!(base.around(None), base);
        }
        assert_eq!(TURTLE.around(Some(3200)).labels(), ["200 K", "500 K", "1 M", "2 M", "3.2 M", "5 M", "10 M"]);
        assert_eq!(UPLOAD.around(Some(400)).labels(), ["20 K", "50 K", "100 K", "200 K", "400 K", "2 M", "∞"]);
        // Too low for round values under it
        assert!(TURTLE.around(Some(5)).position(Some(5)) < 4.);
    }

    #[test]
    fn the_turtle_slider_ends_at_the_limit() {
        let slider = |limit, cap| TURTLE.around(Some(limit)).capped(Some(cap));
        assert_eq!(slider(3200, 4200).labels(), ["50 K", "100 K", "200 K", "500 K", "1 M", "2 M", "4.2 M"]);
        // Far below the limit it is the usual slider
        assert_eq!(slider(100, 4200), TURTLE.around(Some(100)));
        assert_eq!(TURTLE.around(Some(3200)).capped(None), TURTLE.around(Some(3200)));
        for cap in [1, 2, 3, 10, 25, 100, 1000, 4200, MAX] {
            let scale = slider(cap, cap);
            assert!(scale.end() >= 1., "{scale:?}");
            assert_eq!(scale.limit_at(scale.end()), Some(cap));
            for step in 0..=60 {
                let limit = scale.limit_at(scale.end() * step as f64 / 60.).unwrap();
                assert!((1..=cap).contains(&limit), "{limit} of {cap}");
                assert!(scale.position(Some(limit)).is_finite());
            }
        }
    }

    #[test]
    fn the_turtle_is_never_faster_than_limited() {
        let turtle = AltSpeed { enabled: true, down: 5000, up: 50 };
        let capped = |config: &AppConfig| {
            let t = cap_turtle(turtle, turtle_cap(config));
            assert!(t.enabled);
            (t.down, t.up)
        };
        let mut config = AppConfig::default();
        // "Limited" was never used: its values are only defaults
        assert_eq!(capped(&config), (5000, 50));
        store(&mut config, Some(4000), Some(400));
        assert_eq!(capped(&config), (4000, 50));
        // The menu still shows those values next to the turtle
        store(&mut config, None, None);
        assert_eq!(capped(&config), (4000, 50));
        store(&mut config, None, Some(20));
        assert_eq!(capped(&config), (5000, 20));
    }

    #[test]
    fn right_click_goes_through_all_three() {
        let turtle = Some(AltSpeed { enabled: false, down: 50, up: 50 });
        assert_eq!(Mode::ALL.map(|m| m.next(turtle)), [Mode::Limited, Mode::Turtle, Mode::NoLimit]);
        assert_eq!(Mode::Limited.next(None), Mode::NoLimit);
        assert!(button_tip((None, None), turtle).ends_with("Right-click for Limited"));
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
    fn one_word_for_the_status_bar() {
        let turtle = |enabled| Some(AltSpeed { enabled, down: 3200, up: 400 });
        assert_eq!(Mode::of((None, None), turtle(false)), Mode::NoLimit);
        assert_eq!(Mode::of((None, Some(400)), None), Mode::Limited);
        assert_eq!(Mode::of((Some(3200), Some(400)), turtle(true)), Mode::Turtle);
        assert_eq!(two_lines((Some(4200), None)), "↓ 4.2 MB/s\n↑ ∞");
    }

    #[test]
    fn limits_come_back_after_no_limit() {
        let mut config = AppConfig::default();
        assert_eq!(saved(&config), (Some(1000), Some(100)));
        for limits in [(Some(4200), Some(400)), (None, Some(300)), (Some(2000), None)] {
            store(&mut config, limits.0, limits.1);
            store(&mut config, None, None);
            store(&mut config, None, None);
            assert_eq!(crate::details::global_limits(&config), (None, None));
            assert_eq!(saved(&config), limits);
        }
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
