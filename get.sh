#!/bin/bash
# Vaanam installer for Linux x86_64 and macOS.
# Usage: curl -fsSL https://raw.githubusercontent.com/krishavh/vaanam/main/get.sh | bash
# Remove: curl -fsSL https://raw.githubusercontent.com/krishavh/vaanam/main/get.sh | bash -s -- --uninstall   (Linux)

main() {
    set -u
    local repo="krishavh/vaanam"
    local dry="${VAANAM_DRY:-0}"
    local yes="${VAANAM_YES:-0}"

    # --into WAY [FILE] comes from `vaanam --update`: deb, arch or file, the way this copy was installed.
    local into="" file=""
    case "${1:-}" in
        "") ;;
        --into)
            into="${2:-}"
            file="${3:-}"
            ;;
        --uninstall)
            linux_uninstall "$dry"
            return
            ;;
        *)
            echo "error: unknown argument: $1 (only --uninstall)" >&2
            return 2
            ;;
    esac

    local os
    os="$(uname -s)"
    local arch
    arch="$(uname -m)"

    if [ "$os" = "Darwin" ]; then
        mac_install "$dry" "$yes"
        return
    fi

    if [ "$os" != "Linux" ]; then
        echo "unsupported system: $os" >&2
        echo "build from source: https://github.com/$repo" >&2
        return 1
    fi

    if [ "$arch" != "x86_64" ]; then
        echo "unsupported CPU: $arch" >&2
        echo "build from source: https://github.com/$repo" >&2
        return 1
    fi

    linux_install "$repo" "$dry" "$into" "$file"
}

# What the installer of the tarball put into ~/.local. Your settings and history of Vaanam stay.
linux_uninstall() {
    local bin="$HOME/.local/bin/vaanam"
    local share="$HOME/.local/share"
    local f
    if [ "$1" = "1" ]; then
        echo "would: vaanam --omarchy off (on Omarchy), then remove $bin, the icon and the desktop entry"
        return 0
    fi
    # On Omarchy: gives Super+Return back to the terminal from before. (Before 0.9.0 the option did not exist.)
    if [ -x "$bin" ] && grep -qa "vaanam --omarchy" "$bin"; then
        "$bin" --omarchy off >/dev/null 2>&1
    fi
    local removed=0
    for f in "$bin" "$share/icons/hicolor/scalable/apps/vaanam.svg" "$share/applications/net.hd.Vaanam.desktop"; do
        if [ -e "$f" ] || [ -L "$f" ]; then
            rm -f -- "$f" && echo "removed: $f"
            removed=1
        fi
    done
    [ "$removed" = 1 ] || echo "nothing to remove in ~/.local (a package? then: sudo pacman -R vaanam, or apt remove vaanam)"
    for f in "${XDG_CONFIG_HOME:-$HOME/.config}/vaanam" "$share/vaanam"; do
        if [ -d "$f" ]; then
            echo "kept: $f"
        fi
    done
    return 0
}

# fetch NAME BASE: a file of the release into $tmp, checked with SHA256SUMS.
fetch() {
    local name="$1"
    local base="$2"
    echo "downloading $name"
    if ! curl -fsSL -o "$tmp/$name" "$base/$name"; then
        echo "error: download failed" >&2
        return 1
    fi
    if ! curl -fsSL -o "$tmp/SHA256SUMS" "$base/SHA256SUMS"; then
        echo "error: could not download SHA256SUMS" >&2
        return 1
    fi

    local want
    want="$(grep " $name\$" "$tmp/SHA256SUMS" | awk '{print $1}' | head -n 1)"
    if [ -z "$want" ]; then
        echo "error: no checksum for $name" >&2
        return 1
    fi
    local got
    got="$(sha256sum "$tmp/$name" | awk '{print $1}')"
    if [ "$want" != "$got" ]; then
        echo "error: checksum mismatch" >&2
        echo "  want: $want" >&2
        echo "  got:  $got" >&2
        return 1
    fi
}

# A copy that came as a .deb: apt puts the new package over it.
deb_update() {
    local name="vaanam_$1_amd64.deb"
    fetch "$name" "$2" || return 1
    # apt reads the file as a user of its own.
    chmod 755 "$tmp"
    chmod 644 "$tmp/$name"
    echo "apt installs the package. sudo asks for your password."
    sudo apt-get install "$tmp/$name"
}

# A copy that came from one of the two PKGBUILDs: makepkg builds the same one again, pacman installs it.
arch_update() {
    local version="$1"
    local repo="$2"
    local pkg
    pkg="$(pacman -Qqo /usr/bin/vaanam 2>/dev/null)"
    case "$pkg" in
        vaanam|vaanam-bin) ;;
        *)
            echo "error: /usr/bin/vaanam is not of the package vaanam or vaanam-bin" >&2
            return 1
            ;;
    esac
    if ! curl -fsSL -o "$tmp/PKGBUILD" "https://raw.githubusercontent.com/$repo/main/packaging/arch/$pkg/PKGBUILD"; then
        echo "error: download failed" >&2
        return 1
    fi
    if ! grep -qx "pkgver=$version" "$tmp/PKGBUILD"; then
        echo "error: the Arch package of $version is not ready yet. Try again in an hour." >&2
        return 1
    fi
    echo "makepkg makes the package $pkg. sudo asks for your password."
    (cd "$tmp" && makepkg -si)
}

