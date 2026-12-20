// src/search.rs

use crate::filter::{is_build_artifact, should_skip_dir};
use crate::store::VisitStats;

use ignore::WalkBuilder;
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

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

/// Score how well `query` matches `name_lower` as a fuzzy subsequence.
/// Higher is better; returns None when `query` is not a subsequence.
pub fn fuzzy_score(name_lower: &str, query: &str) -> Option<i64> {
    let q: Vec<char> = query.to_lowercase().chars().collect();
    if q.is_empty() {
        return Some(0);
    }
    let chars: Vec<char> = name_lower.chars().collect();
    let is_boundary = |idx: usize| -> bool {
        if idx == 0 {
            return true;
        }
        matches!(chars[idx - 1], '-' | '_' | '.' | ' ' | '/')
    };

    let mut positions = Vec::with_capacity(q.len());
    let mut qi = 0usize;
    for (i, &ch) in chars.iter().enumerate() {
        if qi < q.len() && ch == q[qi] {
            positions.push(i);
            qi += 1;
            if qi == q.len() {
                break;
            }
        }
    }
    if qi < q.len() {
        return None;
    }

    let first = positions[0];
    let mut score: i64 = 200 - first as i64 * 4;
    if first == 0 {
        score += 40;
    }
    for (k, &pos) in positions.iter().enumerate() {
        if is_boundary(pos) {
            score += 25;
        }
        if k > 0 {
            let gap = pos.saturating_sub(positions[k - 1] + 1) as i64;
            if gap == 0 {
                score += 18; // consecutive characters
            } else {
                score -= (gap * 3).min(60);
            }
        }
    }
    Some(score)
}

/// Quality score combining rank category with fuzzy/consecutive/boundary bonuses.
pub fn match_quality(name_lower: &str, query: &str) -> i64 {
    let q = query.to_lowercase();
    if q.is_empty() {
        return 0;
    }
    if *name_lower == q {
        return 100_000;
    }
    if let Some(rest) = name_lower.strip_prefix(&q) {
        let boundary = if rest.starts_with(['-', '_', '.', ' ', '/']) { 50 } else { 0 };
        return 80_000 + q.chars().count() as i64 * 20 + boundary;
    }
    if let Some(pos) = name_lower.find(&q) {
        let boundary = if pos == 0 || matches!(name_lower.as_bytes()[pos - 1], b'-' | b'_' | b'.' | b' ' | b'/') {
            40
        } else {
            0
        };
        return 50_000 - pos as i64 * 10 + boundary;
    }
    fuzzy_score(name_lower, &q).map(|s| 10_000 + s).unwrap_or(i64::MIN)
}

