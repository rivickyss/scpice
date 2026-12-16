use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::paths;

#[derive(Debug, Clone)]
enum SectionLine {
    CommentOrBlank(String),
    Entry { key: String, value: String },
}

#[derive(Debug, Clone)]
struct Section {
    name: String,
    lines: Vec<SectionLine>,
}

#[derive(Debug, Clone)]
pub struct IniFile {
    preamble: Vec<String>,
    sections: Vec<Section>,
}

impl IniFile {
    pub fn empty() -> Self {
        Self {
            preamble: Vec::new(),
            sections: Vec::new(),
        }
    }

    pub fn parse(content: &str) -> Self {
        let content = content.strip_prefix('\u{feff}').unwrap_or(content);
        let mut ini = Self::empty();
        let mut current_section: Option<usize> = None;

        for raw_line in content.lines() {
            let line = raw_line.trim_end_matches('\r');
            let trimmed = line.trim();

            if trimmed.is_empty() || trimmed.starts_with(';') || trimmed.starts_with('#') {
                match current_section {
                    Some(idx) => ini.sections[idx]
                        .lines
                        .push(SectionLine::CommentOrBlank(line.to_string())),
                    None => ini.preamble.push(line.to_string()),
                }
                continue;
            }

            if trimmed.starts_with('[') && trimmed.ends_with(']') && trimmed.len() >= 2 {
                let sec_name = trimmed[1..trimmed.len() - 1].trim().to_string();
                let idx = ini.ensure_section(&sec_name);
                current_section = Some(idx);
                continue;
            }

            if let Some((raw_key, raw_val)) = line.split_once('=') {
                let key = raw_key.trim().to_string();
                let value = raw_val.trim().to_string();
                let idx = match current_section {
                    Some(i) => i,
                    None => {
                        let i = ini.ensure_section("");
                        current_section = Some(i);
                        i
                    }
                };
                ini.set_in_section(idx, &key, &value);
            } else {
                match current_section {
                    Some(idx) => ini.sections[idx]
                        .lines
                        .push(SectionLine::CommentOrBlank(line.to_string())),
                    None => ini.preamble.push(line.to_string()),
                }
            }
        }

        ini
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let content =
            fs::read_to_string(path).map_err(|e| format!("Gagal membaca {}: {e}", path.display()))?;
        Ok(Self::parse(&content))
    }

