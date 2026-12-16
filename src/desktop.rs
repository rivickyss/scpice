use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::fs_utils;

pub const APP_SHORTCUT_NAME: &str = "Spotify (scpice).lnk";
pub const MANAGER_SHORTCUT_NAME: &str = "scpice Manager.lnk";
pub const STARTUP_REG_VALUE: &str = "ScpiceAutoUpdate";

pub fn find_app_exe() -> Result<PathBuf, String> {
    let current = env::current_exe().map_err(|e| format!("Gagal membaca path exe: {e}"))?;
    let name = current
        .file_name()
        .map(|n| n.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if name == "scpice-app.exe" {
        return Ok(current);
    }
    if let Some(dir) = current.parent() {
        let sibling = dir.join("scpice-app.exe");
        if sibling.exists() {
            return Ok(sibling);
        }
    }
    Ok(current)
}

#[cfg(windows)]
fn desktop_dir() -> Option<PathBuf> {
    let mut cmd = Command::new("powershell.exe");
    cmd.args([
        "-NoProfile",
        "-NonInteractive",
        "-Command",
        "[Environment]::GetFolderPath('Desktop')",
    ]);
    fs_utils::hide_console_window(&mut cmd);
    let out = cmd.output().ok()?;
    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if s.is_empty() {
        None
    } else {
        Some(PathBuf::from(s))
    }
}

#[cfg(windows)]
fn start_menu_programs_dir() -> Option<PathBuf> {
    let appdata = env::var("APPDATA").ok()?;
    Some(
        PathBuf::from(appdata)
            .join("Microsoft")
            .join("Windows")
            .join("Start Menu")
            .join("Programs"),
    )
}

#[cfg(windows)]
pub fn shortcut_paths() -> Vec<PathBuf> {
    let mut list = Vec::new();
    if let Some(d) = desktop_dir() {
        list.push(d.join(APP_SHORTCUT_NAME));
    }
    if let Some(sm) = start_menu_programs_dir() {
        list.push(sm.join(APP_SHORTCUT_NAME));
        list.push(sm.join(MANAGER_SHORTCUT_NAME));
    }
    list
}

#[cfg(not(windows))]
pub fn shortcut_paths() -> Vec<PathBuf> {
    Vec::new()
}

pub fn shortcuts_installed() -> bool {
    let paths = shortcut_paths();
    !paths.is_empty() && paths.iter().any(|p| p.exists())
}

#[cfg(windows)]
fn create_lnk(
    lnk_path: &Path,
    target_exe: &Path,
    args: &str,
    icon_source: &Path,
    description: &str,
) -> Result<(), String> {
    let esc = |s: &str| s.replace('\'', "''");
    let work_dir = target_exe
        .parent()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default();
    let script = format!(
        "$ws = New-Object -ComObject WScript.Shell; \
         $sc = $ws.CreateShortcut('{}'); \
         $sc.TargetPath = '{}'; \
         $sc.Arguments = '{}'; \
         $sc.WorkingDirectory = '{}'; \
         $sc.IconLocation = '{},0'; \
         $sc.Description = '{}'; \
         $sc.Save()",
        esc(&lnk_path.to_string_lossy()),
        esc(&target_exe.to_string_lossy()),
        esc(args),
        esc(&work_dir),
        esc(&icon_source.to_string_lossy()),
        esc(description),
    );

    let mut cmd = Command::new("powershell.exe");
    cmd.args(["-NoProfile", "-NonInteractive", "-Command", &script]);
    fs_utils::hide_console_window(&mut cmd);
    let out = cmd
        .output()
        .map_err(|e| format!("Gagal membuat shortcut {}: {e}", lnk_path.display()))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(format!(
            "Gagal membuat shortcut {}: {}",
            lnk_path.display(),
            stderr.trim()
        ));
    }
    Ok(())
}

