# Cross-feature checks: zoom, copy mode, ctl, workspaces, relay, windows.
TG=$(mktemp -d); printf 'PS1="$ "\n' > "$TG/.bashrc"
TG_PID=
TR(){ HOME=$TG VAANAM_CONFIG_DIR=$TG XDG_DATA_HOME=$TG/data VAANAM_CTL_DIR=$TG/ctl SHELL=/bin/bash BASH_SILENCE_DEPRECATION_WARNING=1 timeout -k 5 90 "$@" 2>&1; }
tg_ctl(){ HOME=$TG VAANAM_CONFIG_DIR=$TG XDG_DATA_HOME=$TG/data VAANAM_CTL_DIR=$TG/ctl timeout -k 2 30 "$B" ctl "$@" 2>&1; }
tg_last(){ printf '%s\n' "$1" | grep "^$2" | tail -n 1; }
tg_up(){ local i=0; while [ $i -lt 75 ]; do tg_ctl ls >/dev/null 2>&1 && return 0; sleep 0.2; i=$((i+1)); done; return 1; }
tg_pane(){ tg_ctl ls 2>/dev/null | python3 -c 'import sys,json; d=json.load(sys.stdin); print([p["id"] for t in d[0]["tabs"] for p in t["panes"]][int(sys.argv[1])-1])' "$1" 2>/dev/null; }
tg_count(){ tg_ctl ls 2>/dev/null | python3 -c 'import sys,json; d=json.load(sys.stdin); print(len([p["id"] for t in d[0]["tabs"] for p in t["panes"]]))' 2>/dev/null; }
tg_seen(){ local i=0; while [ $i -lt 75 ]; do grep -q -- "$1" "$TG/out" 2>/dev/null && return 0; sleep 0.2; i=$((i+1)); done; return 1; }
tg_seen_panes(){ local i=0; while [ $i -lt 75 ]; do grep '^PANES' "$TG/out" 2>/dev/null | grep 'active=1' | grep -q 'zoom=false' && return 0; sleep 0.2; i=$((i+1)); done; return 1; }
tg_start(){ printf '%s\n' "$1" > "$TG/config.json"; rm -rf "$TG/ctl"; HOME=$TG VAANAM_CONFIG_DIR=$TG XDG_DATA_HOME=$TG/data VAANAM_CTL_DIR=$TG/ctl SHELL=/bin/bash BASH_SILENCE_DEPRECATION_WARNING=1 timeout -k 5 90 "$B" --theme aurora --no-hud --script "$2" > "$TG/out" 2>&1 & TG_PID=$!; }
tg_end(){ kill -TERM "$TG_PID" 2>/dev/null || true; wait "$TG_PID" 2>/dev/null || true; TG_OUT=$(cat "$TG/out" 2>/dev/null); }
tg_loop(){ local i=0 s=; while [ $i -lt 25 ]; do s="${s}wait:1000;panes?;"; i=$((i+1)); done; printf '%s' "$s"; }

# 1. zoom and search across panes
o=$(TR "$B" --theme aurora --script "wait:1200;act:split-right;wait:400;act:prev-pane;wait:300;feed:needle\n;wait:300;act:next-pane;wait:300;act:pane-zoom;wait:400;find:needle;findopt:a;wait:400;panes?;quit")
tg_p=$(tg_last "$o" PANES)
chk tog-zoom-search-active "$tg_p" "active=1"
chk tog-zoom-search-zoom "$tg_p" "zoom=false"

# 2. zoom and copy mode
o=$(TR "$B" --theme aurora --script "wait:1200;act:split-right;wait:400;act:pane-zoom;wait:400;act:copy-mode;wait:200;copy:k;copy?;copy:Esc;wait:200;panes?;quit")
chk tog-zoom-copy-open "$o" "COPYMODE open=true"
chk tog-zoom-copy-zoom "$(tg_last "$o" PANES)" "zoom=true"

