#!/bin/sh
# jump-cli installer — downloads pre-built binary or builds from source
set -e

REPO="https://github.com/Samujalphukan228/jump-cli"
BIN_NAME="jump-bin"
BIN_DIR="$HOME/.local/bin"
VERSION="0.4.0"
FORCE_BUILD=0

info()    { printf '  > %s\n' "$1"; }
success() { printf '  ok %s\n' "$1"; }
warn()    { printf '  ! %s\n' "$1"; }
die()     { printf '  error: %s\n' "$1" >&2; exit 1; }

for arg in "$@"; do
    case "$arg" in
        --build) FORCE_BUILD=1 ;;
    esac
done

detect_shell_rc() {
    case "$SHELL" in
        */zsh)  printf '%s\n' "$HOME/.zshrc" ;;
        */bash) printf '%s\n' "$HOME/.bashrc" ;;
        */fish) die "fish is not supported yet — use bash or zsh, or load jump.sh manually" ;;
        *)      printf '%s\n' "$HOME/.bashrc" ;;
    esac
}

detect_target() {
    _os=$(uname -s)
    _arch=$(uname -m)
    case "$_os" in
        Linux)
            case "$_arch" in
                x86_64|amd64)  printf '%s\n' "x86_64-unknown-linux-gnu" ;;
                aarch64|arm64) printf '%s\n' "aarch64-unknown-linux-gnu" ;;
                *) return 1 ;;
            esac
            ;;
        Darwin)
            case "$_arch" in
                x86_64)        printf '%s\n' "x86_64-apple-darwin" ;;
                arm64|aarch64) printf '%s\n' "aarch64-apple-darwin" ;;
                *) return 1 ;;
            esac
            ;;
        *) return 1 ;;
    esac
}

remove_wrapper() {
    RC=$1
    [ -f "$RC" ] || return 0
    grep -q "jump shell wrapper" "$RC" 2>/dev/null || return 0

    cp "$RC" "${RC}.bak"
    awk '
        /^# jump shell wrapper/ { skip=1; next }
        /^# end jump shell wrapper/ { skip=0; next }
        skip { next }
        { print }
    ' "${RC}.bak" > "$RC"
    success "removed old wrapper from $RC (backup: ${RC}.bak)"
}

uninstall() {
    info "uninstalling jump-cli"
    pkill -f "$BIN_NAME" 2>/dev/null || true

    if [ -f "$BIN_DIR/$BIN_NAME" ]; then
        rm -f "$BIN_DIR/$BIN_NAME"
        success "removed $BIN_DIR/$BIN_NAME"
    fi

    RC=$(detect_shell_rc)
    remove_wrapper "$RC"

    if [ -d "$HOME/.local/share/jump" ]; then
        rm -rf "$HOME/.local/share/jump"
        success "removed ~/.local/share/jump"
    fi

    printf '\n  done. run: source %s\n\n' "$RC"
    exit 0
}

fetch_jump_sh() {
    TMP_SH=$(mktemp)
    for ref in "v$VERSION" "master"; do
        if curl -fsSL "$REPO/raw/$ref/jump.sh" -o "$TMP_SH" 2>/dev/null; then
            JUMP_SH="$TMP_SH"
            return 0
        fi
    done
    return 1
}

download_binary() {
    TARGET=$(detect_target) || return 1
    URL="$REPO/releases/download/v$VERSION/jump-$TARGET"
    TMP_BIN=$(mktemp)

    info "downloading pre-built binary ($TARGET)"
    if ! curl -fsSL "$URL" -o "$TMP_BIN" 2>/dev/null; then
        rm -f "$TMP_BIN"
        return 1
    fi

    pkill -f "$BIN_NAME" 2>/dev/null || true
    sleep 0.2
    mkdir -p "$BIN_DIR"
    chmod +x "$TMP_BIN"
    mv "$TMP_BIN" "$BIN_DIR/$BIN_NAME"
    success "installed $BIN_DIR/$BIN_NAME (pre-built)"
    return 0
}

