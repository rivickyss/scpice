use std::env;
use std::fs;
use std::io;
use std::path::Path;
use std::time::Duration;

use serde::Deserialize;

use crate::config::AppConfig;
use crate::fs_utils;
use crate::paths::{self, AppPaths};
use crate::state::{self, AppState};
use crate::status;

const USER_AGENT: &str = concat!("scpice/", env!("CARGO_PKG_VERSION"));
const SPICETIFY_RELEASES_API: &str = "https://api.github.com/repos/spicetify/cli/releases/latest";
pub const OFFICIAL_SPOTIFY_SETUP_URL: &str = "https://download.scdn.co/SpotifySetup.exe";

#[derive(Debug, Deserialize)]
struct GithubRelease {
    tag_name: String,
    #[serde(default)]
    assets: Vec<GithubAsset>,
}

#[derive(Debug, Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
}

#[derive(Debug, Clone)]
pub struct UpdateOutcome {
    pub rules_updated: bool,
    pub rules_version: String,
    pub self_updated: bool,
}

pub fn check_and_sync_spicetify(
    paths: &AppPaths,
    cfg: &AppConfig,
    st: &mut AppState,
    force: bool,
) -> Result<UpdateOutcome, String> {
    let enabled = cfg.ini.get_bool("AutoUpdate", "auto_update_spicetify", true);
    let interval_secs = cfg.ini.get_u64("AutoUpdate", "check_interval_hours", 6) * 3600;
    let sync_official = cfg.ini.get_bool("AutoUpdate", "sync_official_cli", false);
    let self_repo = cfg.ini.get_str("AutoUpdate", "self_update_repo", "");

    let mut outcome = UpdateOutcome {
        rules_updated: false,
        rules_version: st.synced_spicetify_version.clone(),
        self_updated: false,
    };

    if !enabled && !force {
        return Ok(outcome);
    }

    let now = state::now_unix();
    let cooldown_ok = force || interval_secs == 0 || now.saturating_sub(st.last_spicetify_check_unix) >= interval_secs;

    if cooldown_ok {
        match fetch_latest_release(SPICETIFY_RELEASES_API, st.spicetify_release_etag.as_deref()) {
            Ok(FetchResult::NotModified) => {
                st.last_spicetify_check_unix = now;
                let _ = st.save(&paths.state_file);
            }
            Ok(FetchResult::Release(rel, etag)) => {
                let latest = rel.tag_name.trim_start_matches('v').to_string();
                st.last_spicetify_check_unix = now;
                st.latest_known_spicetify_version = Some(latest.clone());
                st.spicetify_release_etag = etag;

                let is_newer = status::is_newer_semver(&latest, &st.synced_spicetify_version);
                let need_sync = is_newer || (force && !paths.cached_css_map().exists());

                if need_sync {
                    if is_newer {
                        println!(
                            "[*] Rilis baru spicetify/cli ditemukan: v{} (lokal: v{}).",
                            latest, st.synced_spicetify_version
                        );
                    } else {
                        println!("[*] Menyinkronkan cache spicetify/cli v{latest}...");
                    }
                    if let Some(asset) = pick_spicetify_archive(&rel.assets) {
                        sync_spicetify_assets(paths, &asset.browser_download_url, &latest, sync_official)?;
                        st.synced_spicetify_version = latest.clone();
                        outcome.rules_updated = true;
                        outcome.rules_version = latest;
                    } else {
                        println!("  [warn] Aset rilis yang cocok tidak ditemukan pada v{latest}.");
                    }
                } else {
                    println!("[ok] Rules Spicetify sudah terbaru (v{}).", st.synced_spicetify_version);
                }
                let _ = st.save(&paths.state_file);
            }
            Err(e) => {
                println!("  [warn] Gagal mengecek rilis spicetify/cli: {e}");
                fs_utils::append_log(&paths.log_file, &format!("spicetify check failed: {e}"));
            }
        }
    }

    if !self_repo.trim().is_empty() {
        let self_cooldown_ok =
            force || interval_secs == 0 || now.saturating_sub(st.last_self_check_unix) >= interval_secs;
        if self_cooldown_ok {
            match check_and_apply_self_update(paths, st, self_repo.trim(), now) {
                Ok(updated) => outcome.self_updated = updated,
                Err(e) => {
                    println!("  [warn] Gagal cek self-update `{self_repo}`: {e}");
                    fs_utils::append_log(&paths.log_file, &format!("self update failed: {e}"));
                }
            }
        }
    }

    Ok(outcome)
}

