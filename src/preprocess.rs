use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::thread;

use aho_corasick::{AhoCorasick, MatchKind};
use regex::bytes::Regex as BytesRegex;

use crate::fs_utils;
use crate::paths::AppPaths;
use crate::status::version_at_least;

pub const BUNDLED_CSS_MAP_JSON: &str = include_str!("../assets/css-map.json");
pub const BUNDLED_SPICETIFY_WRAPPER_JS: &str = include_str!("../assets/jsHelper/spicetifyWrapper.js");
pub const BUNDLED_EXP_FEATURES_JS: &str = include_str!("../assets/jsHelper/expFeatures.js");
pub const BUNDLED_HOME_CONFIG_JS: &str = include_str!("../assets/jsHelper/homeConfig.js");
pub const BUNDLED_SIDEBAR_CONFIG_JS: &str = include_str!("../assets/jsHelper/sidebarConfig.js");

const LEGACY_FIXED_WIDTH_GRID_CSS: &str = ".main-gridContainer-gridContainer.main-gridContainer-fixedWidth{grid-template-columns:repeat(auto-fill,var(--column-width,minmax(var(--min-column-width),1fr)))}";

const EXTRA_XPUI_CSS: &str = r#"
:where(.spicetify-topbar-button){align-items:center;display:flex}
.spicetify-topbar-button>button{align-items:center;display:flex;height:32px;justify-content:center;padding:0;width:32px}
:where(.main-addButton-button){align-items:center;background:transparent;border:0;color:rgba(var(--spice-rgb-text),.7);display:flex;height:32px;justify-content:center;padding:0;width:32px}
:where(.main-addButton-button):focus,:where(.main-addButton-button):hover{color:var(--spice-text)}
.main-addButton-button.main-addButton-active{color:var(--spice-button)}
.main-addButton-button.main-addButton-active:focus,.main-addButton-button.main-addButton-active:hover{color:var(--spice-button-active)}
.main-addButton-button.main-addButton-disabled{opacity:.4}
:where(.main-gridContainer-gridContainer){display:grid;grid-gap:var(--grid-gap);grid-auto-rows:min-content;grid-template-columns:repeat(auto-fill,minmax(var(--min-column-width),1fr))}
.main-gridContainer-fixedWidth{grid-template-columns:repeat(auto-fill,var(--column-width));width:calc((var(--column-count) - 1) * var(--grid-gap) + var(--column-count) * var(--column-width))}.main-cardImage-imageWrapper{background-color:var(--card-color,#333);border-radius:var(--card-image-radius,6px);box-shadow:0 8px 24px rgba(0,0,0,.5);padding-bottom:100%;position:relative;width:100%}.main-cardImage-circular{--card-image-radius:50%}.main-card-imagePlaceholder,.main-cardImage-image{height:100%;left:0;position:absolute;top:0;width:100%}.main-card-card{border-radius:8px;-webkit-box-flex:1;background:var(--spice-player);-ms-flex:1;flex:1;isolation:isolate;padding:16px;position:relative;-webkit-transition:background-color .3s;transition:background-color .3s;width:100%}.main-card-card:hover,.main-card-card[data-context-menu-open=true]{background:var(--spice-card)}.main-card-card:focus-within{background:var(--spice-card)}.main-card-card .main-card-cardLink{position:absolute;z-index:0}.RjYPjR7FsVf42b3a5Efm:before,.Z78JmW4GUvvxLXSFjb7R:not(:last-child):after{content:"\2022";margin:0 4px}.main-card-card a,.main-card-card button{position:relative;z-index:1}.main-card-cardLink{bottom:0;content:"";cursor:pointer;left:0;overflow:hidden;right:0;text-indent:100%;top:0;white-space:nowrap;z-index:0}.main-card-cardTitle{z-index:1}.main-card-cardTitleLink:focus,.main-card-cardTitleLink:hover{text-decoration:none}.Wmr5qZ5jui6X37XCrChA{opacity:0}.main-card-newEpisodeIndicator{margin-top:3px}.main-card-imageContainer{pointer-events:none;position:relative}.main-card-imageContainerOld,.main-card-imageContainerSkeleton{margin-bottom:16px}.main-card-cardMetadata{min-height:62px;line-clamp:2;-webkit-line-clamp:2;overflow:hidden;text-overflow:ellipsis}.main-card-DownloadStatusIndicator{bottom:12px;inset-inline-end:12px;position:absolute}.main-card-PlayButtonContainer{border-radius:500px;bottom:8px;-webkit-box-shadow:0 8px 8px rgba(var(--spice-rgb-shadow),.3);box-shadow:0 8px 8px rgba(var(--spice-rgb-shadow),.3);inset-inline-end:8px;opacity:0;pointer-events:none;position:absolute;-webkit-transform:translateY(8px);transform:translateY(8px);z-index:2}@media(pointer:coarse){.main-card-PlayButtonContainer{display:none}}@media(prefers-reduced-motion:no-preference){.main-card-PlayButtonContainer{-webkit-transition:opacity .2s ease-out,-webkit-transform .2s ease-out;transition:transform .2s ease-out,opacity .2s ease-out,-webkit-transform .2s ease-out}}.main-card-PlayButtonContainerVisible{opacity:1;pointer-events:auto;position:absolute;-webkit-transform:translateY(0);transform:translateY(0)}.main-card-cardContainer{--animation-speed:0.2s!important;white-space:normal}.main-card-card:hover .main-card-PlayButtonContainer,.main-card-cardContainer:hover .main-card-PlayButtonContainer{opacity:1;-webkit-transform:translateY(0);transform:translateY(0)}.main-card-card:focus-within .main-card-PlayButtonContainer,.main-card-cardContainer:focus-within{opacity:1;-webkit-transform:translateY(0);transform:translateY(0)}@media(pointer:fine){.main-card-card .main-card-cardLink:hover{cursor:pointer}.main-card-card:hover .main-card-PlayButtonContainer,.main-card-cardContainer:hover .main-card-PlayButtonContainer{opacity:1;pointer-events:auto;position:absolute}.main-card-card:focus-within .main-card-PlayButtonContainer,.main-card-cardContainer:focus-within .main-card-PlayButtonContainer{opacity:1;pointer-events:auto;position:absolute}}.main-card-cardMetadata,.v3isO2phyJAoZRkmme0G{display:-webkit-box;-webkit-box-orient:vertical}
"#;

const MAX_PATCH_WORKERS: usize = 8;

#[derive(Debug, Clone)]
pub struct PreprocessFlags {
    pub disable_sentry: bool,
    pub disable_logging: bool,
    pub remove_rtl: bool,
    pub expose_apis: bool,
    pub spotify_ver: String,
}

pub fn load_css_map(paths: &AppPaths) -> HashMap<String, String> {
    let cached = paths.cached_css_map();
    if let Ok(raw) = fs::read_to_string(&cached) {
        if let Ok(map) = serde_json::from_str::<HashMap<String, String>>(&raw) {
            println!("  Menggunakan css-map.json dari cache ({} entri).", map.len());
            return map;
        }
    }
    let map = serde_json::from_str::<HashMap<String, String>>(BUNDLED_CSS_MAP_JSON).unwrap_or_default();
    println!("  Menggunakan css-map.json bawaan ({} entri).", map.len());
    map
}

pub fn load_js_helper(paths: &AppPaths, name: &str) -> String {
    let cached = paths.cached_js_helper(name);
    if let Ok(raw) = fs::read_to_string(&cached) {
        if !raw.is_empty() {
            return raw;
        }
    }
    match name {
        "spicetifyWrapper.js" => BUNDLED_SPICETIFY_WRAPPER_JS.to_string(),
        "expFeatures.js" => BUNDLED_EXP_FEATURES_JS.to_string(),
        "homeConfig.js" => BUNDLED_HOME_CONFIG_JS.to_string(),
        "sidebarConfig.js" => BUNDLED_SIDEBAR_CONFIG_JS.to_string(),
        _ => String::new(),
    }
}

struct CssReplacers {
    map: HashMap<String, String>,
    js_ac: Option<AhoCorasick>,
    js_repls: Vec<String>,
    css_ac: Option<AhoCorasick>,
    css_repls: Vec<String>,
}

impl CssReplacers {
    fn new(map: HashMap<String, String>) -> Self {
        if map.is_empty() {
            return Self {
                map,
                js_ac: None,
                js_repls: Vec::new(),
                css_ac: None,
                css_repls: Vec::new(),
            };
        }

        let mut js_pats = Vec::with_capacity(map.len() * 2);
        let mut js_repls = Vec::with_capacity(map.len() * 2);
        let mut css_pats = Vec::with_capacity(map.len());
        let mut css_repls = Vec::with_capacity(map.len());

        for (k, v) in &map {
            js_pats.push(format!("{k}:"));
            js_repls.push(format!("\"{v}\":"));
            js_pats.push(k.clone());
            js_repls.push(v.clone());

            css_pats.push(k.clone());
            css_repls.push(v.clone());
        }

        let js_ac = AhoCorasick::builder()
            .match_kind(MatchKind::LeftmostLongest)
            .build(&js_pats)
            .ok();
        let css_ac = AhoCorasick::builder()
            .match_kind(MatchKind::LeftmostLongest)
            .build(&css_pats)
            .ok();

        Self {
            map,
            js_ac,
            js_repls,
            css_ac,
            css_repls,
        }
    }

    fn replace_js(&self, input: &str) -> String {
        let mut out = input.to_string();
        fs_utils::replace_all_fn(&mut out, r"\b[a-zA-Z0-9_]{16,21}[ \t]+:", |caps| {
            let full = caps[0];
            let key = full.trim_end_matches(':').trim_end_matches([' ', '\t']);
            if let Some(val) = self.map.get(key) {
                format!("\"{val}\":")
            } else {
                full.to_string()
            }
        });
        if let Some(ac) = &self.js_ac {
            ac.replace_all(&out, &self.js_repls)
        } else {
            out
        }
    }

    fn replace_css(&self, input: &str) -> String {
        if let Some(ac) = &self.css_ac {
            ac.replace_all(input, &self.css_repls)
        } else {
            input.to_string()
        }
    }
}

pub fn start(
    paths: &AppPaths,
    spotify_path: &Path,
    extracted_apps_path: &Path,
    flags: &PreprocessFlags,
) -> Result<(), String> {
    let app_path = extracted_apps_path.join("xpui");
    if !app_path.exists() {
        return Err(format!("Folder {} tidak ditemukan.", app_path.display()));
    }

    let css_map = load_css_map(paths);
    let replacers = CssReplacers::new(css_map);

    validate_release_build(spotify_path)?;
    extract_v8_snapshot(spotify_path, &app_path);

    let files = fs_utils::collect_files_with_ext(&app_path, &[".js", ".css", ".html"]);
    let total = files.len();
    let workers = thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .min(MAX_PATCH_WORKERS)
        .max(1);
    let next_idx = AtomicUsize::new(0);
    let done = AtomicUsize::new(0);
    let errors: Mutex<Vec<String>> = Mutex::new(Vec::new());

    println!("  Mempatch {total} file dengan {workers} worker...");
    thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| loop {
                let i = next_idx.fetch_add(1, Ordering::Relaxed);
                if i >= total {
                    break;
                }
                let path = &files[i];
                if let Err(err) = patch_single_file(path, flags, &replacers) {
                    if let Ok(mut g) = errors.lock() {
                        g.push(err);
                    }
                }
                done.fetch_add(1, Ordering::Relaxed);
            });
        }
    });

    if let Ok(g) = errors.lock() {
        if !g.is_empty() {
            println!("  [warn] {} file gagal diproses (pertama: {})", g.len(), g[0]);
        }
    }
    println!("[ok] Preprocessing selesai ({} file).", done.load(Ordering::Relaxed));
    Ok(())
}

