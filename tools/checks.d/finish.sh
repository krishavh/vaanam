# Window checks for the repairs of this round: name field, jot, tab name, find, bar,
# sticky header, bands, top row, tabs, profiles, colours.
rm -f "$T/config.json"

fin_last() { printf '%s\n' "$1" | grep "^$2" | tail -n 1; }
fin_nth() { printf '%s\n' "$1" | grep "^$2" | sed -n "${3}p"; }

# 1. The name field takes the focus, and the terminal takes it back.
o=$(R "$B" --theme aurora --script "ready;act:palette;wait:400;bar:save all windows;wait:400;bar:key:Enter;wait:600;naming?;area?;focus-terminal;wait:400;naming?;quit")
chk fin-name-open "$o" "NAMING true"
chk fin-name-focus "$o" "AREA .*card=none focus=GtkText"
chk fin-name-left "$(fin_last "$o" NAMING)" "NAMING false"

# 2. The jot field takes the focus, and the terminal takes it back.
o=$(R "$B" --theme aurora --script "ready;act:palette;wait:400;bar:park a thought;wait:400;bar:key:Enter;wait:600;jot?;area?;focus-terminal;wait:400;jot?;quit")
chk fin-jot-open "$o" "JOT open=true"
chk fin-jot-focus "$o" "card=none focus=GtkText"
chk fin-jot-left "$(fin_last "$o" JOT)" "JOT open=false"

# 3. The tab name field takes the focus.
o=$(R "$B" --theme aurora --script "ready;act:palette;wait:400;bar:give the tab a name;wait:400;bar:key:Enter;wait:600;area?;quit")
chk fin-tabname-focus "$o" "card=none focus=GtkText"

# 4. The find field takes the focus.
o=$(R "$B" --theme aurora --script "ready;act:palette;wait:400;bar:find in scrollback;wait:400;bar:key:Enter;wait:600;find?;area?;quit")
chk fin-find-open "$o" "FIND open=true"
chk fin-find-focus "$o" "card=findbar focus=GtkText"

# 5. The bar opens beside the terminal and closes when the terminal takes the focus.
o=$(R "$B" --theme aurora --script "ready;act:palette;wait:400;bar?;focus-terminal;wait:400;bar?;quit")
chk fin-beside-open "$o" "OMNI open=true"
chk fin-beside-closed "$(fin_last "$o" BAR)" "open=false"

# 6. The sticky header follows the program: on, off after Ctrl+L, on again.
o=$(R "$B" --theme aurora --script "ready;keys:seq 1 200;press:Enter;wait:900;sticky?;press:CtrlL;wait:700;sticky?;keys:seq 1 90;press:Enter;wait:900;sticky?;quit")
chk fin-head-on "$(fin_nth "$o" STICKY 1)" "header=on"
chk fin-head-ctrl-l "$(fin_nth "$o" STICKY 2)" "header=off"
chk fin-head-again "$(fin_nth "$o" STICKY 3)" "header=on"

# 7. A full screen program (less) turns the header off.
o=$(R "$B" --theme aurora --script "ready;keys:seq 1 200;press:Enter;wait:900;keys:seq 1 400 | less -X;press:Enter;wait:1200;sticky?;keys:q;wait:700;sticky?;quit")
chk fin-head-less "$(fin_nth "$o" STICKY 1)" "header=off"

# 8. Bands: shown at the prompt, gone in less, back at the prompt.
o=$(R env LESS= "$B" --theme aurora --script "ready;keys:false;press:Enter;wait:400;keys:false;press:Enter;wait:400;keys:false;press:Enter;wait:900;badges?;keys:seq 1 400 | less +1;press:Enter;wait:1200;badges?;keys:q;wait:900;badges?;quit")
chk fin-bands-before "$(fin_nth "$o" BADGES 1)" "bands=[1-9]"
chk fin-bands-away "$(fin_nth "$o" BADGES 2)" "bands=0"
chk fin-bands-back "$(fin_nth "$o" BADGES 3)" "bands=[1-9]"

printf '{"relay": false}\n' > "$T/config.json"
o=$(R env LESS= "$B" --theme aurora --script "ready;keys:false;press:Enter;wait:400;keys:false;press:Enter;wait:400;keys:false;press:Enter;wait:900;badges?;keys:seq 1 400 | less +1;press:Enter;wait:1200;badges?;keys:q;wait:900;badges?;quit")
chk fin-bands-off-away "$(fin_nth "$o" BADGES 2)" "bands=0"
chk fin-bands-off-back "$(fin_nth "$o" BADGES 3)" "bands=[1-9]"
rm -f "$T/config.json"

