use std::env;
use std::fs::{self, OpenOptions};
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::Duration;

use crate::config::read_spotify_prefs_version;
use crate::fs_utils;
use crate::paths;

pub fn get_spotify_version(spotify_path: &Path, prefs_path: &Path) -> Option<String> {
    if let Some(exe_ver) = read_spotify_exe_version(spotify_path) {
        if let Some(prefs_ver) = read_spotify_prefs_version(prefs_path) {
            if crate::status::versions_match(&prefs_ver, &exe_ver) {
                return Some(prefs_ver);
            }
        }
        return Some(exe_ver);
    }
    read_spotify_prefs_version(prefs_path)
}

pub fn read_spotify_exe_version(spotify_path: &Path) -> Option<String> {
    let exe = spotify_path.join("Spotify.exe");
    if !exe.exists() {
        return None;
    }
    let data = fs::read(&exe).ok()?;
    parse_pe_fixed_file_version(&data)
}

/// Scans a Windows PE binary for `VS_VERSION_INFO` (UTF-16LE) followed by `VS_FIXEDFILEINFO`
/// signature `0xFEEF04BD` to extract the 4-part FileVersion without spawning PowerShell.
pub fn parse_pe_fixed_file_version(data: &[u8]) -> Option<String> {
    const MARKER: &[u8] = &[
        b'V', 0, b'S', 0, b'_', 0, b'V', 0, b'E', 0, b'R', 0, b'S', 0, b'I', 0, b'O', 0, b'N', 0,
        b'_', 0, b'I', 0, b'N', 0, b'F', 0, b'O', 0, 0, 0,
    ];
    const SIG: [u8; 4] = [0xBD, 0x04, 0xEF, 0xFE];

    let mut pos = 0usize;
    while pos + MARKER.len() + 24 < data.len() {
        let rel = data[pos..].windows(MARKER.len()).position(|w| w == MARKER)?;
        let after = pos + rel + MARKER.len();
        let search_end = (after + 16).min(data.len().saturating_sub(24));
        if search_end >= after {
            for offset in after..=search_end {
                if data[offset..offset + 4] == SIG {
                    let ms = u32::from_le_bytes(data[offset + 8..offset + 12].try_into().ok()?);
                    let ls = u32::from_le_bytes(data[offset + 12..offset + 16].try_into().ok()?);
                    let major = ms >> 16;
                    let minor = ms & 0xFFFF;
                    let build = ls >> 16;
                    let rev = ls & 0xFFFF;
                    return Some(format!("{major}.{minor}.{build}.{rev}"));
                }
            }
        }
        pos = after;
    }
    None
}

pub fn is_spotify_running() -> bool {
    #[cfg(windows)]
    {
        let mut cmd = Command::new("tasklist");
        cmd.args(["/FI", "ImageName eq Spotify.exe", "/NH"]);
        fs_utils::hide_console_window(&mut cmd);
        let Ok(out) = cmd.output() else {
            return false;
        };
        String::from_utf8_lossy(&out.stdout)
            .to_ascii_lowercase()
            .contains("spotify.exe")
    }
    #[cfg(not(windows))]
    {
        Command::new("pgrep")
            .args(["-x", "spotify"])
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    }
}

pub fn kill_spotify() -> Result<(), String> {
    if !is_spotify_running() {
        return Ok(());
    }
    println!("[*] Menutup Spotify sementara untuk proses patch...");
    #[cfg(windows)]
    {
        let mut cmd = Command::new("taskkill");
        cmd.args(["/F", "/IM", "Spotify.exe"]);
        fs_utils::hide_console_window(&mut cmd);
        let _ = cmd.output();
    }
    #[cfg(not(windows))]
    {
        let _ = Command::new("pkill").args(["-x", "spotify"]).output();
    }

    for _ in 0..20 {
        if !is_spotify_running() {
            thread::sleep(Duration::from_millis(250));
            return Ok(());
        }
        thread::sleep(Duration::from_millis(200));
    }
    Ok(())
}

