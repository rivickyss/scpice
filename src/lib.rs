pub mod apply;
pub mod backup;
pub mod color;
pub mod config;
pub mod desktop;
pub mod fs_utils;
pub mod marketplace;
pub mod paths;
pub mod preprocess;
pub mod spotify;
pub mod state;
pub mod status;
pub mod updater;

use std::fs;
use std::path::PathBuf;
use std::thread;
use std::time::Duration;

use config::{AppConfig, IniFile};
use paths::AppPaths;
use state::AppState;
use status::{BackupState, SpotifyState};

pub struct RuntimeContext {
    pub paths: AppPaths,
    pub cfg: AppConfig,
    pub st: AppState,
    pub spotify_path: PathBuf,
    pub prefs_path: PathBuf,
    pub is_appx: bool,
}

#[derive(Debug, Clone)]
pub struct StatusSummary {
    pub scpice_version: String,
    pub rules_version: String,
    pub cache_active: bool,
    pub latest_spicetify: Option<String>,
    pub spotify_path: PathBuf,
    pub is_appx: bool,
    pub spotify_version: String,
    pub spotify_state: String,
    pub backup_state: String,
    pub backup_version: String,
    pub backup_with: String,
    pub current_theme: String,
    pub color_scheme: String,
    pub extensions: String,
    pub custom_apps: String,
    pub spotify_running: bool,
    pub startup_enabled: bool,
    pub shortcuts_installed: bool,
    pub marketplace_backup_keys: usize,
    pub marketplace_backup_exts: usize,
    pub marketplace_backup_source: String,
}

pub fn load_context() -> Result<RuntimeContext, String> {
    let paths = AppPaths::discover()?;
    let mut cfg = AppConfig::load_or_create(paths.config_file.clone())?;
    let st = AppState::load(&paths.state_file);

    let raw_spotify = paths::expand_env_vars(&cfg.ini.get_str("Setting", "spotify_path", ""));
    let raw_prefs = paths::expand_env_vars(&cfg.ini.get_str("Setting", "prefs_path", ""));

    let spotify_path = if !raw_spotify.is_empty() && PathBuf::from(&raw_spotify).join("Apps").exists() {
        PathBuf::from(raw_spotify)
    } else if let Some(found) = paths::find_spotify_path() {
        cfg.ini
            .set("Setting", "spotify_path", &found.to_string_lossy());
        let _ = cfg.save();
        found
    } else {
        return Err(
            "Lokasi instalasi Spotify tidak ditemukan. Atur `spotify_path` di config-xpui.ini."
                .to_string(),
        );
    };

    let prefs_path = if !raw_prefs.is_empty() && PathBuf::from(&raw_prefs).exists() {
        PathBuf::from(raw_prefs)
    } else if let Some(found) = paths::find_prefs_path() {
        cfg.ini
            .set("Setting", "prefs_path", &found.to_string_lossy());
        let _ = cfg.save();
        found
    } else {
        spotify_path.join("prefs")
    };

    let is_appx = paths::is_appx_path(&spotify_path);
    Ok(RuntimeContext {
        paths,
        cfg,
        st,
        spotify_path,
        prefs_path,
        is_appx,
    })
}

pub fn resolve_spotify_version(spotify_path: &PathBuf, prefs_path: &PathBuf) -> Result<String, String> {
    spotify::get_spotify_version(spotify_path, prefs_path).ok_or_else(|| {
        "Tidak dapat membaca versi Spotify (Spotify.exe maupun file prefs).".to_string()
    })
}

pub fn status_summary() -> Result<StatusSummary, String> {
    let ctx = load_context()?;
    let spotify_ver = spotify::get_spotify_version(&ctx.spotify_path, &ctx.prefs_path)
        .unwrap_or_else(|| "(tidak diketahui)".to_string());
    let app_dest = ctx.paths.app_dest_path(&ctx.spotify_path, ctx.is_appx);
    let spot_stat = SpotifyState::get(&app_dest);
    let backup_ver = ctx.cfg.ini.get_str("Backup", "version", "");
    let backup_with = ctx.cfg.ini.get_str("Backup", "with", "");
    let back_stat = BackupState::get(&ctx.paths.backup_dir, &backup_ver, &spotify_ver);
    let (mp_keys, mp_exts, mp_source) = marketplace::load_active_backup(&ctx.paths, &ctx.cfg)
        .map(|(src, entries)| {
            (
                entries.len(),
                marketplace::count_installed_extensions(&entries),
                src.label().to_string(),
            )
        })
        .unwrap_or((0, 0, String::new()));

    Ok(StatusSummary {
        scpice_version: env!("CARGO_PKG_VERSION").to_string(),
        rules_version: ctx.st.synced_spicetify_version.clone(),
        cache_active: ctx.paths.cached_css_map().exists(),
        latest_spicetify: ctx.st.latest_known_spicetify_version.clone(),
        spotify_path: ctx.spotify_path,
        is_appx: ctx.is_appx,
        spotify_version: spotify_ver,
        spotify_state: spot_stat.label().to_string(),
        backup_state: back_stat.label().to_string(),
        backup_version: backup_ver,
        backup_with,
        current_theme: ctx.cfg.ini.get_str("Setting", "current_theme", ""),
        color_scheme: ctx.cfg.ini.get_str("Setting", "color_scheme", ""),
        extensions: ctx.cfg.ini.get_str("AdditionalOptions", "extensions", ""),
        custom_apps: ctx.cfg.ini.get_str("AdditionalOptions", "custom_apps", ""),
        spotify_running: spotify::is_spotify_running(),
        startup_enabled: desktop::is_startup_installed(),
        shortcuts_installed: desktop::shortcuts_installed(),
        marketplace_backup_keys: mp_keys,
        marketplace_backup_exts: mp_exts,
        marketplace_backup_source: mp_source,
    })
}