    pub fn serialize(&self) -> String {
        let mut out = String::new();
        for line in &self.preamble {
            out.push_str(line);
            out.push_str("\r\n");
        }

        for (i, sec) in self.sections.iter().enumerate() {
            if !sec.name.is_empty() {
                if i > 0 || !self.preamble.is_empty() {
                    out.push_str("\r\n");
                }
                out.push('[');
                out.push_str(&sec.name);
                out.push_str("]\r\n");
            }

            let max_key_len = sec
                .lines
                .iter()
                .filter_map(|l| match l {
                    SectionLine::Entry { key, .. } => Some(key.len()),
                    SectionLine::CommentOrBlank(_) => None,
                })
                .max()
                .unwrap_or(0);

            for item in &sec.lines {
                match item {
                    SectionLine::CommentOrBlank(s) => {
                        out.push_str(s);
                        out.push_str("\r\n");
                    }
                    SectionLine::Entry { key, value } => {
                        out.push_str(key);
                        for _ in key.len()..max_key_len {
                            out.push(' ');
                        }
                        out.push_str(" = ");
                        out.push_str(value);
                        out.push_str("\r\n");
                    }
                }
            }
        }

        out
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Gagal membuat folder {}: {e}", parent.display()))?;
        }
        let data = self.serialize();
        let tmp = path.with_extension("ini.tmp");
        fs::write(&tmp, data.as_bytes())
            .map_err(|e| format!("Gagal menulis {}: {e}", tmp.display()))?;
        fs::rename(&tmp, path).map_err(|e| {
            let _ = fs::remove_file(&tmp);
            format!("Gagal memindahkan {} ke {}: {e}", tmp.display(), path.display())
        })
    }

    fn ensure_section(&mut self, name: &str) -> usize {
        if let Some(idx) = self.sections.iter().position(|s| s.name == name) {
            idx
        } else {
            self.sections.push(Section {
                name: name.to_string(),
                lines: Vec::new(),
            });
            self.sections.len() - 1
        }
    }

    fn set_in_section(&mut self, idx: usize, key: &str, value: &str) {
        if let Some(SectionLine::Entry { value: v, .. }) =
            self.sections[idx].lines.iter_mut().find(|l| match l {
                SectionLine::Entry { key: k, .. } => k == key,
                SectionLine::CommentOrBlank(_) => false,
            })
        {
            *v = value.to_string();
        } else {
            self.sections[idx].lines.push(SectionLine::Entry {
                key: key.to_string(),
                value: value.to_string(),
            });
        }
    }

    pub fn has_section(&self, name: &str) -> bool {
        self.sections.iter().any(|s| s.name == name)
    }

    pub fn has_key(&self, section: &str, key: &str) -> bool {
        self.get_opt(section, key).is_some()
    }

    pub fn get_opt(&self, section: &str, key: &str) -> Option<&str> {
        let sec = self.sections.iter().find(|s| s.name == section)?;
        sec.lines.iter().find_map(|l| match l {
            SectionLine::Entry { key: k, value } if k == key => Some(value.as_str()),
            _ => None,
        })
    }

    pub fn get_str(&self, section: &str, key: &str, default: &str) -> String {
        self.get_opt(section, key)
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| default.to_string())
    }

    pub fn get_bool(&self, section: &str, key: &str, default: bool) -> bool {
        match self.get_opt(section, key) {
            Some(v) => match v.trim().to_ascii_lowercase().as_str() {
                "1" | "true" | "yes" | "on" => true,
                "0" | "false" | "no" | "off" | "" => false,
                _ => default,
            },
            None => default,
        }
    }

    pub fn get_u64(&self, section: &str, key: &str, default: u64) -> u64 {
        self.get_opt(section, key)
            .and_then(|v| v.trim().parse::<u64>().ok())
            .unwrap_or(default)
    }

    pub fn get_pipe_list(&self, section: &str, key: &str) -> Vec<String> {
        let raw = self.get_str(section, key, "");
        raw.split('|')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .collect()
    }

    pub fn set(&mut self, section: &str, key: &str, value: &str) {
        let idx = self.ensure_section(section);
        self.set_in_section(idx, key, value);
    }

    pub fn section_names(&self) -> Vec<String> {
        self.sections
            .iter()
            .filter(|s| !s.name.is_empty())
            .map(|s| s.name.clone())
            .collect()
    }

    pub fn section_entries(&self, section: &str) -> Vec<(String, String)> {
        let Some(sec) = self.sections.iter().find(|s| s.name == section) else {
            return Vec::new();
        };
        sec.lines
            .iter()
            .filter_map(|l| match l {
                SectionLine::Entry { key, value } => Some((key.clone(), value.clone())),
                SectionLine::CommentOrBlank(_) => None,
            })
            .collect()
    }

    pub fn section_map(&self, section: &str) -> HashMap<String, String> {
        self.section_entries(section).into_iter().collect()
    }
}

pub fn default_config_layout() -> Vec<(&'static str, Vec<(&'static str, &'static str)>)> {
    vec![
        (
            "Setting",
            vec![
                ("spotify_path", ""),
                ("prefs_path", ""),
                ("current_theme", ""),
                ("color_scheme", ""),
                ("inject_theme_js", "1"),
                ("inject_css", "1"),
                ("replace_colors", "1"),
                ("overwrite_assets", "0"),
                ("spotify_launch_flags", ""),
                ("check_spicetify_update", "1"),
                ("always_enable_devtools", "0"),
            ],
        ),
        (
            "Preprocesses",
            vec![
                ("disable_sentry", "1"),
                ("disable_ui_logging", "1"),
                ("remove_rtl_rule", "1"),
                ("expose_apis", "1"),
            ],
        ),
        (
            "AdditionalOptions",
            vec![
                ("extensions", ""),
                ("custom_apps", ""),
                ("sidebar_config", "0"),
                ("home_config", "1"),
                ("experimental_features", "1"),
            ],
        ),
        ("Patch", vec![]),
        (
            "AutoUpdate",
            vec![
                ("auto_update_spicetify", "1"),
                ("auto_update_spotify", "1"),
                ("check_interval_hours", "6"),
                ("watch_interval_secs", "5"),
                ("restart_on_update", "1"),
                ("self_update_repo", ""),
                ("sync_official_cli", "0"),
                ("marketplace_backup_file", ""),
                ("use_bundled_marketplace_backup", "1"),
            ],
        ),
    ]
}