# 3. zoom and a background pane that ends
o=$(TR "$B" --theme aurora --script "wait:1200;act:split-right;wait:400;keys:sleep 2 && exit;press:Enter;wait:300;act:prev-pane;wait:300;act:split-down;wait:400;act:pane-zoom;wait:400;panes?;wait:3500;panes?;quit")
p1=$(printf '%s\n' "$o" | grep '^PANES' | sed -n '1p')
p2=$(printf '%s\n' "$o" | grep '^PANES' | sed -n '2p')
a1=$(printf '%s\n' "$p1" | sed -n 's/.*active=\([0-9]*\).*/\1/p')
a2=$(printf '%s\n' "$p2" | sed -n 's/.*active=\([0-9]*\).*/\1/p')
chk tog-zoom-bg-n "$p2" "PANES n=2 "
chk tog-zoom-bg-zoom "$p2" "zoom=true"
chk tog-zoom-bg-active "$([ -n "$a1" ] && [ "$a1" = "$a2" ] && echo same || echo "$a1 != $a2")" "same"

# 4. tmux keys in copy mode
printf '{"key_set":"tmux"}\n' > "$TG/config.json"
o=$(TR "$B" --theme aurora --script "wait:1200;act:copy-mode;wait:200;hit:Ctrl+B;wait:200;userkeys?;hit:[;wait:300;copy?;quit")
chk tog-tmux-wait "$o" "waiting=true"
chk tog-tmux-close "$(tg_last "$o" COPYMODE)" "COPYMODE open=false"
o=$(TR "$B" --theme aurora --script "wait:1200;act:copy-mode;wait:200;hit:Ctrl+B;hit:C;wait:300;state;copy?;quit")
chk tog-tmux-tab "$o" "STATE tabs=2"
chk tog-tmux-tab-close "$(tg_last "$o" COPYMODE)" "COPYMODE open=false"
o=$(TR "$B" --theme aurora --script "wait:1200;act:split-right;wait:400;hit:Ctrl+B;hit:Z;wait:300;panes?;quit")
chk tog-tmux-zoom "$(tg_last "$o" PANES)" "zoom=true"

# 5. own keys in copy mode
printf '{"keys":{"new-tab":"F6","own":[{"key":"F7","text":"echo never"}]}}\n' > "$TG/config.json"
o=$(TR "$B" --theme aurora --script "wait:1200;act:copy-mode;wait:200;hit:F7;wait:200;copy?;copy:Esc;wait:300;text?;quit")
chk tog-own-copy-open "$o" "COPYMODE open=true"
nochk tog-own-copy-text "$o" "echo never"
o=$(TR "$B" --theme aurora --script "wait:1200;act:copy-mode;wait:200;hit:F6;wait:300;state;copy?;quit")
chk tog-own-tab "$o" "STATE tabs=2"
chk tog-own-tab-close "$(tg_last "$o" COPYMODE)" "COPYMODE open=false"

# 6. paste leaves copy mode
o=$(TR "$B" --theme aurora --script "wait:1200;keys:echo aa;press:Enter;wait:300;act:copy-mode;wait:200;copy:k;copy:0;copy:v;copy:e;copy:y;wait:300;act:copy-mode;wait:200;act:paste;wait:300;copy?;quit")
chk tog-paste-close "$(tg_last "$o" COPYMODE)" "COPYMODE open=false"

# 7. ctl focus and copy mode
L=$(tg_loop)
tg_start '{"control":"write"}' "wait:1200;act:split-right;wait:400;act:pane-zoom;wait:400;${L}quit"
tg_up
tg_seen "zoom=true"
ID=$(tg_pane 1)
o=$(tg_ctl focus --pane "$ID"); rc=$?
chk tog-ctl-focus "rc=$rc $o" "rc=0 "
tg_seen_panes
tg_end; o=$TG_OUT
tg_p=$(tg_last "$o" PANES)
chk tog-ctl-focus-active "$tg_p" "active=1"
chk tog-ctl-focus-zoom "$tg_p" "zoom=false"
tg_start '{"control":"write"}' "wait:1200;act:copy-mode;wait:200;copy?;${L}quit"
tg_up
tg_seen "COPYMODE open=true"
ID=$(tg_pane 1)
o=$(tg_ctl put --pane "$ID" "echo x"); rc=$?
chk tog-ctl-copy-refused "rc=$rc $o" "rc=3 "
chk tog-ctl-copy-msg "rc=$rc $o" "copy mode"
tg_end

