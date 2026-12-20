// src/main.rs

mod app;
mod cli;
mod config;
mod filter;
mod search;
mod store;
mod ui;
mod utils;

use crate::cli::{Cli, CompletionShell};
use crate::search::SearchOptions;
use crate::store::Store;
use crate::ui::dashboard::run_list_dashboard;
use crate::ui::tui::run_tui;

use clap::{CommandFactory, Parser};
use clap_complete::{
    generate,
    shells::{Bash, Fish, Zsh},
};
use std::fs;
use std::path::PathBuf;

const EXIT_ERROR: i32 = 1;
const EXIT_CANCELLED: i32 = 130;

fn emit_target(target: &PathBuf, output: &Option<PathBuf>) {
    let target_str = target.to_string_lossy().to_string();
    let cwd = std::env::current_dir()
        .ok()
        .map(|p| p.to_string_lossy().to_string());
    Store::update(|store| {
        store.prev = cwd;
        store.record_visit(&target_str);
    });
    if let Some(output_path) = output {
        // Internal wrapper protocol: a single NUL-terminated path record so
        // directory names containing newlines or trailing whitespace survive.
        let mut record = target_str.into_bytes();
        record.push(0);
        if let Err(e) = fs::write(output_path, record) {
            eprintln!("error: failed to write {}: {}", output_path.display(), e);
            std::process::exit(EXIT_ERROR);
        }
    } else {
        println!("{}", target.display());
    }
}

fn validate_pin_name(name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err("pin name cannot be empty".to_string());
    }
    if name == "-" || name == "." || name == ".." {
        return Err(format!("'{}' is not a valid pin name", name));
    }
    if name.starts_with('@') {
        return Err("pin name must not start with '@'".to_string());
    }
    if name.len() > 64 {
        return Err("pin name is too long (max 64 characters)".to_string());
    }
    if !name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    {
        return Err(
            "pin name may only contain ASCII letters, digits, '-', '_' and '.'".to_string(),
        );
    }
    Ok(())
}

