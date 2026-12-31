#!/bin/bash
# Build Vaanam packages: .deb, .tar.gz and SHA256SUMS.
set -euo pipefail
umask 022

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)"
PROJECT_DIR="$(cd -- "$SCRIPT_DIR/.." && pwd -P)"

OUT_DIR="$PROJECT_DIR/dist"
NO_BUILD=0

usage() {
    cat <<EOF
Usage: $0 [--out DIR] [--no-build]

  --out DIR     write packages into DIR (default: dist)
  --no-build    skip cargo build --release
EOF
}

while [ $# -gt 0 ]; do
    case "$1" in
        --out)
            if [ $# -lt 2 ]; then
                echo "error: --out needs a directory" >&2
                exit 2
            fi
            OUT_DIR="$2"
            shift 2
            ;;
        --no-build)
            NO_BUILD=1
            shift
            ;;
        -h|--help)
            usage
            exit 0
            ;;
        *)
            echo "error: unknown argument: $1" >&2
            usage >&2
            exit 2
            ;;
    esac
done

need() {
    if ! command -v "$1" >/dev/null 2>&1; then
        echo "error: missing tool: $1" >&2
        exit 1
    fi
}

need dpkg-deb
need dpkg
need tar
need gzip
need sha256sum
need strip
need strings
need install
need sed
need awk
need mktemp

if [ "$NO_BUILD" -eq 0 ]; then
    need cargo
fi