# 8. workspace file and ctl open
o=$(TR "$B" --theme aurora --script "wait:1200;act:split-right;wait:400;newtab;wait:800;workspace-save:two;wait:300;quit")
WF="$TG/data/vaanam/workspaces/two.json"
tg_start '{"control":"write"}' "wait:1200;${L}quit"
tg_up
o=$(tg_ctl open "$WF"); rc=$?
chk tog-ws-open "rc=$rc $o" "rc=0 "
o=$(tg_ctl ls --json 2>/dev/null | python3 -c 'import sys,json; d=json.load(sys.stdin); print(len(d[0]["tabs"]), len([p for t in d[0]["tabs"] for p in t["panes"]]))' 2>/dev/null)
chk tog-ws-counts "$o" "^3 4$"
tg_end

# 9. tab to another window with relay on
rm -rf "$TG/run9"; mkdir -p "$TG/run9"
rm -f "$TG/out9b"
printf '{"control":"off"}\n' > "$TG/config.json"
HOME=$TG VAANAM_CONFIG_DIR=$TG XDG_DATA_HOME=$TG/data VAANAM_ANCHOR_DIR=$TG/run9 VAANAM_RELAY=1 VAANAM_TAKE_OUT="$TG/out9b" VAANAM_TAKE_SCRIPT="wait:9000;prog?;keys:echo is-\$MARK;press:Enter;wait:800;lines?;text?;quit" SHELL=/bin/bash timeout -k 5 90 "$B" --theme aurora --script "wait:1200;newtab;wait:800;keys:MARK=relay-\$((3+4));press:Enter;wait:500;act:tab-window;wait:2500;state;quit" > "$TG/out9a" 2>&1
i=0; while [ $i -lt 100 ] && ! grep -q '^TEXT' "$TG/out9b" 2>/dev/null; do sleep 0.2; i=$((i+1)); done
chk tog-relay-prog "$(grep '^PROG' "$TG/out9b" 2>/dev/null)" "PROG relay=on"
chk tog-relay-shell "$(grep '^| is-relay-7' "$TG/out9b" 2>/dev/null)" "^| is-relay-7"

# 10. tab to a window that is already there
rm -rf "$TG/run10"; mkdir -p "$TG/run10"
printf '{"control":"off"}\n' > "$TG/config.json"
L10=; i=0; while [ $i -lt 25 ]; do L10="${L10}wait:1000;state;"; i=$((i+1)); done
HOME=$TG VAANAM_CONFIG_DIR=$TG XDG_DATA_HOME=$TG/data VAANAM_ANCHOR_DIR=$TG/run10 SHELL=/bin/bash timeout -k 5 90 "$B" --theme aurora --script "wait:1200;${L10}quit" > "$TG/out10a" 2>&1 &
P10=$!
i=0; while [ $i -lt 75 ] && ! grep -q '^STATE' "$TG/out10a" 2>/dev/null; do sleep 0.2; i=$((i+1)); done
o=$(HOME=$TG VAANAM_CONFIG_DIR=$TG XDG_DATA_HOME=$TG/data VAANAM_ANCHOR_DIR=$TG/run10 SHELL=/bin/bash timeout -k 5 90 "$B" --theme aurora --script "wait:1200;newtab;wait:800;act:tab-to-window;wait:2500;state;quit" 2>&1)
chk tog-towin-b "$o" "STATE tabs=1"
i=0; while [ $i -lt 75 ] && ! grep -q 'STATE tabs=2' "$TG/out10a" 2>/dev/null; do sleep 0.2; i=$((i+1)); done
chk tog-towin-a "$(cat "$TG/out10a" 2>/dev/null)" "STATE tabs=2"
kill -TERM "$P10" 2>/dev/null || true; wait "$P10" 2>/dev/null || true

# 11. workspace with two windows
python3 - "$WF" "$TG/data/vaanam/workspaces/pair.json" <<'END'
import json, sys
with open(sys.argv[1]) as fh:
    d = json.load(fh)
