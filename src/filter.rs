// src/filter.rs

use crate::config::SKIP_DIRS;
use std::path::Path;

pub fn should_skip_dir(name: &str, include_hidden: bool) -> bool {
    if name.starts_with('.') && !include_hidden {
        return true;
    }
    let name_lower = name.to_lowercase();
    for pattern in SKIP_DIRS {
        let p = pattern.to_lowercase();
        if p.starts_with('*') {
            if name_lower.ends_with(p.trim_start_matches('*')) {
                return true;
            }
        } else if p.starts_with('.') {
            if name == *pattern {
                return true;
            }
        } else if name_lower == p {
            return true;
        }
    }
    false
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