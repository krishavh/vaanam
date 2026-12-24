export OMARCHY_PATH=/usr/share/omarchy PATH=/usr/share/omarchy/bin:$HOME/.local/bin:$PATH
export XDG_RUNTIME_DIR=/tmp/run-tester XDG_SESSION_TYPE=wayland LANG=C.UTF-8 TERM=xterm-256color XDG_CURRENT_DESKTOP=Hyprland
export WAYLAND_DISPLAY=$(ls -t /tmp/run-tester | grep -E '^wayland-[0-9]$' | sort | tail -1) HYPRLAND_INSTANCE_SIGNATURE=$(ls -t /tmp/run-tester/hypr | head -1)
export DBUS_SESSION_BUS_ADDRESS=$(tr '\0' '\n' < /proc/$(pgrep -x Hyprland | head -1)/environ | sed -n 's/^DBUS_SESSION_BUS_ADDRESS=//p')
export GDK_BACKEND=wayland