d["name"] = "pair"
w = d["windows"][0]
d["windows"] = [w, json.loads(json.dumps(w))]
with open(sys.argv[2], "w") as fh:
    json.dump(d, fh)
END
o=$(TR "$B" --theme aurora --workspace pair --script "wait:5000;windows?;state;quit")
chk tog-pair-windows "$o" "WINDOWS others=1"
pids=$(pgrep -f -- "--workspace pair#1" 2>/dev/null | tr '\n' ' ')
for tg_p in $pids; do kill -TERM "$tg_p" 2>/dev/null || true; done
i=0; while [ $i -lt 25 ] && pgrep -f -- "--workspace pair#1" >/dev/null 2>&1; do sleep 0.2; i=$((i+1)); done
for tg_p in $(pgrep -f -- "--workspace pair#1" 2>/dev/null); do kill -KILL "$tg_p" 2>/dev/null || true; done

# 12. Pager from a zoomed pane and back.
printf '{}\n' > "$TG/config.json"
o=$(TR "$B" --theme aurora --script "ready;keys:seq 1 50;press:Enter;until:50;ready;act:split-right;wait:600;act:prev-pane;wait:200;act:pane-zoom;wait:300;act:scrollback-pager;wait:1500;state;keys:q;wait:1500;state;panes?;outfiles?;quit")
s1=$(printf '%s\n' "$o" | grep '^STATE' | sed -n '1p')
s2=$(printf '%s\n' "$o" | grep '^STATE' | tail -n 1)
chk tog-pager-open "$s1" "tabs=2"
chk tog-pager-quit "$s2" "tabs=1"
chk tog-pager-zoom "$(tg_last "$o" PANES)" "active=1"
chk tog-pager-zoomed "$(tg_last "$o" PANES)" "zoom=true"
chk tog-pager-file "$(tg_last "$o" OUTFILES)" "n=0"

# 13. Copy mode ends when the pager opens.
printf '{}\n' > "$TG/config.json"
o=$(TR "$B" --theme aurora --script "ready;keys:seq 1 50;press:Enter;until:50;ready;act:copy-mode;copy:k;copy?;act:scrollback-pager;wait:1500;state;copy?;quit")
c1=$(printf '%s\n' "$o" | grep '^COPYMODE' | sed -n '1p')
c2=$(printf '%s\n' "$o" | grep '^COPYMODE' | tail -n 1)
chk tog-pager-copy-open "$c1" "open=true"
chk tog-pager-copy-closed "$c2" "open=false"
chk tog-pager-copy-tab "$(tg_last "$o" STATE)" "tabs=2"

# 14. Each new action has its own key: no config.
printf '{}\n' > "$TG/config.json"
o=$(TR "$B" --theme aurora --script "ready;keys:echo hallo;press:Enter;ready;hit:Ctrl+Alt+A;wait:300;toast?;hit:Ctrl+Alt+S;wait:1300;state;quit")
chk tog-hit-teach "$o" "HIT Ctrl+Alt+A .*teach-shell"
chk tog-hit-pager "$o" "HIT Ctrl+Alt+S .*scrollback-pager"
chk tog-hit-tab "$(tg_last "$o" STATE)" "tabs=2"

# 15. Own keys with the tmux keys for the new actions.
printf '{"key_set":"tmux","keys":{"teach-shell":"F7","scrollback-pager":"F8","next-area":"F9"}}\n' > "$TG/config.json"
o=$(TR "$B" --theme aurora --script "ready;keys:echo hallo;press:Enter;ready;hit:F7;wait:300;toast?;hit:F9;wait:300;area?;hit:F9;wait:300;hit:F9;wait:300;area?;hit:F8;wait:1200;state;quit")
chk tog-own-teach "$(tg_last "$o" TOAST)" "THIS SHELL KNOWS VAANAM"
a1=$(printf '%s\n' "$o" | grep '^AREA' | sed -n '1p')
a2=$(printf '%s\n' "$o" | grep '^AREA' | tail -n 1)
chk tog-own-area-top "$a1" "AREA top"
chk tog-own-area-term "$a2" "AREA terminal"
chk tog-own-pager-tab "$(tg_last "$o" STATE)" "tabs=2"

