use std::collections::HashMap;
use std::fs;
use std::path::Path;

use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::color;
use crate::config::{AppConfig, IniFile};
use crate::fs_utils;
use crate::marketplace;
use crate::paths::AppPaths;
use crate::preprocess;
use crate::state::AppState;
use crate::status::{version_at_least, SpotifyState};

#[derive(Debug, Clone, Default, Deserialize)]
struct AppManifest {
    #[serde(default)]
    subfiles: Vec<String>,
    #[serde(default)]
    subfiles_extension: Vec<String>,
    #[serde(default)]
    assets: Vec<String>,
}

#[derive(Debug, Serialize)]
struct SpicetifyConfigJson {
    theme_name: String,
    scheme_name: String,
    schemes: HashMap<String, HashMap<String, String>>,
}

struct AdditionalFlags {
    current_theme: String,
    color_scheme: String,
    inject_theme_js: bool,
    check_spicetify_update: bool,
    extensions: Vec<String>,
    custom_apps: Vec<String>,
    sidebar_config: bool,
    home_config: bool,
    exp_features: bool,
    spicetify_ver: String,
    spotify_ver: String,
}

pub fn run_apply(
    paths: &AppPaths,
    cfg: &AppConfig,
    st: &AppState,
    spotify_path: &Path,
    is_appx: bool,
    spotify_ver: &str,
    spicetify_ver: &str,
) -> Result<(), String> {
    let backup_with = cfg.ini.get_str("Backup", "with", "");
    if backup_with != spicetify_ver {
        return Err(format!(
            "Data backup dibuat dengan rules `{backup_with}`, sedangkan versi aktif `{spicetify_ver}`. Jalankan `scpice restore backup apply` atau `scpice auto`."
        ));
    }

    let app_dest = paths.app_dest_path(spotify_path, is_appx);
    let replace_colors = cfg.ini.get_bool("Setting", "replace_colors", true);
    let expose_apis = cfg.ini.get_bool("Preprocesses", "expose_apis", true);

    let mut extracted_stock = false;
    if !SpotifyState::get(&app_dest).is_applied() {
        println!("[*] Menyalin aset raw ke {}...", app_dest.display());
        if app_dest.exists() {
            fs::remove_dir_all(&app_dest).map_err(|e| {
                format!("Gagal menghapus {}: {e} (pastikan Spotify sudah ditutup)", app_dest.display())
            })?;
        }
        fs_utils::copy_dir(&paths.raw_dir, &app_dest, true, &[])?;
        extracted_stock = true;
    }

    if replace_colors {
        println!("[*] Menerapkan aset themed...");
        fs_utils::copy_dir(&paths.themed_dir, &app_dest, true, &[])?;
    } else if !extracted_stock {
        println!("[*] Menerapkan aset raw...");
        fs_utils::copy_dir(&paths.raw_dir, &app_dest, true, &[])?;
    }

    refresh_theme(paths, cfg, &app_dest)?;

    if expose_apis {
        let helper_dir = app_dest.join("xpui").join("helper");
        fs::create_dir_all(&helper_dir)
            .map_err(|e| format!("Gagal membuat folder helper: {e}"))?;
        let wrapper = preprocess::load_js_helper(paths, "spicetifyWrapper.js");
        fs::write(helper_dir.join("spicetifyWrapper.js"), wrapper.as_bytes())
            .map_err(|e| format!("Gagal menulis spicetifyWrapper.js: {e}"))?;
    }

    let flags = AdditionalFlags {
        current_theme: cfg.ini.get_str("Setting", "current_theme", ""),
        color_scheme: cfg.ini.get_str("Setting", "color_scheme", ""),
        inject_theme_js: cfg.ini.get_bool("Setting", "inject_theme_js", true),
        check_spicetify_update: cfg.ini.get_bool("Setting", "check_spicetify_update", true),
        extensions: cfg.ini.get_pipe_list("AdditionalOptions", "extensions"),
        custom_apps: cfg.ini.get_pipe_list("AdditionalOptions", "custom_apps"),
        sidebar_config: cfg.ini.get_bool("AdditionalOptions", "sidebar_config", false),
        home_config: cfg.ini.get_bool("AdditionalOptions", "home_config", true),
        exp_features: cfg.ini.get_bool("AdditionalOptions", "experimental_features", true),
        spicetify_ver: backup_with,
        spotify_ver: spotify_ver.to_string(),
    };

    apply_additional_options(paths, &app_dest, &flags)?;

    if !flags.extensions.is_empty() {
        refresh_extensions(paths, &app_dest, &flags.extensions)?;
        link_node_modules(paths, &app_dest);
    }

    if !flags.custom_apps.is_empty() {
        refresh_custom_apps(paths, &app_dest, &flags.custom_apps)?;
    }

    match marketplace::write_seed_if_configured(paths, cfg, st, &app_dest) {
        Ok(true) => println!("[ok] Marketplace backup auto-seed diterapkan."),
        Ok(false) => {}
        Err(e) => println!("  [warn] Gagal menulis Marketplace auto-seed: {e}"),
    }

    apply_custom_patches(cfg, &app_dest)?;
    println!("[ok] Apply selesai.");
    Ok(())
}