# 9. The top row: full at a wide window, short at a narrow one, full again.
o=$(R "$B" --theme aurora --script "ready;newtab;wait:500;newtab;wait:500;newtab;wait:500;window:1400x800;wait:900;topbar?;window:800x800;wait:900;topbar?;window:1400x800;wait:900;topbar?;quit")
chk fin-top-wide "$(fin_nth "$o" TOPBAR 1)" "level=0"
chk fin-top-narrow "$(fin_nth "$o" TOPBAR 2)" "level=[2-5]"
chk fin-top-narrow-keeps "$(fin_nth "$o" TOPBAR 2)" "palette"
chk fin-top-narrow-keeps "$(fin_nth "$o" TOPBAR 2)" "toggle-hud"
chk fin-top-back "$(fin_nth "$o" TOPBAR 3)" "level=0"

# 10. The bar shows tabs for find-tab and all entries for the palette.
o=$(R "$B" --theme aurora --script "ready;act:find-tab;wait:400;bar?;bar:key:Esc;wait:300;act:palette;wait:300;bar?;quit")
chk fin-tabs-kind "$(fin_nth "$o" BAR 1)" "kind=tabs"
chk fin-all-kind "$(fin_last "$o" BAR)" "kind=all"

# 11. No profiles: the toast says so, and the form for a new one is open in the settings.
o=$(R "$B" --theme aurora --script "ready;act:profiles;wait:300;toast?;prof:draft?;settings?;quit")
chk fin-no-profiles "$o" "NO PROFILES YET  ·  MAKE ONE HERE"
chk fin-no-profiles-form "$o" "PROFDRAFT name="
chk fin-no-profiles-page "$o" "SETTINGS open=true page=Profiles"

# 12. The colour picker opens and the sky colours stay.
o=$(R "$B" --theme aurora --script "ready;act:palette;wait:400;bar:text colours;wait:400;bar:key:Enter;wait:500;pick?;colours?;quit")
chk fin-colours-picker "$o" "PICK open=true"
chk fin-colours-kept "$o" "COLOURS name=sky"

# 13. A page click opens at the top, not at the old scroll position.
o=$(R "$B" --theme aurora --script "ready;settings;wait:500;settings:click:text;wait:300;settings:end;wait:200;settings?;settings:click:helpers;wait:300;settings?;quit")
chk fin-set-end "$(fin_nth "$o" SETTINGS 1)" "scroll=[1-9]"
chk fin-set-top "$(fin_nth "$o" SETTINGS 2)" "scroll=0"

# 14. With a full scrollback the bands move while a command prints.
printf '{"scrollback": 1000}\n' > "$T/config.json"
printf 'for i in 1 2 3 4 5 6 7 8; do echo $i; sleep 0.5; done\n' > "$T/loop.sh"
o=$(R "$B" --theme aurora --script "ready;keys:seq 1 2000;press:Enter;wait:1200;keys:false;press:Enter;wait:600;keys:bash $T/loop.sh;press:Enter;wait:900;badges?;wait:1500;badges?;quit")
a1=$(fin_nth "$o" BADGES 1 | sed -n 's/.*\( at=.*\)/\1/p')
a2=$(fin_nth "$o" BADGES 2 | sed -n 's/.*\( at=.*\)/\1/p')
chk fin-full-there "$a1" "at=.*[0-9]"
moves=$(if [ "$a1" != "$a2" ]; then echo moves; else echo same; fi)
chk fin-full-moves "$moves" "moves"

# 15. Bands follow the text while you scroll back.
o=$(R "$B" --theme aurora --script "ready;keys:seq 20;press:Enter;wait:500;keys:false;press:Enter;wait:500;keys:seq 60;press:Enter;wait:500;badges?;jump:-1;wait:700;badges?;quit")
b1=$(fin_nth "$o" BADGES 1 | sed -n 's/.*\( at=.*\)/\1/p')
b2=$(fin_nth "$o" BADGES 2 | sed -n 's/.*\( at=.*\)/\1/p')
chk fin-scroll-there "$b2" "at=.*[0-9]"
chk fin-scroll-right "$(fin_nth "$o" BADGES 2)" "right=\(0\|-[0-9]*\)"
moved=$(if [ "$b1" != "$b2" ]; then echo moves; else echo same; fi)
chk fin-scroll-moves "$moved" "moves"

# 16. The reading light comes soon after new text.
o=$(R env VAANAM_SCRIPT_GAP=60 "$B" --theme aurora --script "ready;keys:clear;press:Enter;wait:5000;veil?;keys:seq 30;press:Enter;wait:500;veil?;quit")
v2=$(fin_nth "$o" VEIL 2 | sed -n 's/.*veil=\([0-9.]*\).*/\1/p')
ok=$(awk -v v="$v2" 'BEGIN { print (v + 0 >= 0.55) ? "ok" : "low" }')
chk fin-veil-soon "$ok" "ok"

rm -f "$T/config.json"
