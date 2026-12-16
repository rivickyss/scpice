use std::env;
use std::io::{self, Read, Write};

use scpice::config::AppConfig;
use scpice::paths::AppPaths;
use scpice::state::AppState;
use scpice::{
    apply, backup, desktop, fs_utils, load_context, marketplace, resolve_spotify_version, spotify,
    updater,
};

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let interactive_default = args.is_empty();

    if let Err(err) = run(&args) {
        eprintln!("[error] {err}");
        if let Ok(p) = AppPaths::discover() {
            fs_utils::append_log(&p.log_file, &format!("ERROR: {err}"));
        }
        if interactive_default {
            eprint!("Tekan Enter untuk keluar...");
            let _ = io::stderr().flush();
            let mut buf = [0u8; 1];
            let _ = io::stdin().read(&mut buf);
        }
        std::process::exit(1);
    }
}

fn run(args: &[String]) -> Result<(), String> {
    let cmd = args.first().map(String::as_str).unwrap_or("auto");
    let rest = if args.is_empty() { &[] } else { &args[1..] };

    match cmd {
        "help" | "-h" | "--help" => {
            print_help();
            Ok(())
        }
        "version" | "-v" | "--version" => {
            let paths = AppPaths::discover()?;
            let st = AppState::load(&paths.state_file);
            println!(
                "scpice v{} (spicetify rules v{})",
                env!("CARGO_PKG_VERSION"),
                st.synced_spicetify_version
            );
            Ok(())
        }
        "path" => {
            let paths = AppPaths::discover()?;
            let cfg = AppConfig::load_or_create(paths.config_file.clone())?;
            println!("config_file : {}", paths.config_file.display());
            println!("backup_dir  : {}", paths.backup_dir.display());
            println!("themes_dir  : {}", paths.themes_dir.display());
            println!("extensions  : {}", paths.extensions_dir.display());
            println!("custom_apps : {}", paths.custom_apps_dir.display());
            println!("cache_dir   : {}", paths.cache_dir.display());
            println!("log_file    : {}", paths.log_file.display());
            println!(
                "spotify_path: {}",
                cfg.ini.get_str("Setting", "spotify_path", "(belum diatur)")
            );
            println!(
                "prefs_path  : {}",
                cfg.ini.get_str("Setting", "prefs_path", "(belum diatur)")
            );
            Ok(())
        }
        "status" => cmd_status(),
        "config" => cmd_config(rest),
        "update" => {
            let force = rest.iter().any(|a| a == "--force" || a == "-f");
            let paths = AppPaths::discover()?;
            let cfg = AppConfig::load_or_create(paths.config_file.clone())?;
            let mut st = AppState::load(&paths.state_file);
            let out = updater::check_and_sync_spicetify(&paths, &cfg, &mut st, force)?;
            if out.rules_updated {
                println!(
                    "Jalankan `scpice auto` atau `scpice restore backup apply` untuk menerapkan rules v{}.",
                    out.rules_version
                );
            }
            Ok(())
        }
        "backup" => {
            let also_apply = rest.iter().any(|a| a == "apply");
            let no_kill = rest.iter().any(|a| a == "--no-kill");
            let mut ctx = load_context()?;
            let spotify_ver = resolve_spotify_version(&ctx.spotify_path, &ctx.prefs_path)?;
            if !no_kill {
                spotify::kill_spotify()?;
            }
            backup::run_backup(
                &ctx.paths,
                &mut ctx.cfg,
                &ctx.spotify_path,
                &spotify_ver,
                &ctx.st.synced_spicetify_version,
            )?;
            if also_apply {
                apply::run_apply(
                    &ctx.paths,
                    &ctx.cfg,
                    &ctx.st,
                    &ctx.spotify_path,
                    ctx.is_appx,
                    &spotify_ver,
                    &ctx.st.synced_spicetify_version,
                )?;
            }
            Ok(())
        }
        "apply" => {
            let no_kill = rest.iter().any(|a| a == "--no-kill");
            let ctx = load_context()?;
            let spotify_ver = resolve_spotify_version(&ctx.spotify_path, &ctx.prefs_path)?;
            if !no_kill {
                spotify::kill_spotify()?;
            }
            apply::run_apply(
                &ctx.paths,
                &ctx.cfg,
                &ctx.st,
                &ctx.spotify_path,
                ctx.is_appx,
                &spotify_ver,
                &ctx.st.synced_spicetify_version,
            )?;
            Ok(())
        }
        "refresh" => {
            let ctx = load_context()?;
            let app_dest = ctx.paths.app_dest_path(&ctx.spotify_path, ctx.is_appx);
            apply::refresh_theme(&ctx.paths, &ctx.cfg, &app_dest)?;
            let exts = ctx.cfg.ini.get_pipe_list("AdditionalOptions", "extensions");
            if !exts.is_empty() {
                apply::refresh_extensions(&ctx.paths, &app_dest, &exts)?;
            }
            let apps = ctx.cfg.ini.get_pipe_list("AdditionalOptions", "custom_apps");
            if !apps.is_empty() {
                apply::refresh_custom_apps(&ctx.paths, &app_dest, &apps)?;
            }
            if marketplace::write_seed_if_configured(&ctx.paths, &ctx.cfg, &ctx.st, &app_dest)? {
                println!("[ok] Marketplace backup auto-seed diperbarui.");
            }
            println!("[ok] Refresh tema, extension, dan custom apps selesai.");
            Ok(())
        }
        "restore" => {
            let also_backup = rest.iter().any(|a| a == "backup");
            let also_apply = rest.iter().any(|a| a == "apply");
            let no_kill = rest.iter().any(|a| a == "--no-kill");
            let mut ctx = load_context()?;
            if !no_kill {
                spotify::kill_spotify()?;
            }
            backup::run_restore(&ctx.paths, &ctx.spotify_path, ctx.is_appx)?;
            if also_backup {
                let spotify_ver = resolve_spotify_version(&ctx.spotify_path, &ctx.prefs_path)?;
                backup::run_backup(
                    &ctx.paths,
                    &mut ctx.cfg,
                    &ctx.spotify_path,
                    &spotify_ver,
                    &ctx.st.synced_spicetify_version,
                )?;
                if also_apply {
                    apply::run_apply(
                        &ctx.paths,
                        &ctx.cfg,
                        &ctx.st,
                        &ctx.spotify_path,
                        ctx.is_appx,
                        &spotify_ver,
                        &ctx.st.synced_spicetify_version,
                    )?;
                }
            }
            Ok(())
        }
        "clear" => {
            let paths = AppPaths::discover()?;
            let mut cfg = AppConfig::load_or_create(paths.config_file.clone())?;
            backup::clear_backup(&paths, &mut cfg)
        }
        "restart" => {
            let ctx = load_context()?;
            spotify::kill_spotify()?;
            let flags = ctx.cfg.ini.get_pipe_list("Setting", "spotify_launch_flags");
            let devtools = ctx.cfg.ini.get_bool("Setting", "always_enable_devtools", false);
            spotify::start_spotify(
                &ctx.spotify_path,
                &ctx.paths.app_dest_path(&ctx.spotify_path, ctx.is_appx),
                ctx.is_appx,
                &flags,
                devtools,
            )?;
            println!("[ok] Spotify dijalankan ulang.");
            Ok(())
        }
        "enable-devtools" => spotify::enable_devtools(),
        "install-spotify" => {
            let auto_yes = rest.iter().any(|a| a == "--yes" || a == "-y");
            if let Some(existing) = scpice::paths::find_spotify_path() {
                println!("[ok] Spotify sudah terpasang di {}", existing.display());
                return Ok(());
            }
            if !auto_yes {
                println!(
                    "Spotify Desktop belum terpasang.\nAkan mengunduh & menjalankan installer resmi:\n  {}",
                    updater::OFFICIAL_SPOTIFY_SETUP_URL
                );
                print!("Lanjutkan? [y/N]: ");
                let _ = io::stdout().flush();
                let mut line = String::new();
                let _ = io::stdin().read_line(&mut line);
                let ans = line.trim().to_ascii_lowercase();
                if ans != "y" && ans != "yes" {
                    println!("Dibatalkan.");
                    return Ok(());
                }
            }
            let dir = updater::install_official_spotify(|msg| println!("[*] {msg}"))?;
            println!("[ok] Spotify Desktop terpasang di {}", dir.display());
            if rest.iter().any(|a| a == "apply") {
                let _ = scpice::run_auto(true, &[], false, false, false, |_| {});
            }
            Ok(())
        }
        "auto" => {
            let no_launch = rest.iter().any(|a| a == "--no-launch");
            let no_kill = rest.iter().any(|a| a == "--no-kill");
            let force_check = rest.iter().any(|a| a == "--force-check" || a == "--force");
            let quiet_if_clean = rest.iter().any(|a| a == "--quiet");
            let _ = scpice::run_auto(!no_launch, &[], force_check, quiet_if_clean, no_kill, |_| {});
            Ok(())
        }
        "watch" => {
            let quiet = rest.iter().any(|a| a == "--quiet");
            scpice::run_watch(quiet)
        }
        "panel" => desktop::launch_panel(),
        "install-shortcut" => {
            let ctx = load_context()?;
            let created = desktop::install_shortcuts(&ctx.spotify_path)?;
            for p in created {
                println!("[ok] Shortcut dibuat: {}", p.display());
            }
            Ok(())
        }
        "uninstall-shortcut" => {
            let removed = desktop::uninstall_shortcuts()?;
            println!("[ok] {removed} shortcut dihapus.");
            Ok(())
        }
        "install-startup" => {
            let val = desktop::install_startup()?;
            println!("[ok] Startup terdaftar: {val}");
            Ok(())
        }
        "uninstall-startup" => {
            desktop::uninstall_startup()?;
            println!("[ok] Startup `{}` dihapus.", desktop::STARTUP_REG_VALUE);
            Ok(())
        }
        "import-marketplace" => {
            let file_arg = rest.first().ok_or_else(|| {
                "Sertakan path file backup JSON/txt Marketplace. Contoh: `scpice.exe import-marketplace message.txt`".to_string()
            })?;
            let paths = AppPaths::discover()?;
            let mut cfg = AppConfig::load_or_create(paths.config_file.clone())?;
            let mut st = AppState::load(&paths.state_file);
            let src = std::path::PathBuf::from(file_arg);
            let (dest, key_count, ext_count) =
                marketplace::import_backup(&paths, &mut cfg, &mut st, &src)?;
            println!(
                "[ok] Backup Marketplace diimpor ke {} ({key_count} key, {ext_count} extension).",
                dest.display()
            );
            if let Ok(ctx) = load_context() {
                let app_dest = ctx.paths.app_dest_path(&ctx.spotify_path, ctx.is_appx);
                if scpice::status::SpotifyState::get(&app_dest).is_applied() {
                    if marketplace::write_seed_if_configured(&ctx.paths, &ctx.cfg, &ctx.st, &app_dest)? {
                        println!("[ok] Auto-seed disuntikkan ke Spotify. Restart Spotify untuk menerapkan.");
                    }
                }
                let apps = ctx.cfg.ini.get_pipe_list("AdditionalOptions", "custom_apps");
                if !apps.iter().any(|a| a == "marketplace") {
                    println!("[warn] `marketplace` belum terdaftar di `AdditionalOptions.custom_apps`.");
                }
            }
            Ok(())
        }
        "clear-marketplace-backup" => {
            let paths = AppPaths::discover()?;
            let mut cfg = AppConfig::load_or_create(paths.config_file.clone())?;
            marketplace::clear_backup(&paths, &mut cfg)?;
            if let Ok(ctx) = load_context() {
                let app_dest = ctx.paths.app_dest_path(&ctx.spotify_path, ctx.is_appx);
                marketplace::remove_seed_from_applied(&app_dest);
            }
            println!("[ok] Backup Marketplace dihapus.");
            Ok(())
        }
        other => Err(format!(
            "Perintah tidak dikenal: `{other}`. Jalankan `scpice help` untuk daftar perintah."
        )),
    }
}