pub fn install_shortcuts(spotify_path: &Path) -> Result<Vec<PathBuf>, String> {
    #[cfg(windows)]
    {
        let app_exe = find_app_exe()?;
        let spotify_exe = spotify_path.join("Spotify.exe");
        let icon_src = if spotify_exe.exists() {
            spotify_exe.as_path()
        } else {
            app_exe.as_path()
        };

        let mut created = Vec::new();
        if let Some(d) = desktop_dir() {
            let p = d.join(APP_SHORTCUT_NAME);
            create_lnk(
                &p,
                &app_exe,
                "",
                icon_src,
                "Spotify dengan Spicetify dan auto-update (scpice)",
            )?;
            created.push(p);
        }
        if let Some(sm) = start_menu_programs_dir() {
            fs::create_dir_all(&sm).ok();
            let app_lnk = sm.join(APP_SHORTCUT_NAME);
            create_lnk(
                &app_lnk,
                &app_exe,
                "",
                icon_src,
                "Spotify dengan Spicetify dan auto-update (scpice)",
            )?;
            created.push(app_lnk);

            let mgr_lnk = sm.join(MANAGER_SHORTCUT_NAME);
            create_lnk(
                &mgr_lnk,
                &app_exe,
                "--panel",
                icon_src,
                "Panel kontrol scpice untuk tema, update, dan startup Spotify",
            )?;
            created.push(mgr_lnk);
        }
        Ok(created)
    }
    #[cfg(not(windows))]
    {
        let _ = spotify_path;
        Err("Shortcut Windows hanya tersedia di Windows.".to_string())
    }
}

pub fn uninstall_shortcuts() -> Result<usize, String> {
    let mut removed = 0usize;
    for p in shortcut_paths() {
        if p.exists() {
            fs::remove_file(&p)
                .map_err(|e| format!("Gagal menghapus shortcut {}: {e}", p.display()))?;
            removed += 1;
        }
    }
    Ok(removed)
}

pub fn is_startup_installed() -> bool {
    #[cfg(windows)]
    {
        let mut cmd = Command::new("reg");
        cmd.args([
            "query",
            r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
            "/v",
            STARTUP_REG_VALUE,
        ]);
        fs_utils::hide_console_window(&mut cmd);
        cmd.output().map(|o| o.status.success()).unwrap_or(false)
    }
    #[cfg(not(windows))]
    {
        false
    }
}

pub fn install_startup() -> Result<String, String> {
    #[cfg(windows)]
    {
        let app_exe = find_app_exe()?;
        let is_gui_bin = app_exe
            .file_name()
            .map(|n| n.to_string_lossy().to_ascii_lowercase() == "scpice-app.exe")
            .unwrap_or(false);
        let val = if is_gui_bin {
            format!("\"{}\" --watch", app_exe.display())
        } else {
            format!("\"{}\" watch --quiet", app_exe.display())
        };

        let mut cmd = Command::new("reg");
        cmd.args([
            "add",
            r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
            "/v",
            STARTUP_REG_VALUE,
            "/t",
            "REG_SZ",
            "/d",
            &val,
            "/f",
        ]);
        fs_utils::hide_console_window(&mut cmd);
        let status = cmd
            .status()
            .map_err(|e| format!("Gagal menjalankan reg.exe: {e}"))?;
        if !status.success() {
            return Err("Gagal mendaftarkan startup di Registry.".to_string());
        }
        Ok(val)
    }
    #[cfg(not(windows))]
    {
        Err("Perintah install-startup saat ini hanya tersedia di Windows.".to_string())
    }
}

pub fn uninstall_startup() -> Result<(), String> {
    #[cfg(windows)]
    {
        let mut cmd = Command::new("reg");
        cmd.args([
            "delete",
            r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
            "/v",
            STARTUP_REG_VALUE,
            "/f",
        ]);
        fs_utils::hide_console_window(&mut cmd);
        let status = cmd
            .status()
            .map_err(|e| format!("Gagal menjalankan reg.exe: {e}"))?;
        if !status.success() {
            return Err(format!(
                "Entry startup `{STARTUP_REG_VALUE}` tidak ditemukan atau gagal dihapus."
            ));
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        Err("Perintah uninstall-startup saat ini hanya tersedia di Windows.".to_string())
    }
}

pub fn open_in_explorer(path: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        let target = if path.exists() {
            path.to_path_buf()
        } else {
            path.parent().unwrap_or(path).to_path_buf()
        };
        Command::new("explorer.exe")
            .arg(&target)
            .spawn()
            .map_err(|e| format!("Gagal membuka {}: {e}", target.display()))?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        Err("open_in_explorer hanya tersedia di Windows.".to_string())
    }
}

pub fn launch_panel() -> Result<(), String> {
    let exe = find_app_exe()?;
    let is_gui_bin = exe
        .file_name()
        .map(|n| n.to_string_lossy().to_ascii_lowercase() == "scpice-app.exe")
        .unwrap_or(false);
    if !is_gui_bin {
        return Err("File scpice-app.exe tidak ditemukan di sebelah scpice.exe.".to_string());
    }
    Command::new(&exe)
        .arg("--panel")
        .spawn()
        .map_err(|e| format!("Gagal menjalankan {}: {e}", exe.display()))?;
    Ok(())
}
