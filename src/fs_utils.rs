use std::collections::HashMap;
use std::fs::{self, File};
use std::io;
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, OnceLock};

use regex::Regex;
use walkdir::WalkDir;
use zip::ZipArchive;

static REGEX_CACHE: OnceLock<Mutex<HashMap<String, Regex>>> = OnceLock::new();

pub fn get_regex(pattern: &str) -> Result<Regex, String> {
    let cache = REGEX_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guard) = cache.lock() {
        if let Some(re) = guard.get(pattern) {
            return Ok(re.clone());
        }
    }
    let re = Regex::new(pattern).map_err(|e| format!("Regex tidak valid `{pattern}`: {e}"))?;
    if let Ok(mut guard) = cache.lock() {
        guard.insert(pattern.to_string(), re.clone());
    }
    Ok(re)
}

pub fn replace_all_fn<F>(input: &mut String, pattern: &str, mut repl: F)
where
    F: FnMut(&[&str]) -> String,
{
    let Ok(re) = get_regex(pattern) else {
        return;
    };
    let mut matches = re.captures_iter(input).peekable();
    if matches.peek().is_none() {
        return;
    }

    let mut out = String::with_capacity(input.len());
    let mut last = 0usize;
    for caps in matches {
        let Some(full) = caps.get(0) else {
            continue;
        };
        out.push_str(&input[last..full.start()]);
        let groups: Vec<&str> = (0..caps.len())
            .map(|i| caps.get(i).map(|m| m.as_str()).unwrap_or(""))
            .collect();
        out.push_str(&repl(&groups));
        last = full.end();
    }
    out.push_str(&input[last..]);
    *input = out;
}

pub fn replace_once_fn<F>(input: &mut String, pattern: &str, repl: F) -> bool
where
    F: FnOnce(&[&str]) -> String,
{
    let Ok(re) = get_regex(pattern) else {
        return false;
    };
    let Some(caps) = re.captures(input) else {
        return false;
    };
    let Some(full) = caps.get(0) else {
        return false;
    };
    let groups: Vec<&str> = (0..caps.len())
        .map(|i| caps.get(i).map(|m| m.as_str()).unwrap_or(""))
        .collect();
    let replacement = repl(&groups);
    let mut out = String::with_capacity(input.len() + replacement.len());
    out.push_str(&input[..full.start()]);
    out.push_str(&replacement);
    out.push_str(&input[full.end()..]);
    *input = out;
    true
}

pub fn replace_once_priority<F>(input: &mut String, patterns: &[&str], repl: F) -> bool
where
    F: FnOnce(usize, &[&str]) -> String,
{
    for (idx, pattern) in patterns.iter().enumerate() {
        let Ok(re) = get_regex(pattern) else {
            continue;
        };
        if let Some(caps) = re.captures(input) {
            if let Some(full) = caps.get(0) {
                let groups: Vec<&str> = (0..caps.len())
                    .map(|i| caps.get(i).map(|m| m.as_str()).unwrap_or(""))
                    .collect();
                let replacement = repl(idx, &groups);
                let mut out = String::with_capacity(input.len() + replacement.len());
                out.push_str(&input[..full.start()]);
                out.push_str(&replacement);
                out.push_str(&input[full.end()..]);
                *input = out;
                return true;
            }
        }
    }
    false
}

pub fn find_first_match(input: &str, pattern: &str) -> Option<Vec<String>> {
    let re = get_regex(pattern).ok()?;
    let caps = re.captures(input)?;
    Some(
        (0..caps.len())
            .map(|i| caps.get(i).map(|m| m.as_str().to_string()).unwrap_or_default())
            .collect(),
    )
}

pub fn find_last_match(input: &str, pattern: &str) -> Option<Vec<String>> {
    let re = get_regex(pattern).ok()?;
    let caps = re.captures_iter(input).last()?;
    Some(
        (0..caps.len())
            .map(|i| caps.get(i).map(|m| m.as_str().to_string()).unwrap_or_default())
            .collect(),
    )
}

pub fn find_symbol_with_pattern<'a>(content: &str, patterns: &[&'a str]) -> Option<(Vec<String>, &'a str)> {
    for &pat in patterns {
        if let Ok(re) = get_regex(pat) {
            if let Some(caps) = re.captures(content) {
                let syms = (1..caps.len())
                    .map(|i| caps.get(i).map(|m| m.as_str().to_string()).unwrap_or_default())
                    .collect();
                return Some((syms, pat));
            }
        }
    }
    None
}

pub fn seek_to_close_paren(content: &str, pattern: &str, left: u8, right: u8) -> Option<String> {
    let re = get_regex(pattern).ok()?;
    let m = re.find(content)?;
    let bytes = content.as_bytes();
    let start = m.start();
    let mut end = start;
    let mut count = 0i32;
    let mut started = false;

    while end < bytes.len() {
        let b = bytes[end];
        if b == left {
            count += 1;
            started = true;
        } else if b == right {
            count -= 1;
        }
        end += 1;
        if started && count == 0 {
            return content.get(start..end).map(ToOwned::to_owned);
        }
    }
    None
}