pub fn start_css(extracted_apps_path: &Path) {
    let app_path = extracted_apps_path.join("xpui");
    if !app_path.exists() {
        return;
    }
    let css_files: Vec<PathBuf> = fs_utils::collect_files_with_ext(&app_path, &[".css"])
        .into_iter()
        .filter(|p| {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            !(name.starts_with("pip-mini-player") && name.ends_with(".css"))
        })
        .collect();

    let total = css_files.len();
    let workers = thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .min(MAX_PATCH_WORKERS)
        .max(1);
    let next_idx = AtomicUsize::new(0);

    thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| loop {
                let i = next_idx.fetch_add(1, Ordering::Relaxed);
                if i >= total {
                    break;
                }
                let _ = fs_utils::modify_file(&css_files[i], color_variable_replace);
            });
        }
    });
}

fn validate_release_build(spotify_path: &Path) -> Result<(), String> {
    let candidate = if cfg!(windows) {
        let dll = spotify_path.join("spotify.dll");
        let exe = spotify_path.join("spotify.exe");
        if dll.exists() {
            Some(dll)
        } else if exe.exists() {
            Some(exe)
        } else {
            None
        }
    } else if cfg!(target_os = "macos") {
        let p = spotify_path.join("..").join("MacOS").join("Spotify");
        if p.exists() {
            Some(p)
        } else {
            None
        }
    } else {
        None
    };

    let Some(bin_path) = candidate else {
        return Ok(());
    };

    let bytes = match fs::read(&bin_path) {
        Ok(b) => b,
        Err(e) => {
            println!("  [warn] Tidak bisa memeriksa build type {}: {e}", bin_path.display());
            return Ok(());
        }
    };

    let Ok(re) =
        BytesRegex::new(r"(Master|Release|PR|Local) Build.+(?:cef_)?(\d+\.\d+\.\d+\+g[0-9a-f]+\+chromium-\d+\.\d+\.\d+\.\d+)")
    else {
        return Ok(());
    };

    if let Some(caps) = re.captures(&bytes) {
        let build_type = String::from_utf8_lossy(&caps[1]);
        if build_type != "Release" {
            return Err(format!(
                "Build Spotify terdeteksi `{build_type}`. Spicetify hanya mendukung build `Release`."
            ));
        }
        println!("  Build Spotify tervalidasi: Release.");
    }
    Ok(())
}

