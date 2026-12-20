# Changelog

All notable changes to `jump-cli` are documented here.

## [0.6.1] - 2026-12-20

### Changed

- Switched the TUI palette to **Midnight Black**: a true-black background with neutral dark surfaces while keeping the azure accent and amber pins.
- Removed the centered 104-column cap and side gutters so the jump TUI and `--list` dashboard stretch across the full terminal width.
- Version bumped to `0.6.1`.

## [0.6.0] - 2026-12-20

### Changed

- Complete TUI remodel with the **Midnight** design system: deep-ink palette, azure accent, and amber pins.
- Centered fixed-width (104-column) layout with a brand pill top bar, rounded search field with a live scope/pin/search status chip, open results canvas with highlighted matched characters, sidebar pins/recent panes, and keycap footer hints.
- Redesigned `--list` dashboard with two-line history/pin rows, responsive split panes, focused-pane styling, and clearer status footer.
- Redesigned jump flash card and centered empty/searching placeholders; tiny terminals fall back to a compact single-column layout.
- Version bumped to `0.6.0`.

### Fixed

- Pin lists now respond to arrow/PageUp/PageDown navigation and mouse row selection by deriving the visible count from the active pins view.

## [0.5.0] - 2026-12-20

### Added

- Direct filesystem path support for queries such as `./foo`, `../bar`, `~/code`, and existing relative paths.
- Arbitrary multi-segment queries (`"nexx src api"`) where earlier segments filter parent paths and the last segment matches the directory name.
- Streaming partial global search results in the TUI while traversal is in progress.
- `--clean` to prune history entries, pins, and `prev` whose directories no longer exist.
- `--hidden` flag to include hidden directories while still skipping known metadata folders.
- Optional TOML configuration at `~/.config/jump/config.toml` (`roots`, `skip_dirs`, `no_default_skips`, `local_depth`, `depth`, `respect_gitignore`, `hidden`).
- Multiple search roots with result deduplication and missing-root warnings.
- Interactive `--list` dashboard: selection, jump, delete/unpin, scrolling, visit counts, last-visit age, stale markers, previous-directory footer.
- `@name` pin query syntax, pin matching in the TUI, Tab completion for pins, and exact `@name`/bare-name jumps.
- Pin toggling from the jump TUI with `Ctrl+T`.
- Scope display and `Ctrl+G` toggle between local+global and global-only search.
- Word-wise editing keys (`Ctrl+Left/Right`, `Ctrl+Delete`/`Alt+D`) and Tab completion of selected results in the TUI.
- `--rename-pin <OLD> <NEW>` and dashboard unpin.
- Fish shell support (`jump.fish`) alongside bash and zsh.
- Shell completion generation via `clap_complete` (`--completions bash|zsh|fish`) and `jump.1` man page installation.
- Unit tests for search, filters, app/editing, store persistence/migrations, CLI parsing, config, and utilities.
- `CHANGELOG.md`.

### Changed

- Search traversal uses the `ignore` crate for nested `.gitignore`, `.ignore`, global exclusions, and glob-aware skip rules.
- Explicit local-first ranking invariant when merging local and global results.
- Background directory searches are cancellable on every keystroke.
- Fuzzy scoring rewards consecutive hits, word boundaries, and early matches.
- Store writes are atomic (temp file + fsync + rename) and serialized with a lock file; mutations use reload-modify-save.
- Store schema is versioned (`schema_version = 1`) with forward migration on load.
- Centralized frecency scoring in `VisitStats` and `frecency_score_for`.
- `--pin` validates pin names and rejects missing/non-directory paths; `--unpin` exits 1 when the pin does not exist.
- Exit codes standardized: `0` success, `1` error, `130` cancelled; wrappers propagate them.
- Internal `--output` flag hidden from help and documented as a NUL-terminated output record for newline-safe paths.
- CI now runs `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, and `cargo test --all --locked` without masking failures.
- Version bumped to `0.5.0`.

### Fixed

- Corrupt or unreadable store files are backed up as `data.json.corrupt.<timestamp>` instead of being silently discarded.
- Previous-directory and stale-entry error handling produces consistent `error:` messages.

## [0.4.0]

- Initial public baseline: fuzzy directory jumper with TUI, pins, frecency store, bash/zsh wrapper, and installer.