pub fn list_themes(paths: &AppPaths) -> Vec<String> {
    let mut names = Vec::new();
    for dir in [
        Some(paths.themes_dir.clone()),
        Some(paths.exe_dir.join("Themes")),
        paths::find_official_spicetify_dir().map(|d| d.join("Themes")),
    ]
    .into_iter()
    .flatten()
    {
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            if entry.path().is_dir() {
                let name = entry.file_name().to_string_lossy().to_string();
                if !names.iter().any(|n: &String| n == &name) {
                    names.push(name);
                }
            }
        }
    }
    names.sort();
    names
}

pub fn list_color_schemes(paths: &AppPaths, theme_name: &str) -> Vec<String> {
    if theme_name.trim().is_empty() {
        return Vec::new();
    }
    let color_ini = paths.theme_dir(theme_name).join("color.ini");
    let Ok(ini) = IniFile::load(&color_ini) else {
        return Vec::new();
    };
    let mut names = ini.section_names();
    names.sort();
    names
}

pub fn run_auto<F>(
    launch_after: bool,
    extra_spotify_args: &[String],
    force_check: bool,
    quiet_if_clean: bool,
    no_kill: bool,
    mut on_progress: F,
) -> Result<bool, String>
where
    F: FnMut(&str),
{
    let mut ctx = load_context()?;
    let auto_spotify = ctx.cfg.ini.get_bool("AutoUpdate", "auto_update_spotify", true);

    if ctx.is_appx && !quiet_if_clean {
        println!("[warn] Spotify Microsoft Store terdeteksi. Disarankan memakai installer desktop dari spotify.com.");
    }

    let update_out =
        updater::check_and_sync_spicetify(&ctx.paths, &ctx.cfg, &mut ctx.st, force_check)?;
    let target_rules = update_out.rules_version.clone();

    let spotify_ver = resolve_spotify_version(&ctx.spotify_path, &ctx.prefs_path)?;
    let app_dest = ctx.paths.app_dest_path(&ctx.spotify_path, ctx.is_appx);
    let spot_stat = SpotifyState::get(&app_dest);
    let backup_ver = ctx.cfg.ini.get_str("Backup", "version", "");
    let backup_with = ctx.cfg.ini.get_str("Backup", "with", "");
    let back_stat = BackupState::get(&ctx.paths.backup_dir, &backup_ver, &spotify_ver);

    let rules_mismatch = backup_with != target_rules;
    let needs_backup = back_stat.is_empty() || back_stat.is_outdated() || rules_mismatch;
    let needs_apply = needs_backup || !spot_stat.is_applied() || update_out.rules_updated;

    let was_running = spotify::is_spotify_running();
    let mut patched = false;

    if auto_spotify && (needs_backup || needs_apply) {
        on_progress(&format!(
            "Memperbarui Spicetify (Spotify {spotify_ver}, rules v{target_rules})..."
        ));
        if !quiet_if_clean {
            println!(
                "[*] Perubahan terdeteksi (Spotify: {spotify_ver} / {}, Backup: {}, rules: {backup_with} -> {target_rules}).",
                spot_stat.label(),
                back_stat.label()
            );
        }

        if was_running && !no_kill {
            on_progress("Menutup Spotify sementara untuk proses patch...");
            spotify::kill_spotify()?;
        }

        if needs_backup {
            let current_apps_stat = SpotifyState::get(&ctx.spotify_path.join("Apps"));
            if current_apps_stat.is_applied() && !back_stat.is_empty() {
                on_progress("Merestore file Spotify sebelum backup ulang...");
                backup::run_restore(&ctx.paths, &ctx.spotify_path, ctx.is_appx)?;
            } else if current_apps_stat.is_stock() || current_apps_stat.is_mixed() {
                // Spotify baru saja update dan file .spa sudah kembali.
            } else if back_stat.is_empty() {
                return Err(
                    "Spotify sudah ter-patch tanpa backup .spa. Reinstall Spotify terlebih dahulu agar scpice bisa membuat backup bersih."
                        .to_string(),
                );
            }
            on_progress("Mem-backup & memproses file .spa Spotify...");
            backup::run_backup(
                &ctx.paths,
                &mut ctx.cfg,
                &ctx.spotify_path,
                &spotify_ver,
                &target_rules,
            )?;
        }

        on_progress("Menerapkan tema, extension, dan custom app...");
        apply::run_apply(
            &ctx.paths,
            &ctx.cfg,
            &ctx.st,
            &ctx.spotify_path,
            ctx.is_appx,
            &spotify_ver,
            &target_rules,
        )?;
        ctx.st.last_spotify_version = Some(spotify_ver.clone());
        ctx.st.last_failed_spotify_version = None;
        let _ = ctx.st.save(&ctx.paths.state_file);
        fs_utils::append_log(
            &ctx.paths.log_file,
            &format!("Auto-patch OK: Spotify {spotify_ver}, rules {target_rules}"),
        );
        patched = true;
    } else if !quiet_if_clean {
        println!("[ok] Semua sudah sinkron (Spotify {spotify_ver}, rules {target_rules}).");
    }

    if launch_after {
        let should_launch = !was_running || patched || !extra_spotify_args.is_empty();
        if should_launch {
            on_progress("Membuka Spotify...");
            let mut flags = ctx.cfg.ini.get_pipe_list("Setting", "spotify_launch_flags");
            flags.extend(extra_spotify_args.iter().cloned());
            let devtools = ctx.cfg.ini.get_bool("Setting", "always_enable_devtools", false);
            spotify::start_spotify(&ctx.spotify_path, &app_dest, ctx.is_appx, &flags, devtools)?;
            if !quiet_if_clean {
                println!("[ok] Spotify diluncurkan.");
            }
        }
    }

    Ok(patched)
}

