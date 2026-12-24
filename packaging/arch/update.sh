#!/bin/bash
# After a release: packaging/arch/update.sh VERSION
# Puts the version and the checksums of the published files into both PKGBUILDs and writes the .SRCINFO files.
# makepkg comes from Arch; on another system the test image of tools/omarchy is used.
set -euo pipefail
V="${1:?version, for example 0.9.0}"; cd "$(dirname "$0")"
URL=https://github.com/krishavh/vaanam
sum() { curl -fsSL "$1" | sha256sum | cut -d' ' -f1; }
src="$(sum "$URL/archive/refs/tags/v$V.tar.gz")"
bin="$(sum "$URL/releases/download/v$V/vaanam-$V-linux-x86_64.tar.gz")"
sed -i "s/^pkgver=.*/pkgver=$V/; s/^pkgrel=.*/pkgrel=1/; s/^sha256sums=.*/sha256sums=('$src')/" vaanam/PKGBUILD
sed -i "s/^pkgver=.*/pkgver=$V/; s/^pkgrel=.*/pkgrel=1/; s/^sha256sums=.*/sha256sums=('$bin')/" vaanam-bin/PKGBUILD
for p in vaanam vaanam-bin; do
    if command -v makepkg > /dev/null; then (cd "$p" && makepkg --printsrcinfo) > /tmp/srcinfo.$$
    else docker run --rm -i vaanam-omarchy-test bash -c 'mkdir -p ~/p && cd ~/p && cat > PKGBUILD && makepkg --printsrcinfo' < "$p/PKGBUILD" > /tmp/srcinfo.$$; fi
    mv /tmp/srcinfo.$$ "$p/.SRCINFO"
done
grep -H "sha256sums\|pkgver" vaanam/.SRCINFO vaanam-bin/.SRCINFO