# 16. A closed pane comes back with its profile.
printf '{"profiles":[{"name":"Work","colours":"nord"}]}\n' > "$TG/config.json"
o=$(TR "$B" --theme aurora --profile Work --script "ready;act:split-right;wait:900;act:close-pane;wait:500;act:reopen-tab;wait:1200;panes?;colours?;quit")
chk tog-profile-panes "$(tg_last "$o" PANES)" "n=2"
chk tog-profile-colours "$(tg_last "$o" COLOURS)" "name=nord from=profile"

# 17. A restart in the middle of output loses no line.
R17=$(mktemp -d)
mkdir -p "$R17/run"
printf 'PS1="$ "\n' > "$R17/.bashrc"
cp "$B" "$R17/vaanam-live"
printf '{"restore_lines":10000}\n' > "$R17/config.json"
cat > "$R17/c.sh" <<'END'
i=0; while [ $i -lt 4000 ]; do echo tick-$i; i=$((i+1)); [ $((i%4)) = 0 ] && sleep 0.01; done; echo COUNT-END; sleep 40
END
( cd "$R17" && HOME=$R17 VAANAM_CONFIG_DIR=$R17 XDG_DATA_HOME=$R17/data VAANAM_ANCHOR_DIR=$R17/run VAANAM_RESTORE=1 SHELL=/bin/bash timeout -k 5 60 "$R17/vaanam-live" --theme aurora --script "wait:1500;keys:bash c.sh;press:Enter;wait:3000;update:restart:99.0.0;act:update;wait:9000" > /dev/null 2>&1 )
w17=
i=0; while [ $i -lt 125 ]; do w17=$(pgrep -f "^$R17/vaanam-live\$" 2>/dev/null | sort -n | head -n 1); [ -n "$w17" ] && break; sleep 0.2; i=$((i+1)); done
sleep 14
[ -n "$w17" ] && kill -TERM "$w17" 2>/dev/null || true
i=0; while [ $i -lt 25 ] && [ -n "$w17" ] && kill -0 "$w17" 2>/dev/null; do sleep 0.2; i=$((i+1)); done
o=$(python3 - "$R17" <<'END'
import json, os, re, sys
root = sys.argv[1]
best = ""
def walk(v):
    global best
    if isinstance(v, str):
        if "tick-" in v and len(v) > len(best):
            best = v
    elif isinstance(v, dict):
        for x in v.values():
            walk(x)
    elif isinstance(v, list):
        for x in v:
            walk(x)
for dirpath, dirnames, filenames in os.walk(root):
    for fn in filenames:
        if "session" in fn and fn.endswith(".json"):
            try:
                with open(os.path.join(dirpath, fn)) as fh:
                    walk(json.load(fh))
            except Exception:
                pass
missing = 0
for n in range(4000):
    if not re.search(r"(?<![0-9])tick-%d(?![0-9])" % n, best):
        missing += 1
end = "yes" if "COUNT-END" in best else "no"
print("missing=%d end=%s" % (missing, end))
END
)
chk tog-restart-lines "$o" "missing=0 end=yes"
rm -rf "$R17"

# 18. Less motion and the early start: the sky is drawn although it stands still.
printf '{"reduce_motion":"on"}\n' > "$TG/config.json"
o=$(TR "$B" --theme aurora --script "ready;wait:2500;calm?;quit")
chk tog-calm-still "$(tg_last "$o" CALM)" "CALM still=true"

# 19. A tab with a session log.
printf '{"session_log":true}\n' > "$TG/config.json"
o=$(TR "$B" --theme aurora --script "ready;keys:echo log-one;press:Enter;until:log-one;ready;wait:500;tabs?;log?;quit")
chk tog-log-tab "$(tg_last "$o" TABS)" " log"
chk tog-log-on "$(tg_last "$o" LOG)" "on=true"
f19=$(find "$TG/data/vaanam" -type f -name '*tab1*' -exec grep -l -- "log-one" {} + 2>/dev/null | head -n 1)
chk tog-log-file "file=$f19" "tab1"

rm -rf "$TG"
