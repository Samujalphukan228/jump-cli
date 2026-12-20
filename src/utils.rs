// src/utils.rs

use std::path::{Path, PathBuf};

pub fn expand_tilde(input: &str) -> PathBuf {
    if input == "~" {
        return dirs::home_dir().unwrap_or_else(|| PathBuf::from(input));
    }
    if let Some(rest) = input.strip_prefix("~/") {
        if let Some(home) = dirs::home_dir() {
            return home.join(rest);
        }
    }
    PathBuf::from(input)
}

/// Resolve a query as a filesystem path when it exists (directories or files).
pub fn resolve_path_query(query: &str) -> Option<PathBuf> {
    let trimmed = query.trim().trim_matches('"').trim_matches('\'');
    if trimmed.is_empty() {
        return None;
    }
    let expanded = expand_tilde(trimmed);
    let candidate = if expanded.is_absolute() {
        expanded
    } else {
        std::env::current_dir().ok()?.join(expanded)
    };
    candidate.canonicalize().ok().filter(|p| p.exists())
}

pub fn shorten_path(path: &Path) -> String {
    if let Some(home) = dirs::home_dir() {
        if let Ok(rel) = path.strip_prefix(&home) {
            return format!("~/{}", rel.display());
        }
    }
    path.to_string_lossy().to_string()
}

pub fn format_time(secs: u64) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let diff = now.saturating_sub(secs);
    if diff < 60 {
        "now".to_string()
    } else if diff < 3600 {
        format!("{}m", diff / 60)
    } else if diff < 86400 {
        format!("{}h", diff / 3600)
    } else if diff < 86400 * 30 {
        format!("{}d", diff / 86400)
    } else {
        format!("{}mo", diff / (86400 * 30))
    }
}

/// Human-friendly relative age for a Unix timestamp (`now`, `2h ago`, …).
pub fn time_ago_label(secs: u64) -> String {
    let label = format_time(secs);
    if label == "now" {
        label
    } else {
        format!("{} ago", label)
    }
}

/// Relative age where a zero timestamp means the directory has never been visited.
pub fn format_age(secs: u64) -> String {
    if secs == 0 {
        "never".to_string()
    } else {
        time_ago_label(secs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn expand_tilde_handles_home_prefix() {
        if let Some(home) = dirs::home_dir() {
            assert_eq!(expand_tilde("~"), home);
            assert_eq!(expand_tilde("~/code"), home.join("code"));
        }
        assert_eq!(
            expand_tilde("/absolute/path"),
            PathBuf::from("/absolute/path")
        );
    }

    #[test]
    fn resolve_path_query_finds_existing_paths_and_rejects_others() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("jump-utils-test-{}-{}", std::process::id(), nanos));
        fs::create_dir_all(&dir).unwrap();
        let canonical = dir.canonicalize().unwrap();
        assert_eq!(
            resolve_path_query(dir.to_str().unwrap()),
            Some(canonical.clone())
        );
        assert_eq!(
            resolve_path_query(&format!("'{}'", dir.display())),
            Some(canonical)
        );
        assert_eq!(resolve_path_query(""), None);
        assert_eq!(
            resolve_path_query(dir.join("missing").to_str().unwrap()),
            None
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn format_time_buckets() {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        assert_eq!(format_time(now), "now");
        assert_eq!(format_time(now.saturating_sub(120)), "2m");
        assert_eq!(format_time(now.saturating_sub(7200)), "2h");
        assert_eq!(format_time(now.saturating_sub(2 * 86400)), "2d");
        assert_eq!(format_time(now.saturating_sub(70 * 86400)), "2mo");
    }

    #[test]
    fn relative_age_helpers_handle_never_and_present() {
        assert_eq!(format_age(0), "never");
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        assert_eq!(format_age(now), "now");
    }
}
