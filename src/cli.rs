// src/cli.rs

use clap::{Parser, ValueEnum};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, ValueEnum)]
pub enum CompletionShell {
    Bash,
    Zsh,
    Fish,
}

#[derive(Parser)]
#[command(
    name = "jump",
    about = "Instant directory jumper",
    version = "0.4.0",
    disable_version_flag = true
)]
pub struct Cli {
    #[arg(short = 'v', long = "version", action = clap::ArgAction::Version)]
    pub _version: (),

    /// Optional initial search query
    pub query: Option<String>,

    #[arg(short, long)]
    pub root: Option<PathBuf>,

    /// Search depth from the current directory (default: 4)
    #[arg(long)]
    pub local_depth: Option<usize>,

    /// Search depth from the search root (default: 6)
    #[arg(long)]
    pub depth: Option<usize>,

    #[arg(long)]
    pub all: bool,

    #[arg(long)]
    pub respect_gitignore: bool,

    /// Include hidden directories (except known metadata folders)
    #[arg(long)]
    pub hidden: bool,

    /// Internal: write the selected path as a NUL-terminated record to FILE (used by shell wrappers)
    #[arg(short, long, hide = true, value_name = "FILE")]
    pub output: Option<PathBuf>,

    #[arg(long)]
    pub list: bool,

    /// Remove history entries and pins for directories that no longer exist
    #[arg(long)]
    pub clean: bool,

    /// Print shell completions for jump and exit
    #[arg(long, value_enum, value_name = "SHELL", hide = true)]
    pub completions: Option<CompletionShell>,

    /// Pin a directory as @NAME (PATH defaults to the current directory)
    #[arg(long, num_args = 1..=2, value_names = ["NAME", "[PATH]"])]
    pub pin: Option<Vec<String>>,

    #[arg(long, value_name = "NAME", help = "Remove pin @NAME")]
    pub unpin: Option<String>,

    /// Rename pin @OLD to @NEW
    #[arg(long, num_args = 2, value_names = ["OLD", "NEW"])]
    pub rename_pin: Option<Vec<String>>,
}