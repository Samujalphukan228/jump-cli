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

/// Compute frecency for a path from a stats map at a given timestamp.
pub fn frecency_score_for(
    map: &HashMap<String, VisitStats>,
    path: &str,
    now: u64,
) -> f64 {
    match map.get(path) {
        None => 0.0,
        Some(s) => {
            let age_days = (now.saturating_sub(s.last)) as f64 / 86400.0;
            let decay = if age_days < 1.0 {
                4.0
            } else if age_days < 7.0 {
                2.0
            } else if age_days < 30.0 {
                0.5
            } else {
                0.25
            };
            s.visits as f64 * decay
        }
    }
}

pub struct StoreLock {
    path: PathBuf,
}

impl StoreLock {
    fn lock_path(path: &Path) -> PathBuf {
        path.with_file_name(format!(
            "{}.lock",
            path.file_name().and_then(|n| n.to_str()).unwrap_or("data.json")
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

    fn load_from(path: &Path) -> Self {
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
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("data.json");
        let backup = path.with_file_name(format!("{}.corrupt.{}", name, ts));
        fs::copy(path, &backup).ok().map(|_| backup)
    }

    #[allow(dead_code)]
    pub fn save(&self) {
        let path = Self::data_path();
        let _ = self.save_to(&path);
    }

    #[allow(dead_code)]
    fn save_to(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let _lock = StoreLock::acquire(path);
        self.write_atomic(path)
    }

    fn write_atomic(&self, path: &Path) -> std::io::Result<()> {
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let tmp = path.with_file_name(format!(
            ".{}.tmp.{}.{}",
            path.file_name().and_then(|n| n.to_str()).unwrap_or("data.json"),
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
        let path = Self::data_path();
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _lock = StoreLock::acquire(&path);
        let mut store = Self::load();
        f(&mut store);
        let _ = store.write_atomic(&path);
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
        (before_history - self.frecency.len(), before_pins - self.pins.len())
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
        match self.frecency.get(path) {
            None => 0.0,
            Some(s) => {
                let age_days = (now.saturating_sub(s.last)) as f64 / 86400.0;
                let decay = if age_days < 1.0 {
                    4.0
                } else if age_days < 7.0 {
                    2.0
                } else if age_days < 30.0 {
                    0.5
                } else {
                    0.25
                };
                s.visits as f64 * decay
            }
        }
    }
}