pub fn unzip_file(src: &Path, dest: &Path) -> Result<(), String> {
    let file = File::open(src).map_err(|e| format!("Gagal membuka zip {}: {e}", src.display()))?;
    let mut archive =
        ZipArchive::new(file).map_err(|e| format!("Arsip zip tidak valid {}: {e}", src.display()))?;
    fs::create_dir_all(dest)
        .map_err(|e| format!("Gagal membuat folder tujuan {}: {e}", dest.display()))?;

    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| format!("Gagal membaca entri zip #{i}: {e}"))?;
        let raw_name = entry.name().replace('\\', "/");
        if raw_name.is_empty() || raw_name == "/" || raw_name == "./" || raw_name == "." {
            continue;
        }
        let Some(rel) = safe_zip_rel_path(&raw_name) else {
            return Err(format!("Path ilegal di dalam zip: {}", entry.name()));
        };
        if rel.as_os_str().is_empty() {
            continue;
        }
        let out_path = dest.join(rel);
        if entry.is_dir() {
            fs::create_dir_all(&out_path)
                .map_err(|e| format!("Gagal membuat folder {}: {e}", out_path.display()))?;
        } else {
            if let Some(parent) = out_path.parent() {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("Gagal membuat folder {}: {e}", parent.display()))?;
            }
            let mut out_file = File::create(&out_path)
                .map_err(|e| format!("Gagal membuat file {}: {e}", out_path.display()))?;
            io::copy(&mut entry, &mut out_file)
                .map_err(|e| format!("Gagal mengekstrak {}: {e}", out_path.display()))?;
        }
    }
    Ok(())
}

