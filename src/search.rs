// src/search.rs

use crate::filter::{collect_gitignore_patterns, is_build_artifact, is_gitignored, should_skip_dir};
use crate::store::VisitStats;

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};
use walkdir::WalkDir;

pub fn match_rank(path: &PathBuf, query: &str) -> u8 {
    rank_name(
        &path
            .file_name()
            .map(|n| n.to_string_lossy().to_lowercase())
            .unwrap_or_default(),
        query,
    )
}

pub fn rank_name(name_lower: &str, query: &str) -> u8 {
    let q = query.to_lowercase();
    if *name_lower == q {
        0
    } else if name_lower.starts_with(&q) {
        1
    } else if name_lower.contains(&q) {
        2
    } else {
        3
    }
}

pub fn matches_fuzzy(name_lower: &str, query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    let query_lower = query.to_lowercase();
    let initials: String = name_lower
        .split(|c: char| c == '-' || c == '_')
        .filter_map(|seg| seg.chars().next())
        .collect();
    if initials.contains(&query_lower) {
        return true;
    }
    let mut qchars = query_lower.chars().peekable();
    for ch in name_lower.chars() {
        if qchars.peek().map(|q| *q == ch).unwrap_or(false) {
            qchars.next();
        }
    }
    qchars.peek().is_none()
}

#[derive(Debug, Clone, Default)]
pub struct QueryParts {
    pub path_filters: Vec<String>,
    pub name_query: String,
}

/// Split a query into path segment filters and the final folder-name query.
/// `"nexx src api"` -> path filters ["nexx", "src"], name query "api".
pub fn parse_query(query: &str) -> QueryParts {
    let tokens: Vec<String> = query
        .split_whitespace()
        .map(|t| t.to_lowercase())
        .collect();
    if tokens.is_empty() {
        return QueryParts::default();
    }
    let name_query = tokens.last().cloned().unwrap_or_default();
    let path_filters = tokens[..tokens.len() - 1].to_vec();
    QueryParts {
        path_filters,
        name_query,
    }
}

pub fn search(
    root: &PathBuf,
    query: &str,
    max_depth: usize,
    respect_gitignore: bool,
    frecency: &HashMap<String, VisitStats>,
) -> Vec<PathBuf> {
    let parts = parse_query(query);
    if parts.name_query.is_empty() {
        return vec![];
    }
    let name_query_lower = parts.name_query;
    let path_filters = parts.path_filters;
    let gi_patterns = if respect_gitignore {
        collect_gitignore_patterns(root, root)
    } else {
        vec![]
    };

    let mut matches: Vec<PathBuf> = WalkDir::new(root)
        .max_depth(max_depth)
        .follow_links(false)
        .into_iter()
        .filter_entry(|e| {
            if !e.file_type().is_dir() {
                return false;
            }
            let name = e.file_name().to_string_lossy();
            if should_skip_dir(&name) {
                return false;
            }
            if is_build_artifact(e) {
                return false;
            }
            if respect_gitignore && is_gitignored(&name, &gi_patterns) {
                return false;
            }
            true
        })
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_dir())
        .filter(|e| {
            let name = e.file_name().to_string_lossy().to_lowercase();
            let name_matches =
                name.contains(&name_query_lower) || matches_fuzzy(&name, &name_query_lower);
            if !name_matches {
                return false;
            }
            if !path_filters.is_empty() {
                let path_str = e.path().to_string_lossy().to_lowercase();
                if !path_filters.iter().all(|pf| path_str.contains(pf.as_str())) {
                    return false;
                }
            }
            true
        })
        .map(|e| e.path().to_path_buf())
        .filter(|p| p != root)
        .collect();

    sort_matches(&mut matches, &name_query_lower, frecency);
    matches
}

fn sort_matches(matches: &mut Vec<PathBuf>, name_query: &str, frecency: &HashMap<String, VisitStats>) {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    matches.sort_by(|a, b| {
        let ra = match_rank(a, name_query);
        let rb = match_rank(b, name_query);
        if ra != rb {
            return ra.cmp(&rb);
        }
        let fa = crate::store::frecency_score_for(frecency, &a.to_string_lossy(), now);
        let fb = crate::store::frecency_score_for(frecency, &b.to_string_lossy(), now);
        fb.partial_cmp(&fa)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.cmp(b))
    });
}

/// Combine local and global results with local-first ranking as an explicit invariant.
pub fn merge_local_first(
    local: Vec<PathBuf>,
    global: Vec<PathBuf>,
    query: &str,
    frecency: &HashMap<String, VisitStats>,
) -> Vec<PathBuf> {
    use std::collections::HashSet;
    let parts = parse_query(query);
    let name_query = parts.name_query;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let mut seen: HashSet<PathBuf> = HashSet::new();
    let mut merged: Vec<(bool, PathBuf)> = Vec::new();
    for (is_global, list) in [(false, local), (true, global)] {
        for path in list {
            if seen.insert(path.clone()) {
                merged.push((is_global, path));
            }
        }
    }
    merged.sort_by(|(ga, a), (gb, b)| {
        ga.cmp(gb)
            .then_with(|| match_rank(a, &name_query).cmp(&match_rank(b, &name_query)))
            .then_with(|| {
                let fa = crate::store::frecency_score_for(frecency, &a.to_string_lossy(), now);
                let fb = crate::store::frecency_score_for(frecency, &b.to_string_lossy(), now);
                fb.partial_cmp(&fa).unwrap_or(std::cmp::Ordering::Equal)
            })
            .then_with(|| a.cmp(b))
    });
    merged.into_iter().map(|(_, p)| p).collect()
}