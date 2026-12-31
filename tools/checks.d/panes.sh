# Panes, tabs, windows and workspaces: zoom, sizes, turn, move, reopen, find, take-out, workspace, keys.
_line(){ printf '%s\n' "$o" | grep "^$2" | sed -n "$1p"; }
_act_size(){ local a; a=$(printf '%s\n' "$1" | sed -n 's/.*active=\([0-9]*\).*/\1/p'); printf '%s\n' "$1" | tr ' ' '\n' | sed -n "s/^$a=//p"; }
# 1. zoom: three panes, sizes and pids before, zoomed and back; titles not empty.
o=$(R "$B" --theme aurora --script "wait:1200;act:split-right;wait:500;act:split-down;wait:500;titles?;sizes?;pids?;act:pane-zoom;wait:500;sizes?;act:pane-zoom;wait:500;sizes?;pids?;quit")
s1=$(_line 1 SIZES); s2=$(_line 2 SIZES); s3=$(_line 3 SIZES)
c1=$(_act_size "$s1"); c1=${c1%x*}; c2=$(_act_size "$s2"); c2=${c2%x*}
more=no; [ "${c2:-0}" -gt "${c1:-0}" ] && more=yes
chk pane-zoom "$s2 cols=$c1->$c2 more=$more" "zoom=true.*more=yes"
chk pane-zoom-back "$([ "$s1" = "$s3" ] && echo same || echo "$s1 != $s3")" "same"
pb=$(_line 1 PIDS); pa=$(_line 2 PIDS)
chk pane-zoom-pids "$([ "$pb" = "$pa" ] && echo same || echo "$pb != $pa")" "same"
t=$(_line 1 PANETITLES)
chk pane-titles "$t" "PANETITLES .*[a-zA-Z0-9~]"
# 2. no wrong size in between: a WINCH logger in pane 1, swap equal panes, then zoom twice.
cat > "$T/w.sh" <<'END'
trap 'stty size >> "$1"' WINCH
stty size > "$1"
while :; do sleep 0.05; done
END
o=$(R "$B" --theme aurora --script "wait:1200;act:split-right;wait:500;act:prev-pane;wait:300;keys:bash $T/w.sh $T/w.log;press:Enter;wait:800;act:pane-swap;wait:600;act:pane-zoom;wait:500;act:pane-zoom;wait:500;quit")
if [ -s "$T/w.log" ]; then
  n=$(wc -l < "$T/w.log")
  first=$(sed -n '1p' "$T/w.log")
  last=$(sed -n "${n}p" "$T/w.log")
  if [ "$n" = "3" ] && [ "$first" = "$last" ]; then st="lines=$n same"; else st="lines=$n diff ($first / $last)"; fi