enum FetchResult {
    NotModified,
    Release(GithubRelease, Option<String>),
}

fn fetch_latest_release(url: &str, etag: Option<&str>) -> Result<FetchResult, String> {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(20))
        .build();
    let mut req = agent
        .get(url)
        .set("User-Agent", USER_AGENT)
        .set("Accept", "application/vnd.github+json");
    if let Some(tag) = etag {
        if !tag.is_empty() {
            req = req.set("If-None-Match", tag);
        }
    }

    let resp = req.call().map_err(|e| format!("HTTP error: {e}"))?;
    if resp.status() == 304 {
        return Ok(FetchResult::NotModified);
    }
    let new_etag = resp.header("etag").map(ToOwned::to_owned);
    let release: GithubRelease = resp
        .into_json()
        .map_err(|e| format!("Gagal parse JSON rilis GitHub: {e}"))?;
    Ok(FetchResult::Release(release, new_etag))
}

fn pick_spicetify_archive(assets: &[GithubAsset]) -> Option<&GithubAsset> {
    let needle = if cfg!(windows) {
        if cfg!(target_arch = "aarch64") {
            "windows-arm64.zip"
        } else if cfg!(target_arch = "x86") {
            "windows-x32.zip"
        } else {
            "windows-x64.zip"
        }
    } else if cfg!(target_os = "macos") {
        if cfg!(target_arch = "aarch64") {
            "darwin-arm64.tar.gz"
        } else {
            "darwin-amd64.tar.gz"
        }
    } else if cfg!(target_arch = "aarch64") {
        "linux-arm64.tar.gz"
    } else {
        "linux-amd64.tar.gz"
    };

    assets.iter().find(|a| a.name.ends_with(needle))
}

fn download_to_file(url: &str, dest: &Path) -> Result<(), String> {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(60))
        .build();
    let resp = agent
        .get(url)
        .set("User-Agent", USER_AGENT)
        .call()
        .map_err(|e| format!("Gagal mengunduh {url}: {e}"))?;
    if resp.status() >= 400 {
        return Err(format!("HTTP {} saat mengunduh {url}", resp.status()));
    }
    let mut reader = resp.into_reader();
    let mut out =
        fs::File::create(dest).map_err(|e| format!("Gagal membuat file {}: {e}", dest.display()))?;
    io::copy(&mut reader, &mut out)
        .map_err(|e| format!("Gagal menyimpan unduhan {}: {e}", dest.display()))?;
    Ok(())
}

fn sync_spicetify_assets(
    paths: &AppPaths,
    download_url: &str,
    version: &str,
    sync_official_cli: bool,
) -> Result<(), String> {
    if !download_url.ends_with(".zip") {
        return Err("Auto-sync arsip saat ini hanya mendukung paket .zip (Windows).".to_string());
    }

    let tmp_zip = env::temp_dir().join(format!("scpice-spicetify-{version}.zip"));
    let staging = paths.cache_dir.join(format!("staging-{version}"));
    let current = paths.cached_current_dir();

    println!("  Mengunduh aset spicetify/cli v{version}...");
    download_to_file(download_url, &tmp_zip)?;

    let _ = fs::remove_dir_all(&staging);
    fs_utils::unzip_file(&tmp_zip, &staging)?;
    let _ = fs::remove_file(&tmp_zip);

    let next_current = paths.cache_dir.join("current-next");
    fs_utils::reset_dir(&next_current)?;

    let css_map_src = staging.join("css-map.json");
    if css_map_src.exists() {
        fs_utils::copy_file_to_dir(&css_map_src, &next_current)?;
    }

    let helper_src = staging.join("jsHelper");
    if helper_src.exists() {
        fs_utils::copy_dir(&helper_src, &next_current.join("jsHelper"), true, &[])?;
    }

    if current.exists() {
        let _ = fs::remove_dir_all(&current);
    }
    fs::rename(&next_current, &current)
        .map_err(|e| format!("Gagal mengaktifkan cache versi baru: {e}"))?;

    if sync_official_cli {
        if let Some(official_dir) = paths::find_official_spicetify_dir() {
            sync_official_binary(&staging, &official_dir)?;
        }
    }

    let _ = fs::remove_dir_all(&staging);
    println!("[ok] Cache css-map.json & jsHelper diperbarui ke v{version}.");
    Ok(())
}

