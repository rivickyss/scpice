#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(not(windows))]
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--watch") {
        if let Err(e) = scpice::run_watch(true) {
            eprintln!("{e}");
            std::process::exit(1);
        }
    } else if let Err(e) = scpice::run_auto(true, &args, false, true, false, |_| {}) {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

#[cfg(windows)]
fn main() {
    win_app::entry();
}

#[cfg(windows)]
mod win_app {
    use std::collections::VecDeque;
    use std::env;
    use std::path::PathBuf;
    use std::sync::{Mutex, OnceLock};
    use std::thread;

    use windows_sys::Win32::Foundation::{
        GetLastError, ERROR_ALREADY_EXISTS, HWND, LPARAM, LRESULT, WPARAM,
    };
    use windows_sys::Win32::Graphics::Gdi::{
        GetStockObject, UpdateWindow, COLOR_BTNFACE, DEFAULT_GUI_FONT,
    };
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::System::Threading::CreateMutexW;
    use windows_sys::Win32::UI::Controls::Dialogs::{
        GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW,
    };
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW,
        GetSystemMetrics, LoadCursorW, MessageBoxW, PostMessageW, PostQuitMessage, RegisterClassW,
        SendMessageW, SetWindowTextW, ShowWindow, TranslateMessage, BS_DEFPUSHBUTTON,
        BS_PUSHBUTTON, CBS_DROPDOWNLIST, CB_ADDSTRING, CB_GETCURSEL, CB_GETLBTEXT,
        CB_GETLBTEXTLEN, CB_RESETCONTENT, CB_SETCURSEL, CBN_SELCHANGE, ES_AUTOVSCROLL,
        ES_MULTILINE, ES_READONLY, IDC_ARROW, IDYES, MB_ICONERROR, MB_ICONINFORMATION,
        MB_ICONQUESTION, MB_OK, MB_YESNO, MSG, SM_CXSCREEN, SM_CYSCREEN, SW_SHOW, WM_APP,
        WM_CLOSE, WM_COMMAND, WM_CREATE, WM_DESTROY, WM_SETFONT, WNDCLASSW, WS_BORDER,
        WS_CAPTION, WS_CHILD, WS_EX_TOPMOST, WS_MINIMIZEBOX, WS_OVERLAPPED, WS_POPUP,
        WS_SYSMENU, WS_TABSTOP, WS_VISIBLE, WS_VSCROLL,
    };

    use scpice::config::AppConfig;
    use scpice::paths::AppPaths;
    use scpice::state::AppState;
    use scpice::{apply, backup, desktop, fs_utils, load_context, marketplace, spotify, updater};

    const WM_UI_EVENT: u32 = WM_APP + 1;

    const ID_STATUS_EDIT: usize = 101;
    const ID_THEME_COMBO: usize = 102;
    const ID_SCHEME_COMBO: usize = 103;
    const ID_BTN_APPLY_THEME: usize = 201;
    const ID_BTN_LAUNCH: usize = 202;
    const ID_BTN_UPDATE: usize = 203;
    const ID_BTN_REFRESH: usize = 204;
    const ID_BTN_RESTORE: usize = 205;
    const ID_BTN_SHORTCUT: usize = 206;
    const ID_BTN_STARTUP: usize = 207;
    const ID_BTN_OPEN_THEMES: usize = 208;
    const ID_BTN_OPEN_LOG: usize = 209;
    const ID_BTN_MP_IMPORT: usize = 210;
    const ID_BTN_MP_CLEAR: usize = 211;
    const ID_LOG_LABEL: usize = 301;

    enum SplashEvent {
        Text(String),
        Done(Result<(), String>),
    }

    enum PanelEvent {
        Busy(bool, String),
        Refresh,
        Message { title: String, body: String, is_error: bool },
    }

    struct PanelControls {
        status_edit: isize,
        theme_combo: isize,
        scheme_combo: isize,
        btn_apply_theme: isize,
        btn_launch: isize,
        btn_update: isize,
        btn_refresh: isize,
        btn_restore: isize,
        btn_shortcut: isize,
        btn_startup: isize,
        btn_open_themes: isize,
        btn_open_log: isize,
        btn_mp_import: isize,
        btn_mp_clear: isize,
        log_label: isize,
        busy: bool,
    }

    static SPLASH_QUEUE: OnceLock<Mutex<VecDeque<SplashEvent>>> = OnceLock::new();
    static SPLASH_LABEL: OnceLock<Mutex<isize>> = OnceLock::new();
    static PANEL_QUEUE: OnceLock<Mutex<VecDeque<PanelEvent>>> = OnceLock::new();
    static PANEL_CTRLS: OnceLock<Mutex<Option<PanelControls>>> = OnceLock::new();

    pub fn entry() {
        let args: Vec<String> = env::args().skip(1).collect();

        if args.iter().any(|a| a == "--panel" || a == "--manager") {
            run_panel();
            return;
        }

        if args.iter().any(|a| a == "--watch") {
            run_silent_watch();
            return;
        }

        let extra_args: Vec<String> = args
            .into_iter()
            .filter(|a| a != "--no-splash" && a != "--silent")
            .collect();
        run_launcher(&extra_args);
    }

    fn run_silent_watch() {
        unsafe {
            let mutex_name = wide("Local\\ScpiceWatcherMutex");
            let handle = CreateMutexW(std::ptr::null(), 1, mutex_name.as_ptr());
            if handle.is_null() {
                return;
            }
            if GetLastError() == ERROR_ALREADY_EXISTS {
                return;
            }
        }
        if let Err(err) = scpice::run_watch(true) {
            if let Ok(p) = AppPaths::discover() {
                fs_utils::append_log(&p.log_file, &format!("GUI watch fatal: {err}"));
            }
        }
    }

    fn run_launcher(extra_args: &[String]) {
        if load_context().is_err() && scpice::paths::find_spotify_path().is_none() {
            let ok = confirm_yes_no(
                std::ptr::null_mut(),
                "Spotify (scpice) - Setup Awal",
                "Spotify Desktop belum terpasang di komputer ini.\n\nUnduh dan pasang installer resmi dari Spotify (download.scdn.co/SpotifySetup.exe, diverifikasi tanda tangan digital), lalu terapkan Spicetify?",
            );
            if !ok {
                return;
            }
            run_with_splash("Memasang Spotify Desktop resmi...", extra_args, true);
            return;
        }

        // Jika Spotify sudah berjalan dan ada argumen (mis. link spotify:track:...),
        // langsung teruskan agar perilaku sama persis seperti Spotify normal.
        if spotify::is_spotify_running() && !extra_args.is_empty() {
            if let Ok(ctx) = load_context() {
                let mut flags = ctx.cfg.ini.get_pipe_list("Setting", "spotify_launch_flags");
                flags.extend(extra_args.iter().cloned());
                let app_dest = ctx.paths.app_dest_path(&ctx.spotify_path, ctx.is_appx);
                let devtools = ctx.cfg.ini.get_bool("Setting", "always_enable_devtools", false);
                if let Err(e) =
                    spotify::start_spotify(&ctx.spotify_path, &app_dest, ctx.is_appx, &flags, devtools)
                {
                    show_message("Spotify (scpice)", &e, true);
                }
            }
            return;
        }

        let needs_visible_work = quick_needs_patch();
        if !needs_visible_work {
            // Jalur cepat tanpa splash: cek ringan + langsung luncurkan Spotify.
            if let Err(e) = scpice::run_auto(true, extra_args, false, true, false, |_| {}) {
                log_and_alert(&e);
            }
            return;
        }

        run_with_splash("Mengecek pembaruan Spotify dan Spicetify...", extra_args, false);
    }

    fn run_with_splash(initial_text: &str, extra_args: &[String], install_spotify_first: bool) {
        let q = SPLASH_QUEUE.get_or_init(|| Mutex::new(VecDeque::new()));
        let extra = extra_args.to_vec();

        unsafe {
            let hinst = GetModuleHandleW(std::ptr::null());
            let class_name = wide("ScpiceSplashWindow");
            let wc = WNDCLASSW {
                style: 0,
                lpfnWndProc: Some(splash_wndproc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinst,
                hIcon: std::ptr::null_mut(),
                hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
                hbrBackground: (COLOR_BTNFACE + 1) as *mut core::ffi::c_void,
                lpszMenuName: std::ptr::null(),
                lpszClassName: class_name.as_ptr(),
            };
            RegisterClassW(&wc);

            let width = 400;
            let height = 120;
            let x = (GetSystemMetrics(SM_CXSCREEN) - width) / 2;
            let y = (GetSystemMetrics(SM_CYSCREEN) - height) / 2;

            let title = wide("Spotify (scpice)");
            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST,
                class_name.as_ptr(),
                title.as_ptr(),
                WS_POPUP | WS_CAPTION | WS_VISIBLE,
                x,
                y,
                width,
                height,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                hinst,
                std::ptr::null(),
            );
            let font = GetStockObject(DEFAULT_GUI_FONT);
            let _ = create_static(
                hwnd,
                "Menyiapkan Spotify dengan Spicetify",
                20,
                18,
                360,
                22,
                0,
                font,
            );
            let status_hwnd = create_static(hwnd, initial_text, 20, 48, 360, 32, 0, font);
            let _ = SPLASH_LABEL.set(Mutex::new(status_hwnd as isize));
            ShowWindow(hwnd, SW_SHOW);
            UpdateWindow(hwnd);

            let hwnd_val = hwnd as isize;
            thread::spawn(move || {
                let emit = |msg: &str| {
                    if let Ok(mut g) = q.lock() {
                        g.push_back(SplashEvent::Text(msg.to_string()));
                    }
                    PostMessageW(hwnd_val as HWND, WM_UI_EVENT, 0, 0);
                };

                let res = (|| -> Result<(), String> {
                    if install_spotify_first {
                        updater::install_official_spotify(emit)?;
                    }
                    scpice::run_auto(true, &extra, false, true, false, emit)?;
                    Ok(())
                })();

                if let Ok(mut g) = q.lock() {
                    g.push_back(SplashEvent::Done(res));
                }
                PostMessageW(hwnd_val as HWND, WM_UI_EVENT, 0, 0);
            });

            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }

    fn quick_needs_patch() -> bool {
        let Ok(ctx) = load_context() else {
            return false;
        };
        let app_dest = ctx.paths.app_dest_path(&ctx.spotify_path, ctx.is_appx);
        let spot_stat = scpice::status::SpotifyState::get(&app_dest);
        let spotify_ver = scpice::spotify::get_spotify_version(&ctx.spotify_path, &ctx.prefs_path)
            .unwrap_or_default();
        let backup_ver = ctx.cfg.ini.get_str("Backup", "version", "");
        let backup_with = ctx.cfg.ini.get_str("Backup", "with", "");
        let back_stat = scpice::status::BackupState::get(&ctx.paths.backup_dir, &backup_ver, &spotify_ver);
        !spot_stat.is_applied()
            || back_stat.is_empty()
            || back_stat.is_outdated()
            || backup_with != ctx.st.synced_spicetify_version
    }

    unsafe extern "system" fn splash_wndproc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_UI_EVENT => {
                let mut done: Option<Result<(), String>> = None;
                if let Some(q) = SPLASH_QUEUE.get() {
                    if let Ok(mut g) = q.lock() {
                        while let Some(ev) = g.pop_front() {
                            match ev {
                                SplashEvent::Text(text) => {
                                    if let Some(lbl_mutex) = SPLASH_LABEL.get() {
                                        if let Ok(lbl) = lbl_mutex.lock() {
                                            set_text(*lbl as HWND, &text);
                                        }
                                    }
                                }
                                SplashEvent::Done(res) => {
                                    done = Some(res);
                                }
                            }
                        }
                    }
                }
                if let Some(res) = done {
                    DestroyWindow(hwnd);
                    if let Err(err) = res {
                        log_and_alert(&err);
                    }
                }
                0
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    fn run_panel() {
        let _ = PANEL_QUEUE.get_or_init(|| Mutex::new(VecDeque::new()));
        let _ = PANEL_CTRLS.get_or_init(|| Mutex::new(None));

        unsafe {
            let hinst = GetModuleHandleW(std::ptr::null());
            let class_name = wide("ScpiceManagerWindow");
            let wc = WNDCLASSW {
                style: 0,
                lpfnWndProc: Some(panel_wndproc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinst,
                hIcon: std::ptr::null_mut(),
                hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
                hbrBackground: (COLOR_BTNFACE + 1) as *mut core::ffi::c_void,
                lpszMenuName: std::ptr::null(),
                lpszClassName: class_name.as_ptr(),
            };
            RegisterClassW(&wc);

            let width = 520;
            let height = 510;
            let x = (GetSystemMetrics(SM_CXSCREEN) - width) / 2;
            let y = (GetSystemMetrics(SM_CYSCREEN) - height) / 2;

            let title = wide("scpice Manager - Spotify + Spicetify");
            let hwnd = CreateWindowExW(
                0,
                class_name.as_ptr(),
                title.as_ptr(),
                WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_VISIBLE,
                x,
                y,
                width,
                height,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                hinst,
                std::ptr::null(),
            );
            ShowWindow(hwnd, SW_SHOW);
            UpdateWindow(hwnd);

            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }

    unsafe extern "system" fn panel_wndproc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_CREATE => {
                let font = GetStockObject(DEFAULT_GUI_FONT);
                let _ = create_static(hwnd, "Spotify (scpice)", 16, 12, 320, 22, 0, font);
                let _ = create_static(
                    hwnd,
                    "Kelola auto-update, tema, shortcut Desktop/Start Menu, dan startup watcher.",
                    16,
                    32,
                    470,
                    20,
                    0,
                    font,
                );

                let status_edit = create_control(
                    hwnd,
                    "EDIT",
                    "",
                    WS_CHILD
                        | WS_VISIBLE
                        | WS_BORDER
                        | WS_VSCROLL
                        | (ES_MULTILINE as u32)
                        | (ES_READONLY as u32)
                        | (ES_AUTOVSCROLL as u32),
                    16,
                    58,
                    472,
                    170,
                    ID_STATUS_EDIT,
                    font,
                );

                let _ = create_static(hwnd, "Tema aktif:", 16, 240, 80, 20, 0, font);
                let theme_combo = create_control(
                    hwnd,
                    "COMBOBOX",
                    "",
                    WS_CHILD | WS_VISIBLE | WS_TABSTOP | (CBS_DROPDOWNLIST as u32) | WS_VSCROLL,
                    96,
                    237,
                    155,
                    200,
                    ID_THEME_COMBO,
                    font,
                );
                let _ = create_static(hwnd, "Skema:", 260, 240, 48, 20, 0, font);
                let scheme_combo = create_control(
                    hwnd,
                    "COMBOBOX",
                    "",
                    WS_CHILD | WS_VISIBLE | WS_TABSTOP | (CBS_DROPDOWNLIST as u32) | WS_VSCROLL,
                    308,
                    237,
                    180,
                    200,
                    ID_SCHEME_COMBO,
                    font,
                );

                let btn_apply_theme = create_button(hwnd, "Terapkan Tema", 16, 272, 150, 30, ID_BTN_APPLY_THEME, false, font);
                let btn_refresh = create_button(hwnd, "Refresh Tema", 177, 272, 150, 30, ID_BTN_REFRESH, false, font);
                let btn_launch = create_button(hwnd, "Buka Spotify", 338, 272, 150, 30, ID_BTN_LAUNCH, true, font);

                let btn_update = create_button(hwnd, "Cek Update", 16, 312, 150, 30, ID_BTN_UPDATE, false, font);
                let btn_shortcut = create_button(hwnd, "Pasang Shortcut", 177, 312, 150, 30, ID_BTN_SHORTCUT, false, font);
                let btn_startup = create_button(hwnd, "Aktifkan Auto-Watch", 338, 312, 150, 30, ID_BTN_STARTUP, false, font);

                let btn_open_themes = create_button(hwnd, "Buka Folder Themes", 16, 352, 150, 30, ID_BTN_OPEN_THEMES, false, font);
                let btn_open_log = create_button(hwnd, "Buka Folder Log", 177, 352, 150, 30, ID_BTN_OPEN_LOG, false, font);
                let btn_restore = create_button(hwnd, "Restore Stock", 338, 352, 150, 30, ID_BTN_RESTORE, false, font);

                let btn_mp_import = create_button(hwnd, "Impor Backup MP", 16, 392, 230, 30, ID_BTN_MP_IMPORT, false, font);
                let btn_mp_clear = create_button(hwnd, "Hapus Backup MP", 258, 392, 230, 30, ID_BTN_MP_CLEAR, false, font);

                let log_label = create_static(hwnd, "Siap.", 16, 434, 472, 24, ID_LOG_LABEL, font);

                if let Some(m) = PANEL_CTRLS.get() {
                    if let Ok(mut g) = m.lock() {
                        *g = Some(PanelControls {
                            status_edit: status_edit as isize,
                            theme_combo: theme_combo as isize,
                            scheme_combo: scheme_combo as isize,
                            btn_apply_theme: btn_apply_theme as isize,
                            btn_launch: btn_launch as isize,
                            btn_update: btn_update as isize,
                            btn_refresh: btn_refresh as isize,
                            btn_restore: btn_restore as isize,
                            btn_shortcut: btn_shortcut as isize,
                            btn_startup: btn_startup as isize,
                            btn_open_themes: btn_open_themes as isize,
                            btn_open_log: btn_open_log as isize,
                            btn_mp_import: btn_mp_import as isize,
                            btn_mp_clear: btn_mp_clear as isize,
                            log_label: log_label as isize,
                            busy: false,
                        });
                    }
                }
                refresh_panel_state();
                0
            }
            WM_COMMAND => {
                let id = (wparam & 0xFFFF) as usize;
                let code = ((wparam >> 16) & 0xFFFF) as u32;

                if id == ID_THEME_COMBO && code == CBN_SELCHANGE {
                    reload_schemes_for_selected_theme();
                    return 0;
                }

                if is_panel_busy() {
                    return 0;
                }

                match id {
                    ID_BTN_LAUNCH => spawn_panel_task(hwnd, "Menyiapkan dan membuka Spotify...", || {
                        scpice::run_auto(true, &[], false, true, false, |_| {})?;
                        Ok(None)
                    }),
                    ID_BTN_UPDATE => spawn_panel_task(hwnd, "Mengecek rilis spicetify/cli terbaru...", || {
                        let paths = AppPaths::discover()?;
                        let cfg = AppConfig::load_or_create(paths.config_file.clone())?;
                        let mut st = AppState::load(&paths.state_file);
                        let out = updater::check_and_sync_spicetify(&paths, &cfg, &mut st, true)?;
                        let msg = if out.rules_updated {
                            format!(
                                "Aset spicetify/cli diperbarui ke v{}.\nKlik \"Buka Spotify\" untuk menerapkan perubahan.",
                                out.rules_version
                            )
                        } else {
                            format!("Rules Spicetify sudah terbaru (v{}).", out.rules_version)
                        };
                        Ok(Some(("Cek Update", msg)))
                    }),
                    ID_BTN_REFRESH => spawn_panel_task(hwnd, "Merefresh tema & extension...", || {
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
                        let _ = marketplace::write_seed_if_configured(
                            &ctx.paths,
                            &ctx.cfg,
                            &ctx.st,
                            &app_dest,
                        )?;
                        Ok(Some((
                            "Refresh Tema",
                            "Tema, extension, custom app, dan seed Marketplace berhasil direfresh. Restart Spotify untuk melihat perubahan.".to_string(),
                        )))
                    }),
                    ID_BTN_APPLY_THEME => {
                        let (theme, scheme) = selected_theme_and_scheme();
                        spawn_panel_task(hwnd, "Menyimpan & menerapkan tema...", move || {
                            let mut ctx = load_context()?;
                            ctx.cfg.ini.set("Setting", "current_theme", &theme);
                            ctx.cfg.ini.set("Setting", "color_scheme", &scheme);
                            ctx.cfg.save()?;
                            let app_dest = ctx.paths.app_dest_path(&ctx.spotify_path, ctx.is_appx);
                            if scpice::status::SpotifyState::get(&app_dest).is_applied() {
                                apply::refresh_theme(&ctx.paths, &ctx.cfg, &app_dest)?;
                            }
                            Ok(Some((
                                "Tema Disimpan",
                                format!(
                                    "Tema diatur ke `{}` (skema `{}`). Tekan Ctrl+Shift+R di Spotify atau restart Spotify.",
                                    if theme.is_empty() { "-" } else { &theme },
                                    if scheme.is_empty() { "-" } else { &scheme }
                                ),
                            )))
                        });
                    }
                    ID_BTN_RESTORE => {
                        let ok = confirm_yes_no(
                            hwnd,
                            "Restore Spotify",
                            "Kembalikan Spotify ke kondisi stock (tanpa Spicetify)? Spotify akan ditutup sementara.",
                        );
                        if ok {
                            spawn_panel_task(hwnd, "Merestore Spotify ke stock...", || {
                                let ctx = load_context()?;
                                spotify::kill_spotify()?;
                                backup::run_restore(&ctx.paths, &ctx.spotify_path, ctx.is_appx)?;
                                Ok(Some((
                                    "Restore Selesai",
                                    "Spotify berhasil dikembalikan ke kondisi stock.".to_string(),
                                )))
                            });
                        }
                    }
                    ID_BTN_SHORTCUT => {
                        let installed = desktop::shortcuts_installed();
                        spawn_panel_task(hwnd, "Memperbarui shortcut...", move || {
                            if installed {
                                let n = desktop::uninstall_shortcuts()?;
                                Ok(Some(("Shortcut Dihapus", format!("{n} shortcut dihapus."))))
                            } else {
                                let ctx = load_context()?;
                                let created = desktop::install_shortcuts(&ctx.spotify_path)?;
                                let list = created
                                    .iter()
                                    .map(|p| p.display().to_string())
                                    .collect::<Vec<_>>()
                                    .join("\n");
                                Ok(Some((
                                    "Shortcut Dipasang",
                                    format!("Shortcut dibuat:\n{list}"),
                                )))
                            }
                        });
                    }
                    ID_BTN_STARTUP => {
                        let enabled = desktop::is_startup_installed();
                        spawn_panel_task(hwnd, "Memperbarui startup watcher...", move || {
                            if enabled {
                                desktop::uninstall_startup()?;
                                Ok(Some((
                                    "Auto-Watch Dimatikan",
                                    "Watcher otomatis dihapus dari Windows Startup.".to_string(),
                                )))
                            } else {
                                let val = desktop::install_startup()?;
                                Ok(Some((
                                    "Auto-Watch Diaktifkan",
                                    format!("Watcher senyap terdaftar di Windows Startup:\n{val}"),
                                )))
                            }
                        });
                    }
                    ID_BTN_OPEN_THEMES => {
                        if let Ok(p) = AppPaths::discover() {
                            if let Err(e) = desktop::open_in_explorer(&p.themes_dir) {
                                show_message("scpice Manager", &e, true);
                            }
                        }
                    }
                    ID_BTN_MP_IMPORT => {
                        if let Some(selected) = pick_marketplace_backup_file(hwnd) {
                            spawn_panel_task(hwnd, "Mengimpor backup Marketplace...", move || {
                                let paths = AppPaths::discover()?;
                                let mut cfg = AppConfig::load_or_create(paths.config_file.clone())?;
                                let mut st = AppState::load(&paths.state_file);
                                let (_dest, key_count, ext_count) =
                                    marketplace::import_backup(&paths, &mut cfg, &mut st, &selected)?;
                                if let Ok(ctx) = load_context() {
                                    let app_dest =
                                        ctx.paths.app_dest_path(&ctx.spotify_path, ctx.is_appx);
                                    if scpice::status::SpotifyState::get(&app_dest).is_applied() {
                                        let _ = marketplace::write_seed_if_configured(
                                            &ctx.paths,
                                            &ctx.cfg,
                                            &ctx.st,
                                            &app_dest,
                                        )?;
                                    }
                                }
                                Ok(Some((
                                    "Backup Marketplace Diimpor",
                                    format!(
                                        "Berhasil mengimpor {key_count} key ({ext_count} extension).\nAuto-seed aktif; buka ulang Spotify untuk menerapkan."
                                    ),
                                )))
                            });
                        }
                    }
                    ID_BTN_MP_CLEAR => {
                        spawn_panel_task(hwnd, "Menghapus backup Marketplace...", || {
                            let paths = AppPaths::discover()?;
                            let mut cfg = AppConfig::load_or_create(paths.config_file.clone())?;
                            marketplace::clear_backup(&paths, &mut cfg)?;
                            if let Ok(ctx) = load_context() {
                                let app_dest =
                                    ctx.paths.app_dest_path(&ctx.spotify_path, ctx.is_appx);
                                marketplace::remove_seed_from_applied(&app_dest);
                            }
                            Ok(Some((
                                "Backup Marketplace Dihapus",
                                "File backup tersimpan dan auto-seed telah dilepas.".to_string(),
                            )))
                        });
                    }
                    ID_BTN_OPEN_LOG => {
                        if let Ok(p) = AppPaths::discover() {
                            let target: PathBuf = if p.log_file.exists() {
                                p.log_file.clone()
                            } else {
                                p.cache_dir.parent().unwrap_or(&p.cache_dir).to_path_buf()
                            };
                            if let Err(e) = desktop::open_in_explorer(&target) {
                                show_message("scpice Manager", &e, true);
                            }
                        }
                    }
                    _ => {}
                }
                0
            }
            WM_UI_EVENT => {
                if let Some(q) = PANEL_QUEUE.get() {
                    let mut events = Vec::new();
                    if let Ok(mut g) = q.lock() {
                        while let Some(ev) = g.pop_front() {
                            events.push(ev);
                        }
                    }
                    for ev in events {
                        match ev {
                            PanelEvent::Busy(busy, label) => set_panel_busy(busy, &label),
                            PanelEvent::Refresh => refresh_panel_state(),
                            PanelEvent::Message {
                                title,
                                body,
                                is_error,
                            } => show_message_owned(hwnd, &title, &body, is_error),
                        }
                    }
                }
                0
            }
            WM_CLOSE => {
                DestroyWindow(hwnd);
                0
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    fn spawn_panel_task<F>(hwnd: HWND, label: &str, f: F)
    where
        F: FnOnce() -> Result<Option<(&'static str, String)>, String> + Send + 'static,
    {
        unsafe {
            set_panel_busy(true, label);
        }
        let hwnd_val = hwnd as isize;
        let lbl = label.to_string();
        thread::spawn(move || {
            let push = |ev: PanelEvent| {
                if let Some(q) = PANEL_QUEUE.get() {
                    if let Ok(mut g) = q.lock() {
                        g.push_back(ev);
                    }
                }
                unsafe {
                    PostMessageW(hwnd_val as HWND, WM_UI_EVENT, 0, 0);
                }
            };

            match f() {
                Ok(Some((title, body))) => {
                    push(PanelEvent::Refresh);
                    push(PanelEvent::Busy(false, "Selesai.".to_string()));
                    push(PanelEvent::Message {
                        title: title.to_string(),
                        body,
                        is_error: false,
                    });
                }
                Ok(None) => {
                    push(PanelEvent::Refresh);
                    push(PanelEvent::Busy(false, format!("Selesai ({lbl})")));
                }
                Err(err) => {
                    if let Ok(p) = AppPaths::discover() {
                        fs_utils::append_log(&p.log_file, &format!("panel error: {err}"));
                    }
                    push(PanelEvent::Refresh);
                    push(PanelEvent::Busy(false, "Terjadi error.".to_string()));
                    push(PanelEvent::Message {
                        title: "Error".to_string(),
                        body: err,
                        is_error: true,
                    });
                }
            }
        });
    }

    fn is_panel_busy() -> bool {
        PANEL_CTRLS
            .get()
            .and_then(|m| m.lock().ok())
            .and_then(|g| g.as_ref().map(|c| c.busy))
            .unwrap_or(false)
    }

    unsafe fn set_panel_busy(busy: bool, label: &str) {
        if let Some(m) = PANEL_CTRLS.get() {
            if let Ok(mut g) = m.lock() {
                if let Some(c) = g.as_mut() {
                    c.busy = busy;
                    let enabled = if busy { 0 } else { 1 };
                    for h in [
                        c.theme_combo,
                        c.scheme_combo,
                        c.btn_apply_theme,
                        c.btn_launch,
                        c.btn_update,
                        c.btn_refresh,
                        c.btn_restore,
                        c.btn_shortcut,
                        c.btn_startup,
                        c.btn_open_themes,
                        c.btn_open_log,
                        c.btn_mp_import,
                        c.btn_mp_clear,
                    ] {
                        EnableWindow(h as HWND, enabled);
                    }
                    set_text(c.log_label as HWND, label);
                }
            }
        }
    }

    unsafe fn refresh_panel_state() {
        let Some(m) = PANEL_CTRLS.get() else {
            return;
        };
        let Ok(g) = m.lock() else {
            return;
        };
        let Some(c) = g.as_ref() else {
            return;
        };

        let text = match scpice::status_summary() {
            Ok(s) => {
                set_text(
                    c.btn_shortcut as HWND,
                    if s.shortcuts_installed {
                        "Hapus Shortcut"
                    } else {
                        "Pasang Shortcut"
                    },
                );
                set_text(
                    c.btn_startup as HWND,
                    if s.startup_enabled {
                        "Matikan Auto-Watch"
                    } else {
                        "Aktifkan Auto-Watch"
                    },
                );

                if let Ok(paths) = AppPaths::discover() {
                    populate_themes_and_schemes(
                        c.theme_combo as HWND,
                        c.scheme_combo as HWND,
                        &paths,
                        &s.current_theme,
                        &s.color_scheme,
                    );
                }

                format!(
                    "scpice           : v{}\r\n\
                     Rules Spicetify  : v{} ({})\r\n\
                     Spotify          : {} ({})\r\n\
                     Status Apps      : {}\r\n\
                     Backup           : {} (ver={}, with={})\r\n\
                     Tema / Skema     : {} / {}\r\n\
                     Extensions       : {}\r\n\
                     Custom Apps      : {}\r\n\
                     Spotify berjalan : {}\r\n\
                     Shortcut         : {}\r\n\
                     Auto-Watch login : {}\r\n\
                     Backup MP        : {}",
                    s.scpice_version,
                    s.rules_version,
                    if s.cache_active { "cache" } else { "bundled" },
                    s.spotify_version,
                    if s.is_appx { "AppX" } else { "Desktop" },
                    s.spotify_state,
                    s.backup_state,
                    empty_dash(&s.backup_version),
                    empty_dash(&s.backup_with),
                    empty_dash(&s.current_theme),
                    empty_dash(&s.color_scheme),
                    empty_dash(&s.extensions),
                    empty_dash(&s.custom_apps),
                    if s.spotify_running { "ya" } else { "tidak" },
                    if s.shortcuts_installed { "terpasang" } else { "belum" },
                    if s.startup_enabled { "aktif" } else { "nonaktif" },
                    if s.marketplace_backup_keys > 0 {
                        format!(
                            "{} ({} key, {} ext)",
                            s.marketplace_backup_source, s.marketplace_backup_keys, s.marketplace_backup_exts
                        )
                    } else {
                        "nonaktif".to_string()
                    },
                )
            }
            Err(e) => format!("Gagal membaca status: {e}"),
        };

        set_text(c.status_edit as HWND, &text);
    }

    unsafe fn populate_themes_and_schemes(
        theme_combo: HWND,
        scheme_combo: HWND,
        paths: &AppPaths,
        cur_theme: &str,
        cur_scheme: &str,
    ) {
        SendMessageW(theme_combo, CB_RESETCONTENT, 0, 0);
        let themes = scpice::list_themes(paths);
        let mut selected = 0usize;
        for (i, t) in themes.iter().enumerate() {
            let w = wide(t);
            SendMessageW(theme_combo, CB_ADDSTRING, 0, w.as_ptr() as LPARAM);
            if t == cur_theme {
                selected = i;
            }
        }
        if !themes.is_empty() {
            SendMessageW(theme_combo, CB_SETCURSEL, selected, 0);
        }
        populate_schemes(scheme_combo, paths, cur_theme, cur_scheme);
    }

    unsafe fn populate_schemes(
        scheme_combo: HWND,
        paths: &AppPaths,
        theme_name: &str,
        cur_scheme: &str,
    ) {
        SendMessageW(scheme_combo, CB_RESETCONTENT, 0, 0);
        let schemes = scpice::list_color_schemes(paths, theme_name);
        let mut selected = 0usize;
        for (i, s) in schemes.iter().enumerate() {
            let w = wide(s);
            SendMessageW(scheme_combo, CB_ADDSTRING, 0, w.as_ptr() as LPARAM);
            if s == cur_scheme {
                selected = i;
            }
        }
        if !schemes.is_empty() {
            SendMessageW(scheme_combo, CB_SETCURSEL, selected, 0);
        }
    }

    unsafe fn reload_schemes_for_selected_theme() {
        let (theme, _) = selected_theme_and_scheme();
        if let Some(m) = PANEL_CTRLS.get() {
            if let Ok(g) = m.lock() {
                if let Some(c) = g.as_ref() {
                    if let Ok(paths) = AppPaths::discover() {
                        populate_schemes(c.scheme_combo as HWND, &paths, &theme, "");
                    }
                }
            }
        }
    }

    fn selected_theme_and_scheme() -> (String, String) {
        unsafe {
            let Some(m) = PANEL_CTRLS.get() else {
                return (String::new(), String::new());
            };
            let Ok(g) = m.lock() else {
                return (String::new(), String::new());
            };
            let Some(c) = g.as_ref() else {
                return (String::new(), String::new());
            };
            (combo_selected_text(c.theme_combo as HWND), combo_selected_text(c.scheme_combo as HWND))
        }
    }

    unsafe fn combo_selected_text(combo: HWND) -> String {
        let idx = SendMessageW(combo, CB_GETCURSEL, 0, 0);
        if idx < 0 {
            return String::new();
        }
        let len = SendMessageW(combo, CB_GETLBTEXTLEN, idx as WPARAM, 0);
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; (len as usize) + 1];
        SendMessageW(combo, CB_GETLBTEXT, idx as WPARAM, buf.as_mut_ptr() as LPARAM);
        String::from_utf16_lossy(&buf[..len as usize])
    }

    unsafe fn create_control(
        parent: HWND,
        class: &str,
        text: &str,
        style: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        id: usize,
        font: *mut core::ffi::c_void,
    ) -> HWND {
        let cls = wide(class);
        let txt = wide(text);
        let hwnd = CreateWindowExW(
            0,
            cls.as_ptr(),
            txt.as_ptr(),
            style,
            x,
            y,
            w,
            h,
            parent,
            id as _,
            GetModuleHandleW(std::ptr::null()),
            std::ptr::null(),
        );
        SendMessageW(hwnd, WM_SETFONT, font as WPARAM, 1);
        hwnd
    }

    unsafe fn create_static(
        parent: HWND,
        text: &str,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        id: usize,
        font: *mut core::ffi::c_void,
    ) -> HWND {
        create_control(parent, "STATIC", text, WS_CHILD | WS_VISIBLE, x, y, w, h, id, font)
    }

    unsafe fn create_button(
        parent: HWND,
        text: &str,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        id: usize,
        is_default: bool,
        font: *mut core::ffi::c_void,
    ) -> HWND {
        let style = WS_CHILD
            | WS_VISIBLE
            | WS_TABSTOP
            | if is_default {
                BS_DEFPUSHBUTTON as u32
            } else {
                BS_PUSHBUTTON as u32
            };
        create_control(parent, "BUTTON", text, style, x, y, w, h, id, font)
    }

    unsafe fn set_text(hwnd: HWND, text: &str) {
        let w = wide(text);
        SetWindowTextW(hwnd, w.as_ptr());
    }

    fn empty_dash(s: &str) -> &str {
        if s.is_empty() {
            "-"
        } else {
            s
        }
    }

    fn log_and_alert(err: &str) {
        let mut msg = err.to_string();
        if let Ok(p) = AppPaths::discover() {
            fs_utils::append_log(&p.log_file, &format!("GUI launcher error: {err}"));
            msg.push_str(&format!("\n\nLog: {}", p.log_file.display()));
        }
        show_message("Spotify (scpice) - Error", &msg, true);
    }

    fn show_message(title: &str, body: &str, is_error: bool) {
        show_message_owned(std::ptr::null_mut(), title, body, is_error);
    }

    fn show_message_owned(hwnd: HWND, title: &str, body: &str, is_error: bool) {
        let wt = wide(title);
        let wb = wide(body);
        let flags = MB_OK | if is_error { MB_ICONERROR } else { MB_ICONINFORMATION };
        unsafe {
            MessageBoxW(hwnd, wb.as_ptr(), wt.as_ptr(), flags);
        }
    }

    fn confirm_yes_no(hwnd: HWND, title: &str, body: &str) -> bool {
        let wt = wide(title);
        let wb = wide(body);
        unsafe { MessageBoxW(hwnd, wb.as_ptr(), wt.as_ptr(), MB_YESNO | MB_ICONQUESTION) == IDYES }
    }

    fn pick_marketplace_backup_file(hwnd: HWND) -> Option<PathBuf> {
        let mut file_buf = vec![0u16; 1024];
        let filter: Vec<u16> = "Backup Marketplace (*.json;*.txt)\0*.json;*.txt\0All Files (*.*)\0*.*\0\0"
            .encode_utf16()
            .collect();
        let title = wide("Pilih File Backup Spicetify Marketplace");
        let mut ofn: OPENFILENAMEW = unsafe { std::mem::zeroed() };
        ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
        ofn.hwndOwner = hwnd;
        ofn.lpstrFilter = filter.as_ptr();
        ofn.lpstrFile = file_buf.as_mut_ptr();
        ofn.nMaxFile = file_buf.len() as u32;
        ofn.lpstrTitle = title.as_ptr();
        ofn.Flags = OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR;

        let ok = unsafe { GetOpenFileNameW(&mut ofn) };
        if ok == 0 {
            return None;
        }
        let end = file_buf.iter().position(|&c| c == 0).unwrap_or(file_buf.len());
        let path_str = String::from_utf16_lossy(&file_buf[..end]);
        if path_str.is_empty() {
            None
        } else {
            Some(PathBuf::from(path_str))
        }
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }
}
