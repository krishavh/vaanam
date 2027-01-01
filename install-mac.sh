#!/bin/bash
# Vaanam installer for macOS (bash 3.2 compatible).
# Installs a launcher, an app bundle and the on-device router helper into ~/.local.
# Never uses sudo and never downloads anything except cargo crates for the router build.

set -u

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)"
PROJECT_DIR="$SCRIPT_DIR"

BIN_DIR="$HOME/.local/bin"
LAUNCHER="$BIN_DIR/vaanam"

DATA_DIR="$HOME/.local/share/vaanam"
DEST_PKG="$DATA_DIR/vaanam"

APPS_DIR="$HOME/Applications"
APP_BUNDLE="$APPS_DIR/Vaanam.app"

ROUTER_BIN_SRC="$PROJECT_DIR/rust/router/target/release/vaanam-router"
ROUTER_BIN_DIR="$DATA_DIR/bin"
ROUTER_MODELS_DIR="$DATA_DIR/models"
ROUTER_MODEL_DIR="$ROUTER_MODELS_DIR/router"

NO_ROUTER=0
NO_IMPORT=0
MODE="install"
PURGE=0
CHECK_ONLY=0
PYTHON_MODE=0
WITH_ROUTER=0

usage() {
    cat <<EOF
Usage: $0 [--check] [--python] [--with-router] [--uninstall [--purge]]

  (no arguments)   build the Rust window and install ~/Applications/Vaanam.app and ~/.local/bin/vaanam
  --check          only report what would be done, change nothing
  --python         install the old Python app instead (GTK 3; its sky does not draw on macOS)
  --with-router    also build and install the on-device router helper and model
  --no-import      do not take over settings from your current terminal
  --uninstall      remove the launcher, the app bundle, the Python package copy and router files
  --uninstall --purge   also delete ~/.local/share/vaanam
EOF
}

step_ok()   { echo "ok $*"; }
step_fail() { echo "!! $*"; }
step_note() { echo "-- $*"; }

# --- Step 1: macOS ---
check_macos() {
    if [ "$(uname -s)" != "Darwin" ]; then
        step_fail "this is not macOS; use ./install.sh instead"
        exit 1
    fi
    step_ok "macOS $(sw_vers -productVersion 2>/dev/null || echo unknown)"
}

# --- Step 2: Homebrew ---
find_brew() {
    if command -v brew >/dev/null 2>&1; then
        BREW_BIN="$(command -v brew)"
    elif [ -x /opt/homebrew/bin/brew ]; then
        BREW_BIN="/opt/homebrew/bin/brew"
    elif [ -x /usr/local/bin/brew ]; then
        BREW_BIN="/usr/local/bin/brew"
    else
        step_fail "Homebrew not found"
        echo "Install Homebrew from https://brew.sh and run this script again." >&2
        exit 1
    fi
    BREW_PREFIX="$("$BREW_BIN" --prefix)"
    step_ok "Homebrew at $BREW_PREFIX"
}

# --- Step 3: Python with gi ---
check_python() {
    PY="$BREW_PREFIX/bin/python3"
    if [ ! -x "$PY" ]; then
        step_fail "Homebrew python3 not found at $PY"
        echo "brew install gtk+3 pygobject3 vte3 adwaita-icon-theme"
        exit 1
    fi
    if ! "$PY" -c "import gi; gi.require_version('Gtk','3.0'); gi.require_version('Vte','2.91'); from gi.repository import Gtk, Vte" >/dev/null 2>&1; then
        step_fail "python3 gi with Gtk 3.0 and Vte 2.91 not available"
        echo "brew install gtk+3 pygobject3 vte3 adwaita-icon-theme"
        exit 1
    fi
    step_ok "python3 with gi at $PY"
}

# --- Step 4: copy the package ---
copy_package() {
    if [ ! -f "$PROJECT_DIR/vaanam/__init__.py" ]; then
        step_fail "cannot find the vaanam package next to this script ($PROJECT_DIR)"
        exit 1
    fi
    mkdir -p "$DATA_DIR"
    rm -rf -- "$DEST_PKG"
    mkdir -p "$DEST_PKG"
    cp -R -- "$PROJECT_DIR/vaanam/." "$DEST_PKG/"
    find "$DEST_PKG" -name '__pycache__' -type d -prune -exec rm -rf {} + 2>/dev/null || true
    step_ok "package copied to $DEST_PKG"
}

