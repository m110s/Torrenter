//! The file list of a magnet link straight from its peers.
//!
//! Transmission gets it too, but slowly: it knows the peers after a second and then opens
//! connections a few at a time (measured: ~5 s). Here the trackers and the DHT are asked at
//! once and the list (BEP 9) is requested from up to `MAX_CONNECTIONS` peers at the same
//! time; the first complete one wins (measured: 0.3–1.2 s, also with the DHT alone).
//!
//! Nothing is downloaded or shared, only the `info` part of the `.torrent`, and it is checked
//! against the hash in the link. Runs only beside our own computer's daemon and with its
//! network rules (`Network::of_daemon`): address to bind, DHT on / off, no proxy around.

use crate::transmission::TransmissionClient;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpSocket, UdpSocket};
use tokio::sync::mpsc::{unbounded_channel, UnboundedSender};
use tokio::task::JoinSet;
use tokio::time::{timeout, Instant};

const MAX_CONNECTIONS: usize = 120;
const MAX_PEERS: usize = 600;
const GIVE_UP: Duration = Duration::from_secs(60);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
const READ_TIMEOUT: Duration = Duration::from_secs(6);
/// Metadata of the largest torrents is a few MB
const MAX_METADATA: usize = 32 * 1024 * 1024;
const MAX_MESSAGE: usize = 2 * 1024 * 1024;
const BLOCK: usize = 16 * 1024;
const DHT_ROUTERS: &[&str] = &["dht.transmissionbt.com:6881", "router.bittorrent.com:6881", "router.utorrent.com:6881"];

type Hash = [u8; 20];

/// The daemon's network rules, which we keep too
#[derive(Debug, Clone)]
pub struct Network {
    pub bind: Ipv4Addr,
    pub peer_port: u16,
    pub dht: bool,
    /// DHT nodes the daemon knew when it last closed
    pub dht_nodes: Vec<SocketAddrV4>,
}

impl Network {
    /// None = leave the search to the daemon: it goes through a proxy, accepts only encrypted
    /// connections, or its settings cannot be read
    pub async fn of_daemon(client: &mut TransmissionClient) -> Option<Self> {
        let session = client.get_session_fields(&["config-dir", "dht-enabled", "encryption", "peer-port"]).await.ok()?;
        if session.get("encryption").and_then(|e| e.as_str()) == Some("required") {
            return None;
        }
        let dir = std::path::PathBuf::from(session.get("config-dir")?.as_str()?);
        let settings: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.join("settings.json")).ok()?).ok()?;
        let bind = bind_address(&settings)?;
        let dht = session.get("dht-enabled").and_then(|d| d.as_bool()).unwrap_or(false);
        let dht_nodes = if dht { std::fs::read(dir.join("dht.dat")).ok().map(|b| saved_nodes(&b)).unwrap_or_default() } else { Vec::new() };
        let peer_port = session.get("peer-port").and_then(|p| p.as_u64()).and_then(|p| u16::try_from(p).ok()).unwrap_or(51413);
        Some(Self { bind, peer_port, dht, dht_nodes })
    }
}

/// None = a proxy is set or the address is not usable
fn bind_address(settings: &serde_json::Value) -> Option<Ipv4Addr> {
    // Transmission 4.1 writes the names with _ or with -
    let text = |name: &str| {
        let value = settings.get(name).or_else(|| settings.get(name.replace('_', "-")));
        value.and_then(|v| v.as_str()).unwrap_or("").trim().to_string()
    };
    if !text("proxy_url").is_empty() {
        return None;
    }
    match text("bind_address_ipv4").as_str() {
        "" => Some(Ipv4Addr::UNSPECIFIED),
        addr => addr.parse().ok(),
    }
}

/// The `.torrent` of a magnet link; None = nobody sent it
pub async fn fetch(magnet: &str, network: &Network) -> Option<Vec<u8>> {
    let hash = parse_hash(&crate::magnet::magnet_info_hash(magnet)?)?;
    let trackers = params(magnet, "tr");
    let info = timeout(GIVE_UP, fetch_info(hash, &trackers, &params(magnet, "x.pe"), network)).await.ok()??;
    Some(build_torrent(&info, &trackers, &params(magnet, "ws")))
}

