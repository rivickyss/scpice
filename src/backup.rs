use std::fs;
use std::path::Path;

use crate::config::AppConfig;
use crate::fs_utils;
use crate::paths::AppPaths;
use crate::preprocess::{self, PreprocessFlags};
use crate::status::{BackupState, SpotifyState};

pub fn backup_apps(app_path: &Path, backup_dir: &Path) -> Result<usize, String> {
    fs_utils::copy_dir(app_path, backup_dir, false, &[".spa"])?;
    let count = fs::read_dir(backup_dir)
        .map_err(|e| format!("Gagal membaca folder backup {}: {e}", backup_dir.display()))?
        .flatten()
        .filter(|e| {
            let p = e.path();
            !p.is_dir() && e.file_name().to_string_lossy().ends_with(".spa")
        })
        .count();
    Ok(count)
}

pub fn extract_backup(backup_dir: &Path, raw_dir: &Path) -> Result<(), String> {
    fs_utils::reset_dir(raw_dir)?;
    for app in ["xpui", "login"] {
        let spa = backup_dir.join(format!("{app}.spa"));
        if !spa.exists() {
            continue;
        }
        println!("  Mengekstrak {app}.spa ...");
        fs_utils::unzip_file(&spa, &raw_dir.join(app))?;
    }
    Ok(())
}

pub fn clear_backup(paths: &AppPaths, cfg: &mut AppConfig) -> Result<(), String> {
    fs_utils::reset_dir(&paths.backup_dir)?;
    fs_utils::reset_dir(&paths.raw_dir)?;
    fs_utils::reset_dir(&paths.themed_dir)?;
    cfg.ini.set("Backup", "version", "");
    cfg.ini.set("Backup", "with", "");
    cfg.save()?;
    println!("[ok] Backup dibersihkan.");
    Ok(())
}

pub fn run_backup(
    paths: &AppPaths,
    cfg: &mut AppConfig,
    spotify_path: &Path,
    spotify_version: &str,
    spicetify_version: &str,
) -> Result<(), String> {
    let app_path = spotify_path.join("Apps");
    let backup_version = cfg.ini.get_str("Backup", "version", "");
    let back_stat = BackupState::get(&paths.backup_dir, &backup_version, spotify_version);
    let spot_stat = SpotifyState::get(&app_path);

    if !back_stat.is_empty() {
        if spot_stat.is_backupable() {
            clear_backup(paths, cfg)?;
        } else {
            return Err(
                "Backup sudah ada tetapi folder Apps Spotify sudah ter-patch. Jalankan `restore` terlebih dahulu atau reinstall Spotify."
                    .to_string(),
            );
        }
    }

    if !spot_stat.is_backupable() {
        return Err(format!(
            "Spotify tidak dalam kondisi stock/mixed ({}). Jalankan `restore` terlebih dahulu atau reinstall Spotify.",
            spot_stat.label()
        ));
    }

    println!("[*] Mem-backup file .spa Spotify...");
    let spa_count = backup_apps(&app_path, &paths.backup_dir)?;
    if spa_count == 0 {
        return Err("Tidak ada file .spa yang ditemukan di folder Apps Spotify.".to_string());
    }
    println!("[ok] {spa_count} file .spa berhasil dibackup.");

    println!("[*] Mengekstrak arsip .spa...");
    extract_backup(&paths.backup_dir, &paths.raw_dir)?;

    let flags = PreprocessFlags {
        disable_sentry: cfg.ini.get_bool("Preprocesses", "disable_sentry", true),
        disable_logging: cfg.ini.get_bool("Preprocesses", "disable_ui_logging", true),
        remove_rtl: cfg.ini.get_bool("Preprocesses", "remove_rtl_rule", true),
        expose_apis: cfg.ini.get_bool("Preprocesses", "expose_apis", true),
        spotify_ver: spotify_version.to_string(),
    };

    println!("[*] Menjalankan preprocessing...");
    preprocess::start(paths, spotify_path, &paths.raw_dir, &flags)?;

    fs_utils::reset_dir(&paths.themed_dir)?;
    fs_utils::copy_dir(&paths.raw_dir, &paths.themed_dir, true, &[".html", ".js", ".css"])?;
    preprocess::start_css(&paths.themed_dir);

    cfg.ini.set("Backup", "version", spotify_version);
    cfg.ini.set("Backup", "with", spicetify_version);
    cfg.save()?;
    println!("[ok] Backup & preprocessing selesai (Spotify {spotify_version}, rules {spicetify_version}).");
    Ok(())
}

pub fn run_restore(
    paths: &AppPaths,
    spotify_path: &Path,
    is_appx: bool,
) -> Result<(), String> {
    let dest = paths.app_dest_path(spotify_path, is_appx);
    let has_spa = fs::read_dir(&paths.backup_dir)
        .map_err(|e| format!("Gagal membaca folder backup: {e}"))?
        .flatten()
        .any(|e| {
            let p = e.path();
            !p.is_dir() && e.file_name().to_string_lossy().ends_with(".spa")
        });
    if !has_spa {
        return Err("Folder backup kosong. Tidak ada file .spa untuk direstore.".to_string());
    }

    println!("[*] Merestore Spotify ke kondisi stock...");
    if dest.exists() {
        fs::remove_dir_all(&dest)
            .map_err(|e| format!("Gagal menghapus {}: {e} (pastikan Spotify sudah ditutup)", dest.display()))?;
    }
    fs_utils::copy_dir(&paths.backup_dir, &dest, false, &[".spa"])?;
    println!("[ok] Spotify berhasil direstore.");
    Ok(())
}
