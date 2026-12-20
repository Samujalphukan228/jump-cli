// src/filter.rs

use std::path::Path;

pub fn glob_match(pattern: &str, text: &str) -> bool {
    // Simple case-insensitive wildcard matcher supporting `*` and `?`.
    let p: Vec<char> = pattern.to_lowercase().chars().collect();
    let t: Vec<char> = text.to_lowercase().chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star, mut match_pos) = (None, 0usize);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            match_pos = ti;
            pi += 1;
        } else if let Some(s) = star {
            pi = s + 1;
            match_pos += 1;
            ti = match_pos;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

pub fn should_skip_dir(name: &str, include_hidden: bool, skip_patterns: &[String]) -> bool {
    if name.starts_with('.') && !include_hidden {
        return true;
    }
    let name_lower = name.to_lowercase();
    skip_patterns.iter().any(|pattern| {
        let pattern = pattern.trim();
        if pattern.is_empty() {
            false
        } else if pattern.contains('*') || pattern.contains('?') {
            glob_match(pattern, &name_lower)
        } else if pattern.starts_with('.') {
            name_lower == pattern.to_lowercase()
        } else {
            name_lower == pattern.to_lowercase()
        }
    })
}

pub fn is_build_artifact(path: &Path, name: &str) -> bool {
    if name == "target" {
        if path.join("CACHEDIR.TAG").exists()
            || path.join(".rustc_info.json").exists()
            || path.join("release").exists()
            || path.join("debug").exists()
        {
            return true;
        }
    }
    if name == "node_modules" {
        return true;
    }
    if (name == "venv" || name == ".venv" || name == "env")
        && (path.join("pyvenv.cfg").exists() || path.join("bin/activate").exists())
    {
        return true;
    }
    if name == "debug" && path.join(".fingerprint").exists() {
        return true;
    }
    false
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn glob_matching_handles_wildcards_case_insensitively() {
        assert!(glob_match("*.egg-info", "Foo.EGG-INFO"));
        assert!(glob_match("node_?", "node_1"));
        assert!(glob_match("a*b*c", "axxbyyc"));
        assert!(!glob_match("*.egg-info", "egg-info"));
        assert!(!glob_match("foo?bar", "foobar"));
    }

    #[test]
    fn hidden_dirs_skipped_unless_included() {
        let empty: &[String] = &[];
        assert!(should_skip_dir(".git", false, empty));
        assert!(!should_skip_dir(".git", true, empty));
        assert!(!should_skip_dir("src", false, empty));
    }

    #[test]
    fn skip_patterns_match_exact_and_glob() {
        let patterns = vec![
            "node_modules".to_string(),
            "*.cache".to_string(),
            "".to_string(),
        ];
        assert!(should_skip_dir("NODE_MODULES", false, &patterns));
        assert!(should_skip_dir("web.CACHE", false, &patterns));
        assert!(!should_skip_dir("cache", false, &patterns));
    }

    #[test]
    fn build_artifacts_detected() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "jump-filter-test-{}-{}",
            std::process::id(),
            nanos
        ));
        let rust_target = dir.join("target");
        fs::create_dir_all(rust_target.join("debug")).unwrap();
        assert!(is_build_artifact(&rust_target, "target"));
        assert!(is_build_artifact(Path::new("/any/node_modules"), "node_modules"));

        let py_venv = dir.join("venv");
        fs::create_dir_all(&py_venv).unwrap();
        assert!(!is_build_artifact(&py_venv, "venv"));
        fs::write(py_venv.join("pyvenv.cfg"), "").unwrap();
        assert!(is_build_artifact(&py_venv, "venv"));

        let debug_dir = dir.join("debug");
        fs::create_dir_all(debug_dir.join(".fingerprint")).unwrap();
        assert!(is_build_artifact(&debug_dir, "debug"));
        let _ = fs::remove_dir_all(dir);
    }
}