fn extract_v8_snapshot(spotify_path: &Path, app_path: &Path) {
    let resources_dir = if cfg!(target_os = "macos") {
        spotify_path
            .join("..")
            .join("Frameworks")
            .join("Chromium Embedded Framework.framework")
            .join("Resources")
    } else {
        spotify_path.to_path_buf()
    };

    let Ok(entries) = fs::read_dir(&resources_dir) else {
        return;
    };

    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if !entry.path().is_dir()
            && name.starts_with("v8_context_snapshot")
            && name.ends_with(".bin")
        {
            match fs_utils::read_utf16le_between_markers(
                &entry.path(),
                b"var __webpack_modules__={",
                b"xpui-modules.js.map",
            ) {
                Ok(extracted) => {
                    if let Err(e) = fs::write(app_path.join("xpui-modules.js"), extracted.as_bytes()) {
                        println!("  [warn] Gagal menulis xpui-modules.js: {e}");
                    } else {
                        println!("  V8 snapshot diekstrak ke xpui-modules.js.");
                    }
                    break;
                }
                Err(_) => continue,
            }
        }
    }
}

fn patch_single_file(
    path: &Path,
    flags: &PreprocessFlags,
    replacers: &CssReplacers,
) -> Result<(), String> {
    let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    let ext = path.extension().and_then(|n| n.to_str()).unwrap_or("");

    match ext {
        "js" => {
            fs_utils::modify_file(path, |orig| {
                let mut content = orig.to_string();

                if flags.disable_sentry
                    && (file_name == "xpui.js" || file_name == "xpui-snapshot.js")
                {
                    content = disable_sentry(content);
                }

                if flags.disable_logging {
                    content = disable_logging(content);
                }

                if flags.expose_apis {
                    match file_name {
                        "xpui-modules.js" | "xpui-snapshot.js" => {
                            content = expose_apis_main(content);
                            content = expose_apis_vendor(content);
                        }
                        "xpui.js" => {
                            content = expose_apis_main(content);
                            if version_at_least(&flags.spotify_ver, 1, 2, 57) {
                                content = expose_apis_vendor(content);
                            }
                        }
                        "vendor~xpui.js" => {
                            content = expose_apis_vendor(content);
                        }
                        _ => {}
                    }

                    if version_at_least(&flags.spotify_ver, 1, 2, 28)
                        && !version_at_least(&flags.spotify_ver, 1, 2, 58)
                    {
                        fs_utils::replace_once_fn(&mut content, r"(typeName\])", |caps| {
                            format!("{} || []", caps[1])
                        });
                    }

                    if version_at_least(&flags.spotify_ver, 1, 2, 0)
                        && !version_at_least(&flags.spotify_ver, 1, 2, 78)
                    {
                        fs_utils::replace_once_fn(&mut content, r"\(\(\{[^}]*,\s*imageSrc", |caps| {
                            format!("Spicetify.Snackbar.enqueueImageSnackbar={}", caps[0])
                        });
                    }

                    content = additional_patches(content);
                }

                if matches!(
                    file_name,
                    "dwp-top-bar.js" | "dwp-now-playing-bar.js" | "dwp-home-chips-row.js"
                ) {
                    fs_utils::replace_once_fn(&mut content, r"e\.state\.cinemaState", |_| {
                        "e.state?.cinemaState".to_string()
                    });
                }

                content = replacers.replace_js(&content);
                color_variable_replace_for_js(content)
            })?;
        }
        "css" => {
            fs_utils::modify_file(path, |orig| {
                let mut content = replacers.replace_css(orig);
                if flags.remove_rtl {
                    content = remove_rtl(content);
                }
                if file_name == "xpui.css" || file_name == "xpui-snapshot.css" {
                    content.push_str(EXTRA_XPUI_CSS);
                    content.push_str(LEGACY_FIXED_WIDTH_GRID_CSS);
                }
                content
            })?;
        }
        "html" => {
            fs_utils::modify_file(path, |orig| {
                let mut tags = String::new();
                tags.push_str("<link rel='stylesheet' class='userCSS' href='colors.css'>\n");
                tags.push_str("<link rel='stylesheet' class='userCSS' href='user.css'>\n");
                if flags.expose_apis {
                    tags.push_str("<script src='helper/spicetifyWrapper.js'></script>\n");
                    tags.push_str("<!-- spicetify helpers -->\n");
                }
                let mut content = orig.to_string();
                fs_utils::replace_all_fn(&mut content, r#"<body(\sclass="[^"]*")?>"#, |caps| {
                    format!("{}\n{tags}", caps[0])
                });
                content
            })?;
        }
        _ => {}
    }

    Ok(())
}