fn cmd_status() -> Result<(), String> {
    let s = scpice::status_summary()?;
    println!("scpice version      : v{}", s.scpice_version);
    println!(
        "spicetify rules     : v{} (cache: {})",
        s.rules_version,
        if s.cache_active { "aktif" } else { "bawaan/bundled" }
    );
    if let Some(latest) = &s.latest_spicetify {
        println!("spicetify latest    : v{latest}");
    }
    println!("spotify path        : {}", s.spotify_path.display());
    println!(
        "spotify app_type    : {}",
        if s.is_appx {
            "Microsoft Store (AppX)"
        } else {
            "Desktop Installer"
        }
    );
    println!("spotify version     : {}", s.spotify_version);
    println!("spotify state       : {}", s.spotify_state);
    println!(
        "backup state        : {} (version={}, with={})",
        s.backup_state,
        if s.backup_version.is_empty() {
            "-"
        } else {
            &s.backup_version
        },
        if s.backup_with.is_empty() {
            "-"
        } else {
            &s.backup_with
        }
    );
    println!(
        "current_theme       : {}",
        if s.current_theme.is_empty() {
            "-"
        } else {
            &s.current_theme
        }
    );
    println!(
        "color_scheme        : {}",
        if s.color_scheme.is_empty() {
            "-"
        } else {
            &s.color_scheme
        }
    );
    println!(
        "extensions          : {}",
        if s.extensions.is_empty() {
            "-"
        } else {
            &s.extensions
        }
    );
    println!(
        "custom_apps         : {}",
        if s.custom_apps.is_empty() {
            "-"
        } else {
            &s.custom_apps
        }
    );
    println!(
        "spotify running     : {}",
        if s.spotify_running { "ya" } else { "tidak" }
    );
    println!(
        "startup watcher     : {}",
        if s.startup_enabled { "aktif" } else { "nonaktif" }
    );
    println!(
        "desktop shortcut    : {}",
        if s.shortcuts_installed { "terpasang" } else { "belum" }
    );
    println!(
        "marketplace backup  : {}",
        if s.marketplace_backup_keys > 0 {
            format!(
                "{} ({} key, {} extension)",
                s.marketplace_backup_source, s.marketplace_backup_keys, s.marketplace_backup_exts
            )
        } else {
            "nonaktif".to_string()
        }
    );
    Ok(())
}