fn safe_zip_rel_path(raw: &str) -> Option<PathBuf> {
    let normalized = raw.replace('\\', "/");
    let p = Path::new(&normalized);
    if p.is_absolute() {
        return None;
    }
    let mut clean = PathBuf::new();
    for comp in p.components() {
        match comp {
            Component::Normal(c) => clean.push(c),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    Some(clean)
}

pub fn copy_file_to_dir(src_file: &Path, dest_dir: &Path) -> Result<(), String> {
    let name = src_file
        .file_name()
        .ok_or_else(|| format!("Path tidak memiliki nama file: {}", src_file.display()))?;
    fs::create_dir_all(dest_dir)
        .map_err(|e| format!("Gagal membuat folder {}: {e}", dest_dir.display()))?;
    let dest_path = dest_dir.join(name);
    fs::copy(src_file, &dest_path).map_err(|e| {
        format!(
            "Gagal menyalin {} ke {}: {e}",
            src_file.display(),
            dest_path.display()
        )
    })?;
    Ok(())
}

pub fn copy_dir(src: &Path, dest: &Path, recursive: bool, filters: &[&str]) -> Result<(), String> {
    if !src.exists() {
        return Ok(());
    }
    fs::create_dir_all(dest)
        .map_err(|e| format!("Gagal membuat folder {}: {e}", dest.display()))?;
    let entries =
        fs::read_dir(src).map_err(|e| format!("Gagal membaca folder {}: {e}", src.display()))?;

    for entry in entries {
        let entry = entry.map_err(|e| format!("Gagal membaca entri di {}: {e}", src.display()))?;
        let path = entry.path();
        let file_name = entry.file_name().to_string_lossy().to_string();

        if path.is_dir() {
            if recursive {
                copy_dir(&path, &dest.join(&file_name), true, filters)?;
            }
            continue;
        }

        if !filters.is_empty() && !filters.iter().any(|f| file_name.contains(f)) {
            continue;
        }

        copy_file_to_dir(&path, dest)?;
    }
    Ok(())
}

pub fn reset_dir(dir: &Path) -> Result<(), String> {
    if dir.exists() {
        fs::remove_dir_all(dir)
            .map_err(|e| format!("Gagal menghapus folder {}: {e}", dir.display()))?;
    }
    fs::create_dir_all(dir)
        .map_err(|e| format!("Gagal membuat folder {}: {e}", dir.display()))
}

pub fn modify_file<F>(path: &Path, f: F) -> Result<bool, String>
where
    F: FnOnce(&str) -> String,
{
    let original =
        fs::read_to_string(path).map_err(|e| format!("Gagal membaca {}: {e}", path.display()))?;
    let updated = f(&original);
    if updated == original {
        return Ok(false);
    }
    fs::write(path, updated.as_bytes())
        .map_err(|e| format!("Gagal menulis {}: {e}", path.display()))?;
    Ok(true)
}

pub fn collect_files_with_ext(root: &Path, exts: &[&str]) -> Vec<PathBuf> {
    WalkDir::new(root)
        .into_iter()
        .flatten()
        .filter(|e| e.file_type().is_file())
        .filter(|e| {
            let name = e.file_name().to_string_lossy();
            exts.iter().any(|ext| name.ends_with(ext))
        })
        .map(|e| e.into_path())
        .collect()
}

pub fn read_utf16le_between_markers(
    path: &Path,
    start_marker: &[u8],
    end_marker: &[u8],
) -> Result<String, String> {
    let data = fs::read(path).map_err(|e| format!("Gagal membaca {}: {e}", path.display()))?;
    let is_utf16le = (data.len() >= 2 && data[0] == 0xFF && data[1] == 0xFE)
        || (data.len() > 100 && data[1] == 0x00);
    if !is_utf16le || data.len() < 4 {
        return Err(format!("Bukan format UTF-16LE: {}", path.display()));
    }

    let haystack = &data[2..];
    let start_pat = encode_utf16le(start_marker);
    let end_pat = encode_utf16le(end_marker);

    let start_idx = find_subslice(haystack, &start_pat)
        .ok_or_else(|| "Start marker tidak ditemukan".to_string())?;
    let after_start = &haystack[start_idx + start_pat.len()..];
    let end_rel = find_subslice(after_start, &end_pat)
        .ok_or_else(|| "End marker tidak ditemukan".to_string())?;

    let slice = &haystack[start_idx..start_idx + start_pat.len() + end_rel + end_pat.len()];
    if slice.len() % 2 != 0 {
        return Err("Panjang UTF-16LE tidak genap".to_string());
    }

    let units: Vec<u16> = slice
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    Ok(String::from_utf16_lossy(&units))
}

fn encode_utf16le(ascii_or_utf8: &[u8]) -> Vec<u8> {
    let s = String::from_utf8_lossy(ascii_or_utf8);
    let mut out = Vec::with_capacity(s.len() * 2);
    for unit in s.encode_utf16() {
        out.extend_from_slice(&unit.to_le_bytes());
    }
    out
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || needle.len() > haystack.len() {
        return None;
    }
    let first = needle[0];
    let mut pos = 0usize;
    let limit = haystack.len() - needle.len();
    while pos <= limit {
        let Some(rel) = haystack[pos..=limit].iter().position(|&b| b == first) else {
            return None;
        };
        let idx = pos + rel;
        if &haystack[idx..idx + needle.len()] == needle {
            return Some(idx);
        }
        pos = idx + 1;
    }
    None
}

#[cfg(windows)]
pub fn hide_console_window(cmd: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    cmd.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
pub fn hide_console_window(_cmd: &mut Command) {}

pub fn create_junction(location: &Path, destination: &Path) -> Result<(), String> {
    if destination.exists() {
        let _ = fs::remove_dir_all(destination);
    }
    #[cfg(windows)]
    {
        let mut rm = Command::new("cmd");
        rm.args(["/C", "rmdir", &destination.to_string_lossy()]);
        hide_console_window(&mut rm);
        let _ = rm.output();

        let mut mk = Command::new("cmd");
        mk.args([
            "/C",
            "mklink",
            "/J",
            &destination.to_string_lossy(),
            &location.to_string_lossy(),
        ]);
        hide_console_window(&mut mk);
        let status = mk
            .status()
            .map_err(|e| format!("Gagal menjalankan mklink /J: {e}"))?;
        if !status.success() {
            return Err("Perintah mklink /J gagal".to_string());
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        std::os::unix::fs::symlink(location, destination)
            .map_err(|e| format!("Gagal membuat symlink: {e}"))
    }
}

pub fn append_log(log_file: &Path, message: &str) {
    use std::io::Write;
    let ts = crate::state::now_unix();
    if let Some(parent) = log_file.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(mut f) = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_file)
    {
        let _ = writeln!(f, "[{ts}] {message}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zip_slip_rejected() {
        assert!(safe_zip_rel_path("../evil.txt").is_none());
        assert!(safe_zip_rel_path("a/../../evil.txt").is_none());
        assert!(safe_zip_rel_path("/etc/passwd").is_none());
        assert!(safe_zip_rel_path("C:/evil.txt").is_none());
        assert!(safe_zip_rel_path("a\\b\\c.js").is_some());
    }

    #[test]
    fn utf16_marker_extraction() {
        let mut buf = vec![0xFFu8, 0xFE];
        let payload = "junk var __webpack_modules__={a:1};//xpui-modules.js.map tail";
        for u in payload.encode_utf16() {
            buf.extend_from_slice(&u.to_le_bytes());
        }
        let tmp = std::env::temp_dir().join("scpice_utf16_test.bin");
        fs::write(&tmp, &buf).unwrap();
        let extracted = read_utf16le_between_markers(
            &tmp,
            b"var __webpack_modules__={",
            b"xpui-modules.js.map",
        )
        .unwrap();
        let _ = fs::remove_file(&tmp);
        assert_eq!(extracted, "var __webpack_modules__={a:1};//xpui-modules.js.map");
    }
}