fn disable_sentry(mut input: String) -> String {
    fs_utils::replace_all_fn(&mut input, "/864e5<30", |_| "<0".to_string());
    input
}

fn disable_logging(mut input: String) -> String {
    let empty_patterns = [
        r"sp://logging/v3/\w+",
        r#"[^"\/]+\/[^"\/]+\/(public\/)?v3\/events"#,
    ];
    for pat in empty_patterns {
        fs_utils::replace_all_fn(&mut input, pat, |_| String::new());
    }

    let return_void_patterns = [
        r#"key:"registerEventListeners",value:function\(\)\{"#,
        r#"key:"logImpression",value:function\([\w,]+\)\{"#,
        r#"key:"logNonAuthImpression",value:function\([\w,]+\)\{"#,
        r#"key:"logNavigation",value:function\([\w,]+\)\{"#,
        r#"key:"handleBackgroundStates",value:function\(\)\{"#,
        r#"key:"createLoggingParams",value:function\([\w,]+\)\{"#,
        r#"key:"initSendingEvents",value:function\(\)\{"#,
        r#"key:"flush",value:function\(\)\{"#,
        r#"key:"addItemInEventsStorage",value:function\([^)]*\)\s*\{"#,
        r#"key:"addEventsToESSData",value:function\([^)]*\)\s*\{"#,
        r"registerEventListeners\([^)]*\)\s*\{",
        r"logImpression\([^)]*\)\s*\{",
        r"logNavigation\([^)]*\)\s*\{",
        r"handleBackgroundStates\([^)]*\)\s*\{",
        r"initSendingEvents\([^)]*\)\s*\{",
        r"sendEvents\([^)]*\)\s*\{",
        r"storeEvent\([^)]*\)\s*\{",
        r"addItemInEventsStorage\([^)]*\)\s*\{",
        r"addEventsToESSData\([^)]*\)\s*\{",
    ];
    for pat in return_void_patterns {
        fs_utils::replace_all_fn(&mut input, pat, |c| format!("{}return;", c[0]));
    }

    let return_ids_single = [
        r#"key:"logInteraction",value:function\([\w,]+\)\{"#,
        r#"key:"logNonAuthInteraction",value:function\([\w,]+\)\{"#,
        r"logInteraction\([^)]*\)\s*\{",
    ];
    for pat in return_ids_single {
        fs_utils::replace_all_fn(&mut input, pat, |c| {
            format!("{}return {{interactionId:null,pageInstanceId:null}};", c[0])
        });
    }

    let return_ids_plural = [
        r#"key:"createLoggingParams",value:function\([^)]*\)\s*\{"#,
        r"createLoggingParams\([^)]*\)\s*\{",
    ];
    for pat in return_ids_plural {
        fs_utils::replace_all_fn(&mut input, pat, |c| {
            format!("{}return {{interactionIds:null,pageInstanceIds:null}};", c[0])
        });
    }

    let return_fired = [
        r#"key:"lastFlush",value:function\(\)\{"#,
        r"lastFlush\([^)]*\)\s*\{",
    ];
    for pat in return_fired {
        fs_utils::replace_all_fn(&mut input, pat, |c| {
            format!("{}return Promise.resolve({{fired:true}});", c[0])
        });
    }

    fs_utils::replace_all_fn(
        &mut input,
        r#"(\{key:"send",value:function\([\w,]+\))\{[\d\w\s,{}()\[\]\.,!\?=>&|;:_""]+?\}(\},\{key:"hasContext")"#,
        |c| format!("{}{{return;}}{}", c[1], c[2]),
    );

    input
}

