#!/bin/bash
# scale.sh WxH SCALE : size of the test screen, kept over a reload
echo "hl.monitor({ output = \"WAYLAND-1\", mode = \"$1\", position = \"0x0\", scale = $2 })" > ~/.config/hypr/monitors.lua; hyprctl reload
