use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpotifyState {
    Stock,
    Applied,
    Mixed,
    Invalid,
}

impl SpotifyState {
    pub fn get(apps_folder: &Path) -> Self {
        let Ok(entries) = fs::read_dir(apps_folder) else {
            return Self::Invalid;
        };

        let mut spa_count = 0usize;
        let mut dir_count = 0usize;

        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                dir_count += 1;
            } else if entry.file_name().to_string_lossy().ends_with(".spa") {
                spa_count += 1;
            }
        }

        if spa_count > 0 && dir_count > 0 {
            Self::Mixed
        } else if spa_count > 0 {
            Self::Stock
        } else if dir_count > 0 {
            Self::Applied
        } else {
            Self::Invalid
        }
    }

    pub fn is_backupable(self) -> bool {
        matches!(self, Self::Stock | Self::Mixed)
    }

    pub fn is_applied(self) -> bool {
        self == Self::Applied
    }

    pub fn is_stock(self) -> bool {
        self == Self::Stock
    }

    pub fn is_mixed(self) -> bool {
        self == Self::Mixed
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Stock => "Stock (belum dipatch)",
            Self::Applied => "Applied (sudah dipatch)",
            Self::Mixed => "Mixed (kemungkinan baru update)",
            Self::Invalid => "Invalid (folder Apps kosong/tidak ada)",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackupState {
    Empty,
    Backuped,
    Outdated,
}

impl BackupState {
    pub fn get(backup_folder: &Path, backup_version: &str, spotify_version: &str) -> Self {
        let Ok(entries) = fs::read_dir(backup_folder) else {
            return Self::Empty;
        };

        let spa_count = entries
            .flatten()
            .filter(|e| {
                let p = e.path();
                !p.is_dir() && e.file_name().to_string_lossy().ends_with(".spa")
            })
            .count();

        if spa_count == 0 {
            return Self::Empty;
        }

        if !versions_match(backup_version, spotify_version) {
            Self::Outdated
        } else {
            Self::Backuped
        }
    }

    pub fn is_empty(self) -> bool {
        self == Self::Empty
    }

    pub fn is_outdated(self) -> bool {
        self == Self::Outdated
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Empty => "Empty",
            Self::Backuped => "Backuped",
            Self::Outdated => "Outdated",
        }
    }
}

/// Exact match first; if one string has a `.g<hash>` suffix (from `prefs`) and the other
/// is the 4-part PE FileVersion (`1.3.13.2972`), compare the leading numeric version components.
pub fn versions_match(backup_version: &str, spotify_version: &str) -> bool {
    let b = backup_version.trim();
    let s = spotify_version.trim();
    if b.is_empty() || s.is_empty() {
        return false;
    }
    if b == s {
        return true;
    }
    if b.contains(".g") && s.contains(".g") {
        return false;
    }
    let bn = numeric_version_parts(b);
    let sn = numeric_version_parts(s);
    !bn.is_empty() && bn == sn
}

pub fn numeric_version_parts(v: &str) -> Vec<u32> {
    v.trim_start_matches('v')
        .split('.')
        .take_while(|seg| !seg.is_empty() && seg.chars().all(|c| c.is_ascii_digit()))
        .filter_map(|seg| seg.parse::<u32>().ok())
        .collect()
}

pub fn version_at_least(ver: &str, major: u32, minor: u32, patch: u32) -> bool {
    let parts = numeric_version_parts(ver);
    let a = [
        parts.first().copied().unwrap_or(0),
        parts.get(1).copied().unwrap_or(0),
        parts.get(2).copied().unwrap_or(0),
    ];
    a >= [major, minor, patch]
}

pub fn is_newer_semver(candidate: &str, current: &str) -> bool {
    let c = numeric_version_parts(candidate);
    let cur = numeric_version_parts(current);
    if c.is_empty() || cur.is_empty() {
        return false;
    }
    let len = c.len().max(cur.len());
    for i in 0..len {
        let cv = c.get(i).copied().unwrap_or(0);
        let rv = cur.get(i).copied().unwrap_or(0);
        if cv > rv {
            return true;
        }
        if cv < rv {
            return false;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_version_matching() {
        assert!(versions_match("1.3.13.2972.g6a2b09afd11e", "1.3.13.2972.g6a2b09afd11e"));
        assert!(versions_match("1.3.13.2972.g6a2b09afd11e", "1.3.13.2972"));
        assert!(!versions_match("1.3.13.2972.g6a2b09afd11e", "1.3.14.1000"));
        assert!(!versions_match("1.3.13.2972.g1111", "1.3.13.2972.g2222"));
    }

    #[test]
    fn test_semver_comparison() {
        assert!(is_newer_semver("v2.47.0", "2.46.7"));
        assert!(is_newer_semver("2.46.8", "v2.46.7"));
        assert!(!is_newer_semver("v2.46.7", "2.46.7"));
        assert!(!is_newer_semver("v2.45.9", "2.46.7"));
    }
}
