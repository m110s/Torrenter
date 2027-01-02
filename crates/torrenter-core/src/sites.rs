//! Torrent sites the user added in the settings. They open in a panel next to the list; this
//! decides what such a page may load and which links are torrents (the same in both versions).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Site {
    /// Address of the page that opens first
    pub url: String,
    /// From other sites load only pictures, styles and the like, never their programs and pages:
    /// those bring the ads. A site that needs them too must have this off.
    #[serde(default = "yes")]
    pub only_own: bool,
}

fn yes() -> bool {
    true
}

impl Site {
    /// What the user typed: `ext.to`, `www.site.org/search`, `https://site.org`
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        if text.is_empty() || text.contains(char::is_whitespace) {
            return None;
        }
        let with_scheme = if text.contains("://") { text.to_string() } else { format!("https://{text}") };
        let url = reqwest::Url::parse(&with_scheme).ok()?;
        let host = url.host_str()?;
        let real = host.contains('.') || host.contains(':') || host == "localhost";
        (matches!(url.scheme(), "http" | "https") && real && !host.ends_with('.'))
            .then(|| Site { url: url.to_string(), only_own: true })
    }

    /// `ext.to`
    pub fn name(&self) -> String {
        let host = host(&self.url).unwrap_or_else(|| self.url.clone());
        host.strip_prefix("www.").map(str::to_string).unwrap_or(host)
    }
}

/// A tab of the panel: a pinned one, or one that was open
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tab {
    /// `Site::url` of the site it belongs to
    pub site: String,
    pub url: String,
    pub title: String,
}

/// An open tab of the panel, to open it again
#[derive(Debug, Clone, PartialEq)]
pub struct Open {
    pub tab: Tab,
    /// Pinned: the page it was pinned on
    pub pin: Option<Tab>,
    pub shown: bool,
}

/// Tabs to open with the panel: as they were `left`, or else the pinned ones, or else the last
/// site. Exactly one of them is shown; empty = there are no sites.
pub fn to_open(config: &crate::config::AppConfig, left: Vec<Open>) -> Vec<Open> {
    let known = |open: &Open| config.sites.iter().any(|site| site.url == open.tab.site);
    let mut open: Vec<Open> = left.into_iter().filter(known).collect();
    if open.is_empty() {
        let pinned = |pin: &Tab| Open { tab: pin.clone(), pin: Some(pin.clone()), shown: false };
        open = config.pinned_tabs.iter().map(pinned).filter(known).collect();
    }
    if open.is_empty() {
        let site = config.sites.iter().find(|s| s.url == config.last_site).or(config.sites.first());
        let first = |url: &str| Tab { site: url.to_string(), url: url.to_string(), title: String::new() };
        open = site.map(|site| Open { tab: first(&site.url), pin: None, shown: true }).into_iter().collect();
    }
    if let (false, Some(first)) = (open.iter().any(|open| open.shown), open.first_mut()) {
        first.shown = true;
    }
    open
}

/// Cookies and logins of the sites; deleted with the last site
pub fn data_dir() -> std::path::PathBuf {
    // Windows: not in the roaming profile
    let base = if cfg!(windows) { dirs::data_local_dir() } else { dirs::data_dir() };
    base.unwrap_or_else(std::env::temp_dir).join("torrenter").join("sites")
}

pub fn cache_dir() -> std::path::PathBuf {
    let base = dirs::cache_dir().unwrap_or_else(std::env::temp_dir).join("torrenter");
    base.join(if cfg!(windows) { "sites-cache" } else { "sites" })
}

fn host(url: &str) -> Option<String> {
    reqwest::Url::parse(url).ok()?.host_str().map(str::to_ascii_lowercase)
}

/// The part of the host that belongs to one owner: `www.site.co.uk` → `site.co.uk`
fn own_domain(host: &str) -> String {
    if host.parse::<std::net::IpAddr>().is_ok() || host.starts_with('[') {
        return host.to_string();
    }
    let parts: Vec<&str> = host.split('.').collect();
    let second = parts.len().checked_sub(2).map_or("", |i| parts[i]);
    let country = parts.last().is_some_and(|last| last.len() == 2);
    let shared = country && matches!(second, "co" | "com" | "org" | "net" | "gov" | "ac" | "edu");
    let keep = if shared { 3 } else { 2 };
    parts[parts.len().saturating_sub(keep)..].join(".")
}

