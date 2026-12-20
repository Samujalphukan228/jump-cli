// src/config.rs

use ratatui::style::Color;
use serde::Deserialize;
use std::fs;
use std::path::PathBuf;

// ── VOID design system — #121212 / #FAFAFA monochrome ───────────────────────

pub const BG: Color = Color::Rgb(18, 18, 18);
pub const BG_SURFACE: Color = Color::Rgb(24, 24, 24);
pub const BG_CARD: Color = Color::Rgb(22, 22, 22);
pub const BG_INSET: Color = Color::Rgb(14, 14, 14);
pub const BG_SELECTED: Color = Color::Rgb(46, 46, 46);

pub const TEXT: Color = Color::Rgb(250, 250, 250);
pub const TEXT_BRIGHT: Color = Color::Rgb(255, 255, 255);
pub const TEXT_DIM: Color = Color::Rgb(158, 158, 158);
pub const MUTED: Color = Color::Rgb(97, 97, 97);
pub const GHOST: Color = Color::Rgb(66, 66, 66);

pub const BORDER_DIM: Color = Color::Rgb(38, 38, 38);
pub const RULE: Color = Color::Rgb(42, 42, 42);

pub const RAIL: Color = Color::Rgb(250, 250, 250);
pub const ACCENT_SOFT: Color = Color::Rgb(224, 224, 224);

pub const SKIP_DIRS: &[&str] = &[
    "node_modules",
    ".next",
    "dist",
    "build",
    "__pycache__",
    ".pytest_cache",
    ".mypy_cache",
    ".ruff_cache",
    "venv",
    ".venv",
    "env",
    ".tox",
    ".eggs",
    "*.egg-info",
    "target",
    "debug",
    ".gradle",
    ".m2",
    ".idea",
    ".vscode",
    ".vs",
    ".git",
    ".svn",
    ".hg",
    ".Trash",
    ".Trash-1000",
    "$RECYCLE.BIN",
    "System Volume Information",
    ".npm",
    ".yarn",
    ".pnpm-store",
    ".cache",
    ".local",
    ".cargo",
    ".rustup",
    "coverage",
    ".coverage",
    "htmlcov",
    ".nyc_output",
    ".parcel-cache",
    ".turbo",
    ".angular",
    ".sass-cache",
    "bower_components",
    "vendor",
    ".bundle",
    ".terraform",
    ".serverless",
    "__MACOSX",
    ".debug",
    ".profile",
    ".docker",
    ".kube",
    "snap",
    ".snap",
];

/// User configuration loaded from `~/.config/jump/config.toml`.
#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
pub struct FileConfig {
    /// Extra/search roots. When empty, `$HOME` (or --root) is used.
    pub roots: Vec<PathBuf>,
    /// Additional directory names/globs to skip.
    pub skip_dirs: Vec<String>,
    /// Disable the built-in skip list and use only `skip_dirs`.
    pub no_default_skips: bool,
    pub local_depth: Option<usize>,
    pub depth: Option<usize>,
    pub respect_gitignore: Option<bool>,
    pub hidden: Option<bool>,
}

pub fn config_path() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| {
            dirs::home_dir()
                .unwrap_or_else(|| PathBuf::from("."))
                .join(".config")
        })
        .join("jump")
        .join("config.toml")
}

pub fn load_file_config() -> FileConfig {
    let path = config_path();
    if !path.exists() {
        return FileConfig::default();
    }
    match fs::read_to_string(&path) {
        Ok(raw) => match toml::from_str::<FileConfig>(&raw) {
            Ok(cfg) => cfg,
            Err(e) => {
                eprintln!("warning: ignoring invalid {}: {}", path.display(), e);
                FileConfig::default()
            }
        },
        Err(e) => {
            eprintln!("warning: could not read {}: {}", path.display(), e);
            FileConfig::default()
        }
    }
}

/// Build the effective skip list from built-ins plus user configuration.
pub fn effective_skip_dirs(cfg: &FileConfig) -> Vec<String> {
    let mut list: Vec<String> = if cfg.no_default_skips {
        Vec::new()
    } else {
        SKIP_DIRS.iter().map(|s| s.to_string()).collect()
    };
    for item in &cfg.skip_dirs {
        let trimmed = item.trim();
        if !trimmed.is_empty() && !list.iter().any(|s| s == trimmed) {
            list.push(trimmed.to_string());
        }
    }
    list
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn effective_skips_include_defaults_and_user_entries() {
        let cfg = FileConfig {
            skip_dirs: vec!["  custom  ".into(), "node_modules".into(), "".into()],
            ..Default::default()
        };
        let list = effective_skip_dirs(&cfg);
        assert!(list.iter().any(|s| s == "node_modules"));
        assert!(list.iter().any(|s| s == "custom"));
        assert_eq!(list.iter().filter(|s| *s == "node_modules").count(), 1);
    }

    #[test]
    fn no_default_skips_uses_only_user_entries() {
        let cfg = FileConfig {
            skip_dirs: vec!["foo".into()],
            no_default_skips: true,
            ..Default::default()
        };
        assert_eq!(effective_skip_dirs(&cfg), vec!["foo".to_string()]);
    }

    #[test]
    fn parses_toml_config() {
        let raw = r#"
roots = ["/tmp", "/var"]
skip_dirs = ["vendor"]
no_default_skips = true
local_depth = 2
depth = 5
respect_gitignore = true
hidden = true
"#;
        let cfg: FileConfig = toml::from_str(raw).unwrap();
        assert_eq!(
            cfg.roots,
            vec![PathBuf::from("/tmp"), PathBuf::from("/var")]
        );
        assert_eq!(cfg.skip_dirs, vec!["vendor".to_string()]);
        assert!(cfg.no_default_skips);
        assert_eq!(cfg.local_depth, Some(2));
        assert_eq!(cfg.depth, Some(5));
        assert_eq!(cfg.respect_gitignore, Some(true));
        assert_eq!(cfg.hidden, Some(true));
    }
}
