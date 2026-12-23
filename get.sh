#!/bin/bash
# Vaanam installer for Linux x86_64 and macOS.
# Usage: curl -fsSL https://raw.githubusercontent.com/krishavh/vaanam/main/get.sh | bash

main() {
    set -u
    local repo="krishavh/vaanam"
    local dry="${VAANAM_DRY:-0}"
    local yes="${VAANAM_YES:-0}"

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

    linux_install "$repo" "$dry"
}

linux_install() {
    local repo="$1"
    local dry="$2"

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

    echo "downloading $tarball"
    if ! curl -fsSL -o "$tmp/$tarball" "$base/$tarball"; then
        echo "error: download failed" >&2
        return 1
    fi
    if ! curl -fsSL -o "$tmp/SHA256SUMS" "$base/SHA256SUMS"; then
        echo "error: could not download SHA256SUMS" >&2
        return 1
    fi

    local want
    want="$(grep " $tarball\$" "$tmp/SHA256SUMS" | awk '{print $1}' | head -n 1)"
    if [ -z "$want" ]; then
        echo "error: no checksum for $tarball" >&2
        return 1
    fi
    local got
    got="$(sha256sum "$tmp/$tarball" | awk '{print $1}')"
    if [ "$want" != "$got" ]; then
        echo "error: checksum mismatch" >&2
        echo "  want: $want" >&2
        echo "  got:  $got" >&2
        return 1
    fi

    tar -C "$tmp" -xzf "$tmp/$tarball"
    local dir="$tmp/vaanam-${version}-linux-x86_64"
    if [ ! -f "$dir/install.sh" ]; then
        echo "error: install.sh not found in archive" >&2
        return 1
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
    echo "cloning source"
    git clone --depth 1 https://github.com/krishavh/vaanam "$dir" || {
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
