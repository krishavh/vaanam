# Window checks of the relay (programs talk to the window). Sourced by tools/rscheck.sh.
# Helpers: core_*; no exit, no set, no cd. Cleans up $T/config.json and $T/core.

core_dir="$T/core"
mkdir -p "$core_dir"

# --- 1. core-off: {"relay": false} switches everything off; a plain command still works -----
# (Changed: the relay is on by default now, so this check writes the setting that turns it off.)
printf '{"relay": false}' > "$T/config.json"
cat > "$core_dir/off.sh" <<'EOF'
printf '\033]52;c;aGk=\007'
printf '\033]9;off-note\007'
printf '\033]9;4;1;40\007'
printf '\033[>1u'
printf '\033Pq#1;2;100;0;0#1!40~-!40~\033\\'
EOF
o=$(R "$B" --theme aurora --script "wait:1500;prog?;keys:bash core/off.sh;press:Enter;wait:900;clip?;prog?;pics?;keys:echo core-\$((40+2));press:Enter;wait:600;lines?;quit")
core_off_prog=$(echo "$o" | grep '^PROG' | sed -n 2p)
chk core-off "$core_off_prog" "relay=off"
chk core-off-echo "$o" "core-42"
chk core-off-clip "$core_off_prog" "clip=0"
chk core-off-note "$core_off_prog" "note=0"
chk core-off-read "$core_off_prog" "read=0"
chk core-off-refused "$core_off_prog" "refused=0"
chk core-off-keys "$core_off_prog" "keys=0"
chk core-off-progress "$core_off_prog" "progress=-"
core_off_pics=$(echo "$o" | grep -m1 '^PICS')
if echo "$core_off_pics" | grep -q 'shown=0\|off'; then p=$((p+1)); else f=$((f+1)); echo "FAIL core-off-pics: '$core_off_pics'"; fi

# --- 1b. core-default: no config.json at all -> the relay is on ------------------------------
rm -f "$T/config.json"
o=$(R "$B" --theme aurora --script "wait:1500;prog?;keys:echo core-\$((40+2));press:Enter;wait:600;lines?;quit")
chk core-default "$o" "relay=on"
chk core-default-echo "$o" "core-42"

# --- 2. core-on: relay on, a plain command still works --------------------------------------
printf '{"relay": true}' > "$T/config.json"
o=$(R "$B" --theme aurora --script "wait:1500;prog?;keys:echo core-\$((40+2));press:Enter;wait:600;lines?;quit")
chk core-on "$o" "relay=on"
chk core-on-echo "$o" "core-42"

# --- 3. core-clip: OSC 52 copy from a program -----------------------------------------------
cat > "$core_dir/clip.sh" <<'EOF'
printf '\033]52;c;%s\007' "$(printf 'hello from a program' | base64 | tr -d '\n')"
EOF
o=$(R "$B" --theme aurora --script "wait:1500;keys:bash core/clip.sh;press:Enter;wait:700;clip?;wait:300;prog?;toast?;quit")
chk core-clip "$o" 'CLIP "hello from a program"'
chk core-clip-count "$o" "clip=1"
chk core-clip-toast "$o" "A PROGRAM COPIED 20 CHARACTERS"
core_toast=$(echo "$o" | grep -m1 '^TOAST')
nochk core-clip-toast-text "$core_toast" "hello"
nochk core-clip-toast-text-up "$core_toast" "HELLO"

# --- 4. core-clip-read: OSC 52 query is answered by the relay -------------------------------
cat > "$core_dir/clipread.sh" <<'EOF'
printf '\033]52;c;%s\007' "$(printf 'hello from a program' | base64 | tr -d '\n')"
printf '\033]52;c;?\007'
read -t 1 -n 5 x
echo "got=[$x]"
EOF
o=$(R "$B" --theme aurora --script "wait:1500;keys:bash core/clipread.sh;press:Enter;wait:1600;prog?;lines?;quit")
chk core-clip-read "$o" "got=\[\]"
chk core-clip-read-count "$o" "read=1"