async fn fetch_info(hash: Hash, trackers: &[String], known: &[String], network: &Network) -> Option<Vec<u8>> {
    let mut id: Hash = *b"-TO0001-000000000000";
    id[8..].copy_from_slice(&random::<12>());

    // Dropping the sets (on return) stops everything that still runs
    let (peer_tx, mut peer_rx) = unbounded_channel::<SocketAddrV4>();
    let mut sources = JoinSet::new();
    let mut asked = HashSet::new();
    for host in trackers.iter().filter_map(|t| udp_tracker(t)) {
        if asked.insert(host.clone()) {
            sources.spawn(ask_tracker(host, hash, id, network.clone(), peer_tx.clone()));
        }
    }
    if network.dht {
        sources.spawn(ask_dht(hash, network.clone(), peer_tx.clone()));
    }
    for addr in known.iter().filter_map(|p| p.parse().ok()) {
        let _ = peer_tx.send(addr);
    }
    drop(peer_tx);

    let mut seen = HashSet::new();
    let mut waiting = Vec::new();
    let mut peers = JoinSet::new();
    let mut more = true;
    while more || !peers.is_empty() {
        tokio::select! {
            addr = peer_rx.recv(), if more => match addr {
                Some(addr) if usable(&addr) && seen.len() < MAX_PEERS => {
                    if seen.insert(addr) {
                        waiting.push(addr);
                    }
                }
                Some(_) => {}
                None => more = false,
            },
            Some(done) = peers.join_next() => {
                if let Ok(Some(info)) = done {
                    return Some(info);
                }
            }
        }
        while peers.len() < MAX_CONNECTIONS {
            let Some(addr) = waiting.pop() else { break };
            peers.spawn(ask_peer(addr, hash, id, network.bind));
        }
    }
    None
}

fn usable(addr: &SocketAddrV4) -> bool {
    let ip = addr.ip();
    addr.port() != 0 && !ip.is_unspecified() && !ip.is_loopback() && !ip.is_multicast() && !ip.is_broadcast()
}

// ── Peer: BEP 10 handshake, BEP 9 metadata ────────────────────────────────────

async fn ask_peer(addr: SocketAddrV4, hash: Hash, id: Hash, bind: Ipv4Addr) -> Option<Vec<u8>> {
    let socket = TcpSocket::new_v4().ok()?;
    if !bind.is_unspecified() {
        socket.bind(SocketAddr::from((bind, 0))).ok()?;
    }
    let mut stream = timeout(CONNECT_TIMEOUT, socket.connect(addr.into())).await.ok()?.ok()?;

    let mut hello = Vec::with_capacity(68);
    hello.extend_from_slice(b"\x13BitTorrent protocol");
    hello.extend_from_slice(&[0, 0, 0, 0, 0, 0x10, 0, 0]);
    hello.extend_from_slice(&hash);
    hello.extend_from_slice(&id);
    stream.write_all(&hello).await.ok()?;
    let mut answer = [0u8; 68];
    timeout(READ_TIMEOUT, stream.read_exact(&mut answer)).await.ok()?.ok()?;
    if answer[..20] != hello[..20] || answer[28..48] != hash || answer[25] & 0x10 == 0 {
        return None;
    }
    stream.write_all(&extended(0, b"d1:md11:ut_metadatai1eee")).await.ok()?;

    let mut blocks: Vec<Option<Vec<u8>>> = Vec::new();
    let mut size = 0;
    loop {
        let len = timeout(READ_TIMEOUT, stream.read_u32()).await.ok()?.ok()? as usize;
        if len > MAX_MESSAGE {
            return None;
        }
        let mut message = vec![0; len];
        timeout(READ_TIMEOUT, stream.read_exact(&mut message)).await.ok()?.ok()?;
        let Some((&[20, kind], body)) = message.split_first_chunk::<2>() else { continue };
        match kind {
            0 if blocks.is_empty() => {
                let (head, _) = decode(body)?;
                size = usize::try_from(head.get("metadata_size")?.int()?).ok()?;
                let their_id = u8::try_from(head.get("m")?.get("ut_metadata")?.int()?).ok()?;
                if size == 0 || size > MAX_METADATA || their_id == 0 {
                    return None;
                }
                blocks = vec![None; size.div_ceil(BLOCK)];
                let requests: Vec<u8> =
                    (0..blocks.len()).flat_map(|i| extended(their_id, format!("d8:msg_typei0e5:piecei{}ee", i).as_bytes())).collect();
                stream.write_all(&requests).await.ok()?;
            }
            1 => {
                let (head, used) = decode(body)?;
                match head.get("msg_type")?.int()? {
                    1 => {
                        let index = usize::try_from(head.get("piece")?.int()?).ok()?;
                        *blocks.get_mut(index)? = Some(body[used..].to_vec());
                    }
                    // Rejected: this peer has no list either
                    2 => return None,
                    _ => {}
                }
                if !blocks.is_empty() && blocks.iter().all(|b| b.is_some()) {
                    let info: Vec<u8> = blocks.into_iter().flatten().flatten().collect();
                    let right = info.len() == size && sha1_smol::Sha1::from(&info).digest().bytes() == hash;
                    return right.then_some(info);
                }
            }
            _ => {}
        }
    }
}