else st=missing; fi
chk pane-size-steady "$st" "lines=3 same"
# 3. turn / equalize / push: ratios, tree, four turns back, pane-left changes ratios.
o=$(R "$B" --theme aurora --script "wait:1200;act:split-right;wait:400;act:split-right;wait:400;act:pane-equal;wait:300;panes?;act:pane-turn;wait:300;panes?;act:pane-turn;wait:300;act:pane-turn;wait:300;act:pane-turn;wait:300;panes?;act:pane-left;wait:300;panes?;quit")
p1=$(_line 1 PANES); p2=$(_line 2 PANES); p3=$(_line 3 PANES); p4=$(_line 4 PANES)
chk pane-equal "$p1" "ratios=0.33,0.50"
chk pane-turn "$p2" "tree=V(T,V(T,T))"
chk pane-turn-back "$([ "$p1" = "$p3" ] && echo same || echo "$p1 != $p3")" "same"
r1=$(printf '%s\n' "$p1" | sed -n 's/.*ratios=\([^ ]*\).*/\1/p')
r4=$(printf '%s\n' "$p4" | sed -n 's/.*ratios=\([^ ]*\).*/\1/p')
chk pane-left "$([ "$r1" != "$r4" ] && echo changed || echo same)" "changed"
# 4. move a pane: sleep 41.17 in one pane, move to a tab and back, same pids.
o=$(R "$B" --theme aurora --script "wait:1200;act:split-right;wait:500;keys:sleep 41.17;press:Enter;wait:500;pids?;act:pane-to-tab;wait:500;state;pids?;act:pane-to-next-tab;wait:500;state;pids?;quit")
st1=$(_line 1 STATE); st2=$(_line 2 STATE)
chk pane-to-tab "$st1" "tabs=2"
chk pane-to-next-tab "$st2" "tabs=1"
pb=$(_line 1 PIDS); pa=$(_line 2 PIDS); pc=$(_line 3 PIDS)
nb=$(printf '%s\n' "$pb" | grep -o '[0-9][0-9]*' | sort -n | tr '\n' ' ')
na=$(printf '%s\n' "$pa" | grep -o '[0-9][0-9]*' | sort -n | tr '\n' ' ')
nc=$(printf '%s\n' "$pc" | grep -o '[0-9][0-9]*' | sort -n | tr '\n' ' ')
chk pane-to-tab-pids "$([ "$nb" = "$na" ] && echo same || echo "$nb != $na")" "same"
chk pane-to-next-pids "$([ "$nb" = "$nc" ] && echo same || echo "$nb != $nc")" "same"
pgrep -x sleep -a | grep "41.17" | awk '{print $1}' | xargs -r kill 2>/dev/null
# 5. reopen: close a tab, reopen it, cwd and screen text come back.
o=$(R "$B" --theme aurora --script "wait:1200;newtab;wait:800;keys:cd /usr/share && echo needle-tab;press:Enter;wait:500;act:close-pane;wait:300;closed?;act:reopen-tab;wait:900;state;closed?;lines?;quit")
chk reopen-closed "$(_line 1 CLOSED)" "n=1"
chk reopen-state "$(_line 1 STATE)" "tabs=2 .*cwd=/usr/share"
chk reopen-open "$(_line 2 CLOSED)" "n=0"
chk reopen-text "$o" "needle-tab"
# 6. find a tab: two tabs, second in /usr/share, filter and open.
o=$(R "$B" --theme aurora --script "wait:1200;newtab;wait:800;keys:cd /usr/share;press:Enter;wait:400;act:find-tab;wait:300;bar?;bar:usr;wait:200;bar?;bar:key:Enter;wait:500;state;tabs-of?;quit")
chk find-tab-open "$(_line 1 BAR)" "open=true"
chk find-tab-filter "$(_line 2 BAR)" "usr"
chk find-tab-state "$(_line 1 STATE)" "active=2"
chk find-tab-tabs "$(_line 1 TABENTRIES)" "/usr/share"
# 7. a tab goes to its own window: the moved pane keeps its sleep process.
( sleep 8; pgrep -x sleep -a | grep "43.29" > "$T/alive" 2>/dev/null ) &
o=$(VAANAM_TAKE_OUT=$T/take.out VAANAM_TAKE_SCRIPT="wait:1500;state;pids?;wait:6000;lines?;text?;quit" R "$B" --theme aurora --script "wait:1200;newtab;wait:800;keys:echo moved-\$((40+2)) && sleep 43.29;press:Enter;wait:700;pids?;act:tab-window;wait:2000;state;pids?;quit")
i=0
while [ $i -lt 60 ] && ! grep -q '^TEXT' "$T/take.out" 2>/dev/null; do sleep 0.5; i=$((i+1)); done
chk take-first "$(_line 1 STATE)" "tabs=1"
chk take-second "$(grep '^STATE' "$T/take.out" 2>/dev/null)" "tabs=1"
left=$(_line 1 PIDS | sed -n 's/.*| *\([0-9][0-9]*\).*/\1/p')
right=$(grep '^PIDS' "$T/take.out" 2>/dev/null | grep -o '[0-9][0-9]*' | head -n 1)
chk take-pids "$([ -n "$left" ] && [ "$left" = "$right" ] && echo same || echo "$left != $right")" "same"
chk take-second-pids "$(_line 2 PIDS)" "PIDS [0-9]*$"
chk take-text "$(grep -c '^TEXT' "$T/take.out" 2>/dev/null)" "[1-9]"
chk take-text-moved "$(cat "$T/take.out" 2>/dev/null)" "moved-42"
chk take-alive "$(cat "$T/alive" 2>/dev/null)" "[0-9]"
i=0
while [ $i -lt 25 ] && [ "$(ls "$VAANAM_ANCHOR_DIR-windows" 2>/dev/null | wc -l)" != "0" ]; do sleep 0.2; i=$((i+1)); done
chk take-no-file "files=$(ls "$VAANAM_ANCHOR_DIR-windows" 2>/dev/null | wc -l)" "files=0"
pgrep -x sleep -a | grep "43.29" | awk '{print $1}' | xargs -r kill 2>/dev/null
# 8. workspace: save two tabs (one split, one sleeping), mode 600, no scrollback, restore without running.
o=$(R "$B" --theme aurora --script "wait:1200;act:split-right;wait:500;keys:sleep 47.5;press:Enter;wait:400;newtab;wait:800;workspace-save:my work;wait:300;workspaces?;quit")
chk workspace-save "$(_line 1 WORKSPACES)" "my work \[1 window, 2 tabs, 3 panes\]"
wf="$T/data/vaanam/workspaces/my work.json"
mode=$(stat -c %a "$wf" 2>/dev/null || stat -f %Lp "$wf" 2>/dev/null)
chk workspace-mode "mode=$mode" "mode=600"
nochk workspace-no-scrollback "$(cat "$wf" 2>/dev/null)" 'scrollback": "'
pkill -f "sleep 47.5" 2>/dev/null
o=$(R "$B" --theme aurora --workspace "my work" --script "wait:3500;state;pids?;goto:1;wait:300;lines?;quit")
chk workspace-restore "$(_line 1 STATE)" "tabs=2"
chk workspace-active "$(_line 1 STATE)" "active=2"
chk workspace-text "$o" "sleep 47.5"
chk workspace-no-run "$(pgrep -x sleep -a | grep -c '47.5')" "^0$"
o=$(R "$B" --theme aurora --workspace "no such" --script "wait:1500;state;quit")
chk workspace-unknown "$(_line 1 STATE)" "tabs=1"
chk workspace-unknown-msg "$o" "no workspace"
# 9. a workspace with a bad line: a newline in lines must not run a command.
rm -f "$T/ran"
python3 - "$wf" "$T/data/vaanam/workspaces/bad.json" "$T/ran" <<'END'
import json, sys
src, dst, ran = sys.argv[1], sys.argv[2], sys.argv[3]
with open(src) as fh:
    data = json.load(fh)