pub fn start_spotify(
    spotify_path: &Path,
    app_dest_path: &Path,
    is_appx: bool,
    launch_flags: &[String],
    always_enable_devtools: bool,
) -> Result<(), String> {
    if always_enable_devtools {
        if let Err(e) = enable_devtools() {
            println!("  [warn] {e}");
        }
    }

    #[cfg(windows)]
    {
        if is_appx {
            let local = env::var("LOCALAPPDATA")
                .map_err(|_| "LOCALAPPDATA tidak ditemukan".to_string())?;
            let exe = PathBuf::from(local)
                .join("Microsoft")
                .join("WindowsApps")
                .join("Spotify.exe");
            let mut cmd = Command::new(exe);
            cmd.arg(format!("--app-directory={}", app_dest_path.display()));
            for f in launch_flags {
                cmd.arg(f);
            }
            cmd.spawn()
                .map_err(|e| format!("Gagal menjalankan Spotify AppX: {e}"))?;
        } else {
            let exe = spotify_path.join("Spotify.exe");
            let mut cmd = Command::new(&exe);
            for f in launch_flags {
                cmd.arg(f);
            }
            cmd.spawn()
                .map_err(|e| format!("Gagal menjalankan {}: {e}", exe.display()))?;
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = (app_dest_path, is_appx);
        let exe = spotify_path.join("spotify");
        let mut cmd = Command::new(exe);
        for f in launch_flags {
            cmd.arg(f);
        }
        cmd.spawn()
            .map_err(|e| format!("Gagal menjalankan Spotify: {e}"))?;
        Ok(())
    }
}

pub fn enable_devtools() -> Result<(), String> {
    let bnk_path = find_offline_bnk()
        .ok_or_else(|| "File offline.bnk tidak ditemukan. Jalankan Spotify terlebih dahulu.".to_string())?;
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(&bnk_path)
        .map_err(|e| format!("Gagal membuka {}: {e}", bnk_path.display()))?;
    let data = fs::read(&bnk_path)
        .map_err(|e| format!("Gagal membaca {}: {e}", bnk_path.display()))?;

    let marker = b"app-developer";
    let first = data
        .windows(marker.len())
        .position(|w| w == marker)
        .ok_or_else(|| "Marker `app-developer` tidak ditemukan di offline.bnk".to_string())?;
    let last = data
        .windows(marker.len())
        .rposition(|w| w == marker)
        .ok_or_else(|| "Marker `app-developer` kedua tidak ditemukan di offline.bnk".to_string())?;

    let off1 = (first + 14) as u64;
    let off2 = (last + 15) as u64;
    if off2 >= data.len() as u64 {
        return Err("Offset offline.bnk di luar batas file".to_string());
    }

    file.seek(SeekFrom::Start(off1))
        .map_err(|e| format!("Seek error: {e}"))?;
    file.write_all(&[50u8])
        .map_err(|e| format!("Write error: {e}"))?;
    file.seek(SeekFrom::Start(off2))
        .map_err(|e| format!("Seek error: {e}"))?;
    file.write_all(&[50u8])
        .map_err(|e| format!("Write error: {e}"))?;

    println!("[ok] DevTools diaktifkan di {}.", bnk_path.display());
    Ok(())
}

fn find_offline_bnk() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        if let Ok(local) = env::var("LOCALAPPDATA") {
            let p = PathBuf::from(local).join("Spotify").join("offline.bnk");
            if p.exists() {
                return Some(p);
            }
        }
        if paths::win_appx_path().is_some() {
            if let Some(prefs) = paths::win_appx_prefs() {
                if let Some(dir) = prefs.parent() {
                    let p = dir.join("offline.bnk");
                    if p.exists() {
                        return Some(p);
                    }
                }
            }
        }
        None
    }
    #[cfg(not(windows))]
    {
        let home = env::var("HOME").ok()?;
        let p = PathBuf::from(home).join(".cache/spotify/offline.bnk");
        if p.exists() {
            Some(p)
        } else {
            None
        }
    }
}

pub fn spotify_file_fingerprint(spotify_path: &Path, prefs_path: &Path) -> String {
    let exe_meta = fs::metadata(spotify_path.join("Spotify.exe")).ok();
    let spa_meta = fs::metadata(spotify_path.join("Apps").join("xpui.spa")).ok();
    let prefs_meta = fs::metadata(prefs_path).ok();

    let fmt_meta = |m: Option<fs::Metadata>| -> String {
        match m {
            Some(md) => {
                let len = md.len();
                let mt = md
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                format!("{len}:{mt}")
            }
            None => "none".to_string(),
        }
    };

    format!(
        "exe={};spa={};prefs={}",
        fmt_meta(exe_meta),
        fmt_meta(spa_meta),
        fmt_meta(prefs_meta)
    )
}