# --- Step 5: launcher ---
write_launcher() {
    mkdir -p "$BIN_DIR"
    cat > "$LAUNCHER" <<EOF
#!/bin/bash
export PATH="$BREW_PREFIX/bin:\$PATH"
export XDG_DATA_DIRS="$BREW_PREFIX/share:\${XDG_DATA_DIRS:-/usr/local/share:/usr/share}"
export GSETTINGS_SCHEMA_DIR="$BREW_PREFIX/share/glib-2.0/schemas"
export PYTHONPATH="$DATA_DIR\${PYTHONPATH:+:\$PYTHONPATH}"
exec "$PY" -m vaanam "\$@"
EOF
    chmod 755 "$LAUNCHER"
    step_ok "launcher written to $LAUNCHER"
    case ":$PATH:" in
        *":$BIN_DIR:"*) ;;
        *)
            echo "note: $BIN_DIR is not in PATH. Add this to ~/.zprofile:"
            echo "  export PATH=\"$BIN_DIR:\$PATH\""
            ;;
    esac
}

# --- Step 6: app bundle ---
read_version() {
    local v
    v="$(sed -n 's/^__version__[[:space:]]*=[[:space:]]*"\([^"]*\)".*/\1/p' "$PROJECT_DIR/vaanam/__init__.py" 2>/dev/null | head -n 1)"
    if [ -z "$v" ]; then
        v="0.0.0"
    fi
    printf '%s' "$v"
}

build_icns() {
    local out_icns="$1"
    local src_icns="$PROJECT_DIR/assets/vaanam.icns"
    if [ -f "$src_icns" ]; then
        cp -f -- "$src_icns" "$out_icns" && return 0
        step_note "no icon: could not copy assets/vaanam.icns"
        return 1
    fi
    local png=""
    if [ -f "$PROJECT_DIR/data/vaanam.png" ]; then
        png="$PROJECT_DIR/data/vaanam.png"
    elif [ -f "$PROJECT_DIR/data/vaanam.svg" ]; then
        if command -v qlmanage >/dev/null 2>&1; then
            local qtmp cand
            qtmp="$(mktemp -d "${TMPDIR:-/tmp}/vaanam-icon.XXXXXX" 2>/dev/null)" || qtmp=""
            if [ -n "$qtmp" ]; then
                if qlmanage -t -s 1024 -o "$qtmp" "$PROJECT_DIR/data/vaanam.svg" >/dev/null 2>&1; then
                    cand="$(ls "$qtmp"/*.png 2>/dev/null | head -n 1)"
                    if [ -n "$cand" ] && [ -f "$cand" ]; then
                        png="$cand"
                    fi
                fi
            fi
        fi
    fi
    if [ -z "$png" ] || [ ! -f "$png" ]; then
        step_note "no icon: assets/vaanam.icns and data/vaanam.png/svg not usable"
        return 1
    fi
    if ! command -v sips >/dev/null 2>&1 || ! command -v iconutil >/dev/null 2>&1; then
        step_note "no icon: sips or iconutil missing"
        return 1
    fi
    local tmpd iconset ok size nm
    tmpd="$(mktemp -d "${TMPDIR:-/tmp}/vaanam-icns.XXXXXX" 2>/dev/null)" || {
        step_note "no icon: mktemp failed"
        return 1
    }
    iconset="$tmpd/vaanam.iconset"
    mkdir -p "$iconset"
    ok=1
    while read -r size nm; do
        [ -n "$size" ] || continue
        if ! sips -z "$size" "$size" "$png" --out "$iconset/icon_$nm.png" >/dev/null 2>&1; then
            ok=0
            break
        fi
    done <<'SIZES'
16 16x16
32 16x16@2x
32 32x32
64 32x32@2x
128 128x128
256 128x128@2x
256 256x256
512 256x256@2x
512 512x512
1024 512x512@2x
SIZES
    if [ "$ok" -eq 1 ]; then
        if iconutil -c icns "$iconset" -o "$out_icns" >/dev/null 2>&1 && [ -f "$out_icns" ]; then
            rm -rf -- "$tmpd"
            return 0
        fi
    fi
    rm -rf -- "$tmpd"
    step_note "no icon: could not build vaanam.icns"
    return 1
}

install_app_bundle() {
    local version
    version="$(read_version)"
    local macos_dir="$APP_BUNDLE/Contents/MacOS"
    local res_dir="$APP_BUNDLE/Contents/Resources"
    mkdir -p "$macos_dir" "$res_dir"
    cat > "$macos_dir/Vaanam" <<EOF
#!/bin/bash
export VAANAM_APP_BUNDLE="$APP_BUNDLE"
exec "$LAUNCHER" "\$@"
EOF
    chmod 755 "$macos_dir/Vaanam"

    local icon_key=""
    if build_icns "$res_dir/vaanam.icns"; then
        icon_key="    <key>CFBundleIconFile</key>
    <string>vaanam</string>"
    fi

    cat > "$APP_BUNDLE/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key>
    <string>Vaanam</string>
    <key>CFBundleDisplayName</key>
    <string>Vaanam</string>
    <key>CFBundleIdentifier</key>
    <string>net.hd.vaanam</string>
    <key>NSPrincipalClass</key>
    <string>NSApplication</string>
    <key>LSUIElement</key>
    <false/>
    <key>CFBundleExecutable</key>
    <string>Vaanam</string>
    <key>CFBundleVersion</key>
    <string>$version</string>
    <key>CFBundleShortVersionString</key>
    <string>$version</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>LSMinimumSystemVersion</key>
    <string>12.0</string>
    <key>NSHighResolutionCapable</key>
    <true/>
    <key>NSMicrophoneUsageDescription</key>
    <string>Vaanam records a voice command when you activate the microphone.</string>
$icon_key
</dict>
</plist>
EOF
    step_ok "app bundle at $APP_BUNDLE"
}

# --- Step 7: router model helper ---
find_cargo() {
    if command -v cargo >/dev/null 2>&1; then
        CARGO_BIN="$(command -v cargo)"
    elif [ -x "$BREW_PREFIX/bin/cargo" ]; then
        CARGO_BIN="$BREW_PREFIX/bin/cargo"
    elif [ -x "$HOME/.cargo/bin/cargo" ]; then
        CARGO_BIN="$HOME/.cargo/bin/cargo"
    else
        CARGO_BIN=""
    fi
}

find_router_model() {
    local d
    for d in "$PROJECT_DIR/router-model" "$PROJECT_DIR/router/out/final" "$PROJECT_DIR/../router-model"; do
        if [ -f "$d/model.safetensors" ] && [ -f "$d/tokenizer.json" ] && [ -f "$d/config.json" ]; then
            printf '%s' "$d"
            return 0
        fi
    done
    return 1
}

install_router() {
    if [ "$NO_ROUTER" -eq 1 ]; then
        step_ok "router skipped (--no-router)"
        return 0
    fi

    if [ -f "$PROJECT_DIR/rust/router/Cargo.toml" ]; then
        find_cargo
        if [ -n "$CARGO_BIN" ]; then
            echo "building vaanam-router with cargo (this downloads Rust crates)"
            if "$CARGO_BIN" build --release --manifest-path "$PROJECT_DIR/rust/router/Cargo.toml" >/tmp/vaanam-router-build.log 2>&1; then
                if [ -x "$ROUTER_BIN_SRC" ]; then
                    mkdir -p "$ROUTER_BIN_DIR"
                    cp -f -- "$ROUTER_BIN_SRC" "$ROUTER_BIN_DIR/vaanam-router"
                    chmod 755 "$ROUTER_BIN_DIR/vaanam-router"
                    step_ok "router binary installed"
                else
                    step_fail "router binary not found after build"
                fi
            else
                step_fail "router build failed; last 15 lines:"
                tail -n 15 /tmp/vaanam-router-build.log 2>/dev/null || true
            fi
        else
            step_fail "cargo not found; skipping router binary"
        fi
    else
        step_fail "rust/router/Cargo.toml not found; skipping router binary"
    fi

    local found
    if found="$(find_router_model)"; then
        mkdir -p "$ROUTER_MODEL_DIR"
        cp -f -- "$found/model.safetensors" "$ROUTER_MODEL_DIR/model.safetensors"
        cp -f -- "$found/tokenizer.json" "$ROUTER_MODEL_DIR/tokenizer.json"
        cp -f -- "$found/config.json" "$ROUTER_MODEL_DIR/config.json"
        step_ok "router model installed from $found"
    else
        echo "router model not found: plain English uses rules only"
    fi
}

# --- Rust window (default on macOS) ---
check_rust_deps() {
    local pkgcfg=""
    if command -v pkg-config >/dev/null 2>&1; then
        pkgcfg="$(command -v pkg-config)"
    elif [ -x "$BREW_PREFIX/bin/pkg-config" ]; then
        pkgcfg="$BREW_PREFIX/bin/pkg-config"
    fi
    if [ -z "$pkgcfg" ]; then
        step_fail "missing: gtk4 / vte3 (GTK 4 build). Run: brew install gtk4 vte3"
        exit 1
    fi
    if ! "$pkgcfg" --exists gtk4 >/dev/null 2>&1; then
        step_fail "missing: gtk4 / vte3 (GTK 4 build). Run: brew install gtk4 vte3"
        exit 1
    fi
    step_ok "gtk4 found"
    if ! "$pkgcfg" --exists vte-2.91-gtk4 >/dev/null 2>&1; then
        step_fail "missing: gtk4 / vte3 (GTK 4 build). Run: brew install gtk4 vte3"
        exit 1
    fi
    step_ok "vte-2.91-gtk4 found"
}

build_rs() {
    local log="${TMPDIR:-/tmp}/vaanam-rs-build.log"
    if (cd "$PROJECT_DIR/rust/app" && "$CARGO_BIN" build --release) >"$log" 2>&1; then
        step_ok "rust/app built"
        return 0
    fi
    step_fail "rust/app build failed; log: $log"
    tail -n 20 "$log" 2>/dev/null || true
    exit 1
}

install_rs_bundle() {
    local bin="$PROJECT_DIR/rust/app/target/release/vaanam-rs"
    if [ ! -x "$bin" ]; then
        step_fail "vaanam-rs binary not found at $bin"
        exit 1
    fi
    local version
    version="$(sed -n 's/^version = "\(.*\)"$/\1/p' "$PROJECT_DIR/rust/app/Cargo.toml" | head -n 1)"
    # Build the new app beside the old one: the old one goes only when the new one runs.
    local app="$APPS_DIR/.Vaanam-new.app"
    rm -rf -- "$app"
    local macos_dir="$app/Contents/MacOS"
    local res_dir="$app/Contents/Resources"
    local share_dir="$app/Contents/share/vaanam/shaders"
    mkdir -p "$macos_dir" "$res_dir" "$share_dir"
    cp -f -- "$bin" "$macos_dir/Vaanam"
    chmod 755 "$macos_dir/Vaanam"
    local f
    for f in "$PROJECT_DIR/vaanam/shaders/"*; do
        if [ -f "$f" ]; then
            cp -f -- "$f" "$share_dir/"
        fi
    done

    local icon_key=""
    if build_icns "$res_dir/vaanam.icns"; then
        icon_key="    <key>CFBundleIconFile</key>
    <string>vaanam</string>"
    fi

    cat > "$app/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key>
    <string>Vaanam</string>
    <key>CFBundleDisplayName</key>
    <string>Vaanam</string>
    <key>CFBundleIdentifier</key>
    <string>net.hd.vaanam</string>
    <key>NSPrincipalClass</key>
    <string>NSApplication</string>
    <key>LSUIElement</key>
    <false/>
    <key>CFBundleExecutable</key>
    <string>Vaanam</string>
    <key>CFBundleVersion</key>
    <string>$version</string>
    <key>CFBundleShortVersionString</key>
    <string>$version</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>LSMinimumSystemVersion</key>
    <string>12.0</string>
    <key>NSHighResolutionCapable</key>
    <true/>
    <key>LSApplicationCategoryType</key>
    <string>public.app-category.developer-tools</string>
    <key>NSMicrophoneUsageDescription</key>
    <string>Vaanam records a voice command when you activate the microphone.</string>
$icon_key
</dict>
</plist>
EOF
    if command -v codesign >/dev/null 2>&1; then
        if codesign --force --deep --sign - "$app" >/dev/null 2>&1; then
            step_ok "app bundle signed (ad hoc)"
        else
            step_note "codesign skipped"
        fi
    else
        step_note "codesign skipped"
    fi

    if ! "$app/Contents/MacOS/Vaanam" --version > /dev/null 2>&1 || [ ! -s "$app/Contents/Info.plist" ]; then
        rm -rf -- "$app"
        step_fail "the new app could not be written (disk full?); the old one is unchanged"
        exit 1
    fi
    rm -rf -- "$APP_BUNDLE"
    mv -- "$app" "$APP_BUNDLE" || { step_fail "could not move the new app to $APP_BUNDLE"; exit 1; }
    step_ok "app bundle at $APP_BUNDLE"
    # After two crashes in a row macOS holds the next start with its own question about old windows. Vaanam brings back its own session, so that question is switched off for this app only.
    if defaults write net.hd.vaanam ApplePersistenceIgnoreState -bool YES 2>/dev/null; then
        step_ok "macOS does not ask about old windows after a crash"
    else
        step_note "could not switch off the macOS question about old windows"
    fi
}

write_rs_launcher() {
    mkdir -p "$BIN_DIR"
    cat > "$LAUNCHER" <<EOF
#!/bin/bash
exec "$APP_BUNDLE/Contents/MacOS/Vaanam" "\$@"
EOF
    chmod 755 "$LAUNCHER"
    step_ok "launcher written to $LAUNCHER"
    case ":$PATH:" in
        *":$BIN_DIR:"*) ;;
        *)
            echo "note: $BIN_DIR is not in PATH. Add this to ~/.zprofile:"
            echo "  export PATH=\"$BIN_DIR:\$PATH\""
            ;;
    esac
}

