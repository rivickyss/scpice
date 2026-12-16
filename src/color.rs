use std::collections::HashMap;
use std::env;
use std::process::Command;

pub const BASE_COLOR_ORDER: &[&str] = &[
    "text",
    "subtext",
    "main",
    "main-elevated",
    "highlight",
    "highlight-elevated",
    "sidebar",
    "player",
    "card",
    "shadow",
    "selected-row",
    "button",
    "button-active",
    "button-disabled",
    "tab-active",
    "notification",
    "notification-error",
    "misc",
];

pub fn base_color_default(key: &str) -> Option<&'static str> {
    Some(match key {
        "text" => "ffffff",
        "subtext" => "b3b3b3",
        "main" => "121212",
        "main-elevated" => "242424",
        "highlight" => "1a1a1a",
        "highlight-elevated" => "2a2a2a",
        "sidebar" => "000000",
        "player" => "181818",
        "card" => "282828",
        "shadow" => "000000",
        "selected-row" => "ffffff",
        "button" => "1db954",
        "button-active" => "1ed760",
        "button-disabled" => "535353",
        "tab-active" => "333333",
        "notification" => "4687d6",
        "notification-error" => "e22134",
        "misc" => "7f7f7f",
        _ => return None,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    pub fn hex(self) -> String {
        format!("{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }

    pub fn rgb_csv(self) -> String {
        format!("{},{},{}", self.r, self.g, self.b)
    }
}

pub fn parse_color(raw: &str) -> Rgb {
    let mut s = raw.trim().to_string();

    if s.starts_with("${") && s.ends_with('}') && s.len() > 3 {
        let inner = &s[2..s.len() - 1];
        if let Some(xrdb_key) = inner.strip_prefix("xrdb:") {
            s = resolve_xrdb(xrdb_key);
        } else if let Ok(val) = env::var(inner) {
            if !val.is_empty() {
                s = val;
            }
        }
    }

    if s.contains(',') {
        let mut parts = s.splitn(3, ',');
        let r = clamp_u8(parts.next().unwrap_or("255"), 10);
        let g = clamp_u8(parts.next().unwrap_or("255"), 10);
        let b = clamp_u8(parts.next().unwrap_or("255"), 10);
        return Rgb { r, g, b };
    }

    let mut hex: String = s
        .chars()
        .skip_while(|c| !c.is_ascii_hexdigit())
        .take_while(|c| c.is_ascii_hexdigit())
        .collect();

    if hex.len() == 3 {
        let chars: Vec<char> = hex.chars().collect();
        hex = format!(
            "{}{}{}{}{}{}",
            chars[0], chars[0], chars[1], chars[1], chars[2], chars[2]
        );
    }

    hex.push_str("ffffff");
    let r = clamp_u8(&hex[0..2], 16);
    let g = clamp_u8(&hex[2..4], 16);
    let b = clamp_u8(&hex[4..6], 16);
    Rgb { r, g, b }
}

fn clamp_u8(raw: &str, radix: u32) -> u8 {
    i64::from_str_radix(raw.trim(), radix)
        .unwrap_or(255)
        .clamp(0, 255) as u8
}

fn resolve_xrdb(expr: &str) -> String {
    let mut parts = expr.splitn(3, ':');
    let key = parts.next().unwrap_or("");
    let fallback = parts.next();

    if let Ok(output) = Command::new("xrdb").arg("-query").output() {
        if output.status.success() {
            let text = String::from_utf8_lossy(&output.stdout);
            for line in text.lines() {
                let trimmed = line.trim();
                let cleaned = trimmed.trim_start_matches("*.").trim_start_matches('*');
                if let Some(rest) = cleaned.strip_prefix(key) {
                    if let Some(val) = rest.strip_prefix(':') {
                        let v = val.trim().trim_start_matches('#');
                        if !v.is_empty() {
                            return v.to_string();
                        }
                    }
                }
            }
        }
    }

    fallback.unwrap_or("ffffff").to_string()
}

pub fn build_colors_css(scheme: Option<&HashMap<String, String>>) -> String {
    let mut merged: HashMap<String, String> = HashMap::new();
    if let Some(map) = scheme {
        for (k, v) in map {
            if !v.trim().is_empty() {
                merged.insert(k.clone(), v.clone());
            }
        }
    }
    for &key in BASE_COLOR_ORDER {
        if !merged.contains_key(key) {
            if let Some(def) = base_color_default(key) {
                merged.insert(key.to_string(), def.to_string());
            }
        }
    }

    let mut keys: Vec<String> = merged.keys().cloned().collect();
    keys.sort_by(|a, b| {
        let ia = BASE_COLOR_ORDER.iter().position(|x| x == a);
        let ib = BASE_COLOR_ORDER.iter().position(|x| x == b);
        match (ia, ib) {
            (Some(x), Some(y)) => x.cmp(&y),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => a.cmp(b),
        }
    });

    let mut vars = String::new();
    let mut rgb_vars = String::new();
    for key in keys {
        let c = parse_color(&merged[&key]);
        vars.push_str(&format!("    --spice-{key}: #{};\n", c.hex()));
        rgb_vars.push_str(&format!("    --spice-rgb-{key}: {};\n", c.rgb_csv()));
    }

    format!(":root {{\n{vars}\n{rgb_vars}\n}}\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hex_and_rgb() {
        assert_eq!(parse_color("#1db954").rgb_csv(), "29,185,84");
        assert_eq!(parse_color("fff").hex(), "ffffff");
        assert_eq!(parse_color("10, 20, 30").hex(), "0a141e");
        assert_eq!(parse_color("${xrdb:missing:123456}").hex(), "123456");
    }

    #[test]
    fn emits_both_spice_and_spice_rgb() {
        let mut s = HashMap::new();
        s.insert("main".to_string(), "2e3440".to_string());
        s.insert("custom-accent".to_string(), "00ff88".to_string());
        let css = build_colors_css(Some(&s));
        assert!(css.contains("--spice-main: #2e3440;"));
        assert!(css.contains("--spice-rgb-main: 46,52,64;"));
        assert!(css.contains("--spice-custom-accent: #00ff88;"));
        assert!(css.contains("--spice-rgb-custom-accent: 0,255,136;"));
        assert!(css.contains("--spice-button: #1db954;"));
    }
}
