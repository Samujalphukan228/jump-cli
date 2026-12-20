// src/store.rs

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const CURRENT_SCHEMA_VERSION: u32 = 1;

#[derive(Serialize, Deserialize)]
pub struct Store {
    #[serde(default)]
    pub schema_version: u32,
    pub frecency: HashMap<String, VisitStats>,
    pub pins: HashMap<String, String>,
    pub prev: Option<String>,
}

impl Default for Store {
    fn default() -> Self {
        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            frecency: HashMap::new(),
            pins: HashMap::new(),
            prev: None,
        }
    }
}

#[derive(Serialize, Deserialize, Default, Clone)]
pub struct VisitStats {
    pub visits: u64,
    pub last: u64,
}

impl VisitStats {
    pub fn frecency_score(&self, now: u64) -> f64 {
        let age_days = (now.saturating_sub(self.last)) as f64 / 86400.0;
        let decay = if age_days < 1.0 {
            4.0
        } else if age_days < 7.0 {
            2.0
        } else if age_days < 30.0 {
            0.5
        } else {
            0.25
        };
        self.visits as f64 * decay
    }
}

/// Compute frecency for a path from a stats map at a given timestamp.
pub fn frecency_score_for(map: &HashMap<String, VisitStats>, path: &str, now: u64) -> f64 {
    map.get(path).map(|s| s.frecency_score(now)).unwrap_or(0.0)
}

pub struct StoreLock {
    path: PathBuf,
}

impl StoreLock {
    fn lock_path(path: &Path) -> PathBuf {
        path.with_file_name(format!(
            "{}.lock",
            path.file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("data.json")
        ))
    }

    fn acquire(path: &Path) -> Option<Self> {
        let lock_path = Self::lock_path(path);
        for _ in 0..100 {
            match OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&lock_path)
            {
                Ok(mut file) => {
                    let _ = write!(file, "{}", std::process::id());
                    return Some(Self { path: lock_path });
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    // Break stale locks left by crashed processes.
                    if let Ok(meta) = fs::metadata(&lock_path) {
                        if let Ok(modified) = meta.modified() {
                            if modified.elapsed().unwrap_or_default() > Duration::from_secs(10) {
                                let _ = fs::remove_file(&lock_path);
                                continue;
                            }
                        }
                    }
                    thread::sleep(Duration::from_millis(10));
                }
                Err(_) => return None,
            }
        }
        None
    }
}

impl Drop for StoreLock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

impl Store {
    pub fn data_path() -> PathBuf {
        let base = dirs::data_local_dir()
            .unwrap_or_else(|| dirs::home_dir().unwrap().join(".local/share"));
        base.join("jump").join("data.json")
    }

    pub fn load() -> Self {
        Self::load_from(&Self::data_path())
    }

    pub fn load_from(path: &Path) -> Self {
        if !path.exists() {
            return Self::default();
        }
        let raw = match fs::read_to_string(path) {
            Ok(s) => s,
            Err(e) => {
                let backup = Self::backup_corrupt(path);
                eprintln!(
                    "warning: could not read {}: {}{}",
                    path.display(),
                    e,
                    backup
                        .map(|b| format!(" (backup: {})", b.display()))
                        .unwrap_or_default()
                );
                return Self::default();
            }
        };
        match serde_json::from_str::<Store>(&raw) {
            Ok(mut store) => {
                if store.schema_version > CURRENT_SCHEMA_VERSION {
                    eprintln!(
                        "warning: {} has schema version {} (newer than supported {})",
                        path.display(),
                        store.schema_version,
                        CURRENT_SCHEMA_VERSION
                    );
                }
                store.migrate();
                store
            }
            Err(e) => {
                let backup = Self::backup_corrupt(path);
                eprintln!(
                    "warning: ignoring corrupt {}: {}{}",
                    path.display(),
                    e,
                    backup
                        .map(|b| format!(" (backup: {})", b.display()))
                        .unwrap_or_default()
                );
                Self::default()
            }
        }
    }