fn remove_rtl(mut input: String) -> String {
    fs_utils::replace_all_fn(&mut input, r"\}\[dir=ltr\]\s?", |_| "} ".to_string());
    fs_utils::replace_all_fn(&mut input, r"html\[dir=ltr\]", |_| "html".to_string());
    fs_utils::replace_all_fn(&mut input, r",\s?\[dir=rtl\].+?(\{.+?\})", |c| c[1].to_string());
    fs_utils::replace_all_fn(&mut input, r"[\w\-\.]+\[dir=rtl\].+?\{.+?\}", |_| String::new());
    fs_utils::replace_all_fn(&mut input, r"\}\[lang=ar\].+?\{.+?\}", |_| "}".to_string());
    fs_utils::replace_all_fn(&mut input, r"\}\[dir=rtl\].+?\{.+?\}", |_| "}".to_string());
    fs_utils::replace_all_fn(&mut input, r"\}html\[dir=rtl\].+?\{.+?\}", |_| "}".to_string());
    fs_utils::replace_all_fn(&mut input, r"\}html\[lang=ar\].+?\{.+?\}", |_| "}".to_string());
    fs_utils::replace_all_fn(&mut input, r"\[lang=ar\].+?\{.+?\}", |_| String::new());
    fs_utils::replace_all_fn(&mut input, r"html\[dir=rtl\].+?\{.+?\}", |_| String::new());
    fs_utils::replace_all_fn(&mut input, r"html\[lang=ar\].+?\{.+?\}", |_| String::new());
    fs_utils::replace_all_fn(&mut input, r"\[dir=rtl\][^)]+?\{.+?\}", |_| String::new());
    input
}

fn additional_patches(mut input: String) -> String {
    fs_utils::replace_all_fn(
        &mut input,
        r"\(0,([\w$]+)\.jsx\)\([\w$]+\.[\w$]+,\{([^{}]*\bcanToggleCanvas:[^{}]*)\}\)",
        |c| {
            let props = format!(",{}", c[2]);
            if !props.contains(",context:") || !props.contains(",item:") {
                return c[0].to_string();
            }
            format!("(0,{}.jsx)(Spicetify.ContextMenuV2._Provider,{{children:{}}})", c[1], c[0])
        },
    );

    fs_utils::replace_all_fn(
        &mut input,
        r#"((?:\w+ ?)?[\w$]+=)(\{kind:"Document",definitions:\[\{(?:\w+:[\w"]+,)+name:\{(?:\w+:[\w"]+,?)+value:("\w+"))"#,
        |c| format!("{}Spicetify.GraphQL.Definitions[{}]={}", c[1], c[3], c[2]),
    );
    fs_utils::replace_all_fn(
        &mut input,
        r#"(=new [\w_\$][\w_\$\d]*\.[\w_\$][\w_\$\d]*\("(\w+)","(query|mutation)","[\w\d]{64}",null\))"#,
        |c| format!("=Spicetify.GraphQL.Definitions[\"{}\"]{}", c[2], c[1]),
    );

    input
}

