// src/search.rs

use crate::filter::{is_build_artifact, should_skip_dir};
use crate::store::VisitStats;

use ignore::WalkBuilder;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub fn match_rank(path: &Path, query: &str) -> u8 {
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
        let boundary = if rest.starts_with(['-', '_', '.', ' ', '/']) {
            50
        } else {
            0
        };
        return 80_000 + q.chars().count() as i64 * 20 + boundary;
    }
    if let Some(pos) = name_lower.find(&q) {
        let boundary = if pos == 0
            || matches!(
                name_lower.as_bytes()[pos - 1],
                b'-' | b'_' | b'.' | b' ' | b'/'
            ) {
            40
        } else {
            0
        };
        return 50_000 - pos as i64 * 10 + boundary;
    }
    fuzzy_score(name_lower, &q)
        .map(|s| 10_000 + s)
        .unwrap_or(i64::MIN)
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
    let tokens: Vec<String> = query.split_whitespace().map(|t| t.to_lowercase()).collect();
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

/// Options controlling a directory search traversal.
#[derive(Debug, Clone)]
pub struct SearchOptions {
    pub max_depth: usize,
    pub respect_gitignore: bool,
    pub hidden: bool,
    pub skip_dirs: Vec<String>,
}

/// Search directories, aborting promptly when `cancel` returns true.
pub fn search_with_cancel(
    root: &PathBuf,
    query: &str,
    opts: &SearchOptions,
    frecency: &HashMap<String, VisitStats>,
    cancel: Option<&dyn Fn() -> bool>,
) -> Vec<PathBuf> {
    search_inner(root, query, opts, frecency, cancel, None)
}

/// Search directories and emit throttled partial snapshots while walking.
pub fn search_streaming<F>(
    root: &PathBuf,
    query: &str,
    opts: &SearchOptions,
    frecency: &HashMap<String, VisitStats>,
    cancel: Option<&dyn Fn() -> bool>,
    mut on_progress: F,
) -> Vec<PathBuf>
where
    F: FnMut(&[PathBuf]),
{
    search_inner(root, query, opts, frecency, cancel, Some(&mut on_progress))
}

type ProgressCallback<'a> = &'a mut dyn FnMut(&[PathBuf]);

