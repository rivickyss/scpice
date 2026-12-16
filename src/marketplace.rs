use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::config::AppConfig;
use crate::paths::AppPaths;
use crate::state::AppState;

pub const DEFAULT_BACKUP_FILENAME: &str = "marketplace-backup.json";
pub const SEED_EXTENSION_FILENAME: &str = "scpice-marketplace-seed.js";
pub const BUNDLED_DEFAULT_BACKUP_JSON: &str =
    include_str!("../assets/default-marketplace-backup.json");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackupSource {
    ExternalFile,
    BundledDefault,
}

impl BackupSource {
    pub fn label(self) -> &'static str {
        match self {
            Self::ExternalFile => "file impor",
            Self::BundledDefault => "bawaan bundled",
        }
    }
}

/// Loads a Spicetify Marketplace JSON backup export (a flat JSON object mapping
/// `marketplace:*` keys to string values). Strips UTF-8 BOM if present.
pub fn load_and_validate_backup(path: &Path) -> Result<BTreeMap<String, String>, String> {
    let raw = fs::read_to_string(path)
        .map_err(|e| format!("Gagal membaca backup Marketplace {}: {e}", path.display()))?;
    parse_and_validate_backup(&raw)
}

pub fn parse_and_validate_backup(raw: &str) -> Result<BTreeMap<String, String>, String> {
    let clean = raw.strip_prefix('\u{feff}').unwrap_or(raw).trim();
    let val: serde_json::Value = serde_json::from_str(clean)
        .map_err(|e| format!("File backup Marketplace bukan JSON valid: {e}"))?;
    let obj = val
        .as_object()
        .ok_or_else(|| "File backup Marketplace harus berupa objek JSON key-value.".to_string())?;

    let mut filtered = BTreeMap::new();
    for (k, v) in obj {
        if !k.starts_with("marketplace:") {
            continue;
        }
        let s = v.as_str().ok_or_else(|| {
            format!("Nilai untuk key `{k}` di backup Marketplace harus berupa string.")
        })?;
        filtered.insert(k.clone(), s.to_string());
    }

    if filtered.is_empty() {
        return Err(
            "Tidak ada key berawalan `marketplace:` yang ditemukan di file backup.".to_string(),
        );
    }

    Ok(filtered)
}

pub fn count_installed_extensions(entries: &BTreeMap<String, String>) -> usize {
    entries
        .get("marketplace:installed-extensions")
        .and_then(|s| serde_json::from_str::<Vec<String>>(s).ok())
        .map(|v| v.len())
        .unwrap_or(0)
}

pub fn resolve_backup_path(paths: &AppPaths, cfg: &AppConfig) -> Option<PathBuf> {
    let configured = cfg.ini.get_str("AutoUpdate", "marketplace_backup_file", "");
    if !configured.trim().is_empty() {
        let p = PathBuf::from(crate::paths::expand_env_vars(configured.trim()));
        if p.is_file() {
            return Some(p);
        }
    }
    let default_path = paths.config_dir.join(DEFAULT_BACKUP_FILENAME);
    if default_path.is_file() {
        return Some(default_path);
    }
    None
}

pub fn load_active_backup(
    paths: &AppPaths,
    cfg: &AppConfig,
) -> Option<(BackupSource, BTreeMap<String, String>)> {
    if let Some(p) = resolve_backup_path(paths, cfg) {
        if let Ok(entries) = load_and_validate_backup(&p) {
            return Some((BackupSource::ExternalFile, entries));
        }
    }
    if cfg
        .ini
        .get_bool("AutoUpdate", "use_bundled_marketplace_backup", true)
    {
        if let Ok(entries) = parse_and_validate_backup(BUNDLED_DEFAULT_BACKUP_JSON) {
            return Some((BackupSource::BundledDefault, entries));
        }
    }
    None
}

pub fn import_backup(
    paths: &AppPaths,
    cfg: &mut AppConfig,
    st: &mut AppState,
    source_path: &Path,
) -> Result<(PathBuf, usize, usize), String> {
    let entries = load_and_validate_backup(source_path)?;
    let key_count = entries.len();
    let ext_count = count_installed_extensions(&entries);

    let dest = paths.config_dir.join(DEFAULT_BACKUP_FILENAME);
    let normalized = serde_json::to_string_pretty(&entries)
        .map_err(|e| format!("Gagal serialisasi backup Marketplace: {e}"))?;
    let tmp = dest.with_extension("json.tmp");
    fs::write(&tmp, normalized.as_bytes())
        .map_err(|e| format!("Gagal menulis {}: {e}", tmp.display()))?;
    fs::rename(&tmp, &dest).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("Gagal menyimpan {}: {e}", dest.display())
    })?;

    cfg.ini
        .set("AutoUpdate", "marketplace_backup_file", &dest.to_string_lossy());
    cfg.ini
        .set("AutoUpdate", "use_bundled_marketplace_backup", "1");
    cfg.save()?;

    st.marketplace_seed_rev = st.marketplace_seed_rev.saturating_add(1);
    st.save(&paths.state_file)?;

    Ok((dest, key_count, ext_count))
}

pub fn clear_backup(paths: &AppPaths, cfg: &mut AppConfig) -> Result<(), String> {
    let default_path = paths.config_dir.join(DEFAULT_BACKUP_FILENAME);
    if default_path.exists() {
        fs::remove_file(&default_path)
            .map_err(|e| format!("Gagal menghapus {}: {e}", default_path.display()))?;
    }
    cfg.ini.set("AutoUpdate", "marketplace_backup_file", "");
    cfg.ini
        .set("AutoUpdate", "use_bundled_marketplace_backup", "0");
    cfg.save()?;
    Ok(())
}