fn sync_official_binary(staging: &Path, official_dir: &Path) -> Result<(), String> {
    let new_exe = staging.join("spicetify.exe");
    if !new_exe.exists() {
        return Ok(());
    }
    let dest_exe = official_dir.join("spicetify.exe");
    let old_exe = official_dir.join("spicetify.exe.old");
    if old_exe.exists() {
        let _ = fs::remove_file(&old_exe);
    }
    if dest_exe.exists() {
        fs::rename(&dest_exe, &old_exe)
            .map_err(|e| format!("Gagal merename spicetify.exe lama: {e}"))?;
    }
    if let Err(e) = fs::copy(&new_exe, &dest_exe) {
        if old_exe.exists() {
            let _ = fs::rename(&old_exe, &dest_exe);
        }
        return Err(format!("Gagal menyalin spicetify.exe baru: {e}"));
    }
    let _ = fs::remove_file(&old_exe);

    let css_map = staging.join("css-map.json");
    if css_map.exists() {
        let _ = fs_utils::copy_file_to_dir(&css_map, official_dir);
    }
    let helper = staging.join("jsHelper");
    if helper.exists() {
        let _ = fs_utils::copy_dir(&helper, &official_dir.join("jsHelper"), true, &[]);
    }
    println!("[ok] spicetify.exe resmi di {} ikut diperbarui.", official_dir.display());
    Ok(())
}

fn check_and_apply_self_update(
    paths: &AppPaths,
    st: &mut AppState,
    repo: &str,
    now: u64,
) -> Result<bool, String> {
    let api_url = format!("https://api.github.com/repos/{repo}/releases/latest");
    match fetch_latest_release(&api_url, st.self_release_etag.as_deref())? {
        FetchResult::NotModified => {
            st.last_self_check_unix = now;
            let _ = st.save(&paths.state_file);
            Ok(false)
        }
        FetchResult::Release(rel, etag) => {
            st.last_self_check_unix = now;
            st.self_release_etag = etag;
            let latest = rel.tag_name.trim_start_matches('v').to_string();
            let current_ver = env!("CARGO_PKG_VERSION");

            if !status::is_newer_semver(&latest, current_ver) {
                let _ = st.save(&paths.state_file);
                return Ok(false);
            }

            let Some(asset) = rel
                .assets
                .iter()
                .find(|a| a.name.to_ascii_lowercase().ends_with(".exe"))
            else {
                let _ = st.save(&paths.state_file);
                return Ok(false);
            };

            let exe = env::current_exe().map_err(|e| format!("Gagal mendeteksi path exe: {e}"))?;
            let exe_new = exe.with_extension("exe.new");
            let exe_old = exe.with_extension("exe.old");
            println!("[*] Mengunduh self-update scpice v{latest}...");
            download_to_file(&asset.browser_download_url, &exe_new)?;

            let _ = fs::remove_file(&exe_old);
            fs::rename(&exe, &exe_old)
                .map_err(|e| format!("Gagal mengganti binary aktif: {e}"))?;
            if let Err(e) = fs::rename(&exe_new, &exe) {
                let _ = fs::rename(&exe_old, &exe);
                return Err(format!("Gagal memasang binary baru: {e}"));
            }
            let _ = st.save(&paths.state_file);
            println!("[ok] scpice diperbarui ke v{latest}. Jalankan ulang untuk memakai versi baru.");
            Ok(true)
        }
    }
}

