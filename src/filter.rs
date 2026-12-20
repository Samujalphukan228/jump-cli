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