fn main() {
    let cli = Cli::parse();
    if let Some(shell) = cli.completions {
        let mut cmd = Cli::command();
        match shell {
            CompletionShell::Bash => generate(Bash, &mut cmd, "jump", &mut std::io::stdout()),
            CompletionShell::Zsh => generate(Zsh, &mut cmd, "jump", &mut std::io::stdout()),
            CompletionShell::Fish => generate(Fish, &mut cmd, "jump", &mut std::io::stdout()),
        }
        return;
    }
    let mut store = Store::load();

    // --list
    if cli.list {
        match run_list_dashboard(&mut store) {
            Ok(Some(target)) => emit_target(&target, &cli.output),
            Ok(None) => {
                eprintln!("cancelled.");
                std::process::exit(EXIT_CANCELLED);
            }
            Err(e) => {
                eprintln!("error: {}", e);
                std::process::exit(EXIT_ERROR);
            }
        }
        return;
    }

    // --pin
    if let Some(pin_args) = cli.pin {
        let name = &pin_args[0];
        if let Err(e) = validate_pin_name(name) {
            eprintln!("error: {}", e);
            std::process::exit(EXIT_ERROR);
        }
        let path = if let Some(p) = pin_args.get(1) {
            crate::utils::expand_tilde(p)
        } else {
            std::env::current_dir().expect("Could not get current dir")
        };
        if !path.exists() {
            eprintln!("error: pin path does not exist: {}", path.display());
            std::process::exit(EXIT_ERROR);
        }
        if !path.is_dir() {
            eprintln!("error: pin path is not a directory: {}", path.display());
            std::process::exit(EXIT_ERROR);
        }
        let canonical = path.canonicalize().unwrap_or(path);
        let canonical_str = canonical.to_string_lossy().to_string();
        Store::update(|store| {
            store.pins.insert(name.clone(), canonical_str.clone());
        });
        eprintln!("✓ pinned @{} → {}", name, canonical.display());
        return;
    }

    // --unpin
    if let Some(ref name) = cli.unpin {
        if let Err(e) = validate_pin_name(name) {
            eprintln!("error: {}", e);
            std::process::exit(EXIT_ERROR);
        }
        let mut removed = false;
        Store::update(|store| {
            removed = store.pins.remove(name).is_some();
        });
        if removed {
            eprintln!("✓ unpinned @{}", name);
        } else {
            eprintln!("error: no pin named @{}", name);
            std::process::exit(EXIT_ERROR);
        }
        return;
    }

    // --rename-pin
    if let Some(args) = cli.rename_pin {
        let old = &args[0];
        let new = &args[1];
        if let Err(e) = validate_pin_name(old).and_then(|_| validate_pin_name(new)) {
            eprintln!("error: {}", e);
            std::process::exit(EXIT_ERROR);
        }
        if old == new {
            eprintln!("error: old and new pin names are the same");
            std::process::exit(EXIT_ERROR);
        }
        let mut outcome = 0u8; // 0 = not found, 1 = renamed, 2 = target exists
        Store::update(|store| {
            if let Some(path) = store.pins.remove(old.as_str()) {
                if store.pins.contains_key(new.as_str()) {
                    store.pins.insert(old.clone(), path);
                    outcome = 2;
                } else {
                    store.pins.insert(new.clone(), path);
                    outcome = 1;
                }
            }
        });
        match outcome {
            1 => {
                eprintln!("✓ renamed @{} → @{}", old, new);
                return;
            }
            2 => {
                eprintln!("error: pin @{} already exists", new);
                std::process::exit(EXIT_ERROR);
            }
            _ => {
                eprintln!("error: no pin named @{}", old);
                std::process::exit(EXIT_ERROR);
            }
        }
    }

    // jump -
    if cli.query.as_deref() == Some("-") {
        match &store.prev {
            None => {
                eprintln!("error: no previous directory");
                std::process::exit(EXIT_ERROR);
            }
            Some(prev) => {
                let target = PathBuf::from(prev);
                if !target.exists() {
                    eprintln!("error: previous directory no longer exists: {}", prev);
                    std::process::exit(EXIT_ERROR);
                }
                emit_target(&target, &cli.output);
                return;
            }
        }
    }

    // Pin exact match — skip TUI (accepts both `@name` and bare `name`)
    if let Some(ref q) = cli.query {
        let pin_name = q.strip_prefix('@').unwrap_or(q.as_str());
        if let Some(pinned_path) = store.pins.get(pin_name) {
            let target = PathBuf::from(pinned_path);
            if target.exists() {
                emit_target(&target, &cli.output);
                return;
            }
        }
    }

    // --clean
    if cli.clean {
        let mut removed_history = 0usize;
        let mut removed_pins = 0usize;
        Store::update(|s| {
            let (h, p) = s.prune();
            removed_history = h;
            removed_pins = p;
        });
        eprintln!(
            "✓ pruned {} stale history entr{} and {} stale pin{}",
            removed_history,
            if removed_history == 1 { "y" } else { "ies" },
            removed_pins,
            if removed_pins == 1 { "" } else { "s" }
        );
        return;
    }

    // Direct path support: `jump ./foo`, `jump ../bar`, `jump ~/code`, `jump src`
    if let Some(ref q) = cli.query {
        if let Some(target) = crate::utils::resolve_path_query(q) {
            if target.is_dir() {
                emit_target(&target, &cli.output);
            } else {
                eprintln!("error: not a directory: {}", target.display());
                std::process::exit(EXIT_ERROR);
            }
            return;
        }
    }

    // Open TUI
    let file_cfg = crate::config::load_file_config();
    let roots: Vec<PathBuf> = if let Some(ref r) = cli.root {
        if !r.exists() {
            eprintln!("error: root does not exist: {}", r.display());
            std::process::exit(EXIT_ERROR);
        }
        vec![r.clone()]
    } else if !file_cfg.roots.is_empty() {
        let mut valid = Vec::new();
        for r in &file_cfg.roots {
            if r.exists() {
                if !valid.contains(r) {
                    valid.push(r.clone());
                }
            } else {
                eprintln!("warning: skipping missing search root: {}", r.display());
            }
        }
        if valid.is_empty() {
            eprintln!("error: no valid search roots configured");
            std::process::exit(EXIT_ERROR);
        }
        valid
    } else {
        vec![dirs::home_dir().expect("No home directory")]
    };

    let local_depth = cli.local_depth.or(file_cfg.local_depth).unwrap_or(4);
    let depth = cli.depth.or(file_cfg.depth).unwrap_or(6);
    let respect_gitignore = cli.respect_gitignore || file_cfg.respect_gitignore.unwrap_or(false);
    let hidden = cli.hidden || file_cfg.hidden.unwrap_or(false);
    let skip_dirs = crate::config::effective_skip_dirs(&file_cfg);
    let local_opts = SearchOptions {
        max_depth: local_depth,
        respect_gitignore,
        hidden,
        skip_dirs: skip_dirs.clone(),
    };
    let global_opts = SearchOptions {
        max_depth: depth,
        respect_gitignore,
        hidden,
        skip_dirs,
    };

    let target = match run_tui(
        cli.query,
        roots,
        local_opts,
        global_opts,
        !cli.all,
        &store,
    ) {
        Ok(Some(p)) => p,
        Ok(None) => {
            eprintln!("cancelled.");
            std::process::exit(EXIT_CANCELLED);
        }
        Err(e) => {
            eprintln!("error: {}", e);
            std::process::exit(EXIT_ERROR);
        }
    };

    emit_target(&target, &cli.output);
}