/// Downloads the official Spotify Desktop stub installer from Spotify's CDN, verifies its
/// Authenticode signature on Windows, runs it, and waits for `Spotify.exe` and `Apps/*.spa`.
pub fn install_official_spotify<F>(mut on_progress: F) -> Result<std::path::PathBuf, String>
where
    F: FnMut(&str),
{
    #[cfg(not(windows))]
    {
        let _ = on_progress;
        return Err("Auto-install SpotifySetup.exe hanya tersedia di Windows.".to_string());
    }

    #[cfg(windows)]
    {
        let setup_path = env::temp_dir().join("scpice-SpotifySetup.exe");
        on_progress("Mengunduh installer resmi Spotify...");
        download_to_file(OFFICIAL_SPOTIFY_SETUP_URL, &setup_path)?;

        let magic = fs::read(&setup_path)
            .map_err(|e| format!("Gagal membaca {}: {e}", setup_path.display()))?;
        if magic.len() < 64 || &magic[0..2] != b"MZ" {
            let _ = fs::remove_file(&setup_path);
            return Err("File unduhan bukan executable Windows yang valid.".to_string());
        }

        on_progress("Memverifikasi tanda tangan digital Spotify...");
        if let Err(e) = verify_spotify_signature(&setup_path) {
            let _ = fs::remove_file(&setup_path);
            return Err(e);
        }

        on_progress("Menjalankan installer resmi Spotify...");
        let status = std::process::Command::new(&setup_path)
            .status()
            .map_err(|e| format!("Gagal menjalankan SpotifySetup.exe: {e}"))?;
        let _ = fs::remove_file(&setup_path);

        if !status.success() {
            return Err(format!(
                "Installer Spotify berakhir dengan kode keluar {:?}.",
                status.code()
            ));
        }

        on_progress("Menunggu instalasi Spotify selesai...");
        for _ in 0..120 {
            if let Some(dir) = paths::find_spotify_path() {
                let apps = dir.join("Apps");
                let has_spa = fs::read_dir(&apps)
                    .ok()
                    .map(|it| {
                        it.flatten()
                            .any(|e| e.file_name().to_string_lossy().ends_with(".spa"))
                    })
                    .unwrap_or(false);
                if dir.join("Spotify.exe").exists() && has_spa {
                    return Ok(dir);
                }
            }
            std::thread::sleep(Duration::from_secs(1));
        }

        Err("Installer selesai, tetapi instalasi Spotify Desktop (%APPDATA%\\Spotify\\Apps\\*.spa) belum ditemukan.".to_string())
    }
}

#[cfg(windows)]
fn verify_spotify_signature(exe_path: &Path) -> Result<(), String> {
    let esc = exe_path.to_string_lossy().replace('\'', "''");
    let script = format!(
        "$sig = Get-AuthenticodeSignature -LiteralPath '{esc}'; \
         Write-Output ($sig.Status.ToString() + '|' + $sig.SignerCertificate.Subject)"
    );
    let mut cmd = std::process::Command::new("powershell.exe");
    cmd.args(["-NoProfile", "-NonInteractive", "-Command", &script]);
    fs_utils::hide_console_window(&mut cmd);
    let out = cmd
        .output()
        .map_err(|e| format!("Gagal memverifikasi tanda tangan digital: {e}"))?;
    let line = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let (status, subject) = line.split_once('|').unwrap_or((&line, ""));
    if status != "Valid" || !subject.to_ascii_lowercase().contains("spotify") {
        return Err(format!(
            "Verifikasi tanda tangan digital gagal (status={status}, signer={subject}). Eksekusi dibatalkan."
        ));
    }
    Ok(())
}