pub fn refresh_theme(paths: &AppPaths, cfg: &AppConfig, app_dest: &Path) -> Result<(), String> {
    let theme_name = cfg.ini.get_str("Setting", "current_theme", "");
    let scheme_name = cfg.ini.get_str("Setting", "color_scheme", "");
    let inject_css = cfg.ini.get_bool("Setting", "inject_css", true);
    let inject_js = cfg.ini.get_bool("Setting", "inject_theme_js", true);
    let overwrite_assets = cfg.ini.get_bool("Setting", "overwrite_assets", false);

    let theme_dir = if !theme_name.is_empty() {
        Some(paths.theme_dir(&theme_name))
    } else {
        None
    };

    let (active_scheme, all_schemes) = load_theme_colors(theme_dir.as_deref(), &scheme_name);

    let xpui_dir = app_dest.join("xpui");
    fs::create_dir_all(&xpui_dir)
        .map_err(|e| format!("Gagal membuat folder {}: {e}", xpui_dir.display()))?;

    let colors_css = color::build_colors_css(active_scheme.as_ref());
    fs::write(xpui_dir.join("colors.css"), colors_css.as_bytes())
        .map_err(|e| format!("Gagal menulis colors.css: {e}"))?;

    let user_css = if inject_css {
        theme_dir
            .as_ref()
            .and_then(|d| fs::read_to_string(d.join("user.css")).ok())
            .unwrap_or_default()
    } else {
        String::new()
    };
    fs::write(xpui_dir.join("user.css"), user_css.as_bytes())
        .map_err(|e| format!("Gagal menulis user.css: {e}"))?;

    let cfg_json = SpicetifyConfigJson {
        theme_name: theme_name.clone(),
        scheme_name: active_scheme_name(&all_schemes, &scheme_name),
        schemes: all_schemes,
    };
    let json_bytes = serde_json::to_string_pretty(&cfg_json)
        .map_err(|e| format!("Gagal membuat spicetify-config.json: {e}"))?;
    fs::write(xpui_dir.join("spicetify-config.json"), json_bytes.as_bytes())
        .map_err(|e| format!("Gagal menulis spicetify-config.json: {e}"))?;

    let theme_js_dest = xpui_dir.join("extensions").join("theme.js");
    if inject_js {
        if let Some(dir) = &theme_dir {
            let src = dir.join("theme.js");
            if src.exists() {
                fs_utils::copy_file_to_dir(&src, &xpui_dir.join("extensions"))?;
            }
        }
    } else if theme_js_dest.exists() {
        let _ = fs::remove_file(theme_js_dest);
    }

    if overwrite_assets {
        if let Some(dir) = &theme_dir {
            let assets = dir.join("assets");
            if assets.exists() {
                fs_utils::copy_dir(&assets, &xpui_dir, true, &[])?;
            }
        }
    }

    Ok(())
}

fn load_theme_colors(
    theme_dir: Option<&Path>,
    requested_scheme: &str,
) -> (Option<HashMap<String, String>>, HashMap<String, HashMap<String, String>>) {
    let Some(dir) = theme_dir else {
        return (None, HashMap::new());
    };
    let color_ini_path = dir.join("color.ini");
    let Ok(color_ini) = IniFile::load(&color_ini_path) else {
        return (None, HashMap::new());
    };

    let names = color_ini.section_names();
    let mut schemes = HashMap::new();
    for name in &names {
        schemes.insert(name.clone(), color_ini.section_map(name));
    }

    let picked_name = active_scheme_name(&schemes, requested_scheme);
    let active = if !picked_name.is_empty() {
        schemes.get(&picked_name).cloned()
    } else {
        None
    };

    (active, schemes)
}

fn active_scheme_name(
    schemes: &HashMap<String, HashMap<String, String>>,
    requested: &str,
) -> String {
    if !requested.is_empty() && schemes.contains_key(requested) {
        return requested.to_string();
    }
    if !requested.is_empty() {
        return requested.to_string();
    }
    let mut keys: Vec<&String> = schemes.keys().collect();
    keys.sort();
    keys.first().map(|s| (*s).clone()).unwrap_or_default()
}