fn extended(id: u8, body: &[u8]) -> Vec<u8> {
    let mut m = ((body.len() + 2) as u32).to_be_bytes().to_vec();
    m.extend_from_slice(&[20, id]);
    m.extend_from_slice(body);
    m
}

// ── UDP tracker (BEP 15) ──────────────────────────────────────────────────────

/// "host:port" of a `udp://` tracker. The others are left to the daemon (no TLS here).
fn udp_tracker(url: &str) -> Option<String> {
    let host = url.trim().strip_prefix("udp://")?.split(['/', '?']).next()?;
    host.rsplit_once(':').filter(|(name, port)| !name.is_empty() && port.parse::<u16>().is_ok())?;
    Some(host.to_string())
}

async fn udp_socket(bind: Ipv4Addr) -> Option<UdpSocket> {
    UdpSocket::bind(SocketAddr::from((bind, 0))).await.ok()
}

async fn resolve(host: &str) -> Option<SocketAddr> {
    timeout(Duration::from_secs(5), tokio::net::lookup_host(host)).await.ok()?.ok()?.find(|a| a.is_ipv4())
}

async fn ask_tracker(host: String, hash: Hash, id: Hash, network: Network, peers: UnboundedSender<SocketAddrV4>) -> Option<()> {
    let socket = udp_socket(network.bind).await?;
    socket.connect(resolve(&host).await?).await.ok()?;

    let mut connect = 0x0417_2710_1980u64.to_be_bytes().to_vec();
    connect.extend_from_slice(&0u32.to_be_bytes());
    let connection = tracker_request(&socket, connect, 0).await?.get(..8)?.to_vec();

    let mut announce = connection;
    announce.extend_from_slice(&1u32.to_be_bytes());
    // tracker_request puts the transaction id here
    let mut rest = Vec::new();
    rest.extend_from_slice(&hash);
    rest.extend_from_slice(&id);
    rest.extend_from_slice(&[0; 8]); // downloaded
    rest.extend_from_slice(&1u64.to_be_bytes()); // left: unknown, but not a seed
    rest.extend_from_slice(&[0; 8]); // uploaded
    rest.extend_from_slice(&[0; 8]); // event: none, our own address
    rest.extend_from_slice(&random::<4>()); // key
    rest.extend_from_slice(&200u32.to_be_bytes());
    rest.extend_from_slice(&network.peer_port.to_be_bytes());
    let answer = tracker_request_with(&socket, announce, rest, 1).await?;
    for peer in compact(answer.get(12..)?) {
        peers.send(peer).ok()?;
    }
    Some(())
}

async fn tracker_request(socket: &UdpSocket, head: Vec<u8>, action: u32) -> Option<Vec<u8>> {
    tracker_request_with(socket, head, Vec::new(), action).await
}