install_rust_if_needed() {
    if command -v cargo >/dev/null 2>&1; then
        success "rust: $(cargo --version)"
        return
    fi
    info "installing rust via rustup"
    curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --no-modify-path
    # shellcheck disable=SC1091
    . "$HOME/.cargo/env"
    success "rust installed"
}

build_binary() {
    command -v git >/dev/null 2>&1 || die "git is required"
    command -v cargo >/dev/null 2>&1 || . "$HOME/.cargo/env"

    TMP_DIR=$(mktemp -d)

    info "cloning $REPO"
    git clone --depth 1 "$REPO" "$TMP_DIR/jump-cli" >/dev/null 2>&1

    info "building release binary (this may take a few minutes)"
    (cd "$TMP_DIR/jump-cli" && cargo build --release)

    pkill -f "$BIN_NAME" 2>/dev/null || true
    sleep 0.2
    mkdir -p "$BIN_DIR"
    cp "$TMP_DIR/jump-cli/target/release/jump" "$BIN_DIR/$BIN_NAME"
    chmod +x "$BIN_DIR/$BIN_NAME"
    JUMP_SH="$TMP_DIR/jump-cli/jump.sh"
    [ -f "$JUMP_SH" ] || die "jump.sh missing in repository checkout"
    success "installed $BIN_DIR/$BIN_NAME (built from source)"

    # only remove TMP if jump.sh was copied from here
    _keep_sh="$JUMP_SH"
    rm -rf "$TMP_DIR"
    JUMP_SH="$_keep_sh"
    [ -f "$JUMP_SH" ] || fetch_jump_sh || die "could not fetch jump.sh"
}

check_optional_deps() {
    command -v chafa >/dev/null 2>&1 \
        && success "chafa found (better image previews)" \
        || warn "chafa not found — optional, improves image preview"
    command -v ffmpeg >/dev/null 2>&1 \
        && success "ffmpeg found (video/audio previews)" \
        || warn "ffmpeg not found — optional, enables video/audio metadata"
}

install_wrapper() {
    RC=$(detect_shell_rc)
    touch "$RC"
    remove_wrapper "$RC"

    info "installing shell functions into $RC"
    printf '\n' >> "$RC"
    cat "$JUMP_SH" >> "$RC"
    rm -f "$JUMP_SH" 2>/dev/null || true
    success "added jump and exp to $RC"
}

ensure_path() {
    RC=$(detect_shell_rc)
    case ":$PATH:" in
        *":$BIN_DIR:"*) ;;
        *)
            if ! grep -Fq "$BIN_DIR" "$RC" 2>/dev/null; then
                printf '\nexport PATH="%s:$PATH"\n' "$BIN_DIR" >> "$RC"
                success "added $BIN_DIR to PATH in $RC"
            fi
            ;;
    esac
}

print_header() {
    printf '\n'
    printf '  jump-cli v%s\n' "$VERSION"
    printf '  directory jumper + file explorer\n'
    printf '\n'
}

if [ "$1" = "--uninstall" ] || [ "$1" = "uninstall" ]; then
    uninstall
fi

print_header

JUMP_SH=""

if [ "$FORCE_BUILD" -eq 1 ]; then
    install_rust_if_needed
    build_binary
elif download_binary; then
    fetch_jump_sh || die "could not fetch jump.sh"
else
    warn "no pre-built binary for this platform — building from source"
    install_rust_if_needed
    build_binary
fi

check_optional_deps
install_wrapper
ensure_path

RC=$(detect_shell_rc)
printf '\n'
printf '  installed.\n'
printf '  reload your shell:\n'
printf '    source %s\n' "$RC"
printf '\n'
printf '  try:\n'
printf '    jump src\n'
printf '    jump\n'
printf '    exp\n'
printf '\n'
printf '  force source build: sh install.sh --build\n'
printf '  uninstall: sh install.sh --uninstall\n'
printf '\n'