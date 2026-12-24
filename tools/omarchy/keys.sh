#!/bin/bash
# Runs inside the test container, in the Hyprland session (see run.sh): real key presses into Vaanam under the
# config of Omarchy, and what came of them. One line for each check.
. /share/env.sh
pass=0 fail=0
ok() { if [ "$2" = yes ]; then pass=$((pass + 1)); echo "ok    $1"; else fail=$((fail + 1)); echo "FAIL  $1   ($3)"; fi; }
has() { case "$2" in *"$1"*) echo yes ;; *) echo no ;; esac; }
clients() { hyprctl clients -j; }
count() { clients | jq '[.[] | select(.class == "net.hd.Vaanam")] | length'; }
active() { hyprctl activewindow -j | jq -r ".$1"; }
closeall() { clients | jq -r '.[].pid' | xargs -r kill 2>/dev/null; sleep 1; }
open() { (setsid omarchy-launch-terminal "$@" > /tmp/open.log 2>&1 &); sleep "${WAIT:-2.5}"; }
typed() { vkey text:"$1"; sleep 0.2; }
enter() { vkey Return; sleep "${1:-0.5}"; }

closeall
rm -rf /tmp/k && mkdir -p /tmp/k/project

# --- the default terminal of Omarchy
ok "xdg-terminal-exec names Vaanam" "$(has net.hd.Vaanam.desktop "$(xdg-terminal-exec --print-id)")" "$(xdg-terminal-exec --print-id)"
vkey super+Return; sleep 3
ok "Super+Return opens Vaanam" "$(has net.hd.Vaanam "$(active class)")" "$(active class)"
ok "tag terminal" "$(has terminal "$(active 'tags | join(" ")')")" "$(active tags)"
ok "no size of its own: the tile is full" "$([ "$(active 'size[0]')" -gt 1800 ] && echo yes)" "$(active size)"
typed "cd /tmp/k/project && pwd > /tmp/k/first"; enter
vkey super+Return; sleep 3
typed "pwd > /tmp/k/second"; enter
ok "a second Super+Return starts in the folder of the first" "$(has /tmp/k/project "$(cat /tmp/k/second)")" "$(cat /tmp/k/second)"
ok "two windows, two processes" "$([ "$(clients | jq '[.[] | select(.class == "net.hd.Vaanam") | .pid] | unique | length')" = 2 ] && echo yes)" "$(count)"
vkey super+w; sleep 1
ok "Super+W closes one" "$([ "$(count)" = 1 ] && echo yes)" "$(count)"

# --- clipboard: Super+C, Super+V, Insert
wl-copy -n "echo from-the-clipboard > /tmp/k/pasted"
vkey super+v; sleep 0.5; enter
ok "Super+V pastes" "$(has from-the-clipboard "$(cat /tmp/k/pasted)")" "$(cat /tmp/k/pasted)"
wl-copy -n "echo insert-key > /tmp/k/insert"
vkey shift+Insert; sleep 0.5; enter
ok "Shift+Insert pastes the clipboard" "$(has insert-key "$(cat /tmp/k/insert)")" "$(cat /tmp/k/insert)"
typed "clear; echo copy-me-7"; enter
vkey ctrl+shift+a; sleep 0.3
vkey super+c; sleep 0.6
ok "Super+C copies the selection" "$(has copy-me-7 "$(wl-paste)")" "$(wl-paste | head -c 80)"
wl-copy -n nothing; vkey ctrl+shift+a; sleep 0.3; vkey ctrl+Insert; sleep 0.6
ok "Ctrl+Insert copies too" "$(has copy-me-7 "$(wl-paste)")" "$(wl-paste | head -c 80)"
typed "sleep 30; echo survived > /tmp/k/int"; enter; vkey ctrl+shift+a; sleep 0.2; vkey super+c; sleep 0.6
ok "Super+C does not stop a running program" "$(pgrep -x sleep -a | grep -q 'sleep 30' && echo yes)" "sleep is gone"
vkey ctrl+c; sleep 0.5

# --- keys that belong to the program in front
typed "cat -v > /tmp/k/keys"; enter
vkey shift+Return; vkey alt+shift+Return; vkey alt+Left; vkey alt+2; vkey ctrl+space; vkey ctrl+Prior
sleep 0.4; enter; vkey ctrl+d; sleep 0.4
k="$(cat /tmp/k/keys)"
ok "Shift+Return is its own key" "$(has '^[[13;2u' "$k")" "$k"
ok "Alt+Shift+Return is its own key" "$(has '^[[13;4u' "$k")" "$k"
ok "Alt+Left goes to the program with one pane" "$(has '^[[1;3D' "$k")" "$k"
ok "Alt+2 goes to the program with one tab" "$(has '^[2' "$k")" "$k"
ok "Ctrl+Space goes to the program" "$(has '^@' "$k")" "$k"
ok "Ctrl+PageUp goes to the program with one tab" "$(has '^[[5;5~' "$k")" "$k"

# --- tmux with the keys of Omarchy
closeall; open --dir=/tmp/k/project bash -c "tmux -L t new -s Work"
vkey ctrl+space; vkey c; sleep 0.6
ok "tmux: Ctrl+Space c makes a window" "$([ "$(tmux -L t list-windows | wc -l)" = 2 ] && echo yes)" "$(tmux -L t list-windows)"
vkey alt+1; sleep 0.4
ok "tmux: Alt+1 goes to window 1" "$(has '1' "$(tmux -L t display -p '#I')")" "$(tmux -L t display -p '#I')"
vkey alt+Return; sleep 0.6
ok "tmux: Alt+Return splits" "$([ "$(tmux -L t list-panes | wc -l)" = 2 ] && echo yes)" "$(tmux -L t list-panes)"
tmux -L t kill-server; sleep 1
ok "the window closes with its program" "$([ "$(count)" = 0 ] && echo yes)" "$(count)"

# --- command line
(setsid xdg-terminal-exec --app-id=org.omarchy.demo --title=Demo -e sh -c 'printf "%s|" "$@" > /tmp/k/args; sleep 3' _ "two words" "it's" '$HOME' &) ; sleep 2.5
ok "xdg-terminal-exec gives app id" "$(has org.omarchy.demo "$(active class)")" "$(active class)"
ok "xdg-terminal-exec gives title" "$(has Demo "$(active title)")" "$(active title)"
ok "words of -e arrive as they are" "$([ "$(cat /tmp/k/args)" = "two words|it's|\$HOME|" ] && echo yes)" "$(cat /tmp/k/args)"
sleep 2
(setsid omarchy-launch-tui btop &) >/dev/null 2>&1; sleep 3
ok "omarchy-launch-tui: btop floats under its own name" "$(has 'org.omarchy.btop true' "$(active class) $(active floating)")" "$(active class) $(active floating)"
closeall

echo "RESULT $pass ok, $fail failed"
[ "$fail" = 0 ]