/// Sends head + transaction id + rest; returns the answer after its action and transaction id
async fn tracker_request_with(socket: &UdpSocket, head: Vec<u8>, rest: Vec<u8>, action: u32) -> Option<Vec<u8>> {
    let transaction = random::<4>();
    let packet = [head, transaction.to_vec(), rest].concat();
    let mut buf = vec![0; 4096];
    for wait in [1, 2, 4, 8] {
        socket.send(&packet).await.ok()?;
        let until = Instant::now() + Duration::from_secs(wait);
        while let Ok(received) = tokio::time::timeout_at(until, socket.recv(&mut buf)).await {
            let answer = &buf[..received.ok()?];
            if answer.get(4..8) == Some(&transaction) {
                return (answer[..4] == action.to_be_bytes()).then(|| answer[8..].to_vec());
            }
        }
    }
    None
}

// ── DHT (BEP 5): only looks for peers, does not announce ──────────────────────

async fn ask_dht(hash: Hash, network: Network, peers: UnboundedSender<SocketAddrV4>) -> Option<()> {
    const PARALLEL: usize = 24;
    const ANSWER_WITHIN: Duration = Duration::from_millis(1500);
    let socket = udp_socket(network.bind).await?;
    let me: Hash = random();
    // Not asked yet, by distance from the hash (the first ones have no id: distance 0)
    let mut nodes: BTreeSet<(Hash, SocketAddrV4)> = BTreeSet::new();
    let mut known = HashSet::new();
    let mut asked: HashMap<SocketAddrV4, Instant> = HashMap::new();
    for addr in network.dht_nodes.iter().copied().filter(usable) {
        if known.insert(addr) {
            nodes.insert(([0; 20], addr));
        }
    }
    let mut routers = JoinSet::new();
    for router in DHT_ROUTERS {
        routers.spawn(resolve(router));
    }
    let mut query = b"d1:ad2:id20:".to_vec();
    query.extend_from_slice(&me);
    query.extend_from_slice(b"9:info_hash20:");
    query.extend_from_slice(&hash);
    query.extend_from_slice(b"e1:q9:get_peers2:roi1e1:t2:mg1:y1:qe");

    let mut buf = vec![0; 4096];
    let mut total = 0;
    loop {
        asked.retain(|_, at| at.elapsed() < ANSWER_WITHIN);
        while asked.len() < PARALLEL && total < 1500 {
            let Some((_, addr)) = nodes.pop_first() else { break };
            total += 1;
            if socket.send_to(&query, addr).await.is_ok() {
                asked.insert(addr, Instant::now());
            }
        }
        if asked.is_empty() && nodes.is_empty() && routers.is_empty() || total >= 1500 && asked.is_empty() {
            return Some(());
        }
        tokio::select! {
            Some(router) = routers.join_next() => {
                if let Ok(Some(SocketAddr::V4(addr))) = router {
                    if known.insert(addr) {
                        nodes.insert(([0; 20], addr));
                    }
                }
            }
            received = socket.recv_from(&mut buf) => {
                // Windows reports an unreachable node here: go on
                let Ok((len, SocketAddr::V4(from))) = received else { continue };
                if asked.remove(&from).is_none() {
                    continue;
                }
                let Some((answer, _)) = decode(&buf[..len]) else { continue };
                let Some(r) = answer.get("r") else { continue };
                for value in r.get("values").map(Value::list).unwrap_or_default() {
                    for peer in compact(value.bytes().unwrap_or_default()) {
                        peers.send(peer).ok()?;
                    }
                }
                for node in r.get("nodes").and_then(Value::bytes).unwrap_or_default().chunks_exact(26) {
                    let Some(addr) = compact(&node[20..]).next().filter(usable) else { continue };
                    if known.insert(addr) {
                        let distance = std::array::from_fn(|i| node[i] ^ hash[i]);
                        nodes.insert((distance, addr));
                    }
                }
            }
            _ = tokio::time::sleep(Duration::from_millis(100)) => {}
        }
    }
}

/// Nodes in Transmission's `dht.dat`
fn saved_nodes(data: &[u8]) -> Vec<SocketAddrV4> {
    let Some((saved, _)) = decode(data) else { return Vec::new() };
    let nodes = saved.get("nodes").and_then(Value::bytes).map(|b| compact(b).collect());
    nodes.unwrap_or_default()
}