# --- 5. core-clip-off: program_clipboard false -> no copy, no counter ------------------------
cat > "$core_dir/clip2.sh" <<'EOF'
printf '\033]52;c;%s\007' "$(printf 'other words' | base64 | tr -d '\n')"
EOF
printf '{"relay": true, "program_clipboard": false}' > "$T/config.json"
o=$(R "$B" --theme aurora --script "wait:1500;keys:bash core/clip2.sh;press:Enter;wait:700;clip?;wait:300;prog?;quit")
chk core-clip-off "$o" "clip=0"
nochk core-clip-off-text "$o" 'other words'

# --- 6. core-clip-big: 1.5 MB of base64 is refused, the shell keeps going --------------------
printf '{"relay": true}' > "$T/config.json"
cat > "$core_dir/clipbig.sh" <<'EOF'
{ printf '\033]52;c;'; head -c 1500000 /dev/zero | tr '\0' 'A'; printf '\007'; }
echo big-sent
EOF
o=$(R "$B" --theme aurora --script "wait:1500;keys:bash core/clipbig.sh;press:Enter;wait:4000;keys:echo after-big;press:Enter;wait:1200;prog?;lines?;quit")
chk core-clip-big "$o" "refused=[1-9]"
chk core-clip-big-count "$o" "clip=0"
chk core-clip-big-after "$o" "after-big"

# --- 7. core-note: OSC 9, OSC 777 and OSC 99 notes ------------------------------------------
cat > "$core_dir/note9.sh" <<'EOF'
printf '\033]9;build is done\007'
EOF
o=$(R "$B" --theme aurora --script "wait:1500;keys:bash core/note9.sh;press:Enter;wait:700;toast?;prog?;quit")
chk core-note "$o" "[Bb][Uu][Ii][Ll][Dd]"
chk core-note-count "$o" "note=1"
cat > "$core_dir/note777.sh" <<'EOF'
printf '\033]777;notify;Tests;all green\007'
EOF
o=$(R "$B" --theme aurora --script "wait:1500;keys:bash core/note777.sh;press:Enter;wait:700;prog?;quit")
chk core-note-777 "$o" 'last="Tests: all green"'
cat > "$core_dir/note99.sh" <<'EOF'
printf '\033]99;i=1:d=0;Hello\033\\\033]99;i=1:d=1:p=body;World\033\\'
EOF
o=$(R "$B" --theme aurora --script "wait:1500;keys:bash core/note99.sh;press:Enter;wait:700;prog?;quit")
chk core-note-99 "$o" 'last="Hello: World"'

# --- 8. core-note-flood: 200 different notes, the window lives ------------------------------
cat > "$core_dir/flood.sh" <<'EOF'
i=0
while [ "$i" -lt 200 ]; do
    printf '\033]9;note number %s\007' "$i"
    i=$((i+1))
done
EOF
o=$(R "$B" --theme aurora --script "wait:1500;keys:bash core/flood.sh;press:Enter;wait:1200;keys:echo after-flood;press:Enter;wait:600;state;lines?;quit")
chk core-note-flood "$o" "STATE tabs=1"
chk core-note-flood-after "$o" "after-flood"

# --- 9. core-progress: OSC 9;4 progress, shown while the program runs, gone after -----------
cat > "$core_dir/prog.sh" <<'EOF'
printf '\033]9;4;1;40\007'
sleep 3
EOF
o=$(R "$B" --theme aurora --script "wait:1500;keys:bash core/prog.sh;press:Enter;wait:700;prog?;wait:3200;keys:echo prog-done;press:Enter;wait:600;prog?;quit")
chk core-progress "$o" "progress=0.40"
chk core-progress-end "$o" "progress=-"

# --- 10. core-exit: exit in one of two panes closes that pane -------------------------------
o=$(R "$B" --theme aurora --script "wait:1500;act:split-right;wait:900;keys:exit;press:Enter;wait:1200;state;quit")
chk core-exit "$o" "panes=1"