import_terminals() {
    if [ "$NO_IMPORT" -eq 1 ]; then
        return 0
    fi
    local bin="$APP_BUNDLE/Contents/MacOS/Vaanam"
    local out=""
    out="$("$bin" --import-terminals 2>&1 || true)"
    if [ -n "$out" ]; then
        echo "your terminal settings:"
        printf '%s\n' "$out" | sed 's/^/  /'
    else
        echo "your terminal settings: nothing taken over"
    fi
}

self_check_rs() {
    local bin="$APP_BUNDLE/Contents/MacOS/Vaanam"
    if [ ! -x "$bin" ]; then
        step_fail "binary not executable: $bin"
        return 0
    fi
    local out
    if out="$("$bin" --version 2>/dev/null | head -n 1)"; then
        step_ok "version: $out"
    else
        step_note "version check skipped"
    fi
}

config_path() {
    if [ -n "${VAANAM_CONFIG_DIR:-}" ]; then
        printf '%s/config.json' "$VAANAM_CONFIG_DIR"
    else
        printf '%s/vaanam/config.json' "${XDG_CONFIG_HOME:-$HOME/.config}"
    fi
}

final_lines_rs() {
    echo
    echo "Start Vaanam with:"
    echo "  open -a Vaanam"
    echo "  vaanam            (if ~/.local/bin is in your PATH)"
    echo
    echo "App bundle: $APP_BUNDLE"
    echo "Rust window: tabs, sky, type-ahead. Not yet: side panel, splits, plain English, focus mode."
    echo "change them any time in $(config_path); the window reloads the file"
}