fn patch_context_menu_v2(mut input: String) -> String {
    let Ok(comp_re) = fs_utils::get_regex(r"function\(\{((?:[^{}]|\{[^{}]*\})*)\},[\w$]+\)\{") else {
        return input;
    };
    let Ok(children_re) = fs_utils::get_regex(r"(?:^|,)\s*children\s*:\s*([\w$]+)") else {
        return input;
    };

    let mut insert_at: Option<usize> = None;
    let mut children_ident = String::new();

    for caps in comp_re.captures_iter(&input) {
        let Some(full) = caps.get(0) else {
            continue;
        };
        let props = caps.get(1).map(|m| m.as_str()).unwrap_or("");
        if !props.contains("onClose:")
            || !props.contains("getInitialFocusElement:")
            || !props.contains("disableV2LeadingSlot:")
            || props.contains("withDefaultClassNames:")
        {
            continue;
        }
        let Some(ch) = children_re.captures(props) else {
            continue;
        };
        if insert_at.is_some() {
            insert_at = None;
            children_ident.clear();
            break;
        }
        insert_at = Some(full.end());
        children_ident = ch[1].to_string();
    }

    if let Some(idx) = insert_at {
        let patch = format!("{children_ident}=[Spicetify.ContextMenuV2.renderItems(),{children_ident}].flat();");
        input.insert_str(idx, &patch);
        return input;
    }

    fs_utils::replace_once_fn(&mut input, r#"("Menu".+?children:)([\w$][\w$\d]*)"#, |c| {
        format!("{}[Spicetify.ContextMenuV2.renderItems(),{}].flat()", c[1], c[2])
    });
    input
}

fn expose_apis_main(mut input: String) -> String {
    if let Some(cm) = fs_utils::find_first_match(&input, r#".*(?:value:"contextmenu"|"[^"]*":"context-menu")"#) {
        let cropped = &cm[0];
        if let Some(rm) = fs_utils::find_last_match(cropped, r"([a-zA-Z_\$][\w\$]*)\.useRef") {
            let react = &rm[1];
            let old = fs_utils::find_last_match(
                cropped,
                r"([a-zA-Z_\$][\w\$]*)=[\w_$]+\.menu[^}]*,([a-zA-Z_\$][\w\$]*)=[\w_$]+\.trigger[^}]*,([a-zA-Z_\$][\w\$]*)=[\w_$]+\.triggerRef",
            );
            let cur = fs_utils::find_last_match(
                cropped,
                r"\(\{[^}]*menu:([a-zA-Z_\$][\w\$]*),[^}]*trigger:([a-zA-Z_\$][\w\$]*),[^}]*triggerRef:([a-zA-Z_\$][\w\$]*)",
            );
            let (menu, trigger, target) = if let Some(m) = old {
                (m[1].clone(), m[2].clone(), m[3].clone())
            } else if let Some(m) = cur {
                (m[1].clone(), m[2].clone(), m[3].clone())
            } else {
                ("e.menu".to_string(), "e.trigger".to_string(), "e.triggerRef".to_string())
            };

            fs_utils::replace_all_fn(
                &mut input,
                r#"\(0,([\w_$]+)\.jsx\)\((?:[\w_$]+\.[\w_$]+,\{value:"contextmenu"[^}]+\}\)\}\)|"[\w-]+",\{[^}]+:"context-menu"[^}]+\}\))"#,
                |c| {
                    format!(
                        "(0,{}.jsx)((Spicetify.ContextMenuV2._context||(Spicetify.ContextMenuV2._context={react}.createContext(null))).Provider,{{value:{{props:{menu}?.props,trigger:{trigger},target:{target}}},children:{}}})",
                        c[1], c[0]
                    )
                },
            );
        }
    }

    fs_utils::replace_all_fn(
        &mut input,
        r"(?:\w+ |,)([\w$]+)=(\([\w$]+=[\w$]+\.dispatch)",
        |c| {
            format!(
                ";globalThis.Spicetify.showNotification=(message,isError=false,msTimeout)=>{}({{message,feedbackType:isError?\"ERROR\":\"NOTICE\",msTimeout}});const {}={}",
                c[1], c[1], c[2]
            )
        },
    );
    fs_utils::replace_all_fn(&mut input, r#"\["spotify:show.+?\]"#, |_| "[]".to_string());
    fs_utils::replace_all_fn(
        &mut input,
        r"\w+\(\)\.createElement\(\w+,\{onChange:this\.handleSaberStateChange\}\),",
        |_| String::new(),
    );
    fs_utils::replace_all_fn(&mut input, r#""data-testid":("user-widget-link")?"#, |c| {
        if !c[1].is_empty() {
            c[0].to_string()
        } else {
            "\"\":".to_string()
        }
    });
    fs_utils::replace_all_fn(
        &mut input,
        r#"((?:setTitlebarHeight|registerFactory)[\w(){}<>:.,&$!=;""?!#%/\- ]+)(\{version:[a-zA-Z_\$][\w\$]*,)"#,
        |c| format!("{}Spicetify._platform={}", c[1], c[2]),
    );
    fs_utils::replace_all_fn(
        &mut input,
        r"(,[\w$]+=)(([$\w,.:=;(){}]+\(\{session:[\w$]+,features:[\w$]+,seoExperiment:[\w$]+\}))",
        |c| format!("{}Spicetify.Platform.ReduxStore={}", c[1], c[2]),
    );
    fs_utils::replace_all_fn(
        &mut input,
        r"(,[$\w]+=)((function\([\w$]{1}\)\{var [\w$]+=[\w$]+\.platform,[\w$]+=[\w$]+\.children,)|(\(\{platform:[\w$]+,children:[\w$]+\}\)=>\{))",
        |c| format!("{}Spicetify.ReactComponent.PlatformProvider={}", c[1], c[2]),
    );
    fs_utils::replace_all_fn(
        &mut input,
        r"document\.pictureInPictureElement&&\(\w+\.current=[!\w]+,document\.exitPictureInPicture\(\)\),\w+\.current=null",
        |_| String::new(),
    );
    fs_utils::replace_all_fn(
        &mut input,
        r"\b\w\s*\(\)\s*[^;,]*enqueueCustomSnackbar:\s*(\w)\s*[^;]*;",
        |c| format!("{}Spicetify.Snackbar.enqueueCustomSnackbar={};", c[0], c[1]),
    );
    fs_utils::replace_all_fn(
        &mut input,
        r"(=)[^=]*\(\)\.enqueueCustomSnackbar;",
        |c| format!("=Spicetify.Snackbar.enqueueCustomSnackbar{};", c[1]),
    );
    fs_utils::replace_all_fn(
        &mut input,
        r"(=)(\(\(\{[^}]*,\s*imageSrc)",
        |c| format!("{}Spicetify.Snackbar.enqueueImageSnackbar={}", c[1], c[2]),
    );
    fs_utils::replace_once_fn(
        &mut input,
        r"(;const [\w\d]+=)((?:\(0,[\w\d]+\.memo\))[\(\d,\w\.\){:}=]+\=[\d\w]+\.[\d\w]+\.getLocaleForURLPath\(\))",
        |c| format!("{}Spicetify.ReactComponent.Navigation={}", c[1], c[2]),
    );

    patch_context_menu_v2(input)
}

