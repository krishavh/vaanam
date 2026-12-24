#!/bin/bash
# Packs the web page: site/ + the scene shaders of the app -> OUT.zip (upload it to the host by hand).
# Use: tools/site.sh OUT.zip      The films (site/film) are not in git.
set -e; cd "$(dirname "$0")/.."; out="$(realpath -m "${1:?OUT.zip}")"; t="$(mktemp -d)"; trap 'rm -rf "$t"' EXIT
mkdir -p "$t/skies" "$t/img" "$t/film"
cp -r site/index.html site/omarchy.html site/*.js site/font "$t/"; cp site/img/og.jpg site/img/og-omarchy.jpg site/img/omarchy-dark.webp site/img/omarchy-light.webp "$t/img/"; cp site/film/* "$t/film/"
for f in vaanam/shaders/*.frag; do [ "$(basename "$f")" = post.frag ] || cp "$f" "$t/skies/"; done
cp site/wheel.frag "$t/skies/"
cp rust/app/data/plates/ursid.jpg rust/app/data/plates/ursid-a.png "$t/skies/"
rm -f "$out"; (cd "$t" && /usr/bin/python3 -m zipfile -c "$out" ./*); ls -la "$out"