fn apply_additional_options(
    paths: &AppPaths,
    app_dest: &Path,
    flags: &AdditionalFlags,
) -> Result<(), String> {
    let xpui = app_dest.join("xpui");
    let helper_dir = xpui.join("helper");

    if flags.sidebar_config {
        fs::create_dir_all(&helper_dir).ok();
        fs::write(
            helper_dir.join("sidebarConfig.js"),
            preprocess::load_js_helper(paths, "sidebarConfig.js").as_bytes(),
        )
        .map_err(|e| format!("Gagal menulis sidebarConfig.js: {e}"))?;
    }
    if flags.home_config {
        fs::create_dir_all(&helper_dir).ok();
        fs::write(
            helper_dir.join("homeConfig.js"),
            preprocess::load_js_helper(paths, "homeConfig.js").as_bytes(),
        )
        .map_err(|e| format!("Gagal menulis homeConfig.js: {e}"))?;
    }
    if flags.exp_features {
        fs::create_dir_all(&helper_dir).ok();
        fs::write(
            helper_dir.join("expFeatures.js"),
            preprocess::load_js_helper(paths, "expFeatures.js").as_bytes(),
        )
        .map_err(|e| format!("Gagal menulis expFeatures.js: {e}"))?;
    }

    let index_html = xpui.join("index.html");
    if index_html.exists() {
        patch_index_html(paths, &index_html, flags)?;
    }

    let js_targets = ["xpui.js", "xpui-modules.js"];
    for name in js_targets {
        let p = xpui.join(name);
        if !p.exists() {
            continue;
        }
        let _ = fs_utils::modify_file(&p, |orig| {
            let mut content = orig.to_string();
            if flags.exp_features {
                patch_exp_features(&mut content);
            }
            if flags.sidebar_config {
                patch_sidebar_config(&mut content);
            }
            if flags.home_config {
                patch_home_config(&mut content);
            }
            content
        });
    }

    if flags.exp_features {
        let target = if version_at_least(&flags.spotify_ver, 1, 2, 57) {
            xpui.join("xpui.js")
        } else {
            xpui.join("vendor~xpui.js")
        };
        if target.exists() {
            let _ = fs_utils::modify_file(&target, |orig| {
                let mut c = orig.to_string();
                patch_exp_features(&mut c);
                c
            });
        }
    }

    if flags.home_config {
        let home_v2 = xpui.join("home-v2.js");
        if home_v2.exists() {
            let _ = fs_utils::modify_file(&home_v2, |orig| {
                let mut c = orig.to_string();
                patch_home_config(&mut c);
                c
            });
        } else if let Some(target) = find_home_config_target(&xpui) {
            let _ = fs_utils::modify_file(&target, |orig| {
                let mut c = orig.to_string();
                patch_home_config(&mut c);
                c
            });
        }
    }

    if !flags.custom_apps.is_empty() {
        if let Some(target) = find_custom_app_target(&xpui) {
            let _ = fs_utils::modify_file(&target, |orig| {
                insert_custom_app(orig, &flags.custom_apps)
            });
            let snapshot = xpui.join("xpui-snapshot.js");
            if target != snapshot && snapshot.exists() {
                let _ = fs_utils::modify_file(&snapshot, |orig| {
                    insert_custom_app_chunk_map(orig, &flags.custom_apps)
                });
            }
        } else {
            println!(
                "  [warn] Target custom app tidak ditemukan pada versi Spotify {} (mungkin perlu update rules css/js).",
                flags.spotify_ver
            );
        }
    }

    let modals = xpui.join("xpui-desktop-modals.js");
    if modals.exists() {
        let _ = fs_utils::modify_file(&modals, insert_version_info);
    }

    Ok(())
}