do_check_rs() {
    check_macos
    find_brew
    export PATH="$BREW_PREFIX/bin:$PATH"
    if ! xcrun --find clang >/dev/null 2>&1; then
        step_fail "clang not found. Run: xcode-select --install"
        exit 1
    fi
    step_ok "clang found"
    check_rust_deps
    find_cargo
    if [ -z "$CARGO_BIN" ]; then
        step_fail "cargo not found. Run: brew install rust"
        exit 1
    fi
    step_ok "cargo at $CARGO_BIN"
    echo "check: would build rust/app with $CARGO_BIN"
    echo "check: would create $APP_BUNDLE"
    echo "check: would switch off the macOS question about old windows for Vaanam"
    echo "check: would write launcher $LAUNCHER"
    if [ "$NO_IMPORT" -eq 0 ]; then
        echo "check: would run $APP_BUNDLE/Contents/MacOS/Vaanam --import-terminals"
    fi
}

# --- Step 8: self-check ---
self_check() {
    echo "self-check:"
    PYTHONPATH="$DATA_DIR" "$PY" -m vaanam.platform 2>&1 | sed 's/^/  /' || true
    "$LAUNCHER" --version 2>&1 | sed 's/^/  /' || true
    step_ok "self-check done"
}

# --- Step 9: final lines ---
final_lines() {
    echo
    echo "Start Vaanam with:"
    echo "  vaanam            (if ~/.local/bin is in your PATH)"
    echo "  $LAUNCHER"
    echo "or open Vaanam from Launchpad."
    echo
    echo "first start: macOS may ask to allow the app; this build is not signed"
}

