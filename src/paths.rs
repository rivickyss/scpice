use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone)]
pub struct AppPaths {
    pub config_dir: PathBuf,
    pub config_file: PathBuf,
    pub backup_dir: PathBuf,
    pub raw_dir: PathBuf,
    pub themed_dir: PathBuf,
    pub themes_dir: PathBuf,
    pub extensions_dir: PathBuf,
    pub custom_apps_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub state_file: PathBuf,
    pub log_file: PathBuf,
    pub exe_dir: PathBuf,
}

impl AppPaths {
    pub fn discover() -> Result<Self, String> {
        let config_dir = get_spicetify_config_dir()?;
        let state_root = get_spicetify_state_dir(&config_dir);
        let exe_dir = env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(Path::to_path_buf))
            .unwrap_or_else(|| PathBuf::from("."));

        let paths = Self {
            config_file: config_dir.join("config-xpui.ini"),
            backup_dir: state_root.join("Backup"),
            raw_dir: state_root.join("Extracted").join("Raw"),
            themed_dir: state_root.join("Extracted").join("Themed"),
            themes_dir: config_dir.join("Themes"),
            extensions_dir: config_dir.join("Extensions"),
            custom_apps_dir: config_dir.join("CustomApps"),
            cache_dir: state_root.join("scpice-cache"),
            state_file: state_root.join("scpice-state.json"),
            log_file: state_root.join("scpice.log"),
            config_dir,
            exe_dir,
        };

        for dir in [
            &paths.config_dir,
            &paths.backup_dir,
            &paths.raw_dir,
            &paths.themed_dir,
            &paths.themes_dir,
            &paths.extensions_dir,
            &paths.custom_apps_dir,
            &paths.cache_dir,
        ] {
            fs::create_dir_all(dir)
                .map_err(|e| format!("Gagal membuat folder {}: {e}", dir.display()))?;
        }

        Ok(paths)
    }

    pub fn theme_dir(&self, name: &str) -> PathBuf {
        let user_dir = self.themes_dir.join(name);
        if user_dir.exists() {
            return user_dir;
        }
        let exe_theme = self.exe_dir.join("Themes").join(name);
        if exe_theme.exists() {
            return exe_theme;
        }
        if let Some(official) = find_official_spicetify_dir() {
            let p = official.join("Themes").join(name);
            if p.exists() {
                return p;
            }
        }
        user_dir
    }

    pub fn find_extension(&self, name: &str) -> Option<PathBuf> {
        let p = self.extensions_dir.join(name);
        if p.exists() {
            return Some(p);
        }
        let p2 = self.exe_dir.join("Extensions").join(name);
        if p2.exists() {
            return Some(p2);
        }
        if let Some(official) = find_official_spicetify_dir() {
            let p3 = official.join("Extensions").join(name);
            if p3.exists() {
                return Some(p3);
            }
        }
        None
    }

    pub fn find_custom_app(&self, name: &str) -> Option<PathBuf> {
        for base in [
            Some(self.custom_apps_dir.clone()),
            Some(self.exe_dir.join("CustomApps")),
            find_official_spicetify_dir().map(|d| d.join("CustomApps")),
        ]
        .into_iter()
        .flatten()
        {
            let folder = base.join(name);
            if folder.exists() {
                if let Some(sub) = find_custom_app_subfolder(&folder) {
                    return Some(sub);
                }
                return Some(folder);
            }
        }
        None
    }

    pub fn cached_current_dir(&self) -> PathBuf {
        self.cache_dir.join("current")
    }

    pub fn cached_css_map(&self) -> PathBuf {
        self.cached_current_dir().join("css-map.json")
    }

    pub fn cached_js_helper(&self, name: &str) -> PathBuf {
        self.cached_current_dir().join("jsHelper").join(name)
    }

    pub fn app_dest_path(&self, spotify_path: &Path, is_appx: bool) -> PathBuf {
        if is_appx {
            self.config_dir.join("AppX")
        } else {
            spotify_path.join("Apps")
        }
    }
}

fn find_custom_app_subfolder(folder: &Path) -> Option<PathBuf> {
    if folder.join("index.js").exists() {
        return Some(folder.to_path_buf());
    }
    let entries = fs::read_dir(folder).ok()?;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            if p.join("index.js").exists() {
                return Some(p);
            }
            if let Some(sub) = find_custom_app_subfolder(&p) {
                return Some(sub);
            }
        }
    }
    None
}

fn get_spicetify_config_dir() -> Result<PathBuf, String> {
    if let Ok(val) = env::var("SPICETIFY_CONFIG") {
        if !val.trim().is_empty() {
            return Ok(PathBuf::from(val));
        }
    }
    #[cfg(windows)]
    {
        let appdata = env::var("APPDATA")
            .map_err(|_| "Environment variable APPDATA tidak ditemukan".to_string())?;
        Ok(PathBuf::from(appdata).join("spicetify"))
    }
    #[cfg(not(windows))]
    {
        if let Ok(xdg) = env::var("XDG_CONFIG_HOME") {
            if !xdg.is_empty() {
                return Ok(PathBuf::from(xdg).join("spicetify"));
            }
        }
        let home = env::var("HOME").map_err(|_| "Environment variable HOME tidak ditemukan".to_string())?;
        Ok(PathBuf::from(home).join(".config").join("spicetify"))
    }
}

