use serde::{Deserialize, Serialize};
use std::path::PathBuf;

// `serde(default)`: polje koje fali u config.json (npr. nova opcija posle nadogradnje)
// dobija podrazumevanu vrednost — ranije je jedno polje koje fali bacalo CEO config
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    // Ograničenja brzine
    pub max_download_speed: u32,      // KB/s, 0 = unlimited
    pub max_upload_speed: u32,        // KB/s, 0 = unlimited
    pub download_speed_enabled: bool, // Da li je ograničenje downloada uključeno
    pub upload_speed_enabled: bool,   // Da li je ograničenje uploada uključeno
    /// Which directions (download, upload) were limited before "No limit" was chosen;
    /// none = the limits were never used
    pub limited_before: (bool, bool),

    // UI podešavanja
    pub window_width: i32,
    pub window_height: i32,
    pub theme: String, // "light", "dark", "auto"

    // Transmission podešavanja
    pub transmission_url: String,

    // Network podešavanja
    pub dht_enabled: bool,
    #[serde(default = "default_pex_enabled")]
    pub pex_enabled: bool,

    // Ostala podešavanja
    pub download_dir: PathBuf,

    // Sort podešavanja
    #[serde(default = "default_sort_criteria")]
    pub sort_criteria: String, // "name", "progress", "size", etc.
    #[serde(default = "default_sort_direction")]
    pub sort_direction: String, // "asc", "desc"

    // Interakcija: da li se properties otvara na single klik (default false = dupli klik)
    #[serde(default)]
    pub single_click_open: bool,

    /// Izgled bočne trake: "classic" (Properties u dijalogu) ili "tabs" (Properties u tabovima)
    #[serde(default = "default_sidebar_layout")]
    pub sidebar_layout: String,

    /// Dugme Classic / Tabs u zaglavlju; bez njega se izgled menja samo u podešavanjima
    #[serde(default = "default_true")]
    pub show_layout_button: bool,

    /// Pločice iznad liste: brzine, kad je sve gotovo, danas (umesto Session Speed u traci)
    #[serde(default = "default_true")]
    pub show_tiles: bool,

    /// „What to fix“: trackeri i port koje korisnik ne želi više da vidi (`fixes::Step::Hide`)
    pub hidden_problems: Vec<String>,

    /// Zatvaranje prozora: false = izlaz, true = aplikacija ostaje u tray-u
    pub close_to_tray: bool,

    /// Sklopljene sekcije liste (`section_rank`) — za sada samo Windows verzija
    #[serde(default)]
    pub collapsed_sections: Vec<u8>,

    /// Add Torrent: choose the files before the download starts (Windows)
    #[serde(default = "default_true")]
    pub choose_files_on_add: bool,

    /// Torrent sites, opened next to the list
    pub sites: Vec<crate::sites::Site>,
    /// The one that opens first (the last one used)
    pub last_site: String,
    /// Tabs that open with the panel every time, on the page they were pinned on
    pub pinned_tabs: Vec<crate::sites::Tab>,
    /// Width of the panel with the site
    pub site_panel_width: i32,
}

fn default_sidebar_layout() -> String {
    crate::layout::SidebarLayout::Classic.key().to_string()
}

fn default_true() -> bool {
    true
}

fn default_pex_enabled() -> bool {
    true
}

fn default_sort_criteria() -> String {
    "name".to_string()
}

fn default_sort_direction() -> String {
    "asc".to_string()
}

/// Podrazumevana adresa daemona. U Flatpak-u port 9092: Flatpak je samostalna instalacija
/// (svoj daemon i torrenti), a mreža je zajednička sa sistemom — na 9091 bi našao
/// native daemon (Torrenter, transmission-gtk …) i prikazao njegove torrente.
/// Windows: isto 9092 — sopstveni daemon pored instaliranog Transmission-a (koji je na 9091).
pub fn default_transmission_url() -> String {
    let own = cfg!(windows) || std::path::Path::new("/.flatpak-info").exists();
    let port = if own { 9092 } else { 9091 };
    format!("http://localhost:{}/transmission/rpc", port)
}

// Trenutna adresa Transmission RPC-a — jedno mesto za celu aplikaciju.
// Postavlja se iz config-a pri startu i kad se promeni u Preferences.
static TRANSMISSION_URL: std::sync::RwLock<String> = std::sync::RwLock::new(String::new());

/// Adresa Transmission RPC-a (iz config-a; default localhost:9091)
pub fn transmission_url() -> String {
    let url = TRANSMISSION_URL.read().map(|u| u.clone()).unwrap_or_default();
    if url.trim().is_empty() {
        default_transmission_url()
    } else {
        url
    }
}