pub fn generate_seed_js(entries: &BTreeMap<String, String>, rev: u64) -> Result<String, String> {
    let data_json = serde_json::to_string(entries)
        .map_err(|e| format!("Gagal membuat data seed JSON: {e}"))?;
    let hash_hex = format!("{rev:x}-{:016x}", fnv1a_64(data_json.as_bytes()));

    Ok(format!(
        r#"(() => {{
  const HASH = "{hash_hex}";
  const MARKER = "scpice:marketplace-seed-hash";
  const DATA = {data_json};
  try {{
    if (window.localStorage.getItem(MARKER) !== HASH) {{
      for (const [k, v] of Object.entries(DATA)) {{
        if (k.startsWith("marketplace:") && typeof v === "string") {{
          window.localStorage.setItem(k, v);
        }}
      }}
      window.localStorage.setItem(MARKER, HASH);
    }}
  }} catch (err) {{
    console.error("[scpice] gagal menerapkan backup marketplace:", err);
  }}
}})();
"#
    ))
}

pub fn write_seed_if_configured(
    paths: &AppPaths,
    cfg: &AppConfig,
    st: &AppState,
    app_dest: &Path,
) -> Result<bool, String> {
    let seed_dest = app_dest
        .join("xpui")
        .join("extensions")
        .join(SEED_EXTENSION_FILENAME);

    let Some((_source, entries)) = load_active_backup(paths, cfg) else {
        if seed_dest.exists() {
            let _ = fs::remove_file(&seed_dest);
        }
        let _ = ensure_seed_script_tag(app_dest, false);
        return Ok(false);
    };

    let js = generate_seed_js(&entries, st.marketplace_seed_rev)?;
    if let Some(parent) = seed_dest.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Gagal membuat folder {}: {e}", parent.display()))?;
    }
    fs::write(&seed_dest, js.as_bytes())
        .map_err(|e| format!("Gagal menulis {}: {e}", seed_dest.display()))?;
    ensure_seed_script_tag(app_dest, true)?;
    Ok(true)
}

pub fn remove_seed_from_applied(app_dest: &Path) {
    let seed_dest = app_dest
        .join("xpui")
        .join("extensions")
        .join(SEED_EXTENSION_FILENAME);
    if seed_dest.exists() {
        let _ = fs::remove_file(&seed_dest);
    }
    let _ = ensure_seed_script_tag(app_dest, false);
}

pub fn ensure_seed_script_tag(app_dest: &Path, present: bool) -> Result<(), String> {
    let index_html = app_dest.join("xpui").join("index.html");
    if !index_html.is_file() {
        return Ok(());
    }
    let tag = format!("<script src='extensions/{SEED_EXTENSION_FILENAME}'></script>\n");
    crate::fs_utils::modify_file(&index_html, |orig| {
        let stripped = orig.replace(&tag, "");
        if !present {
            return stripped;
        }
        if let Some(pos) = stripped.find("<script defer src='extensions/") {
            let mut out = String::with_capacity(stripped.len() + tag.len());
            out.push_str(&stripped[..pos]);
            out.push_str(&tag);
            out.push_str(&stripped[pos..]);
            out
        } else if let Some(pos) = stripped.find("</body>") {
            let mut out = String::with_capacity(stripped.len() + tag.len());
            out.push_str(&stripped[..pos]);
            out.push_str(&tag);
            out.push_str(&stripped[pos..]);
            out
        } else {
            stripped
        }
    })?;
    Ok(())
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_valid_marketplace_backup_and_filters_keys() {
        let sample = "\u{feff}{\"marketplace:installed-extensions\":\"[\\\"marketplace:installed:spicetify/cli/Extensions/trashbin.js\\\"]\",\"marketplace:local-theme\":\"marketplace\",\"other:key\":\"ignored\"}";
        let entries = parse_and_validate_backup(sample).unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(count_installed_extensions(&entries), 1);
        assert!(!entries.contains_key("other:key"));
    }

    #[test]
    fn rejects_invalid_or_empty_backup() {
        assert!(parse_and_validate_backup("not json").is_err());
        assert!(parse_and_validate_backup("[]").is_err());
        assert!(parse_and_validate_backup("{\"foo\":\"bar\"}").is_err());
        assert!(parse_and_validate_backup("{\"marketplace:tabs\":123}").is_err());
    }

    #[test]
    fn bundled_default_backup_is_valid_and_excludes_adblock() {
        let entries = parse_and_validate_backup(BUNDLED_DEFAULT_BACKUP_JSON).unwrap();
        assert_eq!(count_installed_extensions(&entries), 12);
        assert!(!BUNDLED_DEFAULT_BACKUP_JSON.to_ascii_lowercase().contains("adblock"));
    }

    #[test]
    fn seed_js_contains_marker_and_rev_hash() {
        let mut m = BTreeMap::new();
        m.insert("marketplace:local-theme".to_string(), "marketplace".to_string());
        let js1 = generate_seed_js(&m, 1).unwrap();
        let js2 = generate_seed_js(&m, 2).unwrap();
        assert!(js1.contains("scpice:marketplace-seed-hash"));
        assert!(js1.contains("\"marketplace:local-theme\":\"marketplace\""));
        assert_ne!(js1, js2);
    }
}