fn patch_index_html(
    paths: &AppPaths,
    html_path: &Path,
    flags: &AdditionalFlags,
) -> Result<(), String> {
    let mut extensions_html = String::from("\n");
    let mut helper_html = String::from("\n");

    if flags.inject_theme_js {
        extensions_html.push_str("<script defer src='extensions/theme.js'></script>\n");
    }
    if flags.sidebar_config {
        helper_html.push_str("<script defer src='helper/sidebarConfig.js'></script>\n");
    }
    if flags.home_config {
        helper_html.push_str("<script defer src='helper/homeConfig.js'></script>\n");
    }
    if flags.exp_features {
        helper_html.push_str("<script defer src='helper/expFeatures.js'></script>\n");
    }

    if !flags.spicetify_ver.is_empty() {
        let ext_list = flags
            .extensions
            .iter()
            .map(|e| format!("\"{}\"", escape_js_str(e)))
            .collect::<Vec<_>>()
            .join(",");
        let app_list = flags
            .custom_apps
            .iter()
            .map(|a| format!("\"{}\"", escape_js_str(a)))
            .collect::<Vec<_>>()
            .join(",");
        helper_html.push_str(&format!(
            "<script>\n\tSpicetify.Config={{}};\n\tSpicetify.Config[\"version\"]=\"{}\";\n\tSpicetify.Config[\"current_theme\"]=\"{}\";\n\tSpicetify.Config[\"color_scheme\"]=\"{}\";\n\tSpicetify.Config[\"extensions\"] = [{ext_list}];\n\tSpicetify.Config[\"custom_apps\"] = [{app_list}];\n\tSpicetify.Config[\"check_spicetify_update\"]={};\n</script>\n",
            escape_js_str(&flags.spicetify_ver),
            escape_js_str(&flags.current_theme),
            escape_js_str(&flags.color_scheme),
            flags.check_spicetify_update
        ));
    }

    for ext in &flags.extensions {
        if ext.ends_with(".mjs") {
            extensions_html.push_str(&format!(
                "<script defer type='module' src='extensions/{ext}'></script>\n"
            ));
        } else {
            extensions_html.push_str(&format!("<script defer src='extensions/{ext}'></script>\n"));
        }
    }

    for app in &flags.custom_apps {
        if let Some(app_dir) = paths.find_custom_app(app) {
            if let Ok(raw) = fs::read_to_string(app_dir.join("manifest.json")) {
                if let Ok(manifest) = serde_json::from_str::<AppManifest>(&raw) {
                    for ef in manifest.subfiles_extension {
                        if ef.ends_with(".mjs") {
                            extensions_html.push_str(&format!(
                                "<script defer type='module' src='extensions/{app}/{ef}'></script>\n"
                            ));
                        } else {
                            extensions_html.push_str(&format!(
                                "<script defer src='extensions/{app}/{ef}'></script>\n"
                            ));
                        }
                    }
                }
            }
        }
    }

    fs_utils::modify_file(html_path, |orig| {
        let mut content = orig.to_string();
        fs_utils::replace_all_fn(
            &mut content,
            r#"<script defer="defer" src="/xpui-snapshot\.js"></script>"#,
            |_| {
                r#"<script defer="defer" src="/xpui-modules.js"></script><script defer="defer" src="/xpui-snapshot.js"></script>"#.to_string()
            },
        );
        fs_utils::replace_all_fn(&mut content, r"<!-- spicetify helpers -->", |c| {
            format!("{}{helper_html}", c[0])
        });
        fs_utils::replace_all_fn(&mut content, r"</body>", |c| {
            format!("{extensions_html}{}", c[0])
        });
        content
    })?;

    Ok(())
}

fn escape_js_str(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

const CUSTOM_APP_REACT_PATTERNS: &[&str] = &[
    r#"([\w_\$][\w_\$\d]*(?:\(\))?)\.lazy\(\((?:\(\)=>|function\(\)\{return )(\w+)\.(\w+)\(["']?[\w-]+["']?\)\.then\(\w+\.bind\(\w+,["']?[\w-]+["']?\)\)\}?\)\)"#,
    r#"([\w_\$][\w_\$\d]*)\.lazy\(async\(\)=>\{(?:[^{}]|\{[^{}]*\})*await\s+(\w+)\.(\w+)\(["']?[\w-]+["']?\)\.then\(\w+\.bind\(\w+,["']?[\w-]+["']?\)\)"#,
    r#"([\w_\$][\w_\$\d]*(?:\(\))?)\.lazy\(async\(\)=>await\s+Promise\.all\(\[(\w+)\.(\w+)\(["']?[\w-]+["']?\)"#,
];

const CUSTOM_APP_ELEMENT_PATTERNS: &[&str] = &[
    r#"(\([\w$\.,]+\))\(([\w\.]+),\{path:"/settings(?:/[\w\*]+)?",?(element|children)?"#,
    r#"([\w_\$][\w_\$\d]*(?:\(\))?\.createElement|\([\w$\.,]+\))\(([\w\.]+),\{path:"\/collection"(?:,(element|children)?[:.\w,{}()$/*"]+)?\}"#,
];

fn find_custom_app_target(xpui: &Path) -> Option<std::path::PathBuf> {
    for name in ["xpui-modules.js", "xpui-snapshot.js", "xpui.js"] {
        let p = xpui.join(name);
        let Ok(content) = fs::read_to_string(&p) else {
            continue;
        };
        let react_ok = fs_utils::find_symbol_with_pattern(&content, CUSTOM_APP_REACT_PATTERNS)
            .map(|(s, _)| s.len() >= 3)
            .unwrap_or(false);
        let ele_ok = fs_utils::find_symbol_with_pattern(&content, CUSTOM_APP_ELEMENT_PATTERNS)
            .map(|(s, _)| s.len() >= 3)
            .unwrap_or(false);
        if react_ok && ele_ok {
            return Some(p);
        }
    }
    None
}

fn find_home_config_target(xpui: &Path) -> Option<std::path::PathBuf> {
    let entries = fs::read_dir(xpui).ok()?;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() || p.extension().and_then(|s| s.to_str()) != Some("js") {
            continue;
        }
        let Ok(content) = fs::read_to_string(&p) else {
            continue;
        };
        if content.contains("HomeFeedBaselineUnifiedShelf")
            && content.contains("HomeShortsSectionData")
            && content.contains("\"data-testid\":\"home-page\"")
        {
            return Some(p);
        }
    }
    None
}