fn get_spicetify_state_dir(config_dir: &Path) -> PathBuf {
    if let Ok(val) = env::var("SPICETIFY_STATE") {
        if !val.trim().is_empty() {
            return PathBuf::from(val);
        }
    }
    #[cfg(windows)]
    {
        config_dir.to_path_buf()
    }
    #[cfg(not(windows))]
    {
        if let Ok(xdg) = env::var("XDG_STATE_HOME") {
            if !xdg.is_empty() {
                return PathBuf::from(xdg).join("spicetify");
            }
        }
        env::var("HOME")
            .map(|h| PathBuf::from(h).join(".local").join("state").join("spicetify"))
            .unwrap_or_else(|_| config_dir.to_path_buf())
    }
}

pub fn find_official_spicetify_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        let local = env::var("LOCALAPPDATA").ok()?;
        let p = PathBuf::from(local).join("spicetify");
        if p.exists() {
            return Some(p);
        }
    }
    None
}

pub fn expand_env_vars(input: &str) -> String {
    let mut vars: Vec<(String, String)> = env::vars()
        .filter(|(k, _)| !k.is_empty())
        .collect();
    vars.sort_by(|a, b| b.0.len().cmp(&a.0.len()));

    let mut out = input.to_string();
    for (k, v) in vars {
        let needle = format!("${k}");
        if out.contains(&needle) {
            out = out.replace(&needle, &v);
        }
        #[cfg(windows)]
        {
            let pct = format!("%{k}%");
            if out.contains(&pct) {
                out = out.replace(&pct, &v);
            }
        }
    }
    out
}

pub fn find_spotify_path() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        if let Ok(appdata) = env::var("APPDATA") {
            let p = PathBuf::from(appdata).join("Spotify");
            if p.join("Spotify.exe").exists() {
                return Some(p);
            }
        }
        win_appx_path()
    }
    #[cfg(not(windows))]
    {
        for p in [
            "/opt/spotify",
            "/usr/share/spotify",
            "/usr/share/spotify-client",
        ] {
            let pb = PathBuf::from(p);
            if pb.join("Apps").exists() {
                return Some(pb);
            }
        }
        None
    }
}

pub fn find_prefs_path() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        if let Ok(appdata) = env::var("APPDATA") {
            let p = PathBuf::from(appdata).join("Spotify").join("prefs");
            if p.exists() {
                return Some(p);
            }
        }
        win_appx_prefs()
    }
    #[cfg(not(windows))]
    {
        let home = env::var("HOME").ok()?;
        let p = PathBuf::from(home).join(".config/spotify/prefs");
        if p.exists() {
            Some(p)
        } else {
            None
        }
    }
}

pub fn is_appx_path(spotify_path: &Path) -> bool {
    let s = spotify_path.to_string_lossy().to_ascii_lowercase();
    s.contains("windowsapps") && s.contains("spotifyab")
}

#[cfg(windows)]
pub fn win_appx_path() -> Option<PathBuf> {
    let mut cmd = Command::new("powershell.exe");
    cmd.args([
        "-NoProfile",
        "-NonInteractive",
        "-Command",
        r#"(Get-AppxPackage | Where-Object -Property Name -Eq "SpotifyAB.SpotifyMusic").InstallLocation"#,
    ]);
    crate::fs_utils::hide_console_window(&mut cmd);
    let out = cmd.output().ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if s.is_empty() {
        None
    } else {
        Some(PathBuf::from(s))
    }
}

#[cfg(windows)]
pub fn win_appx_prefs() -> Option<PathBuf> {
    let mut cmd = Command::new("powershell.exe");
    cmd.args([
        "-NoProfile",
        "-NonInteractive",
        "-Command",
        r#"(Get-AppxPackage | Where-Object -Property Name -Match "^SpotifyAB").PackageFamilyName"#,
    ]);
    crate::fs_utils::hide_console_window(&mut cmd);
    let out = cmd.output().ok()?;
    if !out.status.success() {
        return None;
    }
    let family = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if family.is_empty() {
        return None;
    }
    let local = env::var("LOCALAPPDATA").ok()?;
    let p = PathBuf::from(local)
        .join("Packages")
        .join(family)
        .join("LocalState")
        .join("Spotify")
        .join("prefs");
    if p.exists() {
        Some(p)
    } else {
        None
    }
}

#[cfg(not(windows))]
pub fn win_appx_path() -> Option<PathBuf> {
    None
}

#[cfg(not(windows))]
pub fn win_appx_prefs() -> Option<PathBuf> {
    None
}
