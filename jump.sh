# jump shell wrapper — v0.5.0
# Directory jumper
# Installed into ~/.bashrc or ~/.zshrc by install.sh

JUMP_BIN="${JUMP_BIN:-$HOME/.local/bin/jump-bin}"

_jump_cd() {
    local tmp
    tmp=$(mktemp)
    "$JUMP_BIN" "$@" --output "$tmp"
    local exit_code=$?
    if [ $exit_code -ne 0 ]; then
        rm -f "$tmp"
        return $exit_code
    fi
    if [ -s "$tmp" ]; then
        local target=""
        IFS= read -r -d '' target < "$tmp"
        rm -f "$tmp"
        [ -n "$target" ] || return 1
        cd -- "$target" || return 1
    else
        rm -f "$tmp"
    fi
}

function jump() {
    if [ "${1:-}" = "-" ]; then
        _jump_cd -
        return $?
    fi
    _jump_cd "$@"
}

# end jump shell wrapper