# --- 11. core-size: the terminal size is the same with and without the relay ----------------
o=$(R "$B" --theme aurora --script "wait:1500;act:split-right;wait:900;keys:echo size=\$(stty size);press:Enter;wait:500;lines?;quit")
core_size_on=$(echo "$o" | grep -o 'size=[0-9][0-9]* [0-9][0-9]*' | tail -n 1)
printf '{"relay": false}' > "$T/config.json"
o=$(R "$B" --theme aurora --script "wait:1500;act:split-right;wait:900;keys:echo size=\$(stty size);press:Enter;wait:500;lines?;quit")
core_size_off=$(echo "$o" | grep -o 'size=[0-9][0-9]* [0-9][0-9]*' | tail -n 1)
if [ -n "$core_size_on" ] && [ "$core_size_on" = "$core_size_off" ]; then p=$((p+1)); else f=$((f+1)); echo "FAIL core-size: relay '$core_size_on' vs off '$core_size_off'"; fi
core_cols=$(echo "$core_size_on" | awk '{print $2}')
if [ -n "$core_cols" ] && [ "$core_cols" -lt 120 ]; then p=$((p+1)); else f=$((f+1)); echo "FAIL core-size-cols: cols='$core_cols' not under 120"; fi

# --- 12. core-jobs: no CtrlC step in the script language, left out --------------------------
echo "note: core-jobs skipped (no press:CtrlC step in the script language)"
# --- 14. core-stop: Ctrl+S / Ctrl+Q cannot be typed in a script, left out -------------------
echo "note: core-stop skipped (Ctrl+S / Ctrl+Q cannot be typed in a script)"

# --- 13. core-big: 200000 lines of output, the shell survives -------------------------------
cat > "$core_dir/big.sh" <<'EOF'
seq 1 200000
echo "core-end-$?"
EOF
printf '{"relay": true}' > "$T/config.json"
o=$(R "$B" --theme aurora --script "wait:1500;keys:bash core/big.sh;press:Enter;wait:4000;lines?;quit")
chk core-big "$o" "200000"
chk core-big-end "$o" "core-end-0"

# --- 15. core-pic-sixel: a sixel picture, scrolled away, then cleared ------------------------
cat > "$core_dir/pic_sixel.sh" <<'EOF'
printf '\033Pq#1;2;100;0;0#1!40~-!40~\033\\'
printf '\n'
echo below-pic
EOF
printf '{"relay": true}' > "$T/config.json"
o=$(R "$B" --theme aurora --script "wait:1500;keys:bash core/pic_sixel.sh;press:Enter;wait:900;pics?;lines?;keys:seq 1 200;press:Enter;wait:900;pics?;keys:clear;press:Enter;wait:900;pics?;lines?;quit")
core_p1=$(echo "$o" | grep '^PICS' | sed -n 1p)
core_p2=$(echo "$o" | grep '^PICS' | sed -n 2p)
core_p3=$(echo "$o" | grep '^PICS' | sed -n 3p)
chk core-pic-sixel "$core_p1" "shown=1 visible=1"
chk core-pic-sixel-row "$core_p1" "row=1 col=0 "
chk core-pic-sixel-last "$core_p1" "last=40x12"
chk core-pic-sixel-below "$o" "below-pic"
chk core-pic-sixel-scroll "$core_p2" "shown=1 visible=0"
chk core-pic-sixel-clear "$core_p3" "PICS shown=0"

# --- 16. core-pic-kitty: a kitty picture with 16 base64 characters --------------------------
cat > "$core_dir/pic_kitty.sh" <<'EOF'
printf '\033_Ga=T,f=24,s=2,v=2,c=4,r=2;////////////////\033\\'
EOF
o=$(R "$B" --theme aurora --script "wait:1500;keys:bash core/pic_kitty.sh;press:Enter;wait:900;pics?;quit")
chk core-pic-kitty "$o" "shown=1"
chk core-pic-kitty-cells "$o" "cells=4x2"
chk core-pic-kitty-last "$o" "last=2x2"

# --- 17. core-pic-parts: the same picture sent in two chunks --------------------------------
cat > "$core_dir/pic_parts.sh" <<'EOF'
printf '\033_Ga=T,f=24,s=2,v=2,c=4,r=2,m=1;////////\033\\'
printf '\033_Gm=0;////////\033\\'
EOF
o=$(R "$B" --theme aurora --script "wait:1500;keys:bash core/pic_parts.sh;press:Enter;wait:900;pics?;quit")
chk core-pic-parts "$o" "shown=1"