/// Do both addresses belong to the same site?
pub fn same_site(a: &str, b: &str) -> bool {
    match (host(a), host(b)) {
        (Some(a), Some(b)) => own_domain(&a) == own_domain(&b),
        _ => false,
    }
}

/// What to do when a page wants to open an address
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Visit {
    Open,
    /// A magnet link: add it
    Magnet,
    /// An ad, or an address only another program understands
    Block,
}

/// `page` = the site's own address; None while its first page is still loading (a site that
/// moved redirects to its new domain)
pub fn visit(url: &str, page: Option<&str>, only_own: bool) -> Visit {
    if crate::magnet::is_magnet_link(url) {
        return Visit::Magnet;
    }
    let Ok(parsed) = reqwest::Url::parse(url) else { return Visit::Block };
    match parsed.scheme() {
        "http" | "https" => {}
        // Parts a page makes itself, e.g. the frame of a human check
        "about" | "blob" | "data" => return Visit::Open,
        _ => return Visit::Block,
    }
    // Torrent files are often kept on another address; `answer` looks at what really arrives
    let torrent = parsed.path().to_ascii_lowercase().ends_with(".torrent");
    if torrent || !foreign(url, page, only_own) { Visit::Open } else { Visit::Block }
}

fn foreign(url: &str, page: Option<&str>, only_own: bool) -> bool {
    only_own && page.is_some_and(|page| !same_site(url, page) && !same_site(url, HUMAN_CHECK)) && !is_trailer(url)
}

/// A YouTube player inside the page (only the player, not the rest of YouTube)
fn is_trailer(url: &str) -> bool {
    let youtube = ["https://youtube.com/", "https://youtube-nocookie.com/"].iter().any(|site| same_site(url, site));
    youtube && reqwest::Url::parse(url).is_ok_and(|url| url.scheme() == "https" && url.path().starts_with("/embed/"))
}

/// "Verify you are human", answered by the user: must load, or the site never opens
const HUMAN_CHECK: &str = "https://challenges.cloudflare.com/";

/// What the server sent for an address
pub struct Answer<'a> {
    pub url: &'a str,
    pub mime: &'a str,
    pub file_name: &'a str,
    /// The page can show it (otherwise a browser would download it)
    pub can_show: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Received {
    Show,
    /// A torrent file: download it and add it
    Torrent,
    Block,
    /// Some other download: not the job of Torrenter
    OtherFile,
}

pub fn receive(answer: &Answer, page: Option<&str>, only_own: bool) -> Received {
    let is_page = matches!(answer.mime, "text/html" | "application/xhtml+xml");
    if !is_page && is_torrent_file(answer.mime, answer.file_name) {
        Received::Torrent
    } else if foreign(answer.url, page, only_own) && !answer.url.starts_with("about:") && !answer.url.starts_with("blob:") && !answer.url.starts_with("data:") {
        Received::Block
    } else if answer.can_show {
        Received::Show
    } else {
        Received::OtherFile
    }
}

pub fn is_torrent_file(mime: &str, file_name: &str) -> bool {
    mime.eq_ignore_ascii_case("application/x-bittorrent") || file_name.to_ascii_lowercase().ends_with(".torrent")
}

/// Is this really a torrent file (and not, say, a page with an error)?
pub fn is_torrent_data(data: &[u8]) -> bool {
    data.first() == Some(&b'd') && data.windows(6).any(|part| part == b"4:info")
}

/// Programs of other sites the shield lets through, as (host with everything under it, path):
/// the human check, well-known libraries (they also load pictures as the page is scrolled), and
/// the YouTube player of trailers
const LET_THROUGH: &[(&str, &str)] = &[
    ("cloudflare.com", "/"),
    ("ajax.googleapis.com", "/"),
    ("code.jquery.com", "/"),
    ("cdn.jsdelivr.net", "/npm/"),
    ("youtube.com", "/"),
    ("youtube-nocookie.com", "/"),
    ("googlevideo.com", "/"),
];

