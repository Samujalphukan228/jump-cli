// src/main.rs

mod app;
mod cli;
mod config;
mod filter;
mod search;
mod store;
mod ui;
mod utils;

use crate::cli::Cli;
use crate::store::Store;
use crate::ui::dashboard::run_list_dashboard;
use crate::ui::tui::run_tui;

use clap::Parser;
use std::fs;
use std::path::PathBuf;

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
        fs::write(output_path, target.to_string_lossy().as_bytes())
            .expect("Failed to write output file");
    } else {
        println!("{}", target.display());
    }
}

fn main() {
    let cli = Cli::parse();
    let store = Store::load();

    // --list
    if cli.list {
        if let Err(e) = run_list_dashboard(&store) {
            eprintln!("TUI error: {}", e);
        }
        return;
    }

    // --pin
    if let Some(pin_args) = cli.pin {
        let name = &pin_args[0];
        let path = if pin_args.len() == 2 {
            PathBuf::from(&pin_args[1])
        } else {
            std::env::current_dir().expect("Could not get current dir")
        };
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
        let mut removed = false;
        Store::update(|store| {
            removed = store.pins.remove(name).is_some();
        });
        if removed {
            eprintln!("✓ unpinned @{}", name);
        } else {
            eprintln!("✗ no pin named @{}", name);
        }
        return;
    }

    // jump -
    if cli.query.as_deref() == Some("-") {
        match &store.prev {
            None => {
                eprintln!("✗ no previous directory");
                std::process::exit(1);
            }
            Some(prev) => {
                let target = PathBuf::from(prev);
                if !target.exists() {
                    eprintln!("✗ previous dir gone: {}", prev);
                    std::process::exit(1);
                }
                emit_target(&target, &cli.output);
                return;
            }
        }
    }

    // Pin exact match — skip TUI
    if let Some(ref q) = cli.query {
        if let Some(pinned_path) = store.pins.get(q) {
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
                eprintln!("✗ not a directory: {}", target.display());
                std::process::exit(1);
            }
            return;
        }
    }

    // Open TUI
    let root = cli
        .root
        .unwrap_or_else(|| dirs::home_dir().expect("No home directory"));

    if !root.exists() {
        eprintln!("error: root does not exist: {}", root.display());
        std::process::exit(1);
    }

    let local_depth = if cli.all { 0 } else { cli.local_depth };

    let target = match run_tui(
        cli.query,
        root,
        local_depth,
        cli.depth,
        cli.respect_gitignore,
        cli.hidden,
        &store,
    ) {
        Ok(Some(p)) => p,
        Ok(None) => {
            eprintln!("cancelled.");
            std::process::exit(0);
        }
        Err(e) => {
            eprintln!("error: {}", e);
            std::process::exit(1);
        }
    };

    emit_target(&target, &cli.output);
}