# --- 18. core-pic-iterm: an iTerm2 inline PNG, inline=1 and inline=0 ------------------------
cat > "$core_dir/pic_iterm.sh" <<'EOF'
printf '\033]1337;File=inline=1;width=3;height=2:iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==\007'
EOF
o=$(R "$B" --theme aurora --script "wait:1500;keys:bash core/pic_iterm.sh;press:Enter;wait:900;pics?;quit")
chk core-pic-iterm "$o" "shown=1"
chk core-pic-iterm-cells "$o" "cells=3x2"
cat > "$core_dir/pic_iterm0.sh" <<'EOF'
printf '\033]1337;File=inline=0;width=3;height=2:iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==\007'
EOF
o=$(R "$B" --theme aurora --script "wait:1500;keys:bash core/pic_iterm0.sh;press:Enter;wait:900;pics?;quit")
chk core-pic-iterm-off "$o" "shown=0"

# --- 19. core-pic-ask: kitty query answered by the relay ------------------------------------
cat > "$core_dir/pic_ask.sh" <<'EOF'
printf '\033_Gi=31,s=1,v=1,a=q,t=d,f=24;AAAA\033\\'
IFS= read -rs -t 2 -d '\' x
printf 'ans=%q\n' "$x"
EOF
o=$(R "$B" --theme aurora --script "wait:1500;keys:bash core/pic_ask.sh;press:Enter;wait:900;lines?;quit")
chk core-pic-ask "$o" "i=31;OK"
cat > "$core_dir/pic_askf.sh" <<'EOF'
printf '\033_Gi=31,s=1,v=1,a=q,t=f,f=24;L2V0Yy9ob3N0cw==\033\\'
IFS= read -rs -t 2 -d '\' x
printf 'ans=%q\n' "$x"
EOF
o=$(R "$B" --theme aurora --script "wait:1500;keys:bash core/pic_askf.sh;press:Enter;wait:900;lines?;quit")
chk core-pic-ask-f "$o" "EINVAL"
nochk core-pic-ask-f-ok "$o" ";OK"

# --- 20. core-pic-da: skipped ---------------------------------------------------------------
echo "note: core-pic-da skipped (VTE does not answer while a script locks the input); better_answer has unit tests"

# --- 21. core-pic-alt: a picture on the alternate screen, gone after leaving it -------------
cat > "$core_dir/pic_alt.sh" <<'EOF'
printf '\033[?1049h'
printf '\033Pq#1;2;100;0;0#1!40~-!40~\033\\'
sleep 1.5
printf '\033[?1049l'
EOF
o=$(R "$B" --theme aurora --script "wait:1500;keys:bash core/pic_alt.sh;press:Enter;wait:900;pics?;wait:1800;pics?;quit")
core_a1=$(echo "$o" | grep '^PICS' | sed -n 1p)
core_a2=$(echo "$o" | grep '^PICS' | sed -n 2p)
chk core-pic-alt "$core_a1" "shown=1"
chk core-pic-alt-end "$core_a2" "shown=0"

# --- 22. core-pic-off: program_pictures false -> no picture, text still there ---------------
printf '{"relay": true, "program_pictures": false}' > "$T/config.json"
o=$(R "$B" --theme aurora --script "wait:1500;keys:bash core/pic_sixel.sh;press:Enter;wait:900;pics?;lines?;quit")
chk core-pic-off "$o" "shown=0"
chk core-pic-off-below "$o" "below-pic"

# --- 23. core-pic-flood: 150 sixel pictures, the window lives -------------------------------
cat > "$core_dir/pic_flood.sh" <<'EOF'
i=0
while [ "$i" -lt 150 ]; do
    printf '\033Pq#1;2;100;0;0#1!40~-!40~\033\\'
    printf '\n'
    i=$((i+1))
done
echo pics-end
EOF
printf '{"relay": true}' > "$T/config.json"
o=$(R "$B" --theme aurora --script "wait:1500;keys:bash core/pic_flood.sh;press:Enter;wait:5000;pics?;lines?;quit")
chk core-pic-flood "$o" "pics-end"
chk core-pic-flood-shown "$o" "shown=[1-6]\?[0-9] "