/// The shield: may a page of `page` load this part? From other sites come pictures (posters are
/// often kept elsewhere), styles and fonts (`looks`; without them the page looks wrong), and
/// [`LET_THROUGH`]. Ads are programs and frames of other sites, and those stay out.
pub fn may_load(url: &str, page: &str, looks: bool) -> bool {
    let Ok(parsed) = reqwest::Url::parse(url) else { return true };
    if !matches!(parsed.scheme(), "http" | "https" | "ws" | "wss") || looks || same_site(url, page) {
        return true;
    }
    let host = parsed.host_str().unwrap_or_default().to_ascii_lowercase();
    parsed.scheme() == "https"
        && LET_THROUGH.iter().any(|(site, path)| {
            (host == *site || host.ends_with(&format!(".{site}"))) && parsed.path().starts_with(path)
        })
}

/// The same as [`may_load`] in the WebKit content blocker format. Pictures come without cookies,
/// so they do not follow the user.
///
/// WebKit refuses the whole list when one address uses a pattern it does not know, e.g. `a|b`.
pub fn block_rules() -> String {
    let mut rules = vec![
        serde_json::json!({
            "trigger": { "url-filter": "^https?://", "load-type": ["third-party"] },
            "action": { "type": "block" }
        }),
        serde_json::json!({
            "trigger": { "url-filter": "^https?://", "resource-type": ["image", "style-sheet", "font"] },
            "action": { "type": "ignore-previous-rules" }
        }),
        serde_json::json!({
            "trigger": { "url-filter": "^https?://", "load-type": ["third-party"], "resource-type": ["image", "style-sheet", "font"] },
            "action": { "type": "block-cookies" }
        }),
    ];
    rules.extend(LET_THROUGH.iter().map(|(site, path)| {
        let address = format!("^https://([^/]+\\.)?{}{path}", site.replace('.', "\\."));
        serde_json::json!({ "trigger": { "url-filter": address }, "action": { "type": "ignore-previous-rules" } })
    }));
    serde_json::Value::from(rules).to_string()
}

