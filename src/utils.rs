// src/utils.rs

use crate::config::*;
use ratatui::style::Color;
use std::path::PathBuf;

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

pub fn shorten_path(path: &PathBuf) -> String {
    if let Some(home) = dirs::home_dir() {
        if let Ok(rel) = path.strip_prefix(&home) {
            return format!("~/{}", rel.display());
        }
    }
    path.to_string_lossy().to_string()
}

pub fn rank_badge(rank: u8) -> (&'static str, Color) {
    match rank {
        0 => ("exact ", TEXT_BRIGHT),
        1 => ("prefix", TEXT),
        2 => ("match ", TEXT_DIM),
        _ => ("fuzzy ", MUTED),
    }
}