fn custom_app_chunk_maps(apps: &[String]) -> (String, String) {
    let mut app_map = String::new();
    let mut css_enable = String::new();
    for app in apps {
        let name = format!("spicetify-routes-{app}");
        app_map.push_str(&format!("\"{name}\":\"{name}\","));
        css_enable.push_str(&format!(",\"{name}\":1"));
    }
    (app_map, css_enable)
}

fn insert_custom_app_chunk_map(orig: &str, apps: &[String]) -> String {
    let mut content = orig.to_string();
    let (app_map, css_enable) = custom_app_chunk_maps(apps);
    fs_utils::replace_all_fn(&mut content, r#"\{(\d+:"xpui)"#, |c| {
        format!("{{{app_map}{}", c[1])
    });
    fs_utils::replace_once_fn(&mut content, r#"(\.u=\w+=>""\+\(\(\{)"#, |c| {
        format!("{}{app_map}", c[1])
    });
    fs_utils::replace_once_fn(
        &mut content,
        r"(\.f\.miniCss=function\(\w+,\w+(?:,\w+)?\).*?\(\{)([0-9:,]+)(\}\)\[\w+\])",
        |c| format!("{}{}{}{}", c[1], c[2], css_enable, c[3]),
    );
    content
}

fn insert_custom_app(orig: &str, apps: &[String]) -> String {
    let mut content = orig.to_string();
    let Some((react_syms, matched_react_pat)) =
        fs_utils::find_symbol_with_pattern(&content, CUSTOM_APP_REACT_PATTERNS)
    else {
        return content;
    };
    let Some((mut ele_syms, matched_ele_pat)) =
        fs_utils::find_symbol_with_pattern(&content, CUSTOM_APP_ELEMENT_PATTERNS)
    else {
        return content;
    };
    if react_syms.len() < 3 || ele_syms.len() < 3 {
        return content;
    }

    let mut wildcard = "";
    if ele_syms[2].is_empty() {
        ele_syms[2] = "children".to_string();
    } else if ele_syms[2] == "element" {
        wildcard = "*";
    }

    let mut app_react_map = String::new();
    let mut app_ele_map = String::new();
    let mut app_name_array = String::new();
    let mut app_map = String::new();
    let mut css_enable = String::new();

    for (idx, app) in apps.iter().enumerate() {
        let name = format!("spicetify-routes-{app}");
        app_map.push_str(&format!("\"{name}\":\"{name}\","));
        app_name_array.push_str(&format!("\"{app}\","));
        app_react_map.push_str(&format!(
            ",spicetifyApp{idx}={}.lazy((()=>new Promise(r=>Spicetify.Events.webpackLoaded.on(r)).then(()=>{}.{}(\"{name}\")).then({}.bind({},\"{name}\"))))",
            react_syms[0], react_syms[1], react_syms[2], react_syms[1], react_syms[1]
        ));
        app_ele_map.push_str(&format!(
            "{}({},{{path:\"/{app}/{wildcard}\",pathV6:\"/{app}/*\",{}:{}(spicetifyApp{idx},{{}})}}),",
            ele_syms[0], ele_syms[1], ele_syms[2], ele_syms[0]
        ));
        css_enable.push_str(&format!(",\"{name}\":1"));
    }

    fs_utils::replace_all_fn(&mut content, r#"\{(\d+:"xpui)"#, |c| {
        format!("{{{app_map}{}", c[1])
    });

    if let Some(matched_block) =
        fs_utils::seek_to_close_paren(&content, matched_react_pat, b'(', b')')
    {
        if let Some(pos) = content.find(&matched_block) {
            let replacement = format!("{matched_block}{app_react_map}");
            content.replace_range(pos..pos + matched_block.len(), &replacement);
        }
    }

    fs_utils::replace_once_fn(&mut content, matched_ele_pat, |c| {
        format!("{app_ele_map}{}", c[0])
    });

    content = insert_nav_link(&content, &app_name_array);

    fs_utils::replace_once_fn(&mut content, r"\d+:1,\d+:1,\d+:1", |c| {
        format!("{}{css_enable}", c[0])
    });

    content
}

