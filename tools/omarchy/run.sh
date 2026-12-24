#!/bin/bash
# Test Vaanam under the real config of Omarchy, in a container, on no screen of yours.
#
#   tools/omarchy/run.sh                 key and theme tests with the binary of rust/app/target/release
#   tools/omarchy/run.sh --package       build and install packaging/arch/vaanam from this source first
#   tools/omarchy/run.sh --keep          leave the container running (docker exec -it vaanam-omarchy-hypr bash)
#
# Needs docker and a GPU with a render node (/dev/dri). Pictures go to tools/omarchy/out.
set -euo pipefail
cd "$(dirname "$0")"
NAME=vaanam-omarchy-hypr ROOT="$(cd ../.. && pwd)" PACKAGE=0 KEEP=0
for a in "$@"; do case "$a" in --package) PACKAGE=1 ;; --keep) KEEP=1 ;; *) echo "unknown: $a" >&2; exit 2 ;; esac; done

docker build -q -t vaanam-omarchy-test . > /dev/null
SHARE="$(mktemp -d)"
finish() { [ "$KEEP" = 1 ] || docker rm -f "$NAME" > /dev/null 2>&1 || true; rm -rf "$SHARE"; }
trap finish EXIT
mkdir -p out "$SHARE/out"; chmod 755 "$SHARE"; chmod 777 "$SHARE/out"
cp ./*.sh "$SHARE/"
docker rm -f "$NAME" > /dev/null 2>&1 || true
docker run -d --init --name "$NAME" --device /dev/dri --group-add "$(stat -c %g /dev/dri/renderD128)" \
    -v "$SHARE:/share" vaanam-omarchy-test sleep infinity > /dev/null
in_session() { docker exec "$NAME" bash -c ". /share/env.sh; $*"; }

if [ "$PACKAGE" = 1 ]; then
    V="$(sed -n 's/^version = "\(.*\)"/\1/p' "$ROOT/rust/app/Cargo.toml" | head -1)"
    git -C "$ROOT" archive --prefix="vaanam-$V/" -o "$SHARE/vaanam-$V.tar.gz" HEAD
    sed "s/^pkgver=.*/pkgver=$V/" "$ROOT/packaging/arch/vaanam/PKGBUILD" > "$SHARE/PKGBUILD"; chmod -R a+rX "$SHARE"
    docker exec "$NAME" bash -c 'mkdir -p ~/build && cp /share/PKGBUILD /share/vaanam-*.tar.gz ~/build && cd ~/build \
        && makepkg -si --noconfirm --noprogressbar '"${CHECK:---nocheck}"' && namcap PKGBUILD vaanam-*.pkg.tar.*'
else
    cp "$ROOT/rust/app/target/release/vaanam-rs" "$SHARE/vaanam"
    cp "$ROOT/tools/portable-install.sh" "$SHARE/install.sh"; cp "$ROOT/data/vaanam.svg" "$SHARE/"
    chmod -R a+rX "$SHARE"
    docker exec "$NAME" bash /share/install.sh
fi

docker exec -d "$NAME" bash /share/session.sh
for _ in $(seq 60); do in_session 'hyprctl monitors' 2> /dev/null | grep -q Monitor && break; sleep 0.5; done
in_session 'OMARCHY_FONT_HEADLESS=1 omarchy-font-set "JetBrainsMono Nerd Font" > /dev/null 2>&1; bash /share/scale.sh 1920x1200 1 > /dev/null; vaanam --omarchy on'
bad=0
in_session 'bash /share/keys.sh' || bad=1
in_session 'SHOTS=/share/out bash /share/themes.sh' || bad=1
in_session 'vaanam --omarchy off; ls ~/.config/xdg-terminals.list ~/.local/state/omarchy/toggles/hypr/vaanam.lua 2>&1 | grep -v "No such" && exit 1; true' || bad=1
cp "$SHARE"/out/*.png out/ 2> /dev/null || true
exit "$bad"