fn search_inner(
    root: &PathBuf,
    query: &str,
    opts: &SearchOptions,
    frecency: &HashMap<String, VisitStats>,
    cancel: Option<&dyn Fn() -> bool>,
    mut progress: Option<ProgressCallback<'_>>,
) -> Vec<PathBuf> {
    let max_depth = opts.max_depth;
    let respect_gitignore = opts.respect_gitignore;
    let hidden = opts.hidden;
    let skip_dirs = opts.skip_dirs.clone();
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
    let include_hidden = hidden;
    let skip_patterns = skip_dirs;

    builder.filter_entry(move |e| {
        if e.depth() == 0 {
            return true;
        }
        if !e.file_type().map(|ft| ft.is_dir()).unwrap_or(false) {
            return false;
        }
        let name = e.file_name().to_string_lossy();
        if should_skip_dir(&name, include_hidden, &skip_patterns) {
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

fn sort_matches(matches: &mut [PathBuf], name_query: &str, frecency: &HashMap<String, VisitStats>) {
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
#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "jump-search-test-{}-{}-{}",
            tag,
            std::process::id(),
            nanos
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn opts(depth: usize) -> SearchOptions {
        SearchOptions {
            max_depth: depth,
            respect_gitignore: false,
            hidden: false,
            skip_dirs: vec!["vendor".into()],
        }
    }

    #[test]
    fn rank_name_orders_exact_prefix_contains_fuzzy() {
        assert_eq!(rank_name("src", "src"), 0);
        assert_eq!(rank_name("src", "sr"), 1);
        assert_eq!(rank_name("my-src", "src"), 2);
        assert_eq!(rank_name("my-src", "zzz"), 3);
    }

    #[test]
    fn parse_query_splits_path_filters_and_name() {
        let parts = parse_query("  NeXX   SRC   api ");
        assert_eq!(parts.path_filters, vec!["nexx", "src"]);
        assert_eq!(parts.name_query, "api");
        let single = parse_query("api");
        assert!(single.path_filters.is_empty());
        assert_eq!(single.name_query, "api");
        assert_eq!(parse_query("   ").name_query, "");
    }

    #[test]
    fn fuzzy_scoring_rewards_consecutive_and_boundaries() {
        assert!(fuzzy_score("nexxupp-backend", "nxb").is_some());
        assert!(fuzzy_score("nexxupp-backend", "zzz").is_none());
        assert_eq!(fuzzy_score("abc", ""), Some(0));
        let consecutive = fuzzy_score("abcdef", "abc").unwrap();
        let spaced = fuzzy_score("axbxcx", "abc").unwrap();
        assert!(consecutive > spaced);
        let boundary = fuzzy_score("foo-bar", "fb").unwrap();
        let interior = fuzzy_score("fxxb", "fb").unwrap();
        assert!(boundary > interior);
    }

    #[test]
    fn match_quality_orders_exact_over_prefix_over_contains_over_fuzzy() {
        let exact = match_quality("src", "src");
        let prefix = match_quality("src-tools", "src");
        let contains = match_quality("my-src", "src");
        let fuzzy = match_quality("super-rust-code", "src");
        assert!(exact > prefix);
        assert!(prefix > contains);
        assert!(contains > fuzzy);
        assert_eq!(match_quality("anything", ""), 0);
    }

    #[test]
    fn search_finds_matching_directories_and_respects_hidden_and_skips() {
        let root = temp_dir("walk");
        for rel in [
            "alpha",
            "beta/alpha-child",
            "alpha/nested/alpha-deep",
            ".hidden/alpha-hidden",
            ".alpha-dot",
            "node_modules/alpha-mod",
            "vendor/alpha-vendor",
            "target/debug/alpha-build",
        ] {
            fs::create_dir_all(root.join(rel)).unwrap();
        }

        let frecency = HashMap::new();
        let found = search_with_cancel(&root, "alpha", &opts(6), &frecency, None);
        let names: Vec<String> = found
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert!(names.contains(&"alpha".to_string()));
        assert!(names.contains(&"alpha-child".to_string()));
        assert!(names.contains(&"alpha-deep".to_string()));
        assert!(!names.contains(&"alpha-build".to_string()));
        assert!(!names.contains(&"alpha-mod".to_string()));
        assert!(!names.contains(&"alpha-vendor".to_string()));
        assert!(!names.contains(&"alpha-hidden".to_string()));
        assert!(!names.contains(&"alpha-dot".to_string()));

        let mut no_skip_opts = opts(6);
        no_skip_opts.skip_dirs.clear();
        let no_skip = search_with_cancel(&root, "alpha", &no_skip_opts, &frecency, None);
        let no_skip_names: Vec<String> = no_skip
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert!(no_skip_names.contains(&"alpha-vendor".to_string()));
        assert!(!no_skip_names.contains(&"alpha-mod".to_string()));
        assert!(!no_skip_names.contains(&"alpha-build".to_string()));

        let mut hidden_opts = opts(6);
        hidden_opts.hidden = true;
        hidden_opts.skip_dirs = vec!["vendor".into(), "target".into()];
        let hidden_found = search_with_cancel(&root, "alpha", &hidden_opts, &frecency, None);
        let hidden_names: Vec<String> = hidden_found
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert!(hidden_names.contains(&"alpha-hidden".to_string()));
        assert!(hidden_names.contains(&".alpha-dot".to_string()));
        assert!(!hidden_names.contains(&"alpha-mod".to_string()));
        assert!(!hidden_names.contains(&"alpha-vendor".to_string()));
        assert!(!hidden_names.contains(&"alpha-build".to_string()));

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn search_respects_depth_limit() {
        let root = temp_dir("depth");
        fs::create_dir_all(root.join("alpha/deep/alpha-deep")).unwrap();
        let frecency = HashMap::new();
        let shallow = search_with_cancel(&root, "alpha", &opts(1), &frecency, None);
        let names: Vec<String> = shallow
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, vec!["alpha"]);
        let deep = search_with_cancel(&root, "alpha", &opts(3), &frecency, None);
        assert_eq!(deep.len(), 2);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn search_respects_gitignore_when_enabled() {
        let root = temp_dir("gitignore");
        fs::create_dir_all(root.join("ignored/alpha-ignored")).unwrap();
        fs::create_dir_all(root.join("kept/alpha-kept")).unwrap();
        fs::write(root.join(".gitignore"), "ignored/\n").unwrap();
        let frecency = HashMap::new();

        let off = search_with_cancel(&root, "alpha", &opts(4), &frecency, None);
        assert_eq!(off.len(), 2);

        let mut on_opts = opts(4);
        on_opts.respect_gitignore = true;
        let on = search_with_cancel(&root, "alpha", &on_opts, &frecency, None);
        let names: Vec<String> = on
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, vec!["alpha-kept"]);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn multi_segment_query_filters_on_parent_path() {
        let root = temp_dir("multi");
        fs::create_dir_all(root.join("beta/alpha-child")).unwrap();
        fs::create_dir_all(root.join("gamma/alpha-other")).unwrap();
        let frecency = HashMap::new();
        let found = search_with_cancel(&root, "beta alpha", &opts(4), &frecency, None);
        let names: Vec<String> = found
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, vec!["alpha-child"]);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn cancellation_stops_search_and_streaming_matches_plain_search() {
        let root = temp_dir("cancel");
        for i in 0..5 {
            fs::create_dir_all(root.join(format!("alpha-{}", i))).unwrap();
        }
        let frecency = HashMap::new();
        let cancelled = search_with_cancel(&root, "alpha", &opts(3), &frecency, Some(&|| true));
        assert!(cancelled.is_empty());
        let mut snapshots = 0usize;
        let streamed =
            search_streaming(&root, "alpha", &opts(3), &frecency, Some(&|| false), |_| {
                snapshots += 1
            });
        let plain = search_with_cancel(&root, "alpha", &opts(3), &frecency, None);
        assert_eq!(streamed, plain);
        assert_eq!(streamed.len(), 5);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn merge_puts_local_results_first_and_dedupes() {
        let frecency = HashMap::new();
        let local = vec![PathBuf::from("/x/zzz"), PathBuf::from("/x/dup")];
        let global = vec![
            PathBuf::from("/x/aaa"),
            PathBuf::from("/x/dup"),
            PathBuf::from("/x/bbb"),
        ];
        let merged = merge_local_first(local, global, "aaa", &frecency);
        let pos = |needle: &str| merged.iter().position(|p| p == &PathBuf::from(needle));
        assert!(pos("/x/zzz").unwrap() < pos("/x/aaa").unwrap());
        assert!(pos("/x/dup").unwrap() < pos("/x/aaa").unwrap());
        assert!(pos("/x/dup").unwrap() < pos("/x/bbb").unwrap());
        assert_eq!(merged.len(), 4);
        assert_eq!(merged.iter().filter(|p| p.ends_with("dup")).count(), 1);
    }

    #[test]
    fn merge_uses_frecency_to_break_ties() {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let mut frecency = HashMap::new();
        frecency.insert(
            "/x/bbb".to_string(),
            VisitStats {
                visits: 10,
                last: now,
            },
        );
        let local = vec![PathBuf::from("/x/aaa"), PathBuf::from("/x/bbb")];
        let merged = merge_local_first(local, vec![], "zz", &frecency);
        assert_eq!(merged[0], PathBuf::from("/x/bbb"));
    }
}