# --- 24. core-title: OSC 2 title from a program, gone when the program ends ----------------
cat > "$core_dir/title.sh" <<'EOF'
printf '\033]2;MY\001 PROG \342\200\256x\007'; sleep 2
EOF
rm -f "$T/config.json"
o=$(R "$B" --theme aurora --script "ready;keys:bash core/title.sh;press:Enter;wait:900;state;wait:2200;state;quit")
core_t1=$(echo "$o" | grep '^STATE' | sed -n 1p)
core_t2=$(echo "$o" | grep '^STATE' | sed -n 2p)
chk core-title "$core_t1" "titles=MY PROG x"
nochk core-title-end "$core_t2" "MY PROG"

# --- 25. core-title-off: program_titles false -> the program title is ignored --------------
printf '{"program_titles": false}' > "$T/config.json"
o=$(R "$B" --theme aurora --script "ready;keys:bash core/title.sh;press:Enter;wait:900;state;quit")
core_t1=$(echo "$o" | grep '^STATE' | sed -n 1p)
chk core-title-off "$core_t1" "titles="
nochk core-title-off-name "$core_t1" "MY PROG"

# --- 26. core-title-name: a name the user gave wins over the program title -----------------
rm -f "$T/config.json"
o=$(R "$B" --theme aurora --script "ready;keys:bash core/title.sh;press:Enter;wait:900;tabs:rename:mine;tabs?;quit")
core_t1=$(echo "$o" | grep '^TABS' | sed -n 1p)
chk core-title-name "$core_t1" '"mine"'
nochk core-title-name-prog "$core_t1" "MY PROG"

# --- 27. core-title-relay-off: relay off -> the program title is shown too -----------------
printf '{"relay": false}' > "$T/config.json"
o=$(R "$B" --theme aurora --script "ready;keys:bash core/title.sh;press:Enter;wait:900;state;quit")
core_t1=$(echo "$o" | grep '^STATE' | sed -n 1p)
chk core-title-relay-off "$core_t1" "MY PROG x"

# --- 28. core-titlestack: title stack push/pop, the older title comes back ----------------
cat > "$core_dir/stack.sh" <<'EOF'
printf '\033]2;ONE-T\007\033[22;0t\033]2;TWO-T\007\033[23;0t'; sleep 2
EOF
rm -f "$T/config.json"
o=$(R "$B" --theme aurora --script "ready;keys:bash core/stack.sh;press:Enter;wait:900;state;quit")
core_t1=$(echo "$o" | grep '^STATE' | sed -n 1p)
chk core-titlestack "$core_t1" "ONE-T"
nochk core-titlestack-two "$core_t1" "TWO-T"

# --- 29. core-sync-ask: the relay answers the sync query, also while input is locked ------
cat > "$core_dir/sync.sh" <<'EOF'
printf '\033[?2026$p'; IFS= read -rs -t 2 -d y a; printf '\033[?2026h\033[?2026$p'; IFS= read -rs -t 2 -d y b; printf '\033[?2026l'; printf 'ans=%q %q\n' "$a" "$b"
EOF
rm -f "$T/config.json"
o=$(R "$B" --theme aurora --script "ready;keys:bash core/sync.sh;press:Enter;wait:1500;lines?;quit")
chk core-sync-ask "$o" "2026;2.*2026;1"

# --- 30. core-sync-hold: sync mode holds the text, it is there after 900 ms ---------------
cat > "$core_dir/hold.sh" <<'EOF'
printf '\033[?2026hheld-text\n'; sleep 3; printf '\033[?2026l'
EOF
rm -f "$T/config.json"
o=$(R "$B" --theme aurora --script "ready;keys:bash core/hold.sh;press:Enter;wait:900;lines?;quit")
chk core-sync-hold "$o" "held-text"

# --- 31. core-move: a counted stream while its tab moves 10 times between two windows ---
if [ -f tools/movetest.py ]; then
    rm -f "$T/config.json"
    o=$(/usr/bin/python3 tools/movetest.py --binary "$B" --relay 1 2>&1)
    chk core-move "$o" "moves=10 same=true missing=0 double=0"
fi

# --- cleanup --------------------------------------------------------------------------------
rm -f "$T/config.json"
rm -rf "$core_dir"
