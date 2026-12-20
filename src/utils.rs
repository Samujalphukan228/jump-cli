// src/utils.rs

use crate::config::*;
use ratatui::style::Color;
use std::path::PathBuf;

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
