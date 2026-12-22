#!/bin/bash
# Opens the real window on a Mac with the real zsh, takes pictures, prints what the window saw.
# Use: bash tools/macwindow.sh OUTDIR      (build first). Used by the GitHub build; works on any Mac.
cd "$(dirname "$0")/.." || exit 2
B="$PWD/rust/app/target/release/vaanam-rs"; [ -x "$B" ] || { echo "no binary"; exit 2; }
mkdir -p "$1"; OUT="$(cd "$1" && pwd)"
H="$(mktemp -d)"; mkdir -p "$H/demo/src"; echo "hello from notes" > "$H/demo/notes.txt"
printf 'PROMPT="%%1~ %%# "\n' > "$H/.zshrc"; : > "$H/.zprofile"
f=0
run() { # run NAME SHELL SCRIPT
  echo "== $1 ($2)"
  HOME="$H" VAANAM_CONFIG_DIR="$H" XDG_DATA_HOME="$H/data" SHELL="$2" VAANAM_TEST_FLOW=1 \
    "$B" --theme "${THEME:-aurora}" --script "$3" > "$OUT/$1.txt" 2>&1 &
  local p=$! i=0
  while kill -0 $p 2>/dev/null && [ $i -lt 90 ]; do sleep 1; i=$((i+1)); done
  if kill -0 $p 2>/dev/null; then kill -9 $p; echo "FAIL $1: no end after 90 s"; f=$((f+1)); fi
  wait $p; echo "exit $?"; tail -40 "$OUT/$1.txt"
}
want() { if grep -q -- "$2" "$OUT/$1.txt"; then echo "ok   $1: $2"; else echo "FAIL $1: wanted $2"; f=$((f+1)); fi; }
run zsh /bin/zsh "wait:4000;keys:cd demo;press:Enter;wait:900;keys:ls;press:Enter;wait:900;keys:cat ntoes.txt;press:Enter;wait:1500;cmds?;offer?;badges?;lines?;shot:$OUT/zsh-fixit.png;press:Tab;wait:500;ghost;state;quit"
want zsh "CMDS active=true n=3"; want zsh "exit=1"; want zsh "OFFER cat notes.txt"; want zsh "typed=cat notes.txt"
run bash /bin/bash "wait:4000;keys:echo hi;press:Enter;wait:900;keys:false;press:Enter;wait:900;cmds?;lines?;quit"
want bash "CMDS active=true n=2"
THEME=nebula run bar /bin/zsh "wait:4000;bar;bar:split;wait:900;bar?;shot:$OUT/one-bar.png;quit"; want bar "OMNI open=true"
VAANAM_TEST_STARS=1 run stars /bin/zsh "wait:4000;stars;wait:1500;stars?;shot:$OUT/star-map.png;quit"; want stars "STARS open=true"
run menu /bin/zsh "wait:3000;menu?;panes?;combo:Cmd+D;wait:900;panes?;shot:$OUT/split.png;quit"; want menu "PANES n=2"
rm -rf "$H"; echo "RESULT macwindow: $f failed"; [ $f -eq 0 ]