# --- --check ---
do_check() {
    check_macos
    find_brew
    check_python
    echo "check: would copy $PROJECT_DIR/vaanam to $DEST_PKG"
    echo "check: would write launcher $LAUNCHER"
    echo "check: would create app bundle $APP_BUNDLE"
    if [ "$NO_ROUTER" -eq 1 ]; then
        echo "check: router skipped (--no-router)"
    else
        find_cargo
        if [ -n "$CARGO_BIN" ] && [ -f "$PROJECT_DIR/rust/router/Cargo.toml" ]; then
            echo "check: would build router with $CARGO_BIN"
        else
            echo "check: router binary would be skipped (cargo or Cargo.toml missing)"
        fi
        local found
        if found="$(find_router_model)"; then
            echo "check: would copy router model from $found"
        else
            echo "check: router model not found"
        fi
    fi
}

# --- --uninstall ---
do_uninstall() {
    local removed=0
    local f
    for f in "$LAUNCHER" "$APP_BUNDLE" "$DEST_PKG" "$ROUTER_BIN_DIR" "$ROUTER_MODELS_DIR"; do
        if [ -e "$f" ] || [ -L "$f" ]; then
            rm -rf -- "$f"
            echo "removed: $f"
            removed=1
        fi
    done
    if [ "$PURGE" -eq 1 ]; then
        if [ -e "$DATA_DIR" ] || [ -L "$DATA_DIR" ]; then
            rm -rf -- "$DATA_DIR"
            echo "removed: $DATA_DIR"
            removed=1
        fi
    else
        if [ -d "$DATA_DIR" ]; then
            rmdir -- "$DATA_DIR" 2>/dev/null || true
        fi
        if [ -d "$DATA_DIR" ]; then
            echo "kept your config and focus notes in $DATA_DIR"
        fi
    fi
    if [ "$removed" -eq 0 ]; then
        echo "nothing to remove"
    fi
    defaults delete net.hd.vaanam ApplePersistenceIgnoreState >/dev/null 2>&1 || true
    echo "Vaanam uninstalled."
}