pub fn run_watch(quiet: bool) -> Result<(), String> {
    let ctx = load_context()?;
    let poll_secs = ctx.cfg.ini.get_u64("AutoUpdate", "watch_interval_secs", 5).max(2);
    let check_hours = ctx.cfg.ini.get_u64("AutoUpdate", "check_interval_hours", 6);
    let restart_on_update = ctx.cfg.ini.get_bool("AutoUpdate", "restart_on_update", true);

    if !quiet {
        println!(
            "[*] scpice watcher aktif (poll file: {poll_secs}s, cek GitHub: {check_hours}j, restart_on_update: {}).",
            if restart_on_update { "ya" } else { "tidak" }
        );
        println!("    Tekan Ctrl+C untuk berhenti.");
    }

    let mut last_fp = spotify::spotify_file_fingerprint(&ctx.spotify_path, &ctx.prefs_path);
    let mut last_github_check = 0u64;
    let mut retry_after = 0u64;

    loop {
        let now = state::now_unix();
        let fp = spotify::spotify_file_fingerprint(&ctx.spotify_path, &ctx.prefs_path);
        let app_dest = ctx.paths.app_dest_path(&ctx.spotify_path, ctx.is_appx);
        let spot_stat = SpotifyState::get(&app_dest);
        let github_due = check_hours > 0 && now.saturating_sub(last_github_check) >= check_hours * 3600;

        let fp_changed = fp != last_fp;
        if fp_changed {
            retry_after = 0;
        }
        let needs_check = fp_changed
            || github_due
            || ((spot_stat.is_stock() || spot_stat.is_mixed()) && now >= retry_after);

        if needs_check {
            if fp_changed {
                thread::sleep(Duration::from_secs(3));
            }
            let was_running = spotify::is_spotify_running();
            let launch_after = restart_on_update && was_running;
            match run_auto(launch_after, &[], false, quiet, false, |_| {}) {
                Ok(_) => {
                    retry_after = 0;
                }
                Err(e) => {
                    retry_after = state::now_unix() + 300;
                    if !quiet {
                        eprintln!("[warn] Auto-update gagal (coba lagi dalam 5 menit): {e}");
                    }
                    fs_utils::append_log(&ctx.paths.log_file, &format!("watch auto error: {e}"));
                }
            }
            last_fp = spotify::spotify_file_fingerprint(&ctx.spotify_path, &ctx.prefs_path);
            if github_due {
                last_github_check = now;
            }
        }

        thread::sleep(Duration::from_secs(poll_secs));
    }
}