fn cmd_config(args: &[String]) -> Result<(), String> {
    let paths = AppPaths::discover()?;
    let mut cfg = AppConfig::load_or_create(paths.config_file.clone())?;

    match args.len() {
        0 => {
            print!("{}", cfg.ini.serialize());
            Ok(())
        }
        1 => {
            let key = &args[0];
            let sec = AppConfig::resolve_key_section(key)
                .ok_or_else(|| format!("Key konfigurasi tidak dikenal: `{key}`"))?;
            println!("{}", cfg.ini.get_str(sec, key, ""));
            Ok(())
        }
        _ => {
            let key = &args[0];
            let val = args[1..].join(" ");
            let sec = AppConfig::resolve_key_section(key)
                .ok_or_else(|| format!("Key konfigurasi tidak dikenal: `{key}`"))?;
            if key == "extensions" || key == "custom_apps" {
                let mut list = cfg.ini.get_pipe_list(sec, key);
                for item in val.split('|').map(str::trim).filter(|s| !s.is_empty()) {
                    if let Some(rm) = item.strip_suffix('-') {
                        list.retain(|x| x != rm);
                    } else if !list.iter().any(|x| x == item) {
                        list.push(item.to_string());
                    }
                }
                cfg.ini.set(sec, key, &list.join("|"));
            } else {
                cfg.ini.set(sec, key, &val);
            }
            cfg.save()?;
            println!("[ok] {sec}.{key} = {}", cfg.ini.get_str(sec, key, ""));
            Ok(())
        }
    }
}