/// Addresses written as 4 bytes of IP and 2 of port
fn compact(bytes: &[u8]) -> impl Iterator<Item = SocketAddrV4> + '_ {
    bytes.chunks_exact(6).map(|b| SocketAddrV4::new(Ipv4Addr::new(b[0], b[1], b[2], b[3]), u16::from_be_bytes([b[4], b[5]])))
}

// ── Bencode: what strangers send, so sizes and depth are checked ──────────────

#[derive(Debug, PartialEq)]
enum Value<'a> {
    Int(i64),
    Bytes(&'a [u8]),
    List(Vec<Value<'a>>),
    Dict(Vec<(&'a [u8], Value<'a>)>),
}

impl<'a> Value<'a> {
    fn get(&self, key: &str) -> Option<&Value<'a>> {
        match self {
            Value::Dict(d) => d.iter().find(|(k, _)| *k == key.as_bytes()).map(|(_, v)| v),
            _ => None,
        }
    }
    fn int(&self) -> Option<i64> {
        if let Value::Int(i) = self { Some(*i) } else { None }
    }
    fn bytes(&self) -> Option<&'a [u8]> {
        if let Value::Bytes(b) = self { Some(b) } else { None }
    }
    fn list(&self) -> &[Value<'a>] {
        if let Value::List(l) = self { l } else { &[] }
    }
}

/// The first value in `data` and its length
fn decode(data: &[u8]) -> Option<(Value<'_>, usize)> {
    decode_at(data, 0, 0)
}

fn decode_at(data: &[u8], start: usize, depth: usize) -> Option<(Value<'_>, usize)> {
    if depth > 16 {
        return None;
    }
    let find = |from: usize, end: u8| data.get(from..)?.iter().take(24).position(|&c| c == end).map(|n| from + n);
    let text = |from: usize, to: usize| std::str::from_utf8(&data[from..to]).ok();
    match *data.get(start)? {
        b'i' => {
            let end = find(start + 1, b'e')?;
            Some((Value::Int(text(start + 1, end)?.parse().ok()?), end + 1))
        }
        b'0'..=b'9' => {
            let colon = find(start, b':')?;
            let len: usize = text(start, colon)?.parse().ok()?;
            let end = (colon + 1).checked_add(len)?;
            Some((Value::Bytes(data.get(colon + 1..end)?), end))
        }
        kind @ (b'l' | b'd') => {
            let mut at = start + 1;
            let (mut list, mut dict) = (Vec::new(), Vec::new());
            while *data.get(at)? != b'e' {
                let (value, next) = decode_at(data, at, depth + 1)?;
                at = next;
                if kind == b'l' {
                    list.push(value);
                } else {
                    let (item, next) = decode_at(data, at, depth + 1)?;
                    at = next;
                    dict.push((value.bytes()?, item));
                }
            }
            Some((if kind == b'l' { Value::List(list) } else { Value::Dict(dict) }, at + 1))
        }
        _ => None,
    }
}

// ── Magnet link → `.torrent` ──────────────────────────────────────────────────

/// Values of a parameter that may repeat (`tr=`, also written `tr.1=`)
fn params(magnet: &str, name: &str) -> Vec<String> {
    let query = magnet.split_once('?').map_or("", |(_, q)| q);
    let mut out: Vec<String> = Vec::new();
    for (key, value) in query.split('&').filter_map(|p| p.split_once('=')) {
        let numbered = || key.strip_prefix(name).and_then(|r| r.strip_prefix('.')).is_some_and(|n| n.parse::<u32>().is_ok());
        if key == name || numbered() {
            let value = urlencoding::decode(value).map(|v| v.into_owned()).unwrap_or_else(|_| value.to_string());
            if !value.is_empty() && !out.contains(&value) {
                out.push(value);
            }
        }
    }
    out
}

fn parse_hash(hex: &str) -> Option<Hash> {
    let mut hash = [0; 20];
    for (i, byte) in hash.iter_mut().enumerate() {
        *byte = u8::from_str_radix(hex.get(2 * i..2 * i + 2)?, 16).ok()?;
    }
    Some(hash)
}

