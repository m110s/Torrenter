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

    // Piece map
    #[serde(default)]
    pub pieces: Option<String>, // base64 encoded bitfield
    #[serde(rename = "pieceCount", default)]
    pub piece_count: i64,
    #[serde(rename = "pieceSize", default)]
    pub piece_size: i64,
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
];

impl TransmissionClient {
    pub fn new(url: &str) -> anyhow::Result<Self> {
        Ok(Self {
            url: url.to_string(),
            session_id: None,
            client: reqwest::Client::new(),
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

    pub async fn port_test(&mut self) -> anyhow::Result<bool> {
        let response = self
            .make_request("port-test", serde_json::Value::Null)
            .await?;

        if let Some(args) = response.arguments {
            Ok(args.get("port-is-open")
                .and_then(|v| v.as_bool())
                .unwrap_or(false))
        } else {
            Err(anyhow::anyhow!("No arguments in port-test response"))
        }
    }

    // NOVA METODA: Postavljanje listening port-a
    pub async fn set_peer_port(&mut self, port: u16, random: bool) -> anyhow::Result<()> {
        let mut arguments = HashMap::new();
        arguments.insert("peer-port", serde_json::Value::Number(port.into()));
        arguments.insert("peer-port-random-on-start", serde_json::Value::Bool(random));

        let response = self
            .make_request("session-set", serde_json::to_value(arguments)?)
            .await?;

        if response.result == "success" {
            println!(
                "Successfully updated peer port: {} (random: {})",
                port, random
            );
            Ok(())
        } else {
            Err(anyhow::anyhow!(
                "Failed to set peer port: {}",
                response.result
            ))
        }
    }

    // NOVA METODA: Postavljanje port forwarding
    pub async fn set_port_forwarding(&mut self, enabled: bool) -> anyhow::Result<()> {
        let mut arguments = HashMap::new();
        arguments.insert("port-forwarding-enabled", serde_json::Value::Bool(enabled));

        let response = self
            .make_request("session-set", serde_json::to_value(arguments)?)
            .await?;

        if response.result == "success" {
            println!("Successfully updated port forwarding: {}", enabled);
            Ok(())
        } else {
            Err(anyhow::anyhow!(
                "Failed to set port forwarding: {}",
                response.result
            ))
        }
    }

    // NOVA METODA: Postavljanje peer limits
    pub async fn set_peer_limits(&mut self, per_torrent: u32, global: u32) -> anyhow::Result<()> {
        let mut arguments = HashMap::new();
        arguments.insert(
            "peer-limit-per-torrent",
            serde_json::Value::Number(per_torrent.into()),
        );
        arguments.insert(
            "peer-limit-global",
            serde_json::Value::Number(global.into()),
        );

        let response = self
            .make_request("session-set", serde_json::to_value(arguments)?)
            .await?;

        if response.result == "success" {
            println!(
                "Successfully updated peer limits: per-torrent={}, global={}",
                per_torrent, global
            );
            Ok(())
        } else {
            Err(anyhow::anyhow!(
                "Failed to set peer limits: {}",
                response.result
            ))
        }
    }

    // NOVA METODA: Postavljanje encryption mode
    pub async fn set_encryption(&mut self, mode: &str) -> anyhow::Result<()> {
        let mut arguments = HashMap::new();
        arguments.insert("encryption", serde_json::Value::String(mode.to_string()));

        let response = self
            .make_request("session-set", serde_json::to_value(arguments)?)
            .await?;

        if response.result == "success" {
            println!("Successfully updated encryption mode: {}", mode);
            Ok(())
        } else {
            Err(anyhow::anyhow!(
                "Failed to set encryption: {}",
                response.result
            ))
        }
    }

    // NOVA METODA: Postavljanje DHT
    pub async fn set_dht(&mut self, enabled: bool) -> anyhow::Result<()> {
        let mut arguments = HashMap::new();
        arguments.insert("dht-enabled", serde_json::Value::Bool(enabled));

        let response = self
            .make_request("session-set", serde_json::to_value(arguments)?)
            .await?;

        if response.result == "success" {
            println!("Successfully updated DHT: {}", enabled);
            Ok(())
        } else {
            Err(anyhow::anyhow!("Failed to set DHT: {}", response.result))
        }
    }

    pub async fn set_pex(&mut self, enabled: bool) -> anyhow::Result<()> {
        let mut arguments = HashMap::new();
        arguments.insert("pex-enabled", serde_json::Value::Bool(enabled));

        let response = self
            .make_request("session-set", serde_json::to_value(arguments)?)
            .await?;

        if response.result == "success" {
            println!("Successfully updated PEX: {}", enabled);
            Ok(())
        } else {
            Err(anyhow::anyhow!("Failed to set PEX: {}", response.result))
        }
    }

    // NOVA METODA: Postavljanje download queue
    pub async fn set_download_queue(&mut self, enabled: bool, size: u32) -> anyhow::Result<()> {
        let mut arguments = HashMap::new();
        arguments.insert("download-queue-enabled", serde_json::Value::Bool(enabled));
        arguments.insert(
            "download-queue-size",
            serde_json::Value::Number(size.into()),
        );

        let response = self
            .make_request("session-set", serde_json::to_value(arguments)?)
            .await?;

        if response.result == "success" {
            println!(
                "✅ Updated download queue: enabled={}, size={}",
                enabled, size
            );
            Ok(())
        } else {
            Err(anyhow::anyhow!(
                "Failed to set download queue: {}",
                response.result
            ))
        }
    }

    // AŽURIRANO: Dodana polja za tracker i file podatke + detaljni podaci za properties
    pub async fn get_torrents(&mut self) -> anyhow::Result<Vec<TorrentInfo>> {
        let mut arguments = HashMap::new();
        arguments.insert(
            "fields",
            serde_json::json!([
                "id",
                "name",
                "status",
                "percentDone",
                "rateDownload",
                "rateUpload",
                "totalSize",
                "downloadedEver",
                "uploadedEver",
                "peers",
                "hashString",
                // Dodajemo tracker i file polja postepeno
                "trackers",
                "trackerStats",
                "files",
                "fileStats",
                "wanted",
                // Error handling
                "error",
                "errorString",
                // Auto-resume labels
                "labels"
            ]),
        );

        let response = self
            .make_request("torrent-get", serde_json::to_value(arguments)?)
            .await?;

        if let Some(args) = response.arguments {
            if let Some(torrents) = args.get("torrents") {
                let torrent_list: Vec<TorrentInfo> = serde_json::from_value(torrents.clone())?;
                Ok(torrent_list)
            } else {
                Ok(vec![])
            }
        } else {
            Ok(vec![])
        }
    }

    // AŽURIRANA METODA: Dodana nova polja za timeline, ETA i SESSION DATA + addedDate + wanted/priorities
    pub async fn get_torrent_details(
        &mut self,
        torrent_id: i32,
    ) -> anyhow::Result<Option<TorrentInfo>> {
        let mut arguments = HashMap::new();
        arguments.insert("ids", serde_json::json!([torrent_id]));
        arguments.insert(
            "fields",
            serde_json::json!([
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
                // Svi detaljni podaci za properties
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
                // DODANA POLJA ZA TIMELINE:
                "dateCreated",
                "addedDate",
                "startDate",
                "activityDate",
                "doneDate",
                "secondsDownloading",
                "secondsSeeding",
                // DODANA POLJA ZA SESSION DATA:
                "downloadedEverSession",
                "uploadedEverSession",
                // Dodatni podaci koji mogu biti korisni
                "downloadDir",
                "comment",
                "creator",
                "bandwidthPriority",
                // Per-torrent speed limits
                "downloadLimit",
                "uploadLimit",
                "downloadLimited",
                "uploadLimited",
                // Auto-resume labels
                "labels",
                // Health / diagnostics
                "metadataPercentComplete",
                "isPrivate",
                "isStalled",
                "error",
                "errorString"
            ]),
        );

        let response = self
            .make_request("torrent-get", serde_json::to_value(arguments)?)
            .await?;

        if let Some(args) = response.arguments {
            if let Some(torrents) = args.get("torrents") {
                let torrent_list: Vec<TorrentInfo> = serde_json::from_value(torrents.clone())?;
                Ok(torrent_list.into_iter().next())
            } else {
                Ok(None)
            }
        } else {
            Ok(None)
        }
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

    // Dodana metoda za brisanje torrenta
    pub async fn remove_torrent(
        &mut self,
        torrent_id: i32,
        delete_local_data: bool,
    ) -> anyhow::Result<()> {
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

    // NOVA METODA: Postavljanje default download direktorijuma
    pub async fn set_download_directory(&mut self, download_dir: &str) -> anyhow::Result<()> {
        let mut arguments = HashMap::new();
        arguments.insert(
            "download-dir",
            serde_json::Value::String(download_dir.to_string()),
        );

        let response = self
            .make_request("session-set", serde_json::to_value(arguments)?)
            .await?;

        if response.result == "success" {
            println!(
                "Successfully updated download directory to: {}",
                download_dir
            );
            Ok(())
        } else {
            Err(anyhow::anyhow!(
                "Failed to set download directory: {}",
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
