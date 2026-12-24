# Test image for Vaanam on Omarchy: Arch Linux, Hyprland, the programs that Omarchy ships and Omarchy's own scripts.
# Built and started by run.sh. About 4 GB.
FROM archlinux:base-devel
ARG OMARCHY=v4.6.2
RUN pacman -Syu --noconfirm --needed git rust gtk4 vte4 mesa hyprland labwc wlr-randr grim jq foot xdg-terminal-exec \
      ttf-jetbrains-mono-nerd neovim tmux btop lazygit wl-clipboard namcap python inotify-tools desktop-file-utils \
      procps-ng which bc socat gum dbus adwaita-icon-theme starship fzf bat eza zoxide fd ripgrep \
    && pacman -Scc --noconfirm
RUN git clone -q --depth 1 --branch "$OMARCHY" https://github.com/basecamp/omarchy /usr/share/omarchy
# A program with a file capability does not start in a container without that right.
RUN setcap -r /usr/bin/labwc; setcap -r /usr/bin/Hyprland; setcap -r /usr/bin/btop; true
# The virtual keyboard for the tests, and a stand-in for uwsm-app, which needs a systemd session.
COPY vkey.c uwsm-app /tmp/
RUN cd /tmp && curl -fsSO https://raw.githubusercontent.com/atx/wtype/master/protocol/virtual-keyboard-unstable-v1.xml \
    && wayland-scanner client-header virtual-keyboard-unstable-v1.xml virtual-keyboard.h \
    && wayland-scanner private-code virtual-keyboard-unstable-v1.xml vk.c \
    && gcc -O1 -I. -o /usr/local/bin/vkey vkey.c vk.c $(pkg-config --cflags --libs wayland-client xkbcommon) \
    && install -m 755 uwsm-app /usr/local/bin/uwsm-app
RUN useradd -u 4242 -m -s /bin/bash tester && echo 'tester ALL=(ALL) NOPASSWD: ALL' > /etc/sudoers.d/tester
USER tester
WORKDIR /home/tester