fn build_torrent(info: &[u8], trackers: &[String], web_seeds: &[String]) -> Vec<u8> {
    fn text(out: &mut Vec<u8>, s: &str) {
        out.extend_from_slice(format!("{}:", s.len()).as_bytes());
        out.extend_from_slice(s.as_bytes());
    }
    let mut out = b"d".to_vec();
    if let Some(first) = trackers.first() {
        text(&mut out, "announce");
        text(&mut out, first);
        text(&mut out, "announce-list");
        out.push(b'l');
        for tracker in trackers {
            out.push(b'l');
            text(&mut out, tracker);
            out.push(b'e');
        }
        out.push(b'e');
    }
    text(&mut out, "info");
    out.extend_from_slice(info);
    if !web_seeds.is_empty() {
        text(&mut out, "url-list");
        out.push(b'l');
        web_seeds.iter().for_each(|seed| text(&mut out, seed));
        out.push(b'e');
    }
    out.push(b'e');
    out
}

/// Ids and transaction numbers: random, not secret
fn random<const N: usize>() -> [u8; N] {
    use std::hash::{BuildHasher, Hasher};
    let mut out = [0; N];
    for chunk in out.chunks_mut(8) {
        let bytes = std::collections::hash_map::RandomState::new().build_hasher().finish().to_ne_bytes();
        chunk.copy_from_slice(&bytes[..chunk.len()]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hostile_bencode_is_refused() {
        assert_eq!(decode(b"d1:ai-5e1:bl2:xyee").unwrap().0.get("a").unwrap().int(), Some(-5));
        assert_eq!(decode(b"i5eREST").unwrap().1, 3);
        assert_eq!(decode(&vec![b'l'; 100_000]), None);
        assert_eq!(decode(b"99999999999999999999:x"), None);
        assert_eq!(decode(b"18446744073709551615:x"), None);
        assert_eq!(decode(b"5:ab"), None);
        assert_eq!(decode(b"d1:a"), None);
        assert_eq!(decode(b"di1ei2ee"), None);
        assert_eq!(decode(b""), None);
    }

    #[test]
    fn torrent_from_a_magnet_link() {
        let magnet = "magnet:?xt=urn:btih:9e3f71178c577dcb032d2d7dfbb436d21769d456&tr=udp%3A%2F%2Fa.org%3A80%2Fannounce&tr.1=http%3A%2F%2Fb.org&tr=udp%3A%2F%2Fa.org%3A80%2Fannounce&ws=http%3A%2F%2Fc.org%2F";
        let trackers = params(magnet, "tr");
        assert_eq!(trackers, ["udp://a.org:80/announce", "http://b.org"]);
        assert_eq!(udp_tracker(&trackers[0]).as_deref(), Some("a.org:80"));
        assert_eq!(udp_tracker(&trackers[1]), None);
        let torrent = build_torrent(b"d4:name1:ae", &trackers, &params(magnet, "ws"));
        assert_eq!(crate::torrent_files::info_hash(&torrent), crate::magnet::magnet_info_hash(magnet));
        let (value, used) = decode(&torrent).unwrap();
        assert_eq!(used, torrent.len());
        assert_eq!(value.get("announce-list").unwrap().list().len(), 2);
        assert_eq!(value.get("url-list").unwrap().list().len(), 1);
    }

    #[test]
    fn network_rules_of_the_daemon() {
        let bind = |s: &str| bind_address(&serde_json::from_str(s).unwrap());
        assert_eq!(bind("{}"), Some(Ipv4Addr::UNSPECIFIED));
        assert_eq!(bind(r#"{"bind-address-ipv4":"10.1.2.3"}"#), Some(Ipv4Addr::new(10, 1, 2, 3)));
        assert_eq!(bind(r#"{"bind_address_ipv4":"10.1.2.3"}"#), Some(Ipv4Addr::new(10, 1, 2, 3)));
        // Not usable or behind a proxy: only the daemon asks
        assert_eq!(bind(r#"{"bind-address-ipv4":"tun0"}"#), None);
        assert_eq!(bind(r#"{"proxy_url":"socks5://127.0.0.1:1080"}"#), None);
    }
}
