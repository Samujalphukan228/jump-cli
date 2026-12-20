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
#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn clap_definition_is_consistent() {
        Cli::command().debug_assert();
    }

    #[test]
    fn defaults_parse_cleanly() {
        let cli = Cli::try_parse_from(["jump"]).unwrap();
        assert!(cli.query.is_none());
        assert_eq!(cli.local_depth, None);
        assert_eq!(cli.depth, None);
        assert!(!cli.all);
        assert!(!cli.hidden);
        assert!(!cli.clean);
        assert!(!cli.list);
        assert!(cli.pin.is_none());
        assert!(cli.unpin.is_none());
        assert!(cli.rename_pin.is_none());
    }

    #[test]
    fn parses_search_flags_and_query() {
        let cli = Cli::try_parse_from([
            "jump",
            "--root",
            "/tmp",
            "--local-depth",
            "3",
            "--depth",
            "5",
            "--all",
            "--respect-gitignore",
            "--hidden",
            "api",
        ])
        .unwrap();
        assert_eq!(cli.root, Some(PathBuf::from("/tmp")));
        assert_eq!(cli.local_depth, Some(3));
        assert_eq!(cli.depth, Some(5));
        assert!(cli.all);
        assert!(cli.respect_gitignore);
        assert!(cli.hidden);
        assert_eq!(cli.query.as_deref(), Some("api"));
    }

    #[test]
    fn parses_pin_management_arguments() {
        let one = Cli::try_parse_from(["jump", "--pin", "work"]).unwrap();
        assert_eq!(one.pin, Some(vec!["work".to_string()]));
        let two = Cli::try_parse_from(["jump", "--pin", "work", "/tmp"]).unwrap();
        assert_eq!(
            two.pin,
            Some(vec!["work".to_string(), "/tmp".to_string()])
        );
        let unpin = Cli::try_parse_from(["jump", "--unpin", "work"]).unwrap();
        assert_eq!(unpin.unpin.as_deref(), Some("work"));
        let rename = Cli::try_parse_from(["jump", "--rename-pin", "old", "new"]).unwrap();
        assert_eq!(
            rename.rename_pin,
            Some(vec!["old".to_string(), "new".to_string()])
        );
        assert!(Cli::try_parse_from(["jump", "--rename-pin", "only-one"]).is_err());
        assert!(Cli::try_parse_from(["jump", "--pin"]).is_err());
    }

    #[test]
    fn parses_completions_and_hides_output_flag() {
        let cli = Cli::try_parse_from(["jump", "--completions", "bash"]).unwrap();
        assert!(matches!(cli.completions, Some(CompletionShell::Bash)));
        let help = Cli::command().render_help().to_string();
        assert!(!help.contains("--output"));
        assert!(help.contains("--hidden"));
        assert!(help.contains("--rename-pin"));
    }
}
