use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

pub const BUNDLED_SPICETIFY_VERSION: &str = "2.46.7";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppState {
    #[serde(default = "default_spicetify_ver")]
    pub synced_spicetify_version: String,
    #[serde(default)]
    pub latest_known_spicetify_version: Option<String>,
    #[serde(default)]
    pub spicetify_release_etag: Option<String>,
    #[serde(default)]
    pub last_spicetify_check_unix: u64,
    #[serde(default)]
    pub self_release_etag: Option<String>,
    #[serde(default)]
    pub last_self_check_unix: u64,
    #[serde(default)]
    pub last_spotify_version: Option<String>,
    #[serde(default)]
    pub last_failed_spotify_version: Option<String>,
    #[serde(default)]
    pub marketplace_seed_rev: u64,
}

fn default_spicetify_ver() -> String {
    BUNDLED_SPICETIFY_VERSION.to_string()
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            synced_spicetify_version: BUNDLED_SPICETIFY_VERSION.to_string(),
            latest_known_spicetify_version: None,
            spicetify_release_etag: None,
            last_spicetify_check_unix: 0,
            self_release_etag: None,
            last_self_check_unix: 0,
            last_spotify_version: None,
            last_failed_spotify_version: None,
            marketplace_seed_rev: 0,
        }
    }
}

impl AppState {
    pub fn load(path: &Path) -> Self {
        fs::read_to_string(path)
            .ok()
            .and_then(|s| {
                let clean = s.strip_prefix('\u{feff}').unwrap_or(&s);
                serde_json::from_str::<Self>(clean).ok()
            })
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Gagal membuat folder state {}: {e}", parent.display()))?;
        }
        let body = serde_json::to_string_pretty(self)
            .map_err(|e| format!("Gagal serialisasi state JSON: {e}"))?;
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, body.as_bytes())
            .map_err(|e| format!("Gagal menulis {}: {e}", tmp.display()))?;
        fs::rename(&tmp, path).map_err(|e| {
            let _ = fs::remove_file(&tmp);
            format!("Gagal memindahkan {} ke {}: {e}", tmp.display(), path.display())
        })
    }
}

pub fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}