fn insert_nav_link(orig: &str, app_name_array: &str) -> String {
    let mut s = orig.to_string();
    if let Some(lib_match) =
        fs_utils::seek_to_close_paren(&s, r#"\("li",\{[^\{]*\{[^\{]*\{to:"\/search"#, b'(', b')')
    {
        if let Some(pos) = s.find(&lib_match) {
            let repl = format!("{lib_match},Spicetify._renderNavLinks([{app_name_array}], false)");
            s.replace_range(pos..pos + lib_match.len(), &repl);
        }
    }

    let patterns = [
        r"(,[a-zA-Z_\$][\w\$]*===(?:[a-zA-Z_\$][\w\$]*\.){2}HOME_NEXT_TO_NAVIGATION&&.+?)\]",
        r#"("global-nav-bar".*[[\w\$&|]*\(0,[a-zA-Z_\$][\w\$]*\.jsx\)\(\s*\w+,\s*\{\s*className:\w*\s*\}\s*\))\]"#,
        r#"(?s)("global-nav-bar".*?&&\s*\(0,\s*[a-zA-Z_\$][\w\$]*\.jsxs?\)\(\s*[a-zA-Z_\$][\w\$]*\s*,\s*\{\s*children:\s*)(\[\s*[\w\$]+\s*\?\s*\(0,\s*[a-zA-Z_\$][\w\$]*\.jsx\).*?\])(\s*\}\))"#,
        r#"("global-nav-bar".*?)(\(0,\s*[a-zA-Z_\$][\w\$]*\.jsx\))(\(\s*\w+,\s*\{\s*className:\w*\s*\}\s*\))"#,
    ];

    fs_utils::replace_once_priority(&mut s, &patterns, |idx, c| match idx {
        0 | 1 => format!("{},Spicetify._renderNavLinks([{app_name_array}], true)]", c[1]),
        2 => format!(
            "{}[{},Spicetify._renderNavLinks([{app_name_array}], true)].flat(){}",
            c[1], c[2], c[3]
        ),
        3 => format!(
            "{}[{}{},Spicetify._renderNavLinks([{app_name_array}], true)].flat()",
            c[1], c[2], c[3]
        ),
        _ => c[0].to_string(),
    });

    s
}

fn patch_home_config(content: &mut String) {
    let patterns = [
        r"(createDesktopHomeFeatureActivationShelfEventFactory.*?)([\w\.]+)(\.map)",
        r#"(&&"HomeShortsSectionData".*?[\],}])([a-zA-Z])(\}\)?\()"#,
        r"(?s)(HomeFeedBaselineUnifiedShelf.*?HomeShortsSectionData.*?)(,[$\w]+=)([$\w]+)\?([$\w]+)\.slice\(0,([$\w]+)\):([$\w]+)",
    ];
    fs_utils::replace_once_priority(content, &patterns, |idx, c| {
        if idx < 2 {
            return format!("{}SpicetifyHomeConfig.arrange({}){}", c[1], c[2], c[3]);
        }
        let (prefix, assign, limit, sections) = (c[1], c[2], c[3], c[4]);
        if c[5] != limit || c[6] != sections {
            return c[0].to_string();
        }
        format!(
            "{prefix}{assign}({limit}?SpicetifyHomeConfig.arrange({sections}).slice(0,{limit}):SpicetifyHomeConfig.arrange({sections}))"
        )
    });
}

fn patch_sidebar_config(content: &mut String) {
    fs_utils::replace_once_fn(
        content,
        r"return null!=\w+&&\w+\.totalLength(\?\w+\(\)\.createElement\(\w+,\{contextUri:)(\w+)\.uri",
        |c| format!("return true{}{}?.uri||\"\"", c[1], c[2]),
    );
}

fn patch_exp_features(content: &mut String) {
    fs_utils::replace_once_fn(
        content,
        r#"(function \w+\((\w+)\)\{)(\w+ \w+=\w\.name;if\("internal")"#,
        |c| format!("{}{}=Spicetify.expFeatureOverride({});{}", c[1], c[2], c[2], c[3]),
    );
    fs_utils::replace_once_fn(
        content,
        r"(([\w$.]+\.fromJSON)\(\w+\)+;)(return ?[\w{}().,]+[\w$]+\.Provider,)(\{value:\{localConfiguration)",
        |c| {
            format!(
                "{}Spicetify.createInternalMap={};{}Spicetify.RemoteConfigResolver={}",
                c[1], c[2], c[3], c[4]
            )
        },
    );
}

fn insert_version_info(orig: &str) -> String {
    let mut content = orig.to_string();
    fs_utils::replace_once_fn(
        &mut content,
        r#"(\w+(?:\(\))?\.createElement|\([\w$\.,]+\))\([\w\."]+,[\w{}():,]+\.containerVersion\}?\),"#,
        |c| {
            let fn_name = c[1];
            format!(
                "{}{fn_name}(\"details\",{{children: [{fn_name}(\"summary\",{{children: \"Spicetify (scpice) v\" + Spicetify.Config.version}}),{fn_name}(\"li\",{{children: \"Theme: \" + Spicetify.Config.current_theme + (Spicetify.Config.color_scheme && \" / \") + Spicetify.Config.color_scheme}}),{fn_name}(\"li\",{{children: \"Extensions: \" + Spicetify.Config.extensions.join(\", \")}}),{fn_name}(\"li\",{{children: \"Custom apps: \" + Spicetify.Config.custom_apps.join(\", \")}}),]}}),",
                c[0]
            )
        },
    );
    content
}

pub fn refresh_extensions(
    paths: &AppPaths,
    app_dest: &Path,
    extensions: &[String],
) -> Result<(), String> {
    push_extensions(paths, app_dest, "", extensions)
}

fn push_extensions(
    paths: &AppPaths,
    app_dest: &Path,
    sub_dir: &str,
    list: &[String],
) -> Result<(), String> {
    let dest = if sub_dir.is_empty() {
        app_dest.join("xpui").join("extensions")
    } else {
        app_dest.join("xpui").join("extensions").join(sub_dir)
    };
    fs::create_dir_all(&dest)
        .map_err(|e| format!("Gagal membuat folder {}: {e}", dest.display()))?;

    for raw in list {
        let p = Path::new(raw);
        let (ext_name, ext_path) = if p.is_absolute() {
            let Some(name) = p.file_name().map(|n| n.to_string_lossy().to_string()) else {
                continue;
            };
            (name, p.to_path_buf())
        } else {
            let mut name = raw.clone();
            if !name.contains(".js") && !name.contains(".mjs") {
                name.push_str(".js");
            }
            let Some(found) = paths.find_extension(&name) else {
                println!("  [warn] Extension `{name}` tidak ditemukan.");
                continue;
            };
            (name, found)
        };

        fs_utils::copy_file_to_dir(&ext_path, &dest)?;

        if ext_name.ends_with(".mjs") {
            let copied = dest.join(&ext_name);
            let _ = fs_utils::modify_file(&copied, apply_mjs_spicetify_map);
        }
    }

    Ok(())
}

fn apply_mjs_spicetify_map(orig: &str) -> String {
    let Ok(re) = Regex::new(r"//\s*spicetify_map\{(.+?)\}\{(.+?)\}") else {
        return orig.to_string();
    };
    let mut lines: Vec<String> = orig.lines().map(ToOwned::to_owned).collect();
    for i in 0..lines.len().saturating_sub(1) {
        if let Some(caps) = re.captures(&lines[i]) {
            let from = &caps[1];
            let to = &caps[2];
            lines[i + 1] = lines[i + 1].replacen(from, to, 1);
        }
    }
    lines.join("\n")
}

fn link_node_modules(paths: &AppPaths, app_dest: &Path) {
    if let Some(nm) = paths.find_extension("node_modules") {
        let dest = app_dest.join("xpui").join("extensions").join("node_modules");
        if let Err(e) = fs_utils::create_junction(&nm, &dest) {
            println!("  [warn] Gagal membuat junction node_modules: {e}");
        }
    }
}

pub fn refresh_custom_apps(
    paths: &AppPaths,
    app_dest: &Path,
    apps: &[String],
) -> Result<(), String> {
    let xpui = app_dest.join("xpui");
    fs::create_dir_all(&xpui)
        .map_err(|e| format!("Gagal membuat folder {}: {e}", xpui.display()))?;

    for app in apps {
        let app_name = format!("spicetify-routes-{app}");
        let Some(app_path) = paths.find_custom_app(app) else {
            println!("  [warn] Custom app `{app}` tidak ditemukan.");
            continue;
        };

        let index_js = app_path.join("index.js");
        let Ok(mut js_content) = fs::read_to_string(&index_js) else {
            println!("  [warn] Custom app `{app}` tidak memiliki index.js.");
            continue;
        };

        let manifest_raw = fs::read_to_string(app_path.join("manifest.json"))
            .unwrap_or_else(|_| "{}".to_string());
        fs::write(xpui.join(format!("{app_name}.json")), manifest_raw.as_bytes())
            .map_err(|e| format!("Gagal menulis {app_name}.json: {e}"))?;

        if let Ok(manifest) = serde_json::from_str::<AppManifest>(&manifest_raw) {
            for sub in manifest.subfiles {
                if let Ok(sub_content) = fs::read_to_string(app_path.join(&sub)) {
                    js_content.push('\n');
                    js_content.push_str(&sub_content);
                }
            }
            if !manifest.subfiles_extension.is_empty() {
                let abs_list: Vec<String> = manifest
                    .subfiles_extension
                    .iter()
                    .map(|ef| app_path.join(ef).to_string_lossy().to_string())
                    .collect();
                push_extensions(paths, app_dest, app, &abs_list)?;
            }
            for asset_rel in manifest.assets {
                let asset_path = app_path.join(&asset_rel);
                if asset_path.is_dir() {
                    let dest = xpui.join("assets").join(app).join(&asset_rel);
                    fs_utils::copy_dir(&asset_path, &dest, true, &[])?;
                } else if asset_path.exists() {
                    let parent = Path::new(&asset_rel).parent().unwrap_or(Path::new(""));
                    let dest = xpui.join("assets").join(app).join(parent);
                    fs_utils::copy_file_to_dir(&asset_path, &dest)?;
                }
            }
        }

        let wrapped = format!(
            "((e)=>{{const t=e.rspackChunk||e.rspackChunkclient_web||e.webpackChunkclient_web||[];return e.rspackChunk=e.rspackChunk||t,e.rspackChunkclient_web=e.rspackChunkclient_web||t,e.webpackChunkclient_web=e.webpackChunkclient_web||t,t}})(\"undefined\"!=typeof self?self:globalThis).push([[\"{app_name}\"],{{\"{app_name}\":(e,t,n)=>{{\n\"use strict\";n.r(t),n.d(t,{{default:()=>render}});\n{js_content}\n}}}}]);"
        );
        fs::write(xpui.join(format!("{app_name}.js")), wrapped.as_bytes())
            .map_err(|e| format!("Gagal menulis {app_name}.js: {e}"))?;

        let css_content = fs::read_to_string(app_path.join("style.css")).unwrap_or_default();
        fs::write(xpui.join(format!("{app_name}.css")), css_content.as_bytes())
            .map_err(|e| format!("Gagal menulis {app_name}.css: {e}"))?;
    }

    Ok(())
}

struct CompiledPatch {
    key_name: String,
    re: Regex,
    repl: String,
    replace_all: bool,
}

fn apply_custom_patches(cfg: &AppConfig, app_dest: &Path) -> Result<(), String> {
    let entries = cfg.ini.section_entries("Patch");
    if entries.is_empty() {
        return Ok(());
    }

    let Ok(re_find) = Regex::new(r"^([\w\d\-~\.]+)_find_(\d+)$") else {
        return Ok(());
    };

    let mut file_order: Vec<String> = Vec::new();
    let mut by_file: HashMap<String, Vec<CompiledPatch>> = HashMap::new();

    for (key, pattern) in &entries {
        let Some(caps) = re_find.captures(key) else {
            continue;
        };
        let file = caps[1].to_string();
        let idx = &caps[2];
        let repl_all_key = format!("{file}_repl_all_{idx}");
        let repl_once_key = format!("{file}_repl_{idx}");

        let (repl, replace_all) = if let Some(v) = cfg.ini.get_opt("Patch", &repl_all_key) {
            (v.to_string(), true)
        } else if let Some(v) = cfg.ini.get_opt("Patch", &repl_once_key) {
            (v.to_string(), false)
        } else {
            println!("  [warn] Replacement untuk patch `{key}` tidak ditemukan.");
            continue;
        };

        let Ok(re) = Regex::new(pattern) else {
            println!("  [warn] Regex tidak valid untuk patch `{key}`.");
            continue;
        };

        if !by_file.contains_key(&file) {
            file_order.push(file.clone());
        }
        by_file.entry(file).or_default().push(CompiledPatch {
            key_name: key.clone(),
            re,
            repl,
            replace_all,
        });
    }

    for file in file_order {
        let path = app_dest.join("xpui").join(&file);
        if !path.is_file() {
            println!("  [warn] File patch `{file}` tidak ditemukan.");
            continue;
        }
        let patches = &by_file[&file];
        fs_utils::modify_file(&path, |orig| {
            let mut content = orig.to_string();
            for p in patches {
                if p.replace_all {
                    let count = p.re.find_iter(&content).count();
                    if count == 0 {
                        println!("  [warn] Pattern tidak cocok untuk patch `{}`.", p.key_name);
                        continue;
                    }
                    content = p.re.replace_all(&content, p.repl.as_str()).into_owned();
                    println!("  [ok] Patch `{}` diterapkan ({count} cocok).", p.key_name);
                } else {
                    let Some(m) = p.re.find(&content) else {
                        println!("  [warn] Pattern tidak cocok untuk patch `{}`.", p.key_name);
                        continue;
                    };
                    if m.start() == m.end() {
                        continue;
                    }
                    content = p.re.replace(&content, p.repl.as_str()).into_owned();
                    println!("  [ok] Patch `{}` diterapkan.", p.key_name);
                }
            }
            content
        })?;
    }

    Ok(())
}