VERSION="$(sed -n 's/^version[[:space:]]*=[[:space:]]*"\([^"]*\)".*/\1/p' "$PROJECT_DIR/rust/app/Cargo.toml" | head -n 1)"
if [ -z "$VERSION" ]; then
    echo "error: could not read version from rust/app/Cargo.toml" >&2
    exit 1
fi

ARCH="$(dpkg --print-architecture)"

if [ -z "${SOURCE_DATE_EPOCH:-}" ]; then
    if command -v git >/dev/null 2>&1 && git -C "$PROJECT_DIR" rev-parse --git-dir >/dev/null 2>&1; then
        SOURCE_DATE_EPOCH="$(git -C "$PROJECT_DIR" log -1 --format=%ct 2>/dev/null || true)"
    fi
fi
if [ -z "${SOURCE_DATE_EPOCH:-}" ]; then
    SOURCE_DATE_EPOCH=1766361600
fi
export SOURCE_DATE_EPOCH

if [ "$NO_BUILD" -eq 0 ]; then
    # The names of the folders on this machine do not belong in a public binary.
    (cd "$PROJECT_DIR/rust/app" &&
        VAANAM_SRC_DIR=/usr/share/vaanam/source RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$PROJECT_DIR=/vaanam --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo --remap-path-prefix=$HOME=/build" \
        cargo build --release --target-dir "$PROJECT_DIR/rust/app/target/package")
    BIN="$PROJECT_DIR/rust/app/target/package/release/vaanam-rs"
else
    BIN="$PROJECT_DIR/rust/app/target/release/vaanam-rs"
fi

if [ ! -x "$BIN" ]; then
    echo "error: $BIN not found (build it first)" >&2
    exit 1
fi

README_SRC="$PROJECT_DIR/README.md"
if [ ! -f "$README_SRC" ]; then
    echo "error: $README_SRC not found" >&2
    exit 1
fi

LEAKS="$(strings -n 6 "$BIN" | grep -cF -e "$HOME" -e "$(id -un)" || true)"
if [ "$LEAKS" != 0 ]; then
    echo "error: the binary holds the name of this user or home folder; build without --no-build" >&2
    exit 1
fi

write_completions() {
    local dir="$1"
    mkdir -p "$dir/completions"
    "$BIN" --completions bash > "$dir/completions/vaanam.bash"
    "$BIN" --completions zsh > "$dir/completions/_vaanam"
    "$BIN" --completions fish > "$dir/completions/vaanam.fish"
    "$BIN" --man > "$dir/vaanam.1"
    local f
    for f in "$dir/completions/vaanam.bash" "$dir/completions/_vaanam" "$dir/completions/vaanam.fish" "$dir/vaanam.1"; do
        if [ ! -s "$f" ]; then
            echo "error: $f is empty" >&2
            exit 1
        fi
    done
}

mkdir -p "$OUT_DIR"
OUT_DIR="$(cd -- "$OUT_DIR" && pwd -P)"

TMP="$(mktemp -d "${TMPDIR:-/tmp}/vaanam-pkg.XXXXXX")"
cleanup() { rm -rf -- "$TMP"; }
trap cleanup EXIT

MADE="$TMP/made"
write_completions "$MADE"

# --- .deb ---
DEB_ROOT="$TMP/deb"
mkdir -p "$DEB_ROOT/DEBIAN"
mkdir -p "$DEB_ROOT/usr/bin"
mkdir -p "$DEB_ROOT/usr/share/applications"
mkdir -p "$DEB_ROOT/usr/share/icons/hicolor/scalable/apps"
mkdir -p "$DEB_ROOT/usr/share/metainfo"
mkdir -p "$DEB_ROOT/usr/share/doc/vaanam"

install -m 755 "$BIN" "$DEB_ROOT/usr/bin/vaanam"
strip --strip-all "$DEB_ROOT/usr/bin/vaanam" 2>/dev/null || true
mkdir -p "$DEB_ROOT/usr/share/bash-completion/completions" \
         "$DEB_ROOT/usr/share/zsh/vendor-completions" \
         "$DEB_ROOT/usr/share/fish/vendor_completions.d" \
         "$DEB_ROOT/usr/share/man/man1"
install -m 644 "$MADE/completions/vaanam.bash" "$DEB_ROOT/usr/share/bash-completion/completions/vaanam"
install -m 644 "$MADE/completions/_vaanam" "$DEB_ROOT/usr/share/zsh/vendor-completions/_vaanam"
install -m 644 "$MADE/completions/vaanam.fish" "$DEB_ROOT/usr/share/fish/vendor_completions.d/vaanam.fish"
gzip -9 -n -c "$MADE/vaanam.1" > "$DEB_ROOT/usr/share/man/man1/vaanam.1.gz"
chmod 644 "$DEB_ROOT/usr/share/man/man1/vaanam.1.gz"
install -m 644 "$PROJECT_DIR/data/net.hd.Vaanam.desktop" "$DEB_ROOT/usr/share/applications/net.hd.Vaanam.desktop"
install -m 644 "$PROJECT_DIR/data/vaanam.svg" "$DEB_ROOT/usr/share/icons/hicolor/scalable/apps/vaanam.svg"
install -m 644 "$PROJECT_DIR/data/net.hd.Vaanam.metainfo.xml" "$DEB_ROOT/usr/share/metainfo/net.hd.Vaanam.metainfo.xml"
install -m 644 "$PROJECT_DIR/LICENSE" "$DEB_ROOT/usr/share/doc/vaanam/copyright"
gzip -9 -n -c "$README_SRC" > "$DEB_ROOT/usr/share/doc/vaanam/README.md.gz"
chmod 644 "$DEB_ROOT/usr/share/doc/vaanam/README.md.gz"

cat > "$DEB_ROOT/DEBIAN/control" <<EOF
Package: vaanam
Version: $VERSION
Section: x11
Priority: optional
Architecture: $ARCH
Maintainer: Vaanam project <krishavh@users.noreply.github.com>
Homepage: https://github.com/krishavh/vaanam
Depends: libc6 (>= 2.34), libgtk-4-1 (>= 4.12), libvte-2.91-gtk4-0 (>= 0.76), libgl1 | libgles2
Recommends: fonts-ubuntu | fonts-dejavu-core, git
Provides: x-terminal-emulator
Description: A terminal under a living sky
 Vaanam is a terminal emulator that draws a living sky behind your shell.
 It keeps tabs, splits and scrollback, and suggests the next command from
 your history.
EOF
chmod 644 "$DEB_ROOT/DEBIAN/control"

cat > "$DEB_ROOT/DEBIAN/postinst" <<'EOF'
#!/bin/sh
set -e
update-alternatives --install /usr/bin/x-terminal-emulator x-terminal-emulator /usr/bin/vaanam 20
EOF
chmod 755 "$DEB_ROOT/DEBIAN/postinst"

cat > "$DEB_ROOT/DEBIAN/prerm" <<'EOF'
#!/bin/sh
set -e
update-alternatives --remove x-terminal-emulator /usr/bin/vaanam
EOF
chmod 755 "$DEB_ROOT/DEBIAN/prerm"

DEB_NAME="vaanam_${VERSION}_${ARCH}.deb"
dpkg-deb --root-owner-group --build "$DEB_ROOT" "$OUT_DIR/$DEB_NAME"

# --- .tar.gz ---
TAR_NAME="vaanam-${VERSION}-linux-x86_64"
TAR_ROOT="$TMP/tar/$TAR_NAME"
mkdir -p "$TAR_ROOT"
install -m 755 "$BIN" "$TAR_ROOT/vaanam"
strip --strip-all "$TAR_ROOT/vaanam" 2>/dev/null || true
mkdir -p "$TAR_ROOT/completions"
install -m 644 "$MADE/completions/vaanam.bash" "$TAR_ROOT/completions/vaanam.bash"
install -m 644 "$MADE/completions/_vaanam" "$TAR_ROOT/completions/_vaanam"
install -m 644 "$MADE/completions/vaanam.fish" "$TAR_ROOT/completions/vaanam.fish"
install -m 644 "$MADE/vaanam.1" "$TAR_ROOT/vaanam.1"
install -m 644 "$PROJECT_DIR/data/vaanam.svg" "$TAR_ROOT/vaanam.svg"
install -m 644 "$PROJECT_DIR/data/net.hd.Vaanam.desktop" "$TAR_ROOT/net.hd.Vaanam.desktop"
install -m 755 "$PROJECT_DIR/tools/portable-install.sh" "$TAR_ROOT/install.sh"
install -m 644 "$PROJECT_DIR/LICENSE" "$TAR_ROOT/LICENSE"
cat > "$TAR_ROOT/README.txt" <<'EOF'
Vaanam - a terminal under a living sky

Run ./install.sh to install into ~/.local/bin and ~/.local/share.
Run ./install.sh --uninstall to remove it again.

Source: https://github.com/krishavh/vaanam
EOF
chmod 644 "$TAR_ROOT/README.txt"

TARBALL="${TAR_NAME}.tar.gz"
tar -C "$TMP/tar" --sort=name --mtime="@$SOURCE_DATE_EPOCH" --owner=0 --group=0 --numeric-owner -czf "$OUT_DIR/$TARBALL" "$TAR_NAME"

# --- SHA256SUMS ---
(cd "$OUT_DIR" && sha256sum "$DEB_NAME" "$TARBALL" > SHA256SUMS)

echo "built:"
echo "  $OUT_DIR/$DEB_NAME"
echo "  $OUT_DIR/$TARBALL"
echo "  $OUT_DIR/SHA256SUMS"