for arg in "$@"; do
    case "$arg" in
        --check)
            CHECK_ONLY=1
            ;;
        --no-router)
            NO_ROUTER=1
            ;;
        --no-import)
            NO_IMPORT=1
            ;;
        --python)
            PYTHON_MODE=1
            ;;
        --with-router)
            WITH_ROUTER=1
            ;;
        --uninstall)
            MODE="uninstall"
            ;;
        --purge)
            MODE="uninstall"
            PURGE=1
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

if [ "$MODE" = "uninstall" ]; then
    do_uninstall
    exit 0
fi

if [ "$PYTHON_MODE" -eq 1 ]; then
    if [ "$CHECK_ONLY" -eq 1 ]; then
        do_check
        exit 0
    fi
    check_macos
    find_brew
    check_python
    copy_package
    write_launcher
    install_app_bundle
    install_router
    self_check
    final_lines
    exit 0
fi

if [ "$CHECK_ONLY" -eq 1 ]; then
    do_check_rs
    exit 0
fi

check_macos
find_brew
export PATH="$BREW_PREFIX/bin:$PATH"
check_rust_deps
find_cargo
if [ -z "$CARGO_BIN" ]; then
    step_fail "cargo not found. Run: brew install rust"
    exit 1
fi
step_ok "cargo at $CARGO_BIN"
build_rs
install_rs_bundle
write_rs_launcher
import_terminals
if [ "$WITH_ROUTER" -eq 1 ]; then
    install_router
fi
self_check_rs
final_lines_rs
