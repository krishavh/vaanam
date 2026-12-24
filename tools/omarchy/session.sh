#!/bin/bash
# A headless labwc, and in it Hyprland with Omarchy's own config, for the user "tester".
export OMARCHY_PATH=/usr/share/omarchy PATH=/usr/share/omarchy/bin:$HOME/.local/bin:$PATH
export XDG_RUNTIME_DIR=/tmp/run-tester XDG_SESSION_TYPE=wayland LANG=C.UTF-8 TERM=xterm-256color
mkdir -p "$XDG_RUNTIME_DIR" ~/.config ~/.local/state/omarchy/toggles/hypr; chmod 700 $XDG_RUNTIME_DIR
[ -d ~/.config/omarchy ] || cp -rn /usr/share/omarchy/config/. ~/.config/
[ -d ~/.local/state/omarchy/current/theme ] || OMARCHY_THEME_HEADLESS=1 OMARCHY_THEME_SKIP_BACKGROUND=1 omarchy-theme-set tokyo-night
cat > /tmp/inner.sh <<X
#!/bin/bash
wlr-randr --output HEADLESS-1 --custom-mode ${SIZE:-1920x1200} > /tmp/randr.log 2>&1
XDG_CURRENT_DESKTOP=Hyprland exec Hyprland > /tmp/hypr.log 2>&1
X
chmod +x /tmp/inner.sh
WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 exec dbus-run-session -- labwc -s /tmp/inner.sh > /tmp/labwc.log 2>&1