fn print_help() {
    println!(
        "scpice v{} - Rebuild standalone Rust dari Spicetify CLI + Auto-Updater

PEMAKAIAN:
  scpice.exe                      Mode CLI launcher (cek update, patch jika perlu, lalu buka Spotify)
  scpice-app.exe                  Mode GUI senyap tanpa CMD (buka Spotify + auto-update + auto-patch)
  scpice-app.exe --panel          Buka Control Panel native Windows (tema, update, shortcut, startup)
  scpice-app.exe --watch          Jalankan background watcher senyap tanpa CMD

PERINTAH CLI:
  auto [opsi]                     --no-launch, --no-kill, --force-check, --quiet
  watch [--quiet]                 Pantau update Spotify & rilis spicetify/cli
  panel                           Buka Control Panel GUI (scpice-app.exe --panel)
  status                          Lihat status Spotify, Backup, rules, tema, shortcut, dan startup
  update [--force]                Sinkronkan css-map.json & jsHelper terbaru dari spicetify/cli
  backup [apply] [--no-kill]      Backup file .spa Spotify dan preprocessing
  apply [--no-kill]               Terapkan theme, extensions, custom apps, dan [Patch]
  refresh                         Refresh cepat tema, extension, dan custom apps
  restore [backup [apply]]        Kembalikan Spotify ke stock (dan opsional backup/apply ulang)
  clear                           Hapus folder Backup dan Extracted
  restart                         Tutup dan jalankan ulang Spotify
  enable-devtools                 Aktifkan DevTools di offline.bnk
  path                            Tampilkan semua path penting
  config [key] [value]            Baca atau ubah nilai config-xpui.ini
  install-spotify [--yes] [apply] Unduh & pasang installer resmi Spotify (verifikasi Authenticode)
  install-shortcut                Buat shortcut Desktop & Start Menu `Spotify (scpice)` dengan icon Spotify
  uninstall-shortcut              Hapus shortcut Desktop & Start Menu
  install-startup                 Daftarkan watcher senyap ke Windows Startup (HKCU Run)
  uninstall-startup               Hapus watcher dari Windows Startup
  import-marketplace <file>       Impor backup JSON/txt Spicetify Marketplace agar auto-apply
  clear-marketplace-backup        Hapus backup Marketplace tersimpan & lepas auto-seed
  version                         Tampilkan versi scpice dan rules spicetify aktif
  help                            Tampilkan bantuan ini",
        env!("CARGO_PKG_VERSION")
    );
}