# A copy that was built here: the program of the release takes its place, in the same folder.
file_update() {
    local new="$1"
    local file="$2"
    if [ ! -f "$file" ]; then
        echo "error: no program at $file" >&2
        return 1
    fi
    if ! "$new" --version >/dev/null 2>&1; then
        echo "error: the program of the release does not start on this system" >&2
        return 1
    fi
    install -m 755 "$new" "$file.new" && mv -f -- "$file.new" "$file" && echo "installed: $file"
}

linux_install() {
    local repo="$1"
    local dry="$2"
    local into="$3"
    local file="$4"

    if [ "$dry" = "1" ]; then
        echo "would: ask GitHub for the newest release of $repo"
        echo "would: download vaanam-<version>-linux-x86_64.tar.gz and SHA256SUMS"
        echo "would: check the sha256 sum"
        echo "would: unpack and run install.sh"
        return 0
    fi

    # Not local: the clean-up runs after this function has ended.
    tmp="$(mktemp -d "${TMPDIR:-/tmp}/vaanam-get.XXXXXX")" || {
        echo "error: mktemp failed" >&2
        return 1
    }
    trap 'rm -rf -- "${tmp:?}"' EXIT

    local api="https://api.github.com/repos/$repo/releases/latest"
    local json
    if ! json="$(curl -fsSL "$api" 2>/dev/null)"; then
        echo "error: could not reach GitHub" >&2
        return 1
    fi

    local tag
    tag="$(printf '%s' "$json" | grep -o '"tag_name"[[:space:]]*:[[:space:]]*"[^"]*"' | head -n 1 | sed 's/.*"\([^"]*\)"$/\1/')"
    if [ -z "$tag" ]; then
        echo "error: no release found" >&2
        return 1
    fi
    local version="${tag#v}"

    local tarball="vaanam-${version}-linux-x86_64.tar.gz"
    local base="https://github.com/$repo/releases/download/$tag"

    case "$into" in
        deb)
            deb_update "$version" "$base"
            return
            ;;
        arch)
            arch_update "$version" "$repo"
            return
            ;;
    esac

    fetch "$tarball" "$base" || return 1
    tar -C "$tmp" -xzf "$tmp/$tarball"
    local dir="$tmp/vaanam-${version}-linux-x86_64"
    if [ ! -f "$dir/install.sh" ]; then
        echo "error: install.sh not found in archive" >&2
        return 1
    fi
    if [ "$into" = file ]; then
        file_update "$dir/vaanam" "$file"
        return
    fi
    bash "$dir/install.sh"
}

mac_install() {
    local dry="$1"
    local yes="$2"

    if ! command -v brew >/dev/null 2>&1; then
        echo "Homebrew is needed. Install it from https://brew.sh" >&2
        return 1
    fi

    if [ "$dry" = "1" ]; then
        echo "would: brew install gtk4 vte3 rust"
        echo "would: git clone --depth 1 https://github.com/krishavh/vaanam"
        echo "would: ./install-mac.sh"
        return 0
    fi

    if [ "$yes" != "1" ]; then
        local ans=""
        if [ -r /dev/tty ]; then
            printf 'Install Vaanam on macOS? [y/N] ' > /dev/tty
            read -r ans < /dev/tty || ans=""
        fi
        case "$ans" in
            y|Y|yes|YES) ;;
            *)
                echo "cancelled"
                return 0
                ;;
        esac
    fi

    echo "installing gtk4, vte3, rust with Homebrew"
    brew install gtk4 vte3 rust || {
        echo "error: brew install failed" >&2
        return 1
    }

    tmp="$(mktemp -d "${TMPDIR:-/tmp}/vaanam-src.XXXXXX")" || {
        echo "error: mktemp failed" >&2
        return 1
    }
    trap 'rm -rf -- "${tmp:?}"' EXIT
    local dir="$tmp/vaanam"
    # The newest release, the same as on Linux. Without an answer: the main branch.
    local tag
    tag="$(curl -fsSL https://api.github.com/repos/krishavh/vaanam/releases/latest 2>/dev/null | grep -o '"tag_name"[[:space:]]*:[[:space:]]*"[^"]*"' | head -n 1 | sed 's/.*"\([^"]*\)"$/\1/')"
    echo "cloning source ${tag}"
    git clone --depth 1 ${tag:+--branch "$tag"} https://github.com/krishavh/vaanam "$dir" || {
        echo "error: git clone failed" >&2
        return 1
    }
    echo "building and installing"
    (cd "$dir" && ./install-mac.sh) || {
        echo "error: install-mac.sh failed" >&2
        return 1
    }
}

main "$@"