pub fn matches_fuzzy(name_lower: &str, query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    fuzzy_score(name_lower, query).is_some()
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

#[allow(dead_code)]
pub fn search(
    root: &PathBuf,
    query: &str,
    max_depth: usize,
    respect_gitignore: bool,
    frecency: &HashMap<String, VisitStats>,
) -> Vec<PathBuf> {
    search_with_cancel(
        root,
        query,
        max_depth,
        respect_gitignore,
        frecency,
        None,
    )
}

/// Search directories, aborting promptly when `cancel` returns true.
pub fn search_with_cancel(
    root: &PathBuf,
    query: &str,
    max_depth: usize,
    respect_gitignore: bool,
    frecency: &HashMap<String, VisitStats>,
    cancel: Option<&dyn Fn() -> bool>,
) -> Vec<PathBuf> {
    search_inner(
        root,
        query,
        max_depth,
        respect_gitignore,
        frecency,
        cancel,
        None,
    )
}

/// Search directories and emit throttled partial snapshots while walking.
pub fn search_streaming<F>(
    root: &PathBuf,
    query: &str,
    max_depth: usize,
    respect_gitignore: bool,
    frecency: &HashMap<String, VisitStats>,
    cancel: Option<&dyn Fn() -> bool>,
    mut on_progress: F,
) -> Vec<PathBuf>
where
    F: FnMut(&[PathBuf]),
{
    search_inner(
        root,
        query,
        max_depth,
        respect_gitignore,
        frecency,
        cancel,
        Some(&mut on_progress),
    )
}

fn search_inner(
    root: &PathBuf,
    query: &str,
    max_depth: usize,
    respect_gitignore: bool,
    frecency: &HashMap<String, VisitStats>,
    cancel: Option<&dyn Fn() -> bool>,
    mut progress: Option<&mut dyn FnMut(&[PathBuf])>,
) -> Vec<PathBuf> {
    let parts = parse_query(query);
    if parts.name_query.is_empty() {
        return vec![];
    }
    let name_query_lower = parts.name_query;
    let path_filters = parts.path_filters;
    let is_cancelled = || cancel.map(|f| f()).unwrap_or(false);

    let mut builder = WalkBuilder::new(root);
    builder
        .max_depth(Some(max_depth))
        .follow_links(false)
        .hidden(false)
        .git_ignore(respect_gitignore)
        .git_global(respect_gitignore)
        .git_exclude(respect_gitignore)
        .ignore(respect_gitignore)
        .parents(respect_gitignore)
        .require_git(false);

    builder.filter_entry(|e| {
        if e.depth() == 0 {
            return true;
        }
        if !e.file_type().map(|ft| ft.is_dir()).unwrap_or(false) {
            return false;
        }
        let name = e.file_name().to_string_lossy();
        if should_skip_dir(&name) {
            return false;
        }
        if is_build_artifact(e.path(), &name) {
            return false;
        }
        true
    });

    let mut matches: Vec<PathBuf> = Vec::new();
    let mut last_emit = Instant::now();
    let mut pending_batch = 0usize;
    for entry in builder.build() {
        if is_cancelled() {
            return vec![];
        }
        let e = match entry {
            Ok(e) => e,
            Err(_) => continue,
        };
        if !e.file_type().map(|ft| ft.is_dir()).unwrap_or(false) {
            continue;
        }
        let name = e.file_name().to_string_lossy().to_lowercase();
        let name_matches =
            name.contains(&name_query_lower) || matches_fuzzy(&name, &name_query_lower);
        if !name_matches {
            continue;
        }
        if !path_filters.is_empty() {
            let path_str = e.path().to_string_lossy().to_lowercase();
            if !path_filters.iter().all(|pf| path_str.contains(pf.as_str())) {
                continue;
            }
        }
        let path = e.path().to_path_buf();
        if path != *root {
            matches.push(path);
            pending_batch += 1;
        }
        if pending_batch >= 32 && last_emit.elapsed() >= Duration::from_millis(75) {
            if let Some(cb) = progress.as_deref_mut() {
                let mut snapshot = matches.clone();
                sort_matches(&mut snapshot, &name_query_lower, frecency);
                cb(&snapshot);
            }
            pending_batch = 0;
            last_emit = Instant::now();
        }
    }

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
        let name_a = a
            .file_name()
            .map(|n| n.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let name_b = b
            .file_name()
            .map(|n| n.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let sa = match_quality(&name_a, name_query);
        let sb = match_quality(&name_b, name_query);
        if sa != sb {
            return sb.cmp(&sa);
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
                let na = a
                    .file_name()
                    .map(|n| n.to_string_lossy().to_lowercase())
                    .unwrap_or_default();
                let nb = b
                    .file_name()
                    .map(|n| n.to_string_lossy().to_lowercase())
                    .unwrap_or_default();
                match_quality(&nb, &name_query).cmp(&match_quality(&na, &name_query))
            })
            .then_with(|| {
                let fa = crate::store::frecency_score_for(frecency, &a.to_string_lossy(), now);
                let fb = crate::store::frecency_score_for(frecency, &b.to_string_lossy(), now);
                fb.partial_cmp(&fa).unwrap_or(std::cmp::Ordering::Equal)
            })
            .then_with(|| a.cmp(b))
    });
    merged.into_iter().map(|(_, p)| p).collect()
}