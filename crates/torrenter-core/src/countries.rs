//! Country flag for the IP of a peer. The table is built into the program, so no address ever
//! leaves the computer. Data: DB-IP Lite (https://db-ip.com, CC BY 4.0), made by
//! `data/update-ip-countries.py`, which also describes the layout.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::LazyLock;

const LOCAL: &str = "🏠";
const UNKNOWN: &str = "🌍";

static DATA: &[u8] = include_bytes!("../data/ip-countries.bin");
static TABLES: LazyLock<Tables> = LazyLock::new(|| Tables::read(DATA));

struct Tables {
    /// Two letters per country
    codes: &'static [u8],
    v4: Ranges<4>,
    v6: Ranges<6>,
}

/// Sorted starts of the ranges, and which country each of them is
struct Ranges<const WIDTH: usize> {
    starts: &'static [[u8; WIDTH]],
    countries: &'static [u8],
}

impl Tables {
    fn read(data: &'static [u8]) -> Self {
        let (count, rest) = data.split_first().expect("ip-countries.bin");
        let (codes, rest) = rest.split_at(*count as usize * 2);
        let (v4, rest) = Ranges::read(rest);
        let (v6, _) = Ranges::read(rest);
        Self { codes, v4, v6 }
    }

    fn country(&self, ip: IpAddr) -> Option<&'static str> {
        let index = match ip {
            IpAddr::V4(ip) => self.v4.find(ip.octets()),
            IpAddr::V6(ip) => {
                let [a, b, c, d, e, f, ..] = ip.octets();
                self.v6.find([a, b, c, d, e, f])
            }
        }?;
        let at = index as usize * 2;
        std::str::from_utf8(&self.codes[at..at + 2]).ok().filter(|code| *code != "ZZ")
    }
}

impl<const WIDTH: usize> Ranges<WIDTH> {
    fn read(data: &'static [u8]) -> (Self, &'static [u8]) {
        let (count, rest) = data.split_first_chunk::<4>().expect("ip-countries.bin");
        let count = u32::from_be_bytes(*count) as usize;
        let (starts, rest) = rest.split_at(count * WIDTH);
        let (countries, rest) = rest.split_at(count);
        (Self { starts: starts.as_chunks().0, countries }, rest)
    }

    /// Big-endian bytes compare like the numbers they are
    fn find(&self, address: [u8; WIDTH]) -> Option<u8> {
        let after = self.starts.partition_point(|start| *start <= address);
        self.countries.get(after.checked_sub(1)?).copied()
    }
}

/// Addresses that never leave the local or the provider's network
fn is_local(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let [a, b, ..] = ip.octets();
            ip.is_private() || ip.is_loopback() || ip.is_link_local() || (a == 100 && (64..128).contains(&b))
        }
        IpAddr::V6(ip) => ip.is_loopback() || ip.is_unique_local() || ip.is_unicast_link_local(),
    }
}

/// The IPv4 address inside an IPv6 one: ::ffff:1.2.3.4, 6to4 and Teredo belong to whoever has it
fn embedded_v4(ip: Ipv6Addr) -> Option<Ipv4Addr> {
    let v4 = |high: u16, low: u16| Ipv4Addr::from((u32::from(high) << 16) | u32::from(low));
    match ip.segments() {
        [0x2002, high, low, ..] => Some(v4(high, low)),
        [0x2001, 0, .., high, low] => Some(v4(!high, !low)),
        _ => ip.to_ipv4_mapped(),
    }
}

/// Two-letter code; `None` = local or not known
fn country_code(ip: IpAddr) -> Option<&'static str> {
    if is_local(ip) { None } else { TABLES.country(ip) }
}

pub fn get_country_flag(ip: &str) -> String {
    let ip = match ip.parse::<IpAddr>() {
        Ok(IpAddr::V6(ip)) => embedded_v4(ip).map_or(IpAddr::V6(ip), IpAddr::V4),
        Ok(ip) => ip,
        Err(_) => return UNKNOWN.to_string(),
    };
    match country_code(ip) {
        // A flag is written as its two letters from the "regional indicator" block
        Some(code) => code.bytes().filter_map(|c| char::from_u32(0x1F1E6 + u32::from(c - b'A'))).collect(),
        None => if is_local(ip) { LOCAL } else { UNKNOWN }.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Networks that have been in the same country for decades
    #[test]
    fn known_networks() {
        for (ip, flag) in [
            ("8.8.8.8", "🇺🇸"),
            ("193.0.6.139", "🇳🇱"),    // RIPE NCC
            ("147.91.1.1", "🇷🇸"),     // University of Belgrade
            ("212.200.10.10", "🇷🇸"),  // Telekom Srbija
            ("161.53.72.120", "🇭🇷"),  // CARNET
            ("193.2.1.66", "🇸🇮"),     // ARNES
            ("217.0.0.1", "🇩🇪"),      // Deutsche Telekom
            ("133.11.0.1", "🇯🇵"),     // University of Tokyo
            ("2001:67c:2e8::1", "🇳🇱"),
            ("2600:1700::1", "🇺🇸"),    // AT&T
        ] {
            assert_eq!(get_country_flag(ip), flag, "{ip}");
        }
    }

    #[test]
    fn local_and_unknown() {
        for ip in ["192.168.1.5", "10.0.0.1", "172.31.0.1", "127.0.0.1", "100.64.3.2", "fe80::1", "fd00::1", "::1", "::ffff:10.0.0.1"] {
            assert_eq!(get_country_flag(ip), LOCAL, "{ip}");
        }
        for ip in ["", "example.org", "1.2.3", "0.0.0.0", "255.255.255.255", "::"] {
            assert_eq!(get_country_flag(ip), UNKNOWN, "{ip}");
        }
    }

    #[test]
    fn ipv4_inside_ipv6() {
        assert_eq!(get_country_flag("::ffff:193.0.6.139"), "🇳🇱");
        assert_eq!(get_country_flag("2002:c100:068b::1"), "🇳🇱");
        assert_eq!(get_country_flag("2001:0:1234::3eff:f974"), "🇳🇱");
    }

    #[test]
    fn table_is_whole() {
        let tables = &*TABLES;
        let countries = tables.codes.len() / 2;
        assert!(countries > 240);
        assert!(tables.v4.starts.is_sorted() && tables.v6.starts.is_sorted());
        assert!(tables.v4.countries.iter().chain(tables.v6.countries).all(|i| usize::from(*i) < countries));
        let size = 1 + tables.codes.len() + 8 + tables.v4.starts.len() * 5 + tables.v6.starts.len() * 7;
        assert_eq!(size, DATA.len());
    }
}