    /// Apply forward schema migrations in place.
    fn migrate(&mut self) {
        if self.schema_version < 1 {
            // v0 -> v1: initial versioned schema (structure unchanged).
            self.schema_version = 1;
        }
    }

    fn backup_corrupt(path: &Path) -> Option<PathBuf> {
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("data.json");
        let backup = path.with_file_name(format!("{}.corrupt.{}", name, ts));
        fs::copy(path, &backup).ok().map(|_| backup)
    }

    pub fn save(&self) {
        let path = Self::data_path();
        let _ = self.save_to(&path);
    }

    pub fn save_to(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let _lock = StoreLock::acquire(path);
        self.write_atomic(path)
    }

    fn write_atomic(&self, path: &Path) -> std::io::Result<()> {
        let json = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let tmp = path.with_file_name(format!(
            ".{}.tmp.{}.{}",
            path.file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("data.json"),
            std::process::id(),
            nanos
        ));
        let result = (|| {
            let mut file = File::create(&tmp)?;
            file.write_all(json.as_bytes())?;
            file.write_all(b"\n")?;
            file.sync_all()?;
            fs::rename(&tmp, path)?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(&tmp);
        }
        result
    }

    /// Atomically reload, mutate, and save under the cross-process lock.
    pub fn update<F: FnOnce(&mut Store)>(f: F) {
        Self::update_at(&Self::data_path(), f);
    }

    /// Path-taking variant of [`Store::update`], used by tests and tooling.
    pub fn update_at<F: FnOnce(&mut Store)>(path: &Path, f: F) {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _lock = StoreLock::acquire(path);
        let mut store = Self::load_from(path);
        f(&mut store);
        let _ = store.write_atomic(path);
    }

    /// Drop history entries, pins, and previous directory that no longer exist.
    pub fn prune(&mut self) -> (usize, usize) {
        let before_history = self.frecency.len();
        self.frecency.retain(|path, _| Path::new(path).is_dir());
        let before_pins = self.pins.len();
        self.pins.retain(|_, path| Path::new(path).is_dir());
        if self
            .prev
            .as_deref()
            .map(|p| !Path::new(p).is_dir())
            .unwrap_or(false)
        {
            self.prev = None;
        }
        (
            before_history - self.frecency.len(),
            before_pins - self.pins.len(),
        )
    }

    pub fn record_visit(&mut self, path: &str) {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let entry = self.frecency.entry(path.to_string()).or_default();
        entry.visits += 1;
        entry.last = now;
    }

    pub fn frecency_score(&self, path: &str) -> f64 {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        frecency_score_for(&self.frecency, path, now)
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "jump-store-test-{}-{}-{}",
            tag,
            std::process::id(),
            nanos
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn default_store_has_current_schema() {
        let store = Store::default();
        assert_eq!(store.schema_version, CURRENT_SCHEMA_VERSION);
        assert!(store.frecency.is_empty());
        assert!(store.pins.is_empty());
        assert!(store.prev.is_none());
    }

    #[test]
    fn load_missing_file_returns_default() {
        let dir = temp_dir("missing");
        let store = Store::load_from(&dir.join("data.json"));
        assert_eq!(store.schema_version, CURRENT_SCHEMA_VERSION);
        assert!(store.frecency.is_empty());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn save_and_load_roundtrip() {
        let dir = temp_dir("roundtrip");
        let path = dir.join("nested").join("data.json");
        let mut store = Store::default();
        store
            .pins
            .insert("work".into(), dir.to_string_lossy().into_owned());
        store.prev = Some("/tmp".into());
        store.record_visit("/tmp");
        store.save_to(&path).unwrap();

        let loaded = Store::load_from(&path);
        assert_eq!(loaded.schema_version, CURRENT_SCHEMA_VERSION);
        assert_eq!(
            loaded.pins.get("work").map(String::as_str),
            Some(dir.to_string_lossy().as_ref())
        );
        assert_eq!(loaded.prev.as_deref(), Some("/tmp"));
        assert_eq!(loaded.frecency.get("/tmp").unwrap().visits, 1);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn migrates_unversioned_store_to_current_schema() {
        let dir = temp_dir("migrate");
        let path = dir.join("data.json");
        fs::write(
            &path,
            r#"{"frecency":{"a":{"visits":2,"last":10}},"pins":{},"prev":null}"#,
        )
        .unwrap();
        let loaded = Store::load_from(&path);
        assert_eq!(loaded.schema_version, CURRENT_SCHEMA_VERSION);
        assert_eq!(loaded.frecency.get("a").unwrap().visits, 2);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn migrate_bumps_zero_version() {
        let mut store = Store {
            schema_version: 0,
            frecency: HashMap::new(),
            pins: HashMap::new(),
            prev: None,
        };
        store.migrate();
        assert_eq!(store.schema_version, 1);
    }

    #[test]
    fn newer_schema_version_is_kept_after_warning() {
        let dir = temp_dir("newer");
        let path = dir.join("data.json");
        fs::write(
            &path,
            r#"{"schema_version":99,"frecency":{},"pins":{},"prev":null}"#,
        )
        .unwrap();
        let loaded = Store::load_from(&path);
        assert_eq!(loaded.schema_version, 99);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn corrupt_file_is_backed_up() {
        let dir = temp_dir("corrupt");
        let path = dir.join("data.json");
        fs::write(&path, "{ definitely not json").unwrap();
        let loaded = Store::load_from(&path);
        assert!(loaded.frecency.is_empty());
        let backups: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with("data.json.corrupt.")
            })
            .collect();
        assert_eq!(backups.len(), 1);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn prune_removes_missing_history_pins_and_prev() {
        let dir = temp_dir("prune");
        let existing = dir.join("exists");
        fs::create_dir_all(&existing).unwrap();
        let mut store = Store::default();
        store.frecency.insert(
            existing.to_string_lossy().into_owned(),
            VisitStats::default(),
        );
        store.frecency.insert(
            dir.join("gone").to_string_lossy().into_owned(),
            VisitStats::default(),
        );
        store
            .pins
            .insert("ok".into(), existing.to_string_lossy().into_owned());
        store.pins.insert(
            "bad".into(),
            dir.join("gone").to_string_lossy().into_owned(),
        );
        store.prev = Some(dir.join("gone").to_string_lossy().into_owned());
        let (h, p) = store.prune();
        assert_eq!((h, p), (1, 1));
        assert_eq!(store.frecency.len(), 1);
        assert_eq!(store.pins.len(), 1);
        assert!(store.prev.is_none());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn frecency_decay_and_scoring() {
        let now = 100 * 86400;
        let fresh = VisitStats {
            visits: 2,
            last: now - 3600,
        };
        assert_eq!(fresh.frecency_score(now), 8.0);
        let week = VisitStats {
            visits: 2,
            last: now - 3 * 86400,
        };
        assert_eq!(week.frecency_score(now), 4.0);
        let month = VisitStats {
            visits: 4,
            last: now - 10 * 86400,
        };
        assert_eq!(month.frecency_score(now), 2.0);
        let old = VisitStats {
            visits: 8,
            last: now - 60 * 86400,
        };
        assert_eq!(old.frecency_score(now), 2.0);
        let mut map = HashMap::new();
        map.insert("/a".to_string(), fresh);
        assert_eq!(frecency_score_for(&map, "/a", now), 8.0);
        assert_eq!(frecency_score_for(&map, "/missing", now), 0.0);
    }

    #[test]
    fn update_at_reloads_and_persists_atomically() {
        let dir = temp_dir("update");
        let path = dir.join("data.json");
        Store::update_at(&path, |s| {
            s.pins.insert("one".into(), "/tmp".into());
        });
        Store::update_at(&path, |s| {
            s.pins.insert("two".into(), "/var".into());
        });
        let loaded = Store::load_from(&path);
        assert_eq!(loaded.pins.len(), 2);
        let leftovers: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.contains(".tmp.") || n.ends_with(".lock"))
            .collect();
        assert!(
            leftovers.is_empty(),
            "leftover temp/lock files: {:?}",
            leftovers
        );
        let _ = fs::remove_dir_all(dir);
    }
}