fn expose_apis_vendor(mut input: String) -> String {
    fs_utils::replace_all_fn(&mut input, r",(\w+)\.prototype\.toAppType", |c| {
        format!(",(globalThis.Spicetify.URI={}){}", c[1], c[0])
    });

    if !input.contains("Spicetify.URI") {
        if let Some(m) = fs_utils::find_first_match(
            &input,
            r"(?:class ([\w$_]+)\{constructor|([\w$_]+)=function\(\)\{function ?[\w$_]+)\([\w$.,={}]+\)\{[\w !?:=.,>&(){}\[\];]*this\.hasBase62Id",
        ) {
            if let Some(mut uri_block) = fs_utils::seek_to_close_paren(
                &input,
                r"\{(?:constructor|function ?[\w$_]+)\([\w$.,={}]+\)\{[\w !?:=.,>&(){}\[\];]*this\.hasBase62Id",
                b'{',
                b'}',
            ) {
                let ident = if !m[1].is_empty() {
                    m[1].clone()
                } else {
                    uri_block.push_str("()");
                    m[2].clone()
                };
                if let Some(pos) = input.find(&uri_block) {
                    let replacement = format!("{uri_block};Spicetify.URI={ident};");
                    input.replace_range(pos..pos + uri_block.len(), &replacement);
                }
            }
        }
    }

    fs_utils::replace_all_fn(&mut input, r"(\w+ [\w$_]+)=[\w$_]+\([\w$_]+>>>0\)", |c| {
        format!("{}=Spicetify._getStyledClassName(arguments,this)", c[1])
    });
    fs_utils::replace_all_fn(&mut input, r"([\w\$_]+)\.setDefaultProps=", |c| {
        format!("Spicetify.Tippy={};{}", c[1], c[0])
    });
    fs_utils::replace_all_fn(
        &mut input,
        r"([\w$]+)=((?:function|\()([\w$.,{}()= ]+(?:springConfig|overshootClamping)){2})",
        |c| format!("{}=Spicetify.ReactFlipToolkit.spring={}", c[1], c[2]),
    );
    fs_utils::replace_all_fn(
        &mut input,
        r"\w+\s*=\s*\w\.call\(this,[^)]+\)\s*\|\|\s*this\)\.enqueueSnackbar",
        |c| format!("Spicetify.Snackbar={}", c[0]),
    );

    input
}

