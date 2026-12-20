# jump shell wrapper — v0.5.0
# Directory jumper
# Installed into ~/.config/fish/config.fish by install.sh

if not set -q JUMP_BIN
    set -g JUMP_BIN "$HOME/.local/bin/jump-bin"
end

function __jump_cd
    set -l tmp (mktemp)
    command $JUMP_BIN $argv --output $tmp
    set -l exit_code $status
    if test $exit_code -ne 0
        rm -f $tmp
        return $exit_code
    end
    if test -s $tmp
        set -l target ""
        read -z target < $tmp
        rm -f $tmp
        if test -n "$target"
            cd -- "$target"
            or return 1
        else
            return 1
        end
    else
        rm -f $tmp
    end
end

function jump
    if test (count $argv) -gt 0 -a "$argv[1]" = "-"
        __jump_cd -
        return $status
    end
    __jump_cd $argv
end

# end jump shell wrapper
