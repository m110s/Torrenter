//! Properties › Health: the value of each row and the dot before it.

use crate::details::PeerAnalysis;
use crate::port::PortStatus;
use crate::transmission::{SessionSettings, TorrentInfo};

/// Small status dot before a text: green, orange, red, grey
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dot {
    Good,
    Warning,
    Bad,
    /// Not known yet
    Unknown,
}

/// `None` = not known yet
impl From<Option<bool>> for Dot {
    fn from(good: Option<bool>) -> Self {
        match good {
            Some(true) => Dot::Good,
            Some(false) => Dot::Bad,
            None => Dot::Unknown,
        }
    }
}

/// Text of a row and its dot; plain facts (numbers, "Private torrent") have none
pub type Value = (String, Option<Dot>);

/// Transmission sends 0 for metadataPercentComplete of finished torrents
pub fn metadata(t: &TorrentInfo) -> Value {
    if t.percent_done >= 1.0 || t.metadata_percent_complete >= 1.0 {
        ("Complete".to_string(), Some(Dot::Good))
    } else if t.metadata_percent_complete > 0.0 {
        (format!("{:.0}%", t.metadata_percent_complete * 100.0), Some(Dot::Unknown))
    } else {
        ("Fetching…".to_string(), Some(Dot::Unknown))
    }
}

pub fn private(t: &TorrentInfo) -> Value {
    (if t.is_private { "Yes" } else { "No" }.to_string(), None)
}

pub fn stalled(t: &TorrentInfo) -> Value {
    if t.is_stalled { ("Yes".to_string(), Some(Dot::Warning)) } else { ("No".to_string(), Some(Dot::Good)) }
}

pub fn error(t: &TorrentInfo) -> Value {
    if t.error_string.is_empty() {
        ("None".to_string(), Some(Dot::Good))
    } else {
        (t.error_string.clone(), Some(Dot::Bad))
    }
}

/// Orange when every connected peer chokes us
pub fn choking(a: &PeerAnalysis) -> Value {
    (a.choking.to_string(), (a.total > 0 && a.choking == a.total).then_some(Dot::Warning))
}

/// Rows of Session Config: DHT, PEX, Port, Encryption
pub fn session(s: &SessionSettings, port: &PortStatus) -> [Value; 4] {
    let on_off = |on: bool| (if on { "Enabled" } else { "Disabled" }.to_string(), Some(Dot::from(Some(on))));
    let encryption = match s.encryption.as_str() {
        "required" => "Required",
        "preferred" => "Preferred",
        "tolerated" => "Tolerated",
        other => other,
    };
    [
        on_off(s.dht_enabled),
        on_off(s.pex_enabled),
        (format!("{} {}", port.port, port.state()), Some(port.open.into())),
        (encryption.to_string(), None),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choking_warns_only_when_everybody_does() {
        let a = PeerAnalysis { total: 3, choking: 2, ..Default::default() };
        assert_eq!(choking(&a), ("2".to_string(), None));
        assert_eq!(choking(&PeerAnalysis { choking: 3, ..a }), ("3".to_string(), Some(Dot::Warning)));
        assert_eq!(choking(&PeerAnalysis::default()), ("0".to_string(), None));
    }
}
