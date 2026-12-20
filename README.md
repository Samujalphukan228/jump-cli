# jump-cli

**cd at the speed of thought. browse files without leaving the terminal.**

[![version](https://img.shields.io/badge/version-0.4.0-lightgrey?style=flat-square)](https://github.com/Samujalphukan228/jump-cli/releases)
[![license](https://img.shields.io/badge/license-MIT-lightgrey?style=flat-square)](LICENSE)

**`jump`** — fuzzy directory search with a live TUI

```bash
curl -sSf https://raw.githubusercontent.com/Samujalphukan228/jump-cli/master/install.sh | sh
source ~/.bashrc   # or ~/.zshrc
```

---

## Install

**One-liner** (downloads a pre-built binary when available; otherwise compiles from source):

```bash
curl -sSf https://raw.githubusercontent.com/Samujalphukan228/jump-cli/master/install.sh | sh
source ~/.bashrc   # or ~/.zshrc
```

Pre-built binaries are published on [GitHub Releases](https://github.com/Samujalphukan228/jump-cli/releases) for Linux (x86_64, aarch64) and macOS (x86_64, Apple Silicon). Install takes seconds when a release exists for your platform.

Force a source build (slower, needs Rust):

```bash
curl -sSf https://raw.githubusercontent.com/Samujalphukan228/jump-cli/master/install.sh | sh -s -- --build
```

**Manual:**

```bash
git clone https://github.com/Samujalphukan228/jump-cli
cd jump-cli
cargo build --release
mkdir -p ~/.local/bin
cp target/release/jump ~/.local/bin/jump-bin
cat jump.sh >> ~/.bashrc
source ~/.bashrc
```

**Uninstall:**

```bash
curl -sSf https://raw.githubusercontent.com/Samujalphukan228/jump-cli/master/install.sh | sh -s -- --uninstall
source ~/.bashrc
```

---

## jump — directory search

```bash
jump              # open search TUI
jump src          # search for "src"
jump api          # substring match
jump nxb          # initialism — matches nexxupp-backend
jump -            # go back to previous directory
jump "nexx src"   # multi-segment — src inside nexx paths
```

**Pins:**

```bash
jump --pin work              # pin cwd as @work
jump --pin api ~/projects/api
jump work                    # instant jump to pin
jump --unpin work
jump --list                  # history + pins dashboard
```

**Flags:**

| Flag | Default | Description |
|------|---------|-------------|
| `--local-depth` | `4` | Search depth from current directory |
| `--depth` | `6` | Search depth from home/root |
| `--root` | `$HOME` | Override search root |
| `--all` | off | Skip local-first search |
| `--respect-gitignore` | off | Skip gitignored directories |
| `--list` | — | Open history and pins dashboard |
| `--pin <name> [path]` | — | Pin a directory |
| `--unpin <name>` | — | Remove a pin |

### Jump TUI keys

| Key | Action |
|-----|--------|
| Type | Live search |
| `↑` `↓` / `Ctrl+p` `Ctrl+n` | Move selection |
| `Enter` | Jump to directory |
| `Esc` / `Ctrl+c` | Cancel |
| `Ctrl+u` | Clear input |
| `Ctrl+w` | Delete word |
| `Home` / `Ctrl+a` | Start of input |
| `End` / `Ctrl+e` | End of input |

### Jump mouse

| Action | Result |
|--------|--------|
| Scroll | Move selection |
| Click row | Select |
| Double-click row | Jump |
| Click search bar | Place cursor |

Results are ranked: exact → prefix → contains → fuzzy. Frecency breaks ties within the same rank.

---

## How search works

1. **Local first** — searches near your cwd, then home (unless `--all`)
2. **Background** — TUI opens immediately; results stream in
3. **Fuzzy** — initialisms (`nxb` → `nexxupp-backend`) and subsequence matching
4. **Skipped by default** — hidden dirs, `node_modules`, `target/`, build caches, IDE folders

Data is stored in `~/.local/share/jump/data.json`.

---

## Exit status

`jump` and its shell wrappers use consistent exit codes:

| Code | Meaning |
|------|---------|
| `0` | Success (a directory was selected, or a command such as `--pin`, `--unpin`, `--rename-pin`, `--clean`, or `--completions` succeeded) |
| `1` | Error (invalid arguments, missing path, missing pin, I/O failure) |
| `130` | Cancelled by the user (Esc / Ctrl+C in the TUI or dashboard, or closing the dashboard without choosing a directory) |

The shell wrapper propagates the binary's exit status, so `jump || ...` behaves
as expected. Error messages go to stderr and follow an `error:` prefix; success
confirmations use `✓`.

---

## Project layout

```
jump-cli/
├── install.sh      # installer + uninstaller
├── jump.sh         # shell wrapper (jump function)
├── src/
│   ├── main.rs     # CLI entry
│   ├── search.rs   # directory search
│   └── ui/         # jump TUI + shared chrome
└── LICENSE
```

---

## Requirements

- Linux or macOS
- `git`
- Rust (installed automatically by `install.sh` if missing)
- bash or zsh for shell integration

---

MIT © [Samujalphukan228](https://github.com/Samujalphukan228)