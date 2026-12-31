#!/bin/bash
# Vaanam portable installer: copies the binary, icon and desktop entry into ~/.local.
# No sudo, no download.
set -u

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)"

BIN_DIR="$HOME/.local/bin"
LAUNCHER="$BIN_DIR/vaanam"
ICON_DIR="$HOME/.local/share/icons/hicolor/scalable/apps"
ICON_DST="$ICON_DIR/vaanam.svg"
APPS_DIR="$HOME/.local/share/applications"
DESKTOP="$APPS_DIR/net.hd.Vaanam.desktop"
COMP_DIR="$HOME/.local/share/bash-completion/completions"
ZSH_DIR="$HOME/.local/share/zsh/site-functions"
FISH_DIR="$HOME/.local/share/fish/vendor_completions.d"
MAN_DIR="$HOME/.local/share/man/man1"

usage() {
    cat <<EOF
Usage: $0 [--uninstall]

  (no arguments)   install Vaanam into ~/.local
  --uninstall      remove the installed files
EOF
}

check_libs() {
    local bin="$1"
    if ! command -v ldd >/dev/null 2>&1; then
        return 0
    fi
    local lost
    lost="$(ldd "$bin" 2>/dev/null | awk '/not found/ {print $1}' | sort -u | tr '\n' ' ')"
    if [ -n "$lost" ]; then
        echo "missing libraries: $lost" >&2
        echo "  Debian/Ubuntu: sudo apt install libgtk-4-1 libvte-2.91-gtk4-0 libgl1" >&2
        echo "  Fedora:        sudo dnf install gtk4 vte291-gtk4 mesa-libGL" >&2
        echo "  Arch, Omarchy: sudo pacman -S --needed gtk4 vte4 mesa" >&2
        echo "  openSUSE:      sudo zypper install gtk4 vte4-gtk4 Mesa-libGL1" >&2
        return 1
    fi
    return 0
}

do_install() {
    if [ -z "${HOME:-}" ]; then
        echo "error: HOME is not set" >&2
        exit 1
    fi
    local src_bin="$SCRIPT_DIR/vaanam"
    if [ ! -x "$src_bin" ]; then
        echo "error: $src_bin not found" >&2
        exit 1
    fi
    check_libs "$src_bin" || exit 1

    mkdir -p "$BIN_DIR"
    if [ -e "$LAUNCHER" ] || [ -L "$LAUNCHER" ]; then
        if [ -f "$LAUNCHER" ] && grep -qa "vaanam" "$LAUNCHER" 2>/dev/null; then
            :
        else
            mv -f -- "$LAUNCHER" "$LAUNCHER.old"
            echo "saved existing $LAUNCHER as $LAUNCHER.old"
        fi
    fi
    # A full disk must not leave half a program: write beside it, then rename.
    if ! { install -m 755 "$src_bin" "$LAUNCHER.new" && mv -f -- "$LAUNCHER.new" "$LAUNCHER"; }; then
        rm -f -- "$LAUNCHER.new"
        echo "error: could not write $LAUNCHER, the old version is unchanged" >&2
        exit 1
    fi

    mkdir -p "$ICON_DIR"
    # `vaanam --omarchy on` has the icon in the colours of the theme: an update leaves it.
    if [ -f "$SCRIPT_DIR/vaanam.svg" ] && [ ! -f "$HOME/.config/omarchy/icons/papercraft/vaanam.svg.tpl" ]; then
        install -m 644 "$SCRIPT_DIR/vaanam.svg" "$ICON_DST"
    fi

    mkdir -p "$APPS_DIR"
    cat > "$DESKTOP" <<EOF
[Desktop Entry]
Type=Application
Name=Vaanam
GenericName=Terminal
Comment=A terminal under a living sky
Exec=$LAUNCHER
Icon=vaanam
Terminal=false
Categories=System;TerminalEmulator;GTK;
Keywords=terminal;shell;console;command;prompt;
StartupWMClass=net.hd.Vaanam
StartupNotify=true
X-TerminalArgExec=-e
X-TerminalArgAppId=--app-id=
X-TerminalArgTitle=--title=
X-TerminalArgDir=--working-directory=
EOF
    chmod 644 "$DESKTOP"

    if [ -f "$SCRIPT_DIR/completions/vaanam.bash" ]; then
        mkdir -p "$COMP_DIR" "$ZSH_DIR" "$FISH_DIR" "$MAN_DIR"
        install -m 644 "$SCRIPT_DIR/completions/vaanam.bash" "$COMP_DIR/vaanam"
        install -m 644 "$SCRIPT_DIR/completions/_vaanam" "$ZSH_DIR/_vaanam"
        install -m 644 "$SCRIPT_DIR/completions/vaanam.fish" "$FISH_DIR/vaanam.fish"
        install -m 644 "$SCRIPT_DIR/vaanam.1" "$MAN_DIR/vaanam.1"
    fi

    echo "installed: $LAUNCHER"
    echo "start it with: vaanam"
    if [ -d "$HOME/.local/state/omarchy/current/theme" ] || [ -d "$HOME/.config/omarchy/current/theme" ]; then
        echo "Omarchy: it follows your theme. To open it with Super+Return: vaanam --omarchy on"
        case ":$PATH:" in
            *":$BIN_DIR:"*) ;;
            *) echo "(~/.local/bin is not in your PATH yet: $LAUNCHER --omarchy on)" ;;
        esac
    fi
}

do_uninstall() {
    local removed=0
    local f
    # On Omarchy: gives Super+Return back to the terminal from before.
    if [ -x "$LAUNCHER" ] && grep -qa "vaanam --omarchy" "$LAUNCHER"; then
        "$LAUNCHER" --omarchy off >/dev/null 2>&1 || true
    fi
    for f in "$LAUNCHER" "$ICON_DST" "$DESKTOP" "$COMP_DIR/vaanam" "$ZSH_DIR/_vaanam" "$FISH_DIR/vaanam.fish" "$MAN_DIR/vaanam.1"; do
        if [ -e "$f" ] || [ -L "$f" ]; then
            rm -f -- "$f"
            echo "removed: $f"
            removed=1
        fi
    done
    if [ "$removed" -eq 0 ]; then
        echo "nothing to remove"
    fi
    echo "Vaanam uninstalled."
}

MODE="install"
for arg in "$@"; do
    case "$arg" in
        --uninstall)
            MODE="uninstall"
            ;;
        -h|--help)
            usage
            exit 0
            ;;
        *)
            echo "error: unknown argument: $arg" >&2
            usage >&2
            exit 2
            ;;
    esac
done

case "$MODE" in
    install) do_install ;;
    uninstall) do_uninstall ;;
esac