fn color_variable_replace(orig: &str) -> String {
    let mut content = orig.to_string();

    fs_utils::replace_all_fn(
        &mut content,
        r"#(181818|212121|282828|242424|1f1f1f|121212|1a1a1a|2a2a2a|000000|000|b3b3b3|a7a7a7|1db954|1877f2|1ed760|1fdf64|169c46|535353|333333|333|7f7f7f|4687d6|2e77d0|e22134|cd1a2b)\b",
        |c| {
            match c[0] {
                "#181818" | "#212121" => "var(--spice-player)",
                "#282828" => "var(--spice-card)",
                "#242424" | "#1f1f1f" => "var(--spice-main-elevated)",
                "#121212" => "var(--spice-main)",
                "#1a1a1a" => "var(--spice-highlight)",
                "#2a2a2a" => "var(--spice-highlight-elevated)",
                "#000" | "#000000" => "var(--spice-sidebar)",
                "#b3b3b3" | "#a7a7a7" => "var(--spice-subtext)",
                "#1db954" | "#1877f2" => "var(--spice-button)",
                "#1ed760" | "#1fdf64" | "#169c46" => "var(--spice-button-active)",
                "#535353" => "var(--spice-button-disabled)",
                "#333" | "#333333" => "var(--spice-tab-active)",
                "#7f7f7f" => "var(--spice-misc)",
                "#4687d6" | "#2e77d0" => "var(--spice-notification)",
                "#e22134" | "#cd1a2b" => "var(--spice-notification-error)",
                other => other,
            }
            .to_string()
        },
    );

    fs_utils::replace_all_fn(&mut content, r"(?i)#ffffff([0-9a-f]{2})\b", |c| {
        format_hex_alpha(c[1], 255.0).unwrap_or_else(|| c[0].to_string())
    });
    fs_utils::replace_all_fn(&mut content, r"(?i)#fff([0-9a-f])\b", |c| {
        format_hex_alpha(c[1], 15.0).unwrap_or_else(|| c[0].to_string())
    });
    fs_utils::replace_all_fn(&mut content, r"(white;|#fff|#ffffff|#f8f8f8)\b", |_| {
        "var(--spice-text)".to_string()
    });
    fs_utils::replace_all_fn(&mut content, r"(?i)rgba\(\s*255\s*,\s*255\s*,\s*255\s*,", |_| {
        "rgba(var(--spice-rgb-text),".to_string()
    });
    fs_utils::replace_all_fn(&mut content, r"rgba\(18,18,18,([\d\.]+)\)", |c| {
        format!("rgba(var(--spice-rgb-main),{})", c[1])
    });
    fs_utils::replace_all_fn(&mut content, r"rgba\(40,40,40,([\d\.]+)\)", |c| {
        format!("rgba(var(--spice-rgb-card),{})", c[1])
    });
    fs_utils::replace_all_fn(&mut content, r"rgba\(0,0,0,([\d\.]+)\)", |c| {
        format!("rgba(var(--spice-rgb-shadow),{})", c[1])
    });
    fs_utils::replace_all_fn(&mut content, r"hsla\(0,0%,100%,\.9\)", |_| {
        "rgba(var(--spice-rgb-text),.9)".to_string()
    });
    fs_utils::replace_all_fn(&mut content, r"hsla\(0,0%,100%,([\d\.]+)\)", |c| {
        format!("rgba(var(--spice-rgb-selected-row),{})", c[1])
    });

    content
}

fn format_hex_alpha(hex: &str, max_val: f64) -> Option<String> {
    let alpha = u8::from_str_radix(hex, 16).ok()?;
    let ratio = (alpha as f64) / max_val;
    let formatted = format!("{ratio:.6}").trim_end_matches('0').trim_end_matches('.').to_string();
    let final_str = if formatted.is_empty() { "0" } else { &formatted };
    Some(format!("rgba(var(--spice-rgb-text),{final_str})"))
}

fn color_variable_replace_for_js(mut content: String) -> String {
    fs_utils::replace_all_fn(&mut content, r##""#1db954""##, |_| {
        r#" getComputedStyle(document.body).getPropertyValue("--spice-button").trim()"#.to_string()
    });
    fs_utils::replace_all_fn(&mut content, r##""#b3b3b3""##, |_| {
        r#" getComputedStyle(document.body).getPropertyValue("--spice-subtext").trim()"#.to_string()
    });
    fs_utils::replace_all_fn(&mut content, r##""#ffffff""##, |_| {
        r#" getComputedStyle(document.body).getPropertyValue("--spice-text").trim()"#.to_string()
    });
    fs_utils::replace_all_fn(&mut content, r#"color:"white""#, |_| {
        r#"color:"var(--spice-text)""#.to_string()
    });
    content
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn css_color_replacement_works() {
        let out = color_variable_replace(
            ".a{background:#121212;color:#b3b3b3;box-shadow:0 2px rgba(0,0,0,.5);border-color:#ffffff80}",
        );
        assert!(out.contains("var(--spice-main)"));
        assert!(out.contains("var(--spice-subtext)"));
        assert!(out.contains("rgba(var(--spice-rgb-shadow),.5)"));
        assert!(out.contains("rgba(var(--spice-rgb-text),"));
    }

    #[test]
    fn css_map_replaces_keys_in_js_and_css() {
        let mut map = HashMap::new();
        map.insert("abcd1234efgh5678".to_string(), "main-view-container".to_string());
        let rep = CssReplacers::new(map);
        let js = rep.replace_js("const x={abcd1234efgh5678:1,y:'abcd1234efgh5678'};");
        assert!(js.contains("\"main-view-container\":1"));
        assert!(js.contains("'main-view-container'"));
        let css = rep.replace_css(".abcd1234efgh5678{color:red}");
        assert_eq!(css, ".main-view-container{color:red}");
    }

    #[test]
    fn bundled_assets_are_non_empty() {
        assert!(!BUNDLED_CSS_MAP_JSON.is_empty());
        assert!(!BUNDLED_SPICETIFY_WRAPPER_JS.is_empty());
        assert!(!BUNDLED_EXP_FEATURES_JS.is_empty());
        assert!(!BUNDLED_HOME_CONFIG_JS.is_empty());
        assert!(!BUNDLED_SIDEBAR_CONFIG_JS.is_empty());
    }
}