/// Tooltip of the shield in the panel
pub fn shield_tip(only_own: bool) -> &'static str {
    if only_own {
        "Ads from other sites are blocked.\nClick if the page looks broken"
    } else {
        "Everything on the page is loaded, ads too.\nClick to block them"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_addresses() {
        let site = Site::parse(" ext.to ").unwrap();
        assert_eq!((site.url.as_str(), site.name().as_str(), site.only_own), ("https://ext.to/", "ext.to", true));
        assert_eq!(Site::parse("http://www.Site.org/search?q=1").unwrap().name(), "site.org");
        for bad in ["", "ubuntu", "ubuntu iso", "ftp://site.org", "javascript:alert(1)", "https://"] {
            assert_eq!(Site::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn webkit_understands_the_rules() {
        let rules: serde_json::Value = serde_json::from_str(&block_rules()).unwrap();
        for rule in rules.as_array().unwrap() {
            let address = rule["trigger"]["url-filter"].as_str().unwrap();
            assert!(!address.contains(['|', '{', '$']) && !address.contains("\\d"), "{address}");
        }
    }

    #[test]
    fn parts_of_a_page() {
        let page = "https://ext.to/";
        for (url, looks, ok) in [
            ("https://cdn.ext.to/app.js", false, true),
            ("https://image.tmdb.org/p.jpg", true, true),
            ("https://ads.example/ad.js", false, false),
            ("wss://ads.example/live", false, false),
            ("https://code.jquery.com/jquery.js", false, true),
            ("https://cdn.jsdelivr.net/gh/ads/ad.js", false, false),
            ("https://challenges.cloudflare.com/turnstile/v0/api.js", false, true),
            ("https://notcloudflare.com/ad.js", false, false),
            ("http://code.jquery.com/jquery.js", false, false),
            ("data:text/javascript,1", false, true),
        ] {
            assert_eq!(may_load(url, page, looks), ok, "{url}");
        }
    }

    #[test]
    fn tabs_that_open() {
        let mut config = crate::config::AppConfig::default();
        assert_eq!(to_open(&config, Vec::new()), []);
        config.sites = ["a.org", "b.org"].iter().filter_map(|url| Site::parse(url)).collect();
        config.last_site = "https://b.org/".into();
        let open = to_open(&config, Vec::new());
        assert!(open.len() == 1 && open[0].shown && open[0].tab.url == "https://b.org/" && open[0].pin.is_none());

        let pin = |site: &str| Tab { site: site.into(), url: format!("{site}new"), title: "New".into() };
        config.pinned_tabs = vec![pin("https://a.org/"), pin("https://removed.org/"), pin("https://b.org/")];
        let open = to_open(&config, Vec::new());
        assert_eq!(open.iter().map(|o| (o.tab.url.as_str(), o.shown)).collect::<Vec<_>>(), [("https://a.org/new", true), ("https://b.org/new", false)]);

        let left = Open { tab: pin("https://b.org/"), pin: None, shown: true };
        assert_eq!(to_open(&config, vec![left.clone()]), [left]);
    }

    #[test]
    fn owner_of_an_address() {
        assert!(same_site("https://cdn.site.org/a", "https://www.site.org/"));
        assert!(same_site("https://a.site.co.uk/", "https://site.co.uk/"));
        assert!(!same_site("https://ads.co.uk/", "https://site.co.uk/"));
        assert!(!same_site("https://notsite.org/", "https://site.org/"));
        assert!(!same_site("http://10.0.0.1/", "http://10.1.0.1/"));
    }

    #[test]
    fn what_a_page_may_open() {
        let page = Some("https://ext.to/");
        let at = |url, page, only_own| visit(url, page, only_own);
        assert_eq!(at("magnet:?xt=urn:btih:abc", page, true), Visit::Magnet);
        assert_eq!(at("https://ext.to/browse/?q=ubuntu", page, true), Visit::Open);
        assert_eq!(at("https://challenges.cloudflare.com/x", page, true), Visit::Open);
        assert_eq!(at("about:blank", page, true), Visit::Open);
        assert_eq!(at("https://ads.example/win", page, true), Visit::Block);
        assert_eq!(at("https://ads.example/win", page, false), Visit::Open);
        assert_eq!(at("https://www.youtube.com/embed/abc?rel=0", page, true), Visit::Open);
        assert_eq!(at("https://www.youtube.com/watch?v=abc", page, true), Visit::Block);
        assert_eq!(at("https://ads.example/embed/abc", page, true), Visit::Block);
        assert_eq!(at("https://ext2.to/", None, true), Visit::Open);
        assert_eq!(at("https://cache.example/A.TORRENT?k=1", page, true), Visit::Open);
        assert_eq!(at("steam://run/1", page, false), Visit::Block);
        assert_eq!(at("file:///etc/passwd", page, false), Visit::Block);
    }

    #[test]
    fn what_the_server_sent() {
        let got = |url, mime, file_name, can_show| {
            receive(&Answer { url, mime, file_name, can_show }, Some("https://ext.to/"), true)
        };
        assert_eq!(got("https://ext.to/get/1", "application/x-bittorrent", "1", false), Received::Torrent);
        assert_eq!(got("https://cache.example/a.torrent", "application/octet-stream", "a.torrent", false), Received::Torrent);
        // A page that only looks like a torrent file
        assert_eq!(got("https://ads.example/a.torrent", "text/html", "a.torrent", true), Received::Block);
        assert_eq!(got("https://ext.to/a.torrent", "text/html", "a.torrent", true), Received::Show);
        assert_eq!(got("https://ext.to/setup.exe", "application/x-msdownload", "setup.exe", false), Received::OtherFile);
        assert_eq!(got("about:blank", "text/html", "", true), Received::Show);
        assert!(is_torrent_data(b"d8:announce3:abc4:infod4:name1:aee"));
        assert!(!is_torrent_data(b"<html>4:info"));
    }
}
