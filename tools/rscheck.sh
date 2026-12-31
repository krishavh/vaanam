#!/bin/bash
# Scripted checks of the Rust window (rust/app). Opens real windows; the keyboard is locked for them.
# Use: bash tools/rscheck.sh        (build first: cd rust/app && cargo build --release)
# Works on a locked screen too (no pictures are taken). Prints one RESULT line; FAIL lines name the check.
cd "$(dirname "$0")/.." || exit 2
B="$PWD/rust/app/target/release/vaanam-rs"
REPO="$PWD"
[ -x "$B" ] || { echo "no binary: build rust/app first"; exit 2; }
# About 10 minutes of windows that open and close: only when you say so, or on a private headless screen.
case "${WAYLAND_DISPLAY:-}" in wayland-[0-9]*) [ -n "${RSCHECK_HERE:-}" ] || { echo "This opens about 100 windows on YOUR screen. Run it with RSCHECK_HERE=1, or see docs/TESTING.md for a private screen."; exit 2; };; esac
# macOS has no `timeout` command: use the one of coreutils, else perl.
command -v timeout >/dev/null 2>&1 || timeout(){ [ "$1" = -k ] && shift 2; if command -v gtimeout >/dev/null 2>&1; then gtimeout "$@"; else perl -e 'alarm shift; exec @ARGV or exit 127' "$@"; fi; }
# A test window must never take the shells that a real window left behind.
export VAANAM_ANCHOR_DIR; VAANAM_ANCHOR_DIR=$(mktemp -d)
TMPDIR=$(mktemp -d "${TMPDIR:-/tmp}/vaanam-rscheck.XXXXXX"); export TMPDIR
OWNPIPE=
trap '[ -n "$OWNPIPE" ] && kill "$OWNPIPE" 2>/dev/null; cd /; rm -rf "$TMPDIR" "$VAANAM_ANCHOR_DIR"' EXIT
T=$(mktemp -d); printf 'echo vaanam-ghost-ok\n' > "$T/.bash_history"; cd "$T" || exit 2
# The private test screen has no PipeWire: the desktop portal then waits 75 s for it at some requests.
# Start one of our own for the whole run, only on that screen and only when no PipeWire socket is there.
case "${WAYLAND_DISPLAY##*/}" in
  vaanam-test*)
    if [ -n "${XDG_RUNTIME_DIR:-}" ] && [ ! -e "$XDG_RUNTIME_DIR/pipewire-0" ] && command -v pipewire >/dev/null 2>&1; then
      case "$XDG_RUNTIME_DIR" in
        /run/user/*) ;;
        *)
          ( setsid sh -c 'echo $$ >"$1"; exec pipewire' _ "$T/.pipewire.pid" >/dev/null 2>&1 & )
          i=0; while [ "$i" -lt 15 ]; do [ -S "$XDG_RUNTIME_DIR/pipewire-0" ] && break; sleep 0.2; i=$((i+1)); done
          if [ -S "$XDG_RUNTIME_DIR/pipewire-0" ] && [ -s "$T/.pipewire.pid" ]; then
            OWNPIPE=$(cat "$T/.pipewire.pid")
          fi
          ;;
      esac
    fi
    ;;
esac
R(){ HOME=$T VAANAM_CONFIG_DIR=$T XDG_DATA_HOME=$T/data SHELL=/bin/bash BASH_SILENCE_DEPRECATION_WARNING=1 timeout -k 5 90 "$@" 2>&1; local rc=$?; if [ $rc -ge 124 ]; then echo "rc=$rc: $*" | cut -c1-400 >> "$T/.crashes"; fi; return 0; }
p=0; f=0
chk(){ if echo "$2" | grep -q -- "$3"; then p=$((p+1)); else f=$((f+1)); echo "FAIL $1: wanted '$3'; last lines: $(echo "$2" | tail -2 | cut -c1-220)"; fi; }
# nochk NAME OUTPUT PATTERN: passes when the pattern is NOT in the output.
nochk(){ if echo "$2" | grep -q -- "$3"; then f=$((f+1)); echo "FAIL $1: not wanted '$3': $(echo "$2" | grep -m1 -- "$3" | cut -c1-220)"; else p=$((p+1)); fi; }
# seen FILE PATTERN [SECONDS]: wait until grep finds PATTERN in FILE (default 15 s).
seen(){ local file=$1 pat=$2 secs=${3:-15} i=0; while [ "$i" -lt $((secs*5)) ]; do grep -q -- "$pat" "$file" 2>/dev/null && return 0; sleep 0.2; i=$((i+1)); done; return 1; }
o=$(R "$B" --self-test); chk selftest "$o" "SELFTEST \([0-9][0-9]*\)/\1$"; chk keys-table "$o" "KEYS table OK"; chk nl-table "$o" "NL OK"
o=$(R "$B" --theme aurora --script "ready;ghost;keys:echo vaa;wait:400;ghost;press:Tab;wait:400;ghost;quit")
chk ghost "$o" "typed=echo vaa suffix=nam-ghost-ok why=ok cap=ok"; chk ghost-tab "$o" "typed=echo vaanam-ghost-ok"
o=$(R "$B" --theme aurora --exec "sleep 1.5; exec bash" --script "wait:300;keys:ec;wait:2500;ghost;keys:ho vaa;wait:500;ghost;quit")
chk early-keys "$o" "typed=echo vaa suffix=nam-ghost-ok why=ok cap=ok-typed-ahead"
o=$(R "$B" --theme aurora --exec "sleep 1.2; exec bash --norc" --script "wait:2500;ghost;keys:echo vaa;wait:500;ghost;quit")
chk slow-rc "$o" "visible=true typed=echo vaa"
o=$(R "$B" --theme aurora --script "ready;keys:echo vaa;wait:400;press:CtrlU;wait:300;ghost;quit"); chk ctrl-u "$o" "typed=- "
o=$(R "$B" --theme aurora --script "ready;keys:who is using port 8080;wait:700;nl?;press:CtrlEnter;wait:500;ghost;quit")
chk nl-hint "$o" "NL shown=true kind=command cmd=sudo ss -ltnp"; chk nl-take "$o" "typed=sudo ss -ltnp"
o=$(R "$B" --theme aurora --script "wait:1500;keys:shortcuts;wait:500;press:Enter;wait:500;keys?;quit"); chk shortcuts-enter "$o" "KEYS open=true"
o=$(R "$B" --theme aurora --script "wait:1200;shortcuts;wait:300;filter:split;wait:200;keys?;press:Down;keys?;press:Enter;wait:500;keys?;panes?;quit")
chk overlay-sel "$o" "sel=split-down"; chk overlay-run "$o" "KEYS open=false"; chk overlay-ran "$o" "PANES n=2 active=2 tree=V(T,T)"
o=$(R "$B" --theme aurora --script "wait:3500;hud?;act:toggle-hud;wait:300;hud?;quit"); chk hud "$o" "HUD shown=true seq=[1-9]"; chk hud-off "$o" "HUD shown=false"
o=$(R "$B" --theme aurora --script "wait:1200;act:split-right;wait:500;act:split-down;wait:500;panes?;act:close-pane;wait:300;act:close-pane;wait:300;panes?;state;quit")
chk panes3 "$o" "PANES n=3 active=3 tree=H(T,V(T,T))"; chk panes1 "$o" "panes=1"
o=$(R "$B" --theme aurora --script "newtab;wait:300;state;sky:ember;state;quit"); chk tabs "$o" "STATE tabs=2"; chk sky "$o" "theme=ember"
o=$(R "$B" --theme aurora --script "wait:1200;focus?;act:focus-start-15;wait:1500;focus?;hud?;act:focus-jot:buy milk;wait:300;act:focus-break;wait:1200;focus?;act:focus-break;wait:500;focus?;act:focus-stop;wait:300;focus?;hud?;quit")
chk focus-sprint "$o" "state=sprint remaining=89[0-9].*shape=pill"; chk focus-break "$o" "state=break.*shape=card"
chk focus-back "$o" "state=sprint.*shape=pill time=1[45]:.. text=\"Focus\""; chk focus-off "$o" "state=off.*hud=true.*shape=hidden"
chk focus-jot "$(cat "$T/data/vaanam/parking-lot.md" 2>&1)" "buy milk"
o=$(R "$B" --theme aurora --exec "sleep 30" --script "wait:1200;act:close-pane;wait:200;toast?;state;quit")
chk guard "$o" "TOAST shown=true text=\"SLEEP IS RUNNING"; chk guard-kept "$o" "STATE tabs=1"
o=$(R "$B" --theme aurora --script "wait:1200;newtab;wait:500;act:close-pane;wait:300;toast?;state;quit"); chk no-guard "$o" "TOAST shown=false"; chk no-guard-closed "$o" "STATE tabs=1"
o=$(R "$B" --theme aurora --script "wait:1200;keys:echo needle-one;press:Enter;wait:300;keys:echo hay;press:Enter;wait:300;find:needle;wait:200;find?;press:Enter;find?;find:zzzz;wait:200;find?;press:Esc;wait:200;find?;quit")
chk find-open "$o" 'FIND open=true text="needle" status="2 of 2"'; chk find-none "$o" 'text="zzzz" status="no match"'; chk find-closed "$o" "FIND open=false"
o=$(R env -u VAANAM_AI_URL -u OPENAI_BASE_URL "$B" --theme aurora --script "wait:1200;ask:list files;wait:800;ask?;press:Esc;wait:200;ask?;quit")
chk ai-off "$o" 'mode=ask.*error="AI is off'; chk ai-closed "$o" "ASK open=false"
# The real AI answer needs an endpoint: VAANAM_AI_URL=http://host:port/v1 bash tools/rscheck.sh
if [ -n "$VAANAM_AI_URL" ]; then
  o=$(R "$B" --theme aurora --script "wait:1200;ask:show the five biggest files in this folder;wait:12000;ask?;press:Enter;wait:500;ghost;quit")
  chk ai-command "$o" 'command="[a-z]'; chk ai-on-line "$o" "GHOST .*typed=[a-z]"
fi
printf 'Host alpha\n  HostName 10.0.0.1\n  User pi\n\nHost beta\n  HostName beta.example\n\nHost *\n  ServerAliveInterval 30\n' > "$T/sshcfg"
printf '{"ssh": {"command": "echo SSH-WOULD-RUN"}}' > "$T/config.json"
o=$(VAANAM_SSH_CONFIG=$T/sshcfg R "$B" --theme aurora --script "wait:1200;ssh;wait:300;ssh?;ssh:be;wait:200;ssh?;press:Enter;wait:1200;ssh?;state;quit")
chk ssh-list "$o" 'SSH open=true rows=2 sel=alpha'; chk ssh-filter "$o" 'rows=1 sel=beta filter="be"'; chk ssh-tab "$o" "STATE tabs=2"
o=$(VAANAM_SSH_CONFIG=$T/sshcfg R "$B" --theme aurora --script "wait:1200;ssh;wait:300;ssh?;press:Esc;wait:200;ssh?;quit"); chk ssh-recent "$o" "rows=2 sel=beta"; chk ssh-esc "$o" "SSH open=false"
rm -f "$T/config.json"
o=$(R "$B" --theme aurora --script "wait:1500;act:split-right;wait:600;act:split-down;wait:600;act:close-pane;wait:400;act:close-pane;wait:400;panes?;quit")
chk panes-back "$o" "PANES n=1"; nochk panes-no-gtk-warning "$o" "Gtk-WARNING\|Gtk-CRITICAL\|GLib-GObject-CRITICAL"
o=$(R "$B" --theme aurora --script "wait:1200;act:zen;wait:300;state;toast?;act:zen;wait:300;state;quit")
chk zen-on "$o" "zen=true"; chk zen-toast "$o" 'text="ZEN '; chk zen-off "$o" "zen=false"
rm -f "$T/bc.txt"
o=$(R "$B" --theme aurora --script "wait:1200;act:broadcast;toast?;act:split-right;wait:900;act:broadcast;wait:200;panes?;keys:echo bc >> $T/bc.txt;press:Enter;wait:700;act:broadcast;wait:200;keys:echo solo >> $T/bc.txt;press:Enter;wait:600;quit")
chk broadcast-needs-2 "$o" "BROADCAST NEEDS 2 PANES"; chk broadcast-on "$o" "broadcast=true"
chk broadcast-both "$(tr '\n' ' ' < "$T/bc.txt")" "^bc bc solo $"
o=$(VAANAM_FIRST_RUN=1 R "$B" --theme aurora --script "wait:3300;toast?;quit"); chk first-run-hint "$o" 'TOAST shown=true text="F1 '
rm -f "$T/data/vaanam/coach.json"   # the coach limits tips to 3 in 10 minutes: start clean
o=$(R "$B" --theme aurora --script "wait:1200;actvia:overlay:toggle-hud;wait:300;toast?;actvia:overlay:toggle-hud;wait:300;coach?;actvia:key:next-sky;actvia:key:next-sky;actvia:key:next-sky;coach?;quit")
chk coach-tip "$o" 'text="NEXT TIME  ·  CTRL+SHIFT+H'; chk coach-once "$o" "COACH enabled=true tips=1 learned=0"; chk coach-learned "$o" "learned=1 known=next-sky"
rm -f "$T/data/vaanam/coach.json"
o=$(R "$B" --theme aurora --script "wait:1200;shortcuts;wait:300;filter:split right;wait:300;press:Enter;wait:500;toast?;panes?;quit"); chk coach-overlay "$o" 'NEXT TIME  ·  CTRL+SHIFT+D'
rm -f "$T/session.json"
o=$(VAANAM_RESTORE=1 R "$B" --theme aurora --script "wait:1200;keys:cd /tmp;press:Enter;wait:500;act:new-tab;wait:900;quit")
o=$(VAANAM_RESTORE=1 R "$B" --theme aurora --script "wait:1800;state;quit"); chk session-restore "$o" "STATE tabs=2 .*cwd=/tmp"
rm -f "$T/session.json"; o=$(R "$B" --theme aurora --script "wait:1000;act:new-tab;wait:500;quit"); chk session-not-in-tests "$(ls "$T/session.json" 2>&1)" "No such file"
o=$(R "$B" --theme aurora --script "wait:1200;act:palette;wait:300;bar?;act:palette;wait:300;bar?;quit"); chk palette-open "$o" "OMNI open=true"; chk palette-close "$o" "OMNI open=false"
o=$(R "$B" --theme aurora --script "wait:1200;shortcuts;wait:300;keys?;quit"); chk shortcuts-open "$o" "KEYS open=true"
o=$(VAANAM_NEW_WINDOW_DRY=1 R "$B" --theme aurora --script "wait:1200;keys:cd /tmp;press:Enter;wait:500;act:new-window;wait:200;quit"); chk new-window "$o" "NEW-WINDOW exe=.*vaanam-rs cwd=/tmp"
o=$(VAANAM_OPEN_DRY=1 R "$B" --theme aurora --script "wait:1200;act:open-link;wait:200;toast?;keys:echo see https://example.com/a?b=1, ok;press:Enter;wait:500;act:open-link;wait:200;toast?;quit")
chk open-link-none "$o" "NO LINK ON SCREEN"; chk open-link "$o" "OPEN-LINK https://example.com/a?b=1$"
o=$(R "$B" --no-sky --exec "exit 3" --seconds 2); chk early-exit "$o" "child exited after"
o=$(R "$B" --nl "install codex"); chk nl-install "$o" "npm install -g @openai/codex"
o=$(R "$B" --nl "ls -la"); chk nl-not-a-request "$o" "NL none"
o=$(VAANAM_ROUTER=off R "$B" --nl "what is eating my disk"); chk model-off "$o" "NL none"
# Read all of it first: `grep -q` would close the pipe while the program still writes.
o=$(R "$B" --self-test); if echo "$o" | grep -q "^MODEL on"; then o=$(R "$B" --nl "what is eating my disk"); chk model "$o" "NL source=model"; else echo "note: on-device model not found, model check skipped"; fi
o=$(VAANAM_TEST_OS=macos R "$B" --nl "who is using port 8080"); chk mac-nl "$o" "lsof -nP -iTCP:8080"
o=$(VAANAM_TEST_OS=macos R "$B" --theme aurora --script "wait:500;combo:Cmd+D;panes?;combo:Cmd+Shift+D;panes?;combo:Cmd+];panes?;combo:Alt+Right;quit")
chk mac-limit "$o" "open-file limit"; chk mac-split "$o" "COMBO Cmd+D -> split-right"; chk mac-split-down "$o" "PANES n=3"; chk mac-next "$o" "COMBO Cmd+] -> next-pane"; chk mac-alt "$o" "COMBO Alt+Right -> ghost-word"
# top bar, risk gate, command-line doors (2026-12-20)
o=$(R "$B" --theme aurora --script "wait:1200;topbar?;act:next-sky;wait:300;topbar?;act:zen;wait:300;topbar?;act:zen;wait:300;topbar?;state;quit")
chk topbar "$o" 'TOPBAR shown=true sky="A U R O R A" buttons=kolam,ssh,voice,palette,starmap,next-sky,toggle-hud,update'; chk topbar-zen "$o" "TOPBAR shown=false"; chk topbar-back "$o" "strip_visible=true .*zen=false"
# `git reset --hard` outside a repository is harmless if the gate ever fails. The `touch` after `||` shows whether the line ran (no `;` in a script step).
o=$(R "$B" --theme aurora --script "wait:1500;keys:git reset --hard || touch risk-ran.txt;wait:500;press:Enter;wait:600;risk?;toast?;quit")
chk risk-hold "$o" "RISK held=1 last=git-destroy"; chk risk-toast "$o" "ENTER AGAIN TO RUN"
if [ -e "$T/risk-ran.txt" ]; then f=$((f+1)); echo "FAIL risk-held-line-ran: the held line ran after ONE Enter"; else p=$((p+1)); fi
o=$(R "$B" --theme aurora --script "wait:1500;keys:git reset --hard || touch risk-ran.txt;wait:500;press:Enter;wait:500;press:Enter;wait:900;risk?;keys:echo fine;wait:300;press:Enter;wait:400;risk?;quit")
if [ -e "$T/risk-ran.txt" ]; then p=$((p+1)); else f=$((f+1)); echo "FAIL risk-second-enter: the line did not run after the second Enter"; fi
nochk risk-plain "$o" "RISK held=2"; rm -f "$T/risk-ran.txt"
mkdir -p "$T/.config/kitty"; printf 'font_family Fira Code\nfont_size 14.0\nscrollback_lines 20000\n' > "$T/.config/kitty/kitty.conf"
o=$(R "$B" --discover); chk discover "$o" "kitty"; chk discover-font "$o" "Fira Code"
o=$(R "$B" --import-terminals); chk import "$o" "set font = Fira Code (from kitty)"; o=$(R "$B" --import-terminals); chk import-again "$o" "kept font"
rm -f "$T/config.json" "$T/config.json.bak"; rm -rf "$T/.config/kitty"
o=$(R "$B" --decide-run "rm -rf /"); chk decide-run "$o" "confirm rm-root"; o=$(R "$B" --decide-run "ls -la"); chk decide-allow "$o" "^allow"
o=$(R "$B" --decide '{"kind":"paste","text":"a\nb\n","at_prompt":true}'); chk decide-json "$o" '"rule":"paste-multiline"'
# live config reload: the file changes while the window is open
rm -f "$T/config.json"
( sleep 3; printf '{"font_scale": 1.3, "scrollback": 4242, "cursor_shape": "block"}\n' > "$T/config.json.new"; mv "$T/config.json.new" "$T/config.json" ) &
o=$(R "$B" --theme aurora --script "wait:1200;cfg?;wait:3600;cfg?;toast?;quit"); wait
chk reload "$o" "scale=1.30 scrollback=4242 cursor=block"; chk reload-count "$o" "reloads=1"; chk reload-toast "$o" "CONFIG RELOADED"
( sleep 3; printf '{"font_scale": 1.9, bad' > "$T/config.json" ) &
o=$(R "$B" --theme aurora --script "wait:1200;cfg?;wait:3600;cfg?;toast?;quit"); wait
chk reload-bad-kept "$o" "scale=1.30 scrollback=4242"; chk reload-bad-toast "$o" "CONFIG NOT VALID"; nochk reload-bad "$o" "scale=1.90"
rm -f "$T/config.json"
# voice without a microphone: the `say:` step gives the sentence straight to the intent rules
o=$(R "$B" --theme aurora --script "wait:1200;voice?;say:split right;wait:500;panes?;say:new tab;wait:400;state;say:switch to ember;wait:400;state;voice?;quit")
chk voice-state "$o" "VOICE enabled=true"; chk voice-split "$o" "PANES n=2"; chk voice-tab "$o" "STATE tabs=2"; chk voice-theme "$o" "theme=ember"; chk voice-last "$o" 'last=switch to ember'
o=$(R "$B" --theme aurora --script "wait:1500;say:who is using port 8080;wait:900;ghost;risk?;quit")
chk voice-nl-typed "$o" "typed=sudo ss -ltnp"; chk voice-no-enter "$o" "RISK held=0"
o=$(R "$B" --theme aurora --script "wait:1200;say:;wait:300;toast?;say:please sing a song about turnips;wait:600;toast?;quit"); chk voice-nothing "$o" "I HEARD NOTHING"
# voice with a stand-in AI server: a spoken answer, a spoken yes, and the limits
python3 "$REPO/tools/fakeai.py" 18097 >/dev/null 2>&1 &
FAKEAI=$!
for _ in 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15; do
  python3 -c "import urllib.request;urllib.request.urlopen('http://127.0.0.1:18097/v1/models',timeout=1)" 2>/dev/null && break
  sleep 0.2
done
printf '{"voice": {"speak": false}}\n' > "$T/config.json"
o=$(VAANAM_AI_URL=http://127.0.0.1:18097/v1 R "$B" --theme aurora --script "wait:1200;say:please say hello;wait:1500;voice?;say:run it;wait:900;lines?;quit")
chk voice-answer "$o" "pending=echo vaanam-voice-ran careful=false"; chk voice-run "$o" "^| vaanam-voice-ran"
o=$(VAANAM_AI_URL=http://127.0.0.1:18097/v1 R "$B" --theme aurora --script "wait:1200;say:remove the build folder;wait:1500;voice?;say:yes, do it;wait:500;toast?;voice?;say:cancel that;wait:300;voice?;quit")
chk voice-careful "$o" "careful=true"; chk voice-needs-key "$o" "NEEDS THE ENTER KEY"; chk voice-needs-key-intent "$o" "intent=NeedsKey"; chk voice-cancel "$o" "pending=- "
o=$(VAANAM_AI_URL=http://127.0.0.1:18097/v1 R "$B" --theme aurora --script "wait:1200;say:what is a kolam;wait:1500;ask?;quit")
chk voice-note "$o" "ASK open=true"
o=$(VAANAM_AI_URL=http://127.0.0.1:18097/v1 R "$B" --theme aurora --script "wait:1200;say:please fail;wait:2500;ask?;quit")
chk voice-error "$o" "fake failure"
o=$(VAANAM_AI_URL=http://127.0.0.1:18097/v1 R "$B" --theme aurora --script "wait:1200;keys:less /etc/services;press:Enter;wait:900;say:please say hello;wait:1500;toast?;quit")
chk voice-program "$o" "A PROGRAM IS RUNNING"
o=$(VAANAM_AI_URL=http://127.0.0.1:18097/v1 R "$B" --theme aurora --script "wait:1200;keys:sleep 3;press:Enter;wait:600;say:tell me when this is done;wait:3600;toast?;quit")
chk voice-tell "$o" "It worked"
o=$(VAANAM_AI_URL=http://127.0.0.1:18097/v1 R "$B" --theme aurora --script "wait:1200;keys:ls /nope;press:Enter;wait:900;say:did it work;wait:300;toast?;quit")
chk voice-didit "$o" "failed with code 2"
o=$(R "$B" --theme aurora --script "wait:1200;say:Blit right.;wait:500;panes?;quit")
chk voice-misheard "$o" "PANES n=2"
rm -f "$T/config.json"
kill "$FAKEAI" 2>/dev/null
# voice cancel with a fake recorder (`sleep`), so the check never opens the microphone
printf '{"voice": {"record_command": "sleep 30"}}\n' > "$T/config.json"
o=$(R "$B" --theme aurora --script "wait:1200;act:voice;wait:900;voice?;press:Esc;wait:500;voice?;quit"); rm -f "$T/config.json"
chk voice-listening "$o" "state=listening"; chk voice-esc-cancel "$o" "state=idle"
# persistence step 1: a second start brings back tabs, splits and the screen text
rm -f "$T/session.json" "$T/config.json"
o=$(R env VAANAM_RESTORE=1 "$B" --theme aurora --script "wait:1500;act:split-right;wait:500;act:new-tab;wait:600;keys:echo MARK-7;press:Enter;wait:500;save;session?;quit")
chk session-save "$o" "SAVE ok"; chk session-first "$o" "SESSION restored=false tabs=2 panes=2,1"
if grep -q '"version": 2' "$T/session.json" 2>/dev/null && grep -q "MARK-7" "$T/session.json"; then p=$((p+1)); else f=$((f+1)); echo "FAIL session-file: no version 2 file with the screen text"; fi
if [ "$(stat -c %a "$T/session.json" 2>/dev/null || stat -f %Lp "$T/session.json" 2>/dev/null)" = "600" ]; then p=$((p+1)); else f=$((f+1)); echo "FAIL session-mode: session.json is not mode 600"; fi
o=$(R env VAANAM_RESTORE=1 "$B" --theme aurora --script "wait:1800;session?;toast?;lines?;quit")
chk session-restore "$o" "SESSION restored=true tabs=2 panes=2,1"; chk session-text "$o" "MARK-7"; chk session-banner "$o" "restored"
rm -f "$T/session.json"
o=$(R env VAANAM_RESTORE=1 "$B" --theme aurora --script "wait:1500;act:split-down;wait:500;act:split-right;wait:500;keys:echo PANE-3;press:Enter;wait:400;save;panes?;quit"); chk session-nested-save "$o" "tree=V(T,H(T,T))"
o=$(R env VAANAM_RESTORE=1 "$B" --theme aurora --script "wait:1800;session?;panes?;lines?;quit"); chk session-nested "$o" "n=3 active=3 tree=V(T,H(T,T))"; chk session-nested-text "$o" "PANE-3"
# a third and a fourth start must not stack banners (each start saves on quit)
R env VAANAM_RESTORE=1 "$B" --theme aurora --script "wait:1800;quit" >/dev/null
o=$(R env VAANAM_RESTORE=1 "$B" --theme aurora --script "wait:1800;lines?;quit")
n=$(echo "$o" | sed -n '/LINES pane=3/,$p' | grep -c "restored ·"); if [ "$n" = "1" ]; then p=$((p+1)); else f=$((f+1)); echo "FAIL session-banner-once: $n banners in pane 3 after 4 starts"; fi
o=$(R "$B" --theme aurora --script "wait:1200;session?;quit"); chk session-script-off "$o" "SESSION restored=false tabs=1"
rm -f "$T/session.json"
# macOS text keys (Option+Left/Right word, Cmd+Left/Right line, Option/Cmd+Backspace)
o=$(VAANAM_TEST_OS=macos R "$B" --theme aurora --script "wait:1500;state;keys:echo one two;wait:300;textkey:alt+left;wait:300;keys:X;press:Enter;wait:600;textkey:alt+up;lines?;quit")
chk mac-keys-state "$o" "mac_text_keys=true"
chk mac-word-left "$o" "TEXTKEY alt+left handled=true"
chk mac-word-left-line "$o" "^| one Xtwo"
chk mac-key-other "$o" "TEXTKEY alt+up handled=false"
o=$(VAANAM_TEST_OS=macos R "$B" --theme aurora --script "wait:1500;keys:two three;wait:200;textkey:cmd+left;wait:200;keys:echo one-;wait:200;textkey:cmd+right;wait:200;keys:-four five;wait:200;textkey:alt+backspace;wait:200;press:Enter;wait:600;keys:zzz;wait:200;textkey:cmd+backspace;wait:200;keys:echo line-clear-ok;press:Enter;wait:600;lines?;quit")
chk mac-line-start-end "$o" "^| one-two three-four"
chk mac-line-delete "$o" "^| line-clear-ok"
nochk mac-line-delete-clean "$o" "zzz"
o=$(R "$B" --theme aurora --script "wait:1500;keys:echo one two;wait:300;textkey:alt+left;wait:300;keys:X;press:Enter;wait:600;lines?;quit")
chk linux-textkey-off "$o" "TEXTKEY alt+left handled=false"
chk linux-textkey-line "$o" "^| one twoX"
printf '{"mac_text_keys": false}\n' > "$T/config.json"
o=$(VAANAM_TEST_OS=macos R "$B" --theme aurora --script "wait:1500;state;textkey:alt+left;quit")
chk mac-keys-off-state "$o" "mac_text_keys=false"
chk mac-keys-off "$o" "TEXTKEY alt+left handled=false"
rm -f "$T/config.json"
o=$(VAANAM_TEST_OS=macos R "$B" --nl "battery status"); chk mac-nl-battery "$o" "cmd=pmset -g batt"
o=$(R "$B" --nl "battery status"); chk linux-nl-battery "$o" "cmd=upower -i"
o=$(R "$B" --decide-run "diskutil zeroDisk /dev/disk4"); chk risk-mac-disk "$o" "confirm disk-format"
o=$(R "$B" --decide-run "sudo csrutil disable"); chk risk-mac-sip "$o" "confirm mac-protection"
o=$(R "$B" --decide-run "rm -rf ~/Library/Caches/com.example.app"); chk risk-mac-cache-ok "$o" "^allow"
# command log, badges, fix-it, next step, sky moments, star map, one bar, calculator, drop/paste, menu, jump
o=$(R "$B" --theme aurora --script "wait:1800;keys:echo hi;press:Enter;wait:400;keys:cat nope-x;press:Enter;wait:500;keys:sleep 1;press:Enter;wait:1500;cmds?;badges?;lastout?;lines?;quit")
chk cmds-active "$o" "CMDS active=true n=3"; chk cmds-exit "$o" "exit=1 row=.* cat nope-x"; chk cmds-badge "$o" "BADGES total=[12] .*exit 1"; nochk cmds-clean "$o" "_vaanam_"
o=$(VAANAM_SHELL_INTEGRATION=0 R "$B" --theme aurora --script "wait:1800;keys:echo hi;press:Enter;wait:400;cmds?;quit"); chk cmds-off "$o" "CMDS active=false n=0"
o=$(VAANAM_TEST_FLOW=1 R "$B" --theme aurora --script "wait:1800;keys:gti status;press:Enter;wait:1200;offer?;press:Tab;wait:400;ghost;quit")
chk fix-offer "$o" "OFFER git status .*fix=true"; chk fix-take "$o" "typed=git status"
o=$(printf 'bash: gti: command not found' | R "$B" --fix "gti status" --exit 127); chk fix-cli "$o" "^git status"
o=$(printf 'Did you mean `x; touch /tmp/owned`?' | R "$B" --fix "foo build" --exit 1); chk fix-hostile "$o" "^-"
if command -v git >/dev/null 2>&1; then
  mkdir -p "$T/gp"; (cd "$T/gp" && git init -q . && echo x > a.txt)
  o=$(VAANAM_TEST_FLOW=1 R "$B" --theme aurora --script "wait:1800;keys:cd gp;press:Enter;wait:500;keys:git add a.txt;press:Enter;wait:900;offer?;quit")
  chk next-step "$o" "OFFER git commit -m .*next"
else echo "note: git not found, next-step check skipped"; fi
o=$(R "$B" --theme aurora --script "wait:1500;moment:meteor;moment:freeze;wait:200;moments?;moment:thaw;moment:moon:0.5;wait:1500;moments?;quit")
chk sky-meteor "$o" "meteors=1"; chk sky-moon "$o" "moon=0\.[45]"
o=$(VAANAM_TEST_STARS=1 R "$B" --theme aurora --script "wait:1500;stars;wait:900;stars?;stars:filter:git;stars?;stars:key:Esc;stars?;stars:key:Enter;wait:400;stars?;ghost;quit")
chk stars-open "$o" "STARS open=true n=60 shown=60"; chk stars-filter "$o" "shown=24 .*filter=\"git\""; chk stars-taken "$o" "STARS open=false"; chk stars-line "$o" "typed=git push"
o=$(VAANAM_TEST_STARS=1 R "$B" --theme aurora --script "wait:2500;daysky?;quit"); chk day-sky "$o" "DAYSKY on=true stars=60 .*draws=[12]"
o=$(VAANAM_TEST_FLOW=1 VAANAM_TEST_RECAP=1 R "$B" --theme aurora --script "wait:3000;recap?;offer?;quit"); chk recap "$o" 'RECAP shown=true title="WHERE YOU WERE'; chk recap-go "$o" "OFFER cd ~/proj"
o=$(R "$B" --theme aurora --script "wait:1500;bar;bar:12*12;wait:200;bar?;bar::neb;wait:200;bar?;bar:key:Enter;wait:900;state;quit")
chk bar-calc "$o" "Answer:= 144"; chk bar-sky "$o" "\[Sky:nebula"; chk bar-ran "$o" "theme=nebula"
o=$(R "$B" --theme aurora --script "wait:1500;keys:=3*47;wait:500;ghost;press:CtrlEnter;wait:300;ghost;keys:e;wait:300;ghost;quit")
chk calc-shown "$o" "calc== 141"; chk calc-e "$o" "typed=e .*calc=-"
o=$(R "$B" --theme aurora --script "wait:1500;drop:/tmp/a b.txt|/tmp/c;wait:200;press:CtrlU;wait:200;drop:/tmp;press:CtrlU;wait:200;paste:echo one\necho two\n;wait:200;quit")
chk drop-quote "$o" "DROP '/tmp/a b.txt' /tmp/c"; chk drop-cd "$o" "DROP cd /tmp"; chk paste-held "$o" "PASTE held: 2 LINES"
o=$(R "$B" --theme aurora --script "wait:1000;menu?;quit"); chk menu "$o" "MENU Shell: new-tab,new-window"
o=$(R "$B" --theme aurora --script "wait:1500;keys:seq 60;press:Enter;wait:500;keys:echo last;press:Enter;wait:400;jump:-1;quit"); chk jump "$o" "JUMP ok=true"
# The side panel of a Mac stands still, however many busy programs its list has.
o=$(R env VAANAM_TEST_OS=macos "$B" --theme aurora --script "wait:2500;hud?;wait:1100;hud?;wait:1100;hud?;wait:1100;hud?;wait:1100;hud?;wait:1100;hud?;quit")
chk hud-still "$(echo "$o" | grep -o 'place=[1-9][0-9.]*' | sort | uniq -c)" "^ *6 place="
# An update in place, with a curl that knows a version 99.0.0: a tab shows it, and New window opens the new program.
if [ "$(uname -s)" = Linux ]; then
  U="$T/up"; mkdir -p "$U/bin" "$U/.local/bin"; cp "$B" "$U/.local/bin/vaanam"
  printf '#!/bin/bash\necho vaanam-rs 99.0.0\n' > "$U/new"; chmod 755 "$U/new"
  cat > "$U/get.sh" <<'END'
#!/bin/bash
echo "WAY $*."
install -m 755 "$HOME/new" "${3:-$HOME/.local/bin/vaanam}"
END
  cat > "$U/bin/curl" <<'END'
#!/bin/bash
case "$*" in *releases/latest) echo '{"tag_name":"v99.0.0"}';; *v99.0.0/get.sh) cat "$HOME/get.sh";; *) exit 22;; esac
END
  chmod 755 "$U/bin/curl"; O="$U/.local/share/vaanam/bin"; mkdir -p "$O"; cp "$B" "$O/vaanam-rs"
  o=$(R env HOME="$U" PATH="$U/bin:$PATH" "$O/vaanam-rs" --update)
  chk update-built "$o" "WAY --into file $O/vaanam-rs"; chk update-built-done "$o" "Vaanam 99.0.0 is installed"
  o=$(R env HOME="$U" PATH="$U/bin:$PATH" "$U/.local/bin/vaanam" --update check); chk update-check "$o" "Vaanam 99.0.0 is there"
  o=$(R env HOME="$U" PATH="$U/bin:$PATH" VAANAM_NEW_WINDOW_DRY=1 "$U/.local/bin/vaanam" --theme aurora --script "wait:1500;act:update;wait:2500;text?;state;act:new-window;keys:x;press:Enter;wait:800;state;quit")
  chk update-tab "$o" "TEXT pane=1 Enter closes this tab"; chk update-tab-open "$o" "STATE tabs=2"; chk update-tab-closed "$o" "STATE tabs=1"
  chk update-new-window "$o" "NEW-WINDOW exe=$U/.local/bin/vaanam cwd"
fi
# a run that was killed, timed out or aborted (exit code 124 or more) is a failure, even when its lines were right
if [ -s "$T/.crashes" ]; then while read -r l; do f=$((f+1)); echo "FAIL crash-or-timeout: $l"; done < "$T/.crashes"; else p=$((p+1)); fi
# ---- dependable: things that once ended the window or lost work (0.9.4)
o=$(R "$B" --theme aurora --script "wait:1500;keys:sleep 5.1;press:Enter;wait:11500;state;quit"); chk long-command "$o" "STATE tabs=1"
o=$(R "$B" --theme aurora --script "wait:1500;keys:head -5 கோலம்.txt || true;press:Enter;wait:700;keys:echo hi > கோலம்.txt;wait:300;press:Enter;wait:500;keys:git --version;press:Enter;wait:700;state;quit"); chk tamil-line "$o" "STATE tabs=1"
o=$(R "$B" --theme aurora --script "wait:1500;newtab;wait:1200;keys:sleep 4321.5;press:Enter;wait:500;closetab;wait:300;closetab;wait:900;keys:echo left=\$(pgrep -ax sleep | grep -c 4321.5);press:Enter;wait:700;lines?;quit"); chk closed-tab-ends "$o" "left=0"
printf '#!/bin/bash\nread -t 20 x\n' > "$T/slow.sh"; chmod +x "$T/slow.sh"
o=$(R "$B" --theme aurora --script "wait:1500;keys:./slow.sh;press:Enter;wait:900;act:close-pane;wait:200;toast?;state;quit"); chk script-guard "$o" "TOAST shown=true text=\"SLOW.SH IS RUNNING"
HOME=$T VAANAM_CONFIG_DIR=$T XDG_DATA_HOME=$T/data SHELL=/bin/bash timeout -k 5 60 "$B" --theme aurora --script "wait:1200;newtab;wait:300;act:split-right;wait:300;next;wait:300;quit" > /dev/full 2>&1; chk no-terminal "rc=$?" "rc=0"
o=$(R "$B" --theme aurora --script "wait:1200;panic;wait:300;newtab;wait:300;state;quit"); chk net-holds "$o" "STATE tabs=2"; chk net-says "$o" "error in: timer"; chk net-log "$(cat "$T/data/vaanam/crash.log")" "test of the net"
S13=$(mktemp -d); tabs=$(printf 'newtab;wait:60;%.0s' 1 2 3 4 5 6 7 8 9 10 11 12)
HOME=$S13 VAANAM_CONFIG_DIR=$S13 XDG_DATA_HOME=$S13/data VAANAM_RESTORE=1 SHELL=/bin/bash VAANAM_SCRIPT_GAP=50 timeout -k 5 60 "$B" --theme aurora --script "wait:1200;${tabs}wait:800;save;quit" > /dev/null 2>&1
mkdir -p "$S13/data/vaanam"; echo 1 > "$S13/data/vaanam/crash.mark"
o=$(HOME=$S13 VAANAM_CONFIG_DIR=$S13 XDG_DATA_HOME=$S13/data VAANAM_RESTORE=1 SHELL=/bin/bash timeout -k 5 60 "$B" --theme aurora --script "wait:2500;state;toast?;quit" 2>&1); chk tabs-13-back "$o" "STATE tabs=13"; chk crash-note "$o" "ENDED WITH AN ERROR"; rm -rf -- "$S13"
S14=$(mktemp -d); printf 'PS1="$ "\nexport PROMPT_COMMAND="true"\n' > "$S14/.bashrc"
o=$(HOME=$S14 VAANAM_CONFIG_DIR=$S14 XDG_DATA_HOME=$S14/data SHELL=/bin/bash timeout -k 5 60 "$B" --theme aurora --script "wait:1500;keys:bash;press:Enter;wait:900;keys:echo in-$((1+1));press:Enter;wait:600;lines?;quit" 2>&1); chk nested-bash "$o" "in-2"; nochk nested-bash-clean "$o" "command not found"
printf 'PS1="$ "\nset -o vi\n' > "$S14/.bashrc"; printf 'echo vaanam-vi-ok\n' > "$S14/.bash_history"
o=$(HOME=$S14 VAANAM_CONFIG_DIR=$S14 XDG_DATA_HOME=$S14/data SHELL=/bin/bash timeout -k 5 60 "$B" --theme aurora --script "wait:1500;state;ghost;quit" 2>&1); chk vi-mode "$o" "vi=true"; rm -rf -- "$S14"
# The window is killed: its shells go on and the next window shows them; a normal end leaves nothing.
S15=$(mktemp -d); mkdir -p "$S15/run"; printf 'PS1="$ "\n' > "$S15/.bashrc"
K(){ HOME=$S15 VAANAM_CONFIG_DIR=$S15 XDG_DATA_HOME=$S15/data VAANAM_ANCHOR_DIR=$S15/run VAANAM_RESTORE=1 SHELL=/bin/bash timeout -k 5 60 "$B" --theme aurora --script "$1" 2>&1; }
K "wait:1500;keys:MARK=alive-42;press:Enter;act:split-right;wait:800;keys:sleep 777.25;press:Enter;newtab;wait:1200;keys:cat;press:Enter;wait:4500;die" > /dev/null 2>&1
o=$(K "wait:3000;toast?;state;keys:hello-cat;press:Enter;wait:300;text?;goto:1;act:prev-pane;keys:echo is-\$MARK;press:Enter;wait:500;lines?;quit")
chk died-toast "$o" "YOUR 3 SHELLS ARE STILL RUNNING"; chk died-tabs "$o" "STATE tabs=2"; chk died-shell "$o" "is-alive-42"; chk died-program "$o" "hello-cat"
python3 -c "import time;time.sleep(1)"; chk normal-end "left=$(pgrep -ax sleep | grep -c 777.25) $(ls "$S15/run" | wc -l)" "left=0 0"; rm -rf -- "$S15"
# The big kolam stands where it is while the side panel is open (it jumped 150 pixels in every picture up to 0.9.4).
o=$(VAANAM_TRACE=frames R "$B" --theme kolam --script "wait:12000;quit" | grep '^FRAME' | tail -n 120 | awk '{print $6}' | sort -u | wc -l); chk kolam-still "places=$o" "places=1$"
o=$(VAANAM_TEST_OS=macos VAANAM_TRACE=frames R "$B" --theme kolam --script "wait:12000;quit" | grep '^FRAME' | tail -n 120 | awk '{print $6}' | sort -u | wc -l); chk mac-kolam-still "places=$o" "places=1$"
# The update button: it sees a newer version, and the restart keeps the shells.
o=$(VAANAM_TEST_UPDATE=1 VAANAM_TEST_NEWEST=99.0.0 R "$B" --theme aurora --script "wait:9500;update?;quit"); chk update-seen "$o" "words=Update to 99.0.0"
o=$(VAANAM_TEST_NEWEST=0.1.0 R "$B" --theme aurora --script "wait:1200;update?;act:update;wait:900;toast?;quit"); chk update-idle "$o" "phase=Idle words=-"; chk update-newest "$o" "IS THE NEWEST VERSION"
S16=$(mktemp -d); mkdir -p "$S16/run"; printf 'PS1="$ "\n' > "$S16/.bashrc"; cp "$B" "$S16/vaanam-live"
HOME=$S16 VAANAM_CONFIG_DIR=$S16 XDG_DATA_HOME=$S16/data VAANAM_ANCHOR_DIR=$S16/run VAANAM_RESTORE=1 SHELL=/bin/bash timeout -k 5 60 "$S16/vaanam-live" --theme aurora --script "wait:1500;keys:sleep 888.25;press:Enter;newtab;wait:1200;update:restart:99.0.0;act:update;wait:9000" > /dev/null 2>&1
python3 -c "import time;time.sleep(6)"; w=$(pgrep -f "^$S16/vaanam-live\$" | sort -n | head -1)
chk restart-live "new=${w:+yes} alive=$(pgrep -ax sleep | grep -c 888.25) sockets=$(ls "$S16/run" | wc -l)" "new=yes alive=1 sockets=0"
[ -n "$w" ] && kill -TERM "$w"; python3 -c "import time;time.sleep(1.5)"; chk restart-end "left=$(pgrep -ax sleep | grep -c 888.25)" "left=0"; rm -rf -- "$S16"
# Extra checks: every file of tools/checks.d, in name order (the folder may be absent or empty).
_rscheck_d=$(cd "$(dirname "$B")/../../../.." && pwd)/tools/checks.d
for _rscheck_f in "$_rscheck_d"/*; do [ -f "$_rscheck_f" ] && . "$_rscheck_f"; done
[ -n "$OWNPIPE" ] && kill "$OWNPIPE" 2>/dev/null
echo "RESULT rscheck: $p passed, $f failed"
cd /
rm -rf "$T" "$VAANAM_ANCHOR_DIR" "$TMPDIR"
[ "$f" -eq 0 ]