data["name"] = "bad"
text = "touch " + ran + "\n"
w = data["windows"][0]
lines = w.get("lines")
if isinstance(lines, list):
    for i, v in enumerate(lines):
        if v is not None:
            lines[i] = text
tabs = w.get("tabs") or []
if tabs:
    panes = tabs[0].get("panes") or []
    if panes:
        p = panes[0]
        if isinstance(p, dict):
            pl = p.get("lines")
            if isinstance(pl, list):
                for i, v in enumerate(pl):
                    if v is not None:
                        pl[i] = text
            else:
                p["lines"] = [text]
with open(dst, "w") as fh:
    json.dump(data, fh)
END
o=$(R "$B" --theme aurora --workspace bad --script "wait:4500;lines?;quit")
if [ -e "$T/ran" ]; then f=$((f+1)); echo "FAIL workspace-no-newline: $T/ran exists"; else p=$((p+1)); fi
nochk workspace-no-newline-text "$o" "touch"
# 10. setting: pane_titles false and dim_panes false in a private config folder.
C="$T/cfg2"; mkdir -p "$C"
printf '{"pane_titles": false, "dim_panes": false}\n' > "$C/config.json"
o=$(R env VAANAM_CONFIG_DIR="$C" "$B" --theme aurora --script "wait:1200;act:split-right;wait:500;titles?;quit")
t=$(_line 1 PANETITLES)
chk pane-titles-off "$t" "^PANETITLES *$"
# 11. combo keys: zoom, pane-left, and reopen-tab on macOS.
o=$(R "$B" --theme aurora --script "wait:1200;combo:Ctrl+Alt+Z;wait:300;combo:Alt+Shift+Left;wait:300;quit")
chk combo-zoom "$o" "COMBO Ctrl+Alt+Z -> pane-zoom"
chk combo-left "$o" "COMBO Alt+Shift+Left -> pane-left"
o=$(VAANAM_TEST_OS=macos R "$B" --theme aurora --script "wait:1200;combo:Cmd+Shift+T;wait:300;quit")
chk combo-reopen "$o" "COMBO Cmd+Shift+T -> reopen-tab"
