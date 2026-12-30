#![allow(dead_code)]

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone)]
pub struct TransmissionClient {
    pub url: String,
    pub session_id: Option<String>,
    client: reqwest::Client,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct RpcRequest {
    method: String,
    arguments: serde_json::Value,
    tag: Option<i32>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct RpcResponse {
    pub result: String,
    pub arguments: Option<serde_json::Value>,
    pub tag: Option<i32>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct TorrentInfo {
    pub id: i32,
    pub name: String,
    pub status: i32,
    #[serde(rename = "percentDone")]
    pub percent_done: f64,
    #[serde(rename = "rateDownload")]
    pub rate_download: i64,
    #[serde(rename = "rateUpload")]
    pub rate_upload: i64,
    #[serde(rename = "totalSize")]
    pub total_size: i64,
    #[serde(rename = "downloadedEver")]
    pub downloaded_ever: i64,
    #[serde(rename = "uploadedEver")]
    pub uploaded_ever: i64,
    pub peers: Option<Vec<serde_json::Value>>,

    // Broj povezanih peer-ova (laki fetch — odlučuje da li treba dohvatiti `peers` listu)
    #[serde(rename = "peersConnected", default)]
    pub peers_connected: i64,
    #[serde(rename = "peersSendingToUs", default)]
    pub peers_sending_to_us: i64,
    #[serde(rename = "queuePosition", default)]
    pub queue_position: i64,

    /// Bytes we still need that the connected peers have (details only)
    #[serde(rename = "desiredAvailable", default)]
    pub desired_available: i64,
    /// Per piece: how many connected peers have it, -1 = we have it (details only)
    #[serde(default)]
    pub availability: Option<Vec<i32>>,

    /// 0 = as in Preferences, 1 = own `seed_ratio_limit`, 2 = no limit
    #[serde(rename = "seedRatioMode", default)]
    pub seed_ratio_mode: i32,
    #[serde(rename = "seedRatioLimit", default)]
    pub seed_ratio_limit: f64,

    // Wanted statistika bez files liste: bajtovi samo wanted delova / koliko je ostalo
    #[serde(rename = "sizeWhenDone", default)]
    pub size_when_done: i64,
    #[serde(rename = "leftUntilDone", default)]
    pub left_until_done: i64,

    // DODANO: hash string za magnet linkove
    #[serde(rename = "hashString")]
    pub hash_string: Option<String>,

    // DODANO: Jednostavni tracker i file podaci
    pub trackers: Option<Vec<serde_json::Value>>,
    #[serde(rename = "trackerStats")]
    pub tracker_stats: Option<Vec<serde_json::Value>>,
    pub files: Option<Vec<serde_json::Value>>,
    #[serde(rename = "fileStats")]
    pub file_stats: Option<Vec<serde_json::Value>>,
    pub wanted: Option<Vec<i32>>, // ISPRAVKA: Array of integers (0=false, 1=true)
    pub priorities: Option<Vec<i32>>, // Array of priority integers

    // NOVA POLJA ZA TIMELINE I ETA:
    pub eta: Option<i64>, // ETA u sekundama (-1 = unknown)
    #[serde(rename = "uploadRatio")]
    pub upload_ratio: Option<f64>, // Upload ratio
    #[serde(rename = "dateCreated")]
    pub date_created: Option<i64>, // Unix timestamp kada je torrent kreiran
    #[serde(rename = "addedDate")]
    pub added_date: Option<i64>, // Unix timestamp kada je torrent dodat u klijent
    #[serde(rename = "startDate")]
    pub start_date: Option<i64>, // Unix timestamp kada je torrent počeo
    #[serde(rename = "activityDate")]
    pub activity_date: Option<i64>, // Unix timestamp poslednje aktivnosti
    #[serde(rename = "doneDate")]
    pub done_date: Option<i64>, // Unix timestamp kada je završen
    #[serde(rename = "downloadDir")]
    pub download_dir: Option<String>, // Download direktorijum
    pub comment: Option<String>, // Komentar torrenta
    pub creator: Option<String>, // Kreator torrenta
    #[serde(rename = "secondsDownloading")]
    pub seconds_downloading: Option<i64>, // Ukupno vreme download-a
    #[serde(rename = "secondsSeeding")]
    pub seconds_seeding: Option<i64>, // Ukupno vreme seeding-a

    // DODANA POLJA ZA SESSION DATA:
    #[serde(rename = "downloadedEverSession")]
    pub downloaded_ever_session: Option<i64>, // Downloaded u trenutnoj sesiji
    #[serde(rename = "uploadedEverSession")]
    pub uploaded_ever_session: Option<i64>, // Uploaded u trenutnoj sesiji

    // Bandwidth priority za torrent: -1=low, 0=normal, 1=high
    #[serde(rename = "bandwidthPriority", default)]
    pub bandwidth_priority: i32,

    // Per-torrent speed limits
    #[serde(rename = "downloadLimit", default)]
    pub download_limit: u32, // KB/s
    #[serde(rename = "uploadLimit", default)]
    pub upload_limit: u32, // KB/s
    #[serde(rename = "downloadLimited", default)]
    pub download_limit_enabled: bool,
    #[serde(rename = "uploadLimited", default)]
    pub upload_limit_enabled: bool,

    // DODANA POLJA ZA ERROR HANDLING:
    #[serde(default)]
    pub error: i32, // 0=OK, 1=tracker warning, 2=tracker error, 3=local error
    #[serde(rename = "errorString", default)]
    pub error_string: String, // Opis greške

    // Auto-resume feature - Transmission labels support
    #[serde(default)]
    pub labels: Vec<String>, // Labels for torrent categorization and pending

    // Health / diagnostics polja
    #[serde(rename = "metadataPercentComplete", default)]
    pub metadata_percent_complete: f64,
    #[serde(rename = "isPrivate", default)]
    pub is_private: bool,
    #[serde(rename = "isStalled", default)]
    pub is_stalled: bool,
    /// How much of the data is already checked (Verify), 0–1
    #[serde(rename = "recheckProgress", default)]
    pub recheck_progress: f64,

    // Piece map
    #[serde(default)]
    pub pieces: Option<String>, // base64 encoded bitfield
    #[serde(rename = "pieceCount", default)]
    pub piece_count: i64,
    #[serde(rename = "pieceSize", default)]
    pub piece_size: i64,

    /// Download in order (Transmission 4.1+; `None` = the daemon does not know it)
    #[serde(default)]
    pub sequential_download: Option<bool>,
    /// The film or song Play opens; not from the daemon, see `play::attach`
    #[serde(skip)]
    pub play: Option<crate::play::Playable>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct SessionStats {
    #[serde(rename = "downloadSpeed")]
    pub download_speed: i64,
    #[serde(rename = "uploadSpeed")]
    pub upload_speed: i64,
    #[serde(rename = "torrentCount")]
    pub torrent_count: i32,
    #[serde(rename = "activeTorrentCount")]
    pub active_torrent_count: Option<i32>,
    #[serde(rename = "current-stats")]
    pub current_stats: Option<SessionStatsDetails>,
    #[serde(rename = "cumulative-stats")]
    pub cumulative_stats: Option<SessionStatsDetails>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SessionStatsDetails {
    #[serde(rename = "downloadedBytes")]
    pub downloaded_bytes: i64,
    #[serde(rename = "uploadedBytes")]
    pub uploaded_bytes: i64,
    #[serde(rename = "filesAdded")]
    pub files_added: Option<i64>,
    #[serde(rename = "secondsActive")]
    pub seconds_active: Option<i64>,
    #[serde(rename = "sessionCount")]
    pub session_count: Option<i64>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct SessionSettings {
    #[serde(rename = "peer-port")]
    pub peer_port: u16,
    #[serde(rename = "peer-port-random-on-start")]
    pub peer_port_random: bool,
    #[serde(rename = "port-forwarding-enabled")]
    pub port_forwarding_enabled: bool,
    #[serde(rename = "peer-limit-per-torrent")]
    pub peer_limit_per_torrent: u32,
    #[serde(rename = "peer-limit-global")]
    pub peer_limit_global: u32,
    #[serde(rename = "encryption")]
    pub encryption: String,
    #[serde(rename = "dht-enabled")]
    pub dht_enabled: bool,
    #[serde(rename = "pex-enabled")]
    pub pex_enabled: bool,
    #[serde(rename = "download-queue-enabled")]
    pub download_queue_enabled: bool,
    #[serde(rename = "download-queue-size")]
    pub download_queue_size: u32,
    /// Kornjača: alternativni limiti brzine (KB/s)
    #[serde(rename = "alt-speed-enabled", default)]
    pub alt_speed_enabled: bool,
    #[serde(rename = "alt-speed-down", default)]
    pub alt_speed_down: u32,
    #[serde(rename = "alt-speed-up", default)]
    pub alt_speed_up: u32,
    #[serde(rename = "seedRatioLimited", default)]
    pub seed_ratio_limited: bool,
    #[serde(rename = "seedRatioLimit", default)]
    pub seed_ratio_limit: f64,
    /// New torrents download in order (`None` = Transmission older than 4.1)
    #[serde(default)]
    pub sequential_download: Option<bool>,
}

/// Stanje kornjače (alternativni limiti brzine) — čita se pri svakom osvežavanju liste
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
pub struct AltSpeed {
    #[serde(rename = "alt-speed-enabled", default)]
    pub enabled: bool,
    #[serde(rename = "alt-speed-down", default)]
    pub down: u32,
    #[serde(rename = "alt-speed-up", default)]
    pub up: u32,
}

/// Sva polja (lista + sidebar + Properties) — samo za pojedinačne torrente
const TORRENT_DETAIL_FIELDS: &[&str] = &[
    "id",
    "name",
    "status",
    "percentDone",
    "rateDownload",
    "rateUpload",
    "totalSize",
    "downloadedEver",
    "uploadedEver",
    "hashString",
    "peers",
    "peersConnected",
    "peersGettingFromUs",
    "peersSendingToUs",
    "trackers",
    "trackerStats",
    "files",
    "fileStats",
    "wanted",
    "priorities",
    "eta",
    "uploadRatio",
    "seedRatioLimit",
    "seedRatioMode",
    "dateCreated",
    "addedDate",
    "startDate",
    "activityDate",
    "doneDate",
    "secondsDownloading",
    "secondsSeeding",
    "downloadedEverSession",
    "uploadedEverSession",
    "downloadDir",
    "comment",
    "creator",
    "bandwidthPriority",
    "downloadLimit",
    "uploadLimit",
    "downloadLimited",
    "uploadLimited",
    "error",
    "errorString",
    "labels",
    "sizeWhenDone",
    "leftUntilDone",
    // Health tab u Properties
    "metadataPercentComplete",
    "isPrivate",
    "isStalled",
    "recheckProgress",
    "queuePosition",
    "desiredAvailable",
    "availability",
    "sequential_download",
];

/// Polja za listu torrenta (bez teških nizova: peers, trackers, files, …)
const TORRENT_LIGHT_FIELDS: &[&str] = &[
    "id",
    "name",
    "status",
    "percentDone",
    "rateDownload",
    "rateUpload",
    "totalSize",
    "downloadedEver",
    "uploadedEver",
    "hashString",
    "peersConnected",
    "peersGettingFromUs",
    "peersSendingToUs",
    "eta",
    "uploadRatio",
    "seedRatioLimit",
    "seedRatioMode",
    "dateCreated",
    "addedDate",
    "startDate",
    "activityDate",
    "doneDate",
    "secondsDownloading",
    "secondsSeeding",
    "downloadedEverSession",
    "uploadedEverSession",
    "downloadDir",
    "bandwidthPriority",
    "downloadLimit",
    "uploadLimit",
    "downloadLimited",
    "uploadLimited",
    "error",
    "errorString",
    "labels",
    "sizeWhenDone",
    "leftUntilDone",
    // Mali niz 0/1 po fajlu — da li torrent ima preskočene fajlove (✴️ oznaka)
    "wanted",
    // Oznake stanja u redu (Windows: Stalled, Fetching metadata)
    "isStalled",
    "recheckProgress",
    "metadataPercentComplete",
    "queuePosition",
    "sequential_download",
];

/// What `add_paused` adds
pub enum AddSource {
    /// Magnet link or torrent URL
    Link(String),
    /// `.torrent` file, base64
    Metainfo(String),
}

impl AddSource {
    /// A magnet link: its file list arrives only after the metadata is fetched
    /// from peers (see `choose`)
    pub fn is_magnet(&self) -> bool {
        matches!(self, AddSource::Link(link) if link.trim_start().get(..7).is_some_and(|p| p.eq_ignore_ascii_case("magnet:")))
    }
}

pub struct AddedTorrent {
    pub id: i32,
    pub name: String,
    pub duplicate: bool,
}

impl TransmissionClient {
    pub fn new(url: &str) -> anyhow::Result<Self> {
        Ok(Self {
            url: url.to_string(),
            session_id: None,
            client: crate::client::http(),
        })
    }

    pub async fn test_connection(&mut self) -> anyhow::Result<bool> {
        match self.get_session_stats().await {
            Ok(_) => Ok(true),
            Err(_) => Ok(false),
        }
    }

    async fn make_request(
        &mut self,
        method: &str,
        arguments: serde_json::Value,
    ) -> anyhow::Result<RpcResponse> {
        let request = RpcRequest {
            method: method.to_string(),
            arguments,
            tag: Some(1),
        };

        let mut req_builder = self.client.post(&self.url).json(&request);

        // Add session ID if we have one
        if let Some(session_id) = &self.session_id {
            req_builder = req_builder.header("X-Transmission-Session-Id", session_id);
        }

        let response = req_builder.send().await?;

        // Check for session ID requirement
        if response.status() == 409 {
            if let Some(session_id) = response.headers().get("X-Transmission-Session-Id") {
                let new_session_id = session_id.to_str()?.to_string();

                // Only print if session ID changed
                if self.session_id.as_ref() != Some(&new_session_id) {
                    println!("Got new session ID: {}", new_session_id);
                }

                self.session_id = Some(new_session_id);

                // Retry with session ID
                let response = self
                    .client
                    .post(&self.url)
                    .header(
                        "X-Transmission-Session-Id",
                        self.session_id.as_ref().unwrap(),
                    )
                    .json(&request)
                    .send()
                    .await?;

                let rpc_response: RpcResponse = response.json().await?;
                if rpc_response.result != "success" {
                    return Err(anyhow::anyhow!("RPC error: {}", rpc_response.result));
                }
                return Ok(rpc_response);
            }
        }

        let rpc_response: RpcResponse = response.json().await?;

        if rpc_response.result != "success" {
            return Err(anyhow::anyhow!("RPC error: {}", rpc_response.result));
        }

        Ok(rpc_response)
    }

    pub async fn get_session_stats(&mut self) -> anyhow::Result<SessionStats> {
        let response = self
            .make_request("session-stats", serde_json::Value::Null)
            .await?;

        if let Some(args) = response.arguments {
            let stats: SessionStats = serde_json::from_value(args)?;
            Ok(stats)
        } else {
            Err(anyhow::anyhow!("No arguments in session-stats response"))
        }
    }

    /// session-set sa samo datim poljima (npr. `{"peer-port": 51413}`) — ostala
    /// podešavanja daemona ostaju netaknuta
    pub async fn session_set(&mut self, arguments: serde_json::Value) -> anyhow::Result<()> {
        self.make_request("session-set", arguments).await?;
        Ok(())
    }

    // NOVA METODA: Dobijanje session settings
    pub async fn get_session_settings(&mut self) -> anyhow::Result<SessionSettings> {
        let response = self
            .make_request("session-get", serde_json::Value::Null)
            .await?;

        if let Some(args) = response.arguments {
            let settings: SessionSettings = serde_json::from_value(args)?;
            Ok(settings)
        } else {
            Err(anyhow::anyhow!("No arguments in session-get response"))
        }
    }

    // Test da li je port otvoren (pita eksterni Transmission server)
    /// Lightweight fetch — ONLY pieces bitfield, count, size. Never call in bulk fetch!
    pub async fn get_torrent_pieces(&mut self, torrent_id: i32) -> anyhow::Result<Option<(String, i64, i64)>> {
        let mut arguments = HashMap::new();
        arguments.insert("ids".to_string(), serde_json::json!([torrent_id]));
        arguments.insert("fields".to_string(), serde_json::json!(["id", "pieces", "pieceCount", "pieceSize"]));

        let response = self.make_request("torrent-get", serde_json::to_value(arguments)?).await?;
        if let Some(args) = response.arguments {
            if let Some(torrents) = args.get("torrents").and_then(|t| t.as_array()) {
                if let Some(t) = torrents.first() {
                    let pieces = t.get("pieces").and_then(|v| v.as_str()).map(|s| s.to_string());
                    let piece_count = t.get("pieceCount").and_then(|v| v.as_i64()).unwrap_or(0);
                    let piece_size = t.get("pieceSize").and_then(|v| v.as_i64()).unwrap_or(0);
                    if let Some(p) = pieces {
                        return Ok(Some((p, piece_count, piece_size)));
                    }
                }
            }
        }
        Ok(None)
    }

    /// Free space where `path` is (RPC `free-space`; works for a remote daemon and on Windows)
    pub async fn free_space(&mut self, path: &str) -> anyhow::Result<i64> {
        let response = self.make_request("free-space", serde_json::json!({ "path": path })).await?;
        response
            .arguments
            .and_then(|a| a.get("size-bytes").and_then(|v| v.as_i64()))
            .ok_or_else(|| anyhow::anyhow!("free-space: {}", response.result))
    }

    pub async fn port_test(&mut self) -> anyhow::Result<bool> {
        let response = self
            .make_request("port-test", serde_json::Value::Null)
            .await?;

        // Bez `port-is-open` test nije uspeo (nema interneta) — to nije isto što i zatvoren port
        response
            .arguments
            .and_then(|args| args.get("port-is-open").and_then(|v| v.as_bool()))
            .ok_or_else(|| anyhow::anyhow!("port-test: {}", response.result))
    }

    /// Proizvoljan RPC (npr. "torrent-stop" bez "ids" = svi torrenti)
    pub async fn raw_request(&mut self, method: &str, arguments: serde_json::Value) -> anyhow::Result<()> {
        let response = self.make_request(method, arguments).await?;
        if response.result == "success" {
            Ok(())
        } else {
            Err(anyhow::anyhow!("{}: {}", method, response.result))
        }
    }

    /// Kornjača: samo tri polja (session-get bez polja vraća desetine podešavanja)
    pub async fn get_alt_speed(&mut self) -> anyhow::Result<AltSpeed> {
        let response = self
            .make_request(
                "session-get",
                serde_json::json!({ "fields": ["alt-speed-enabled", "alt-speed-down", "alt-speed-up"] }),
            )
            .await?;
        let args = response
            .arguments
            .ok_or_else(|| anyhow::anyhow!("No arguments in session-get response"))?;
        Ok(serde_json::from_value(args)?)
    }

    /// Magnet link jednog torrenta (Transmission ga sam pravi, sa ispravnim enkodovanjem i trackerima)
    pub async fn get_magnet_link(&mut self, id: i32) -> anyhow::Result<Option<String>> {
        let response = self
            .make_request("torrent-get", serde_json::json!({ "fields": ["id", "magnetLink"], "ids": [id] }))
            .await?;
        Ok(response
            .arguments
            .as_ref()
            .and_then(|a| a.get("torrents"))
            .and_then(|t| t.as_array())
            .and_then(|t| t.first())
            .and_then(|t| t.get("magnetLink"))
            .and_then(|m| m.as_str())
            .filter(|m| !m.is_empty())
            .map(str::to_string))
    }

    // AŽURIRANA METODA: Dodana nova polja za timeline, ETA i SESSION DATA + addedDate + wanted/priorities
    /// Sva polja (TORRENT_DETAIL_FIELDS) za jedan torrent — Properties dijalog
    pub async fn get_torrent_details(
        &mut self,
        torrent_id: i32,
    ) -> anyhow::Result<Option<TorrentInfo>> {
        let mut torrents = self.torrent_get(TORRENT_DETAIL_FIELDS, Some(&[torrent_id])).await?;
        crate::play::load(self, crate::play::plan(&torrents, Some(torrent_id))).await;
        crate::play::attach(&mut torrents);
        Ok(torrents.into_iter().next())
    }

    /// torrent-get sa datim poljima; `ids = None` → svi torrenti
    async fn torrent_get(
        &mut self,
        fields: &[&str],
        ids: Option<&[i32]>,
    ) -> anyhow::Result<Vec<TorrentInfo>> {
        let mut arguments = serde_json::json!({ "fields": fields });
        if let Some(ids) = ids {
            arguments["ids"] = serde_json::json!(ids);
        }

        let response = self.make_request("torrent-get", arguments).await?;

        match response.arguments.as_ref().and_then(|a| a.get("torrents")) {
            Some(torrents) => Ok(serde_json::from_value(torrents.clone())?),
            None => Ok(vec![]),
        }
    }

    /// SVA polja za SVE torrente (~1.2 MB za 68 torrenta) — ne koristiti u periodičnom refresh-u
    pub async fn get_torrents_with_details(&mut self) -> anyhow::Result<Vec<TorrentInfo>> {
        self.torrent_get(TORRENT_DETAIL_FIELDS, None).await
    }

    /// Laka polja za SVE torrente (bez peers/trackers/files/…) — za periodični refresh liste
    pub async fn get_torrents_light(&mut self) -> anyhow::Result<Vec<TorrentInfo>> {
        self.torrent_get(TORRENT_LIGHT_FIELDS, None).await
    }

    /// Sva polja samo za date torrente (selektovani torrent, Properties)
    pub async fn get_torrents_details_by_ids(&mut self, ids: &[i32]) -> anyhow::Result<Vec<TorrentInfo>> {
        if ids.is_empty() {
            return Ok(vec![]);
        }
        self.torrent_get(TORRENT_DETAIL_FIELDS, Some(ids)).await
    }

    /// Any fields of the given torrents as JSON
    pub async fn get_raw(&mut self, ids: &[i32], fields: &[&str]) -> anyhow::Result<Vec<serde_json::Value>> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let response = self.make_request("torrent-get", serde_json::json!({ "ids": ids, "fields": fields })).await?;
        let torrents = response.arguments.as_ref().and_then(|a| a.get("torrents")).and_then(|t| t.as_array());
        Ok(torrents.cloned().unwrap_or_default())
    }

    /// Download the pieces of a torrent from the first to the last
    pub async fn set_sequential(&mut self, id: i32, on: bool) -> anyhow::Result<()> {
        self.make_request("torrent-set", serde_json::json!({ "ids": [id], "sequential_download": on })).await?;
        Ok(())
    }

    /// The piece that "download in order" begins with
    pub async fn set_first_piece(&mut self, id: i32, piece: i64) -> anyhow::Result<()> {
        self.make_request("torrent-set", serde_json::json!({ "ids": [id], "sequential_download_from_piece": piece })).await?;
        Ok(())
    }

    /// Jedno polje-niz (npr. "peers", "files", "fileStats") za date torrente: id → niz
    pub async fn get_torrents_array_field(
        &mut self,
        ids: &[i32],
        field: &str,
    ) -> anyhow::Result<HashMap<i32, Vec<serde_json::Value>>> {
        let mut result = HashMap::new();
        if ids.is_empty() {
            return Ok(result);
        }
        let response = self
            .make_request("torrent-get", serde_json::json!({ "fields": ["id", field], "ids": ids }))
            .await?;
        if let Some(torrents) = response
            .arguments
            .as_ref()
            .and_then(|a| a.get("torrents"))
            .and_then(|t| t.as_array())
        {
            for t in torrents {
                if let (Some(id), Some(values)) = (
                    t.get("id").and_then(|v| v.as_i64()),
                    t.get(field).and_then(|v| v.as_array()),
                ) {
                    result.insert(id as i32, values.clone());
                }
            }
        }
        Ok(result)
    }

    pub async fn add_magnet(
        &mut self,
        magnet_url: &str,
        download_dir: Option<&str>,
    ) -> anyhow::Result<()> {
        let mut arguments = HashMap::new();
        arguments.insert(
            "filename",
            serde_json::Value::String(magnet_url.to_string()),
        );

        if let Some(dir) = download_dir {
            arguments.insert("download-dir", serde_json::Value::String(dir.to_string()));
        }

        let response = self
            .make_request("torrent-add", serde_json::to_value(arguments)?)
            .await?;

        if response.result == "success" {
            println!("Successfully added magnet link");
            Ok(())
        } else {
            Err(anyhow::anyhow!("Failed to add magnet: {}", response.result))
        }
    }

    // Dodana metoda za URL/magnet
    pub async fn add_torrent_url(&mut self, url: &str) -> anyhow::Result<()> {
        self.add_magnet(url, None).await
    }

    /// Add a torrent STOPPED (to choose its files first): `source` is a magnet / URL
    /// (`filename`) or base64 `.torrent` data (`metainfo`). Returns the new torrent, or the
    /// one already in the list (`duplicate`).
    pub async fn add_paused(&mut self, source: &AddSource) -> anyhow::Result<AddedTorrent> {
        self.add_torrent(source, true, None).await
    }

    /// `download_dir` None = the daemon's own folder
    pub async fn add_torrent(
        &mut self,
        source: &AddSource,
        paused: bool,
        download_dir: Option<&str>,
    ) -> anyhow::Result<AddedTorrent> {
        let mut arguments = serde_json::json!({ "paused": paused });
        if let Some(dir) = download_dir {
            arguments["download-dir"] = serde_json::json!(dir);
        }
        match source {
            AddSource::Link(link) => arguments["filename"] = serde_json::json!(link),
            AddSource::Metainfo(data) => arguments["metainfo"] = serde_json::json!(data),
        }
        let response = self.make_request("torrent-add", arguments).await?;
        if response.result != "success" {
            return Err(anyhow::anyhow!("Failed to add torrent: {}", response.result));
        }
        let args = response.arguments.unwrap_or_default();
        let (torrent, duplicate) = match (args.get("torrent-added"), args.get("torrent-duplicate")) {
            (Some(t), _) => (t, false),
            (None, Some(t)) => (t, true),
            _ => return Err(anyhow::anyhow!("torrent-add: no torrent in the response")),
        };
        Ok(AddedTorrent {
            id: torrent.get("id").and_then(|v| v.as_i64()).unwrap_or(0) as i32,
            name: torrent.get("name").and_then(|v| v.as_str()).unwrap_or_default().to_string(),
            duplicate,
        })
    }

    /// File list of one torrent and how much of its metadata has arrived (a magnet has
    /// no files until then) — for choosing files of a newly added torrent
    pub async fn get_file_list(&mut self, id: i32) -> anyhow::Result<Option<TorrentInfo>> {
        Ok(self
            .torrent_get(
                &[
                    "id", "name", "status", "percentDone", "rateDownload", "rateUpload", "totalSize", "downloadedEver",
                    "uploadedEver", "leftUntilDone", "files", "wanted", "metadataPercentComplete",
                ],
                Some(&[id]),
            )
            .await?
            .into_iter()
            .next())
    }

    /// Where the daemon keeps the `.torrent` (or `.magnet`) file of a torrent
    pub async fn get_torrent_file_path(&mut self, id: i32) -> anyhow::Result<Option<String>> {
        let response = self
            .make_request("torrent-get", serde_json::json!({ "ids": [id], "fields": ["torrentFile"] }))
            .await?;
        Ok(response
            .arguments
            .as_ref()
            .and_then(|a| a.pointer("/torrents/0/torrentFile"))
            .and_then(|p| p.as_str())
            .map(str::to_string))
    }

    /// Some of the daemon's settings
    pub async fn get_session_fields(&mut self, fields: &[&str]) -> anyhow::Result<serde_json::Value> {
        let response = self.make_request("session-get", serde_json::json!({ "fields": fields })).await?;
        response.arguments.ok_or_else(|| anyhow::anyhow!("session-get: no answer"))
    }

    /// The daemon's folder for new torrents
    pub async fn get_download_dir(&mut self) -> anyhow::Result<String> {
        let session = self.get_session_fields(&["download-dir"]).await?;
        let dir = session.get("download-dir").and_then(|d| d.as_str());
        dir.map(str::to_string).ok_or_else(|| anyhow::anyhow!("session-get: no download-dir"))
    }

    /// Change the folder of a torrent without moving its files
    pub async fn set_location(&mut self, id: i32, dir: &str) -> anyhow::Result<()> {
        self.make_request("torrent-set-location", serde_json::json!({ "ids": [id], "location": dir, "move": false }))
            .await?;
        Ok(())
    }

    // Ažurirana metoda za fajlove - prima base64 string umesto file path
    pub async fn add_torrent_file(&mut self, base64_data: &str) -> anyhow::Result<()> {
        let mut arguments = HashMap::new();
        arguments.insert(
            "metainfo",
            serde_json::Value::String(base64_data.to_string()),
        );

        let response = self
            .make_request("torrent-add", serde_json::to_value(arguments)?)
            .await?;

        if response.result == "success" {
            println!("Successfully added torrent file");
            Ok(())
        } else {
            Err(anyhow::anyhow!(
                "Failed to add torrent file: {}",
                response.result
            ))
        }
    }

    // Originalna metoda za dodavanje iz file path
    pub async fn add_torrent_file_from_path(
        &mut self,
        file_path: &str,
        download_dir: Option<&str>,
    ) -> anyhow::Result<()> {
        // Read and base64 encode the torrent file
        let file_contents = std::fs::read(file_path)?;
        use base64::{engine::general_purpose, Engine as _};
        let encoded = general_purpose::STANDARD.encode(&file_contents);

        let mut arguments = HashMap::new();
        arguments.insert("metainfo", serde_json::Value::String(encoded));

        if let Some(dir) = download_dir {
            arguments.insert("download-dir", serde_json::Value::String(dir.to_string()));
        }

        let response = self
            .make_request("torrent-add", serde_json::to_value(arguments)?)
            .await?;

        if response.result == "success" {
            println!("Successfully added torrent file");
            Ok(())
        } else {
            Err(anyhow::anyhow!(
                "Failed to add torrent file: {}",
                response.result
            ))
        }
    }

    // Dodana metoda za pauziranje/pokretanje torrenta
    pub async fn set_torrent_action(
        &mut self,
        torrent_id: i32,
        action: &str,
    ) -> anyhow::Result<()> {
        let mut arguments = HashMap::new();
        arguments.insert("ids", serde_json::json!([torrent_id]));

        let response = self
            .make_request(action, serde_json::to_value(arguments)?)
            .await?;

        if response.result == "success" {
            println!("Successfully {} torrent {}", action, torrent_id);
            Ok(())
        } else {
            Err(anyhow::anyhow!(
                "Failed to {} torrent: {}",
                action,
                response.result
            ))
        }
    }

    async fn get_torrent_hash(&mut self, torrent_id: i32) -> anyhow::Result<Option<String>> {
        let response = self
            .make_request(
                "torrent-get",
                serde_json::json!({ "ids": [torrent_id], "fields": ["hashString"] }),
            )
            .await?;
        Ok(response
            .arguments
            .as_ref()
            .and_then(|a| a.get("torrents"))
            .and_then(|t| t.get(0))
            .and_then(|t| t.get("hashString"))
            .and_then(|h| h.as_str())
            .map(|h| h.to_string()))
    }

    /// Lokalni daemon: obriši .torrent fajlove sa istim info-hash-om pod drugim imenom
    /// (inače ih daemon pri sledećem startu ponovo učita i obrisani torrent se vrati).
    async fn remove_stray_torrent_files(&mut self, hash: &str) {
        if !crate::daemon::is_local_url(&self.url) {
            return;
        }
        let config_dir = match self
            .make_request("session-get", serde_json::json!({ "fields": ["config-dir"] }))
            .await
        {
            Ok(response) => response
                .arguments
                .as_ref()
                .and_then(|a| a.get("config-dir"))
                .and_then(|d| d.as_str())
                .map(std::path::PathBuf::from),
            Err(e) => {
                eprintln!("⚠️ Could not read daemon config-dir: {}", e);
                None
            }
        };
        let Some(config_dir) = config_dir else {
            return;
        };
        let hash = hash.to_string();
        let _ = tokio::task::spawn_blocking(move || {
            crate::torrent_files::remove_stray_torrent_files(&config_dir, &hash)
        })
        .await;
    }

    // Dodana metoda za brisanje torrenta
    pub async fn remove_torrent(
        &mut self,
        torrent_id: i32,
        delete_local_data: bool,
    ) -> anyhow::Result<()> {
        // Hash pre brisanja — posle torrent-remove id više ne postoji
        let hash = self.get_torrent_hash(torrent_id).await.ok().flatten();

        let mut arguments = HashMap::new();
        arguments.insert("ids", serde_json::json!([torrent_id]));
        arguments.insert(
            "delete-local-data",
            serde_json::Value::Bool(delete_local_data),
        );

        let response = self
            .make_request("torrent-remove", serde_json::to_value(arguments)?)
            .await?;

        if response.result == "success" {
            println!(
                "Successfully removed torrent {} (delete_data: {})",
                torrent_id, delete_local_data
            );
            if let Some(hash) = hash {
                self.remove_stray_torrent_files(&hash).await;
            }
            Ok(())
        } else {
            Err(anyhow::anyhow!(
                "Failed to remove torrent: {}",
                response.result
            ))
        }
    }

    pub async fn set_speed_limits(
        &mut self,
        download_limit: u32,
        upload_limit: u32,
    ) -> anyhow::Result<()> {
        let mut arguments = HashMap::new();

        // Download limit
        if download_limit > 0 {
            arguments.insert("speed-limit-down-enabled", serde_json::Value::Bool(true));
            arguments.insert(
                "speed-limit-down",
                serde_json::Value::Number((download_limit as i64).into()),
            );
        } else {
            arguments.insert("speed-limit-down-enabled", serde_json::Value::Bool(false));
        }

        // Upload limit
        if upload_limit > 0 {
            arguments.insert("speed-limit-up-enabled", serde_json::Value::Bool(true));
            arguments.insert(
                "speed-limit-up",
                serde_json::Value::Number((upload_limit as i64).into()),
            );
        } else {
            arguments.insert("speed-limit-up-enabled", serde_json::Value::Bool(false));
        }

        let response = self
            .make_request("session-set", serde_json::to_value(arguments)?)
            .await?;

        if response.result == "success" {
            println!(
                "Speed limits updated: DL={}KB/s UL={}KB/s",
                download_limit, upload_limit
            );
            Ok(())
        } else {
            Err(anyhow::anyhow!(
                "Failed to set speed limits: {}",
                response.result
            ))
        }
    }

    // ===== NOVE METODE ZA FILE CONTROL =====

    // NOVA METODA: Postavljanje file wanted status (bulk)
    pub async fn set_files_wanted(
        &mut self,
        torrent_id: i32,
        file_indices: Vec<usize>,
        wanted: bool,
    ) -> anyhow::Result<()> {
        let mut arguments = HashMap::new();
        arguments.insert("ids", serde_json::json!([torrent_id]));

        if wanted {
            arguments.insert("files-wanted", serde_json::json!(file_indices));
        } else {
            arguments.insert("files-unwanted", serde_json::json!(file_indices));
        }

        let response = self
            .make_request("torrent-set", serde_json::to_value(arguments)?)
            .await?;

        if response.result == "success" {
            println!(
                "Successfully set file wanted status: torrent={}, files={:?}, wanted={}",
                torrent_id, file_indices, wanted
            );
            Ok(())
        } else {
            Err(anyhow::anyhow!(
                "Failed to set file wanted status: {}",
                response.result
            ))
        }
    }

    // NOVA METODA: Postavljanje file priority (bulk)
    pub async fn set_file_priority(
        &mut self,
        torrent_id: i32,
        file_indices: Vec<usize>,
        priority: &str,
    ) -> anyhow::Result<()> {
        let mut arguments = HashMap::new();
        arguments.insert("ids", serde_json::json!([torrent_id]));

        let priority_key = match priority {
            "low" => "priority-low",
            "normal" => "priority-normal",
            "high" => "priority-high",
            _ => return Err(anyhow::anyhow!("Invalid priority: {}", priority)),
        };

        arguments.insert(priority_key, serde_json::json!(file_indices));

        let response = self
            .make_request("torrent-set", serde_json::to_value(arguments)?)
            .await?;

        if response.result == "success" {
            println!(
                "Successfully set file priority: torrent={}, files={:?}, priority={}",
                torrent_id, file_indices, priority
            );
            Ok(())
        } else {
            Err(anyhow::anyhow!(
                "Failed to set file priority: {}",
                response.result
            ))
        }
    }

    // NOVA METODA: Kombinovana metoda za file kontrolu (individual)
    pub async fn set_file_control(
        &mut self,
        torrent_id: i32,
        file_index: usize,
        wanted: bool,
        priority: Option<&str>,
    ) -> anyhow::Result<()> {
        let mut arguments = HashMap::new();
        arguments.insert("ids", serde_json::json!([torrent_id]));

        // Set wanted/unwanted
        if wanted {
            arguments.insert("files-wanted", serde_json::json!([file_index]));
        } else {
            arguments.insert("files-unwanted", serde_json::json!([file_index]));
        }

        // Set priority if provided and file is wanted
        if let Some(prio) = priority {
            if wanted {
                let priority_key = match prio {
                    "low" => "priority-low",
                    "normal" => "priority-normal",
                    "high" => "priority-high",
                    _ => return Err(anyhow::anyhow!("Invalid priority: {}", prio)),
                };
                arguments.insert(priority_key, serde_json::json!([file_index]));
            }
        }

        let response = self
            .make_request("torrent-set", serde_json::to_value(arguments)?)
            .await?;

        if response.result == "success" {
            println!(
                "Successfully set file control: torrent={}, file={}, wanted={}, priority={:?}",
                torrent_id, file_index, wanted, priority
            );
            Ok(())
        } else {
            Err(anyhow::anyhow!(
                "Failed to set file control: {}",
                response.result
            ))
        }
    }

    // ===== NOVE METODE ZA TRACKER MANAGEMENT =====

    // NOVA METODA: Dodavanje tracker-a
    pub async fn add_tracker(&mut self, torrent_id: i32, announce_url: &str) -> anyhow::Result<()> {
        let mut arguments = HashMap::new();
        arguments.insert("ids", serde_json::json!([torrent_id]));
        arguments.insert("trackerAdd", serde_json::json!([announce_url]));

        let response = self
            .make_request("torrent-set", serde_json::to_value(arguments)?)
            .await?;

        if response.result == "success" {
            println!(
                "Successfully added tracker: {} to torrent {}",
                announce_url, torrent_id
            );
            Ok(())
        } else {
            Err(anyhow::anyhow!(
                "Failed to add tracker: {}",
                response.result
            ))
        }
    }

    // NOVA METODA: Uklanjanje tracker-a po ID-u
    pub async fn remove_tracker(&mut self, torrent_id: i32, tracker_id: i32) -> anyhow::Result<()> {
        let mut arguments = HashMap::new();
        arguments.insert("ids", serde_json::json!([torrent_id]));
        arguments.insert("trackerRemove", serde_json::json!([tracker_id]));

        let response = self
            .make_request("torrent-set", serde_json::to_value(arguments)?)
            .await?;

        if response.result == "success" {
            println!(
                "Successfully removed tracker ID {} from torrent {}",
                tracker_id, torrent_id
            );
            Ok(())
        } else {
            Err(anyhow::anyhow!(
                "Failed to remove tracker: {}",
                response.result
            ))
        }
    }

    // NOVA METODA: Zamena tracker-a
    pub async fn replace_tracker(
        &mut self,
        torrent_id: i32,
        tracker_id: i32,
        new_announce_url: &str,
    ) -> anyhow::Result<()> {
        let mut arguments = HashMap::new();
        arguments.insert("ids", serde_json::json!([torrent_id]));
        arguments.insert(
            "trackerReplace",
            serde_json::json!([[tracker_id, new_announce_url]]),
        );

        let response = self
            .make_request("torrent-set", serde_json::to_value(arguments)?)
            .await?;

        if response.result == "success" {
            println!(
                "Successfully replaced tracker ID {} with {} in torrent {}",
                tracker_id, new_announce_url, torrent_id
            );
            Ok(())
        } else {
            Err(anyhow::anyhow!(
                "Failed to replace tracker: {}",
                response.result
            ))
        }
    }

    // NOVA METODA: Postavljanje per-torrent speed limits
    pub async fn set_torrent_speed_limits(
        &mut self,
        torrent_id: i32,
        download_limit: Option<u32>, // Some(kb/s) = enabled with limit, None = disabled
        upload_limit: Option<u32>,   // Some(kb/s) = enabled with limit, None = disabled
    ) -> anyhow::Result<()> {
        let mut arguments = HashMap::new();
        arguments.insert("ids", serde_json::json!([torrent_id]));

        match download_limit {
            Some(limit) => {
                arguments.insert("downloadLimited", serde_json::Value::Bool(true));
                arguments.insert("downloadLimit", serde_json::Value::Number((limit as i64).into()));
            }
            None => {
                arguments.insert("downloadLimited", serde_json::Value::Bool(false));
            }
        }

        match upload_limit {
            Some(limit) => {
                arguments.insert("uploadLimited", serde_json::Value::Bool(true));
                arguments.insert("uploadLimit", serde_json::Value::Number((limit as i64).into()));
            }
            None => {
                arguments.insert("uploadLimited", serde_json::Value::Bool(false));
            }
        }

        let response = self
            .make_request("torrent-set", serde_json::to_value(arguments)?)
            .await?;

        if response.result == "success" {
            println!(
                "Successfully set speed limits for torrent {}: DL={:?} UL={:?}",
                torrent_id, download_limit, upload_limit
            );
            Ok(())
        } else {
            Err(anyhow::anyhow!(
                "Failed to set torrent speed limits: {}",
                response.result
            ))
        }
    }

    // ===== DODAJ OVU NOVU METODU OVDE =====
    pub async fn set_torrent_priority(
        &mut self,
        torrent_id: i32,
        priority: &str,
    ) -> anyhow::Result<()> {
        let priority_value = match priority {
            "high" => 1,
            "low" => -1,
            _ => 0, // normal
        };

        let mut arguments = HashMap::new();
        arguments.insert("ids", serde_json::json!([torrent_id]));
        arguments.insert(
            "bandwidthPriority",
            serde_json::Value::Number(priority_value.into()),
        );

        let response = self
            .make_request("torrent-set", serde_json::to_value(arguments)?)
            .await?;

        if response.result == "success" {
            println!(
                "Successfully set {} priority for torrent {}",
                priority, torrent_id
            );
            Ok(())
        } else {
            Err(anyhow::anyhow!(
                "Failed to set torrent priority: {}",
                response.result
            ))
        }
    }

    // ===== PENDING FEATURE =====

    /// Set labels on a torrent for pending functionality
    pub async fn set_torrent_labels(
        &mut self,
        torrent_id: i32,
        labels: Vec<String>,
    ) -> anyhow::Result<()> {
        let mut arguments = HashMap::new();
        arguments.insert("ids", serde_json::json!([torrent_id]));
        arguments.insert("labels", serde_json::json!(labels));

        let response = self
            .make_request("torrent-set", serde_json::to_value(arguments)?)
            .await?;

        if response.result == "success" {
            println!(
                "Successfully set labels {:?} for torrent {}",
                labels, torrent_id
            );
            Ok(())
        } else {
            Err(anyhow::anyhow!(
                "Failed to set torrent labels: {}",
                response.result
            ))
        }
    }
}

#[cfg(test)]
mod add_source_tests {
    use super::AddSource;

    #[test]
    fn only_magnet_links_are_magnet() {
        assert!(AddSource::Link("magnet:?xt=urn:btih:abc".into()).is_magnet());
        assert!(AddSource::Link("  MAGNET:?xt=urn:btih:abc".into()).is_magnet());
        assert!(!AddSource::Link("https://example.org/a.torrent".into()).is_magnet());
        assert!(!AddSource::Link("mag".into()).is_magnet());
        assert!(!AddSource::Metainfo("ZDg6YW5ub3VuY2U=".into()).is_magnet());
    }
}