pub fn set_transmission_url(url: &str) {
    if let Ok(mut u) = TRANSMISSION_URL.write() {
        *u = url.trim().to_string();
    }
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            max_download_speed: 1000,      // Default 1000 KB/s
            max_upload_speed: 100,         // Default 100 KB/s
            download_speed_enabled: false, // Disabled by default
            upload_speed_enabled: false,   // Disabled by default
            limited_before: (false, false),
            window_width: 920,
            window_height: 700,
            theme: "auto".to_string(), // Default na Auto (prati sistem)
            transmission_url: default_transmission_url(),
            dht_enabled: true, // Enabled by default
            pex_enabled: true, // Enabled by default
            download_dir: dirs::download_dir().unwrap_or_else(|| PathBuf::from("./downloads")),
            sort_criteria: "name".to_string(),
            sort_direction: "asc".to_string(),
            single_click_open: false, // Default: properties na dupli klik
            sidebar_layout: default_sidebar_layout(),
            show_layout_button: true,
            show_tiles: true,
            hidden_problems: Vec::new(),
            close_to_tray: false,
            collapsed_sections: Vec::new(),
            choose_files_on_add: true,
            sites: Vec::new(),
            last_site: String::new(),
            pinned_tabs: Vec::new(),
            site_panel_width: 760,
        }
    }
}

impl AppConfig {
    pub fn load() -> anyhow::Result<Self> {
        let config_path = Self::config_path();

        if config_path.exists() {
            match std::fs::read_to_string(&config_path) {
                Ok(content) => {
                    match serde_json::from_str::<Self>(&content) {
                        Ok(config) => return Ok(config),
                        Err(e) => {
                            eprintln!("Greška pri parsiranju config-a: {}", e);
                            // Pokušaj da učitaš stari format i migriraš ga
                            if let Ok(mut old_config) =
                                serde_json::from_str::<serde_json::Value>(&content)
                            {
                                let obj = old_config.as_object_mut().unwrap();

                                // Dodaj nedostajuće polje transmission_url
                                if !obj.contains_key("transmission_url") {
                                    obj.insert(
                                        "transmission_url".to_string(),
                                        serde_json::Value::String(
                                            default_transmission_url(),
                                        ),
                                    );
                                }

                                // Dodaj nova polja za enable/disable logiku
                                if !obj.contains_key("download_speed_enabled") {
                                    obj.insert(
                                        "download_speed_enabled".to_string(),
                                        serde_json::Value::Bool(false),
                                    );
                                }
                                if !obj.contains_key("upload_speed_enabled") {
                                    obj.insert(
                                        "upload_speed_enabled".to_string(),
                                        serde_json::Value::Bool(false),
                                    );
                                }
                                if !obj.contains_key("dht_enabled") {
                                    obj.insert(
                                        "dht_enabled".to_string(),
                                        serde_json::Value::Bool(true),
                                    );
                                }
                                if !obj.contains_key("pex_enabled") {
                                    obj.insert(
                                        "pex_enabled".to_string(),
                                        serde_json::Value::Bool(true),
                                    );
                                }

                                // Dodaj theme polje
                                if !obj.contains_key("theme") {
                                    obj.insert(
                                        "theme".to_string(),
                                        serde_json::Value::String("auto".to_string()),
                                    );
                                }

                                // ISPRAVKA: Dodaj sort polja sa default vrednostima
                                if !obj.contains_key("sort_criteria") {
                                    obj.insert(
                                        "sort_criteria".to_string(),
                                        serde_json::Value::String("name".to_string()),
                                    );
                                }
                                if !obj.contains_key("sort_direction") {
                                    obj.insert(
                                        "sort_direction".to_string(),
                                        serde_json::Value::String("asc".to_string()),
                                    );
                                }

                                // Pokušaj ponovo da parsiraš
                                if let Ok(migrated_config) =
                                    serde_json::from_value::<Self>(old_config)
                                {
                                    let _ = migrated_config.save(); // Sačuvaj migrirani config
                                    return Ok(migrated_config);
                                }
                            }
                        }
                    }
                }
                Err(e) => eprintln!("Greška pri čitanju config-a: {}", e),
            }
        }

        // Fallback na default config i sačuvaj ga
        let default_config = Self::default();
        let _ = default_config.save(); // Sačuvaj default config
        Ok(default_config)
    }

    pub fn save(&self) -> anyhow::Result<()> {
        let config_path = Self::config_path();

        // Kreiraj direktorijum ako ne postoji
        if let Some(parent) = config_path.parent() {
            std::fs::create_dir_all(parent)?;
        }

        let json = serde_json::to_string_pretty(self)?;
        std::fs::write(&config_path, json)?;

        println!("Config sačuvan u: {:?}", config_path);
        Ok(())
    }

    /// ~/.config/torrenter/config.json (Windows: %APPDATA%\torrenter\config.json)
    pub fn config_path() -> PathBuf {
        dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("torrenter")
            .join("config.json")
    }
}

#[cfg(test)]
mod tests {
    use super::AppConfig;

    #[test]
    fn missing_fields_keep_the_rest() {
        // Samo dva polja — ostala dobijaju podrazumevane vrednosti, postojeća ostaju
        let cfg: AppConfig =
            serde_json::from_str(r#"{ "theme": "dark", "max_upload_speed": 77 }"#).unwrap();
        assert_eq!(cfg.theme, "dark");
        assert_eq!(cfg.max_upload_speed, 77);
        assert_eq!(cfg.transmission_url, AppConfig::default().transmission_url);
    }
}