pub struct AppConfig {
    pub path: PathBuf,
    pub ini: IniFile,
}

impl AppConfig {
    pub fn load_or_create(path: PathBuf) -> Result<Self, String> {
        if !path.exists() {
            let mut ini = IniFile::empty();
            let spotify_path = paths::find_spotify_path().unwrap_or_default();
            let prefs_path = paths::find_prefs_path().unwrap_or_default();

            for (sec, keys) in default_config_layout() {
                ini.ensure_section(sec);
                for (k, v) in keys {
                    let val = match (sec, k) {
                        ("Setting", "spotify_path") => spotify_path.to_string_lossy().to_string(),
                        ("Setting", "prefs_path") => prefs_path.to_string_lossy().to_string(),
                        _ => v.to_string(),
                    };
                    ini.set(sec, k, &val);
                }
            }
            let backup_idx = ini.ensure_section("Backup");
            ini.sections[backup_idx]
                .lines
                .push(SectionLine::CommentOrBlank("; DO NOT CHANGE!".to_string()));
            ini.set("Backup", "version", "");
            ini.set("Backup", "with", "");

            ini.save(&path)?;
            println!("[ok] File konfigurasi default dibuat: {}", path.display());
            return Ok(Self { path, ini });
        }

        let mut ini = IniFile::load(&path)?;
        let mut changed = false;

        for (sec, keys) in default_config_layout() {
            if !ini.has_section(sec) {
                ini.ensure_section(sec);
                changed = true;
            }
            for (k, v) in keys {
                if !ini.has_key(sec, k) {
                    ini.set(sec, k, v);
                    changed = true;
                }
            }
        }
        if !ini.has_section("Backup") {
            ini.set("Backup", "version", "");
            ini.set("Backup", "with", "");
            changed = true;
        }

        if changed {
            ini.save(&path)?;
        }

        Ok(Self { path, ini })
    }

    pub fn save(&self) -> Result<(), String> {
        self.ini.save(&self.path)
    }

    pub fn resolve_key_section(key: &str) -> Option<&'static str> {
        for (sec, keys) in default_config_layout() {
            if keys.iter().any(|(k, _)| *k == key) {
                return Some(sec);
            }
        }
        None
    }
}

pub fn read_spotify_prefs_version(prefs_path: &Path) -> Option<String> {
    let raw = fs::read_to_string(prefs_path).ok()?;
    let content = raw.strip_prefix('\u{feff}').unwrap_or(&raw);
    for line in content.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("app.last-launched-version") {
            if let Some(val) = rest.trim_start().strip_prefix('=') {
                let cleaned = val.trim().trim_matches('"').trim_matches('\'');
                if !cleaned.is_empty() {
                    return Some(cleaned.to_string());
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ini_preserves_inline_semicolons_and_equals() {
        let raw = "[Patch]\r\nfoo_find_1 = a=b;c#d\r\nfoo_repl_1 = x=y\r\n";
        let ini = IniFile::parse(raw);
        assert_eq!(ini.get_str("Patch", "foo_find_1", ""), "a=b;c#d");
        assert_eq!(ini.get_str("Patch", "foo_repl_1", ""), "x=y");
    }

    #[test]
    fn ini_handles_utf8_bom() {
        let raw = "\u{feff}[dark]\r\nmain = 1e1e2e\r\nbutton = 89b4fa\r\n";
        let ini = IniFile::parse(raw);
        assert_eq!(ini.get_str("dark", "main", ""), "1e1e2e");
        assert_eq!(ini.get_str("dark", "button", ""), "89b4fa");
    }

    #[test]
    fn parse_quoted_prefs_version() {
        let tmp = std::env::temp_dir().join("scpice_test_prefs");
        fs::write(&tmp, "app.last-launched-version=\"1.3.13.2972.g6a2b09afd11e\"\n").unwrap();
        let ver = read_spotify_prefs_version(&tmp);
        let _ = fs::remove_file(&tmp);
        assert_eq!(ver.as_deref(), Some("1.3.13.2972.g6a2b09afd11e"));
    }
}
