//! Magnet links: recognition, info-hash, display name, normalization.

const BTIH: &str = "xt=urn:btih:";

/// Text is a magnet link with a BitTorrent info-hash
pub fn is_magnet_link(text: &str) -> bool {
    text.trim().starts_with("magnet:?") && text.contains(BTIH)
}

/// GTK / Windows shell may pass `magnet:///?xt=` or `magnet://?xt=`; Transmission wants `magnet:?xt=`
pub fn normalize_magnet(url: &str) -> String {
    let url = url.trim();
    if url.starts_with("magnet:") {
        if let Some(query_start) = url.find('?') {
            return format!("magnet:{}", &url[query_start..]);
        }
    }
    url.to_string()
}

/// Name from the `dn=` parameter, else "Torrent <hash prefix>"
pub fn display_name(magnet_link: &str) -> String {
    if let Some(dn_start) = magnet_link.find("dn=") {
        let dn_part = &magnet_link[dn_start + 3..];
        let name = dn_part.split('&').next().unwrap_or(dn_part);
        let name = name.replace('+', " ");
        return urlencoding::decode(&name).map(|n| n.into_owned()).unwrap_or(name);
    }
    if let Some(xt_start) = magnet_link.find(BTIH) {
        let hash = magnet_link[xt_start + BTIH.len()..].split('&').next().unwrap_or("");
        let short: String = hash.chars().take(8).collect();
        return format!("Torrent {}", short);
    }
    "Unknown Torrent".to_string()
}

/// Info-hash from a magnet link as lowercase hex (40 chars); hex and base32 forms
pub fn magnet_info_hash(magnet: &str) -> Option<String> {
    let start = magnet.to_ascii_lowercase().find(BTIH)? + BTIH.len();
    let hash: String = magnet[start..].chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
    match hash.len() {
        40 if hash.chars().all(|c| c.is_ascii_hexdigit()) => Some(hash.to_ascii_lowercase()),
        32 => base32_to_hex(&hash),
        _ => None,
    }
}

/// RFC 4648 base32 (32 chars) → hex (40 chars)
fn base32_to_hex(s: &str) -> Option<String> {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
    let mut bits: u64 = 0;
    let mut nbits = 0;
    let mut out = String::with_capacity(40);
    for c in s.to_ascii_uppercase().bytes() {
        let v = ALPHABET.iter().position(|&a| a == c)? as u64;
        bits = (bits << 5) | v;
        nbits += 5;
        if nbits >= 8 {
            nbits -= 8;
            out.push_str(&format!("{:02x}", (bits >> nbits) & 0xff));
        }
    }
    (out.len() == 40).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn info_hash_hex_and_base32() {
        let hex = "magnet:?xt=urn:btih:6465AAC05C6EB72D5D0664F3A831A12F6AD29A9F&dn=x";
        assert_eq!(magnet_info_hash(hex).as_deref(), Some("6465aac05c6eb72d5d0664f3a831a12f6ad29a9f"));
        // the same hash in base32
        let b32 = "magnet:?xt=urn:btih:MRS2VQC4N23S2XIGMTZ2QMNBF5VNFGU7&dn=x";
        assert_eq!(magnet_info_hash(b32).as_deref(), Some("6465aac05c6eb72d5d0664f3a831a12f6ad29a9f"));
        assert_eq!(magnet_info_hash("magnet:?dn=nothing"), None);
    }

    #[test]
    fn names_and_normalization() {
        assert_eq!(display_name("magnet:?xt=urn:btih:abc&dn=Big%20Buck+Bunny&tr=x"), "Big Buck Bunny");
        assert_eq!(display_name("magnet:?xt=urn:btih:0123456789abcdef"), "Torrent 01234567");
        assert_eq!(normalize_magnet("magnet:///?xt=urn:btih:abc"), "magnet:?xt=urn:btih:abc");
        assert_eq!(normalize_magnet(" magnet:?xt=urn:btih:abc "), "magnet:?xt=urn:btih:abc");
    }
}
