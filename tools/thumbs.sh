#!/bin/bash
# Makes the small sky pictures of the settings window: rust/app/data/skies/<name>.jpg (380 x 216).
# Needs a screen (WAYLAND_DISPLAY; a private headless one is fine) and ffmpeg. Use: tools/thumbs.sh [name...]
cd "$(dirname "$0")/.." || exit 2
mkdir -p rust/app/data/skies; T="$(mktemp -d)"; trap 'rm -rf "$T"' EXIT
NAMES="${*:-$(/usr/bin/python3 -c 'from vaanam import themes; print(*themes.ORDER)')}"
for n in $NAMES; do
  /usr/bin/python3 tools/sceneshot.py "$T/$n.png" "$n" 3 0.35 $([ "$n" = sky ] && echo 0.76) >/dev/null 2>&1
  ffmpeg -v error -y -i "$T/$n.png" -vf "scale=380:216:force_original_aspect_ratio=increase:flags=lanczos,crop=380:216" -q:v 4 "rust/app/data/skies/$n.jpg" && ls -la "rust/app/data/skies/$n.jpg" | cut -c24-
done
