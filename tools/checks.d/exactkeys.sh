# Window checks of exact keys and size answers. Sourced by tools/rscheck.sh.
# Helpers: ek_*; no exit, no set, no cd. Cleans up $T/config.json and $T/exactkeys.

ek_dir="$T/exactkeys"
mkdir -p "$ek_dir"
printf '{"relay": true}' > "$T/config.json"

# --- 1. ek-flags: DECRQM answer, keys flag while running, cleared at end --------------------
cat > "$ek_dir/flags.sh" <<'EOF'
printf '\033[>31u'
printf '\033[?u'
stty raw -echo min 0 time 10
ans=$(head -c 6)
stty sane
printf '%s' "$ans" | tr '\033' 'E'
printf '\n'
printf 'flags-on\n'
sleep 3
printf '\033[<u'
printf 'flags-end\n'
EOF
o=$(R "$B" --theme aurora --script "ready;keys:bash exactkeys/flags.sh;press:Enter;until:flags-on;prog?;until:flags-end;prog?;lines?;quit")
ek_f1=$(echo "$o" | grep '^PROG' | sed -n 1p)
ek_f2=$(echo "$o" | grep '^PROG' | sed -n 2p)
chk ek-flags "$ek_f1" "keys=31"
chk ek-flags-end "$ek_f2" "keys=0"
chk ek-flags-ans "$o" 'E\[?31u'

# --- 2. ek-screens: keys flag follows the alternate screen --------------------------------
cat > "$ek_dir/screens.sh" <<'EOF'
printf '\033[>1u'
printf '\033[?1049h'
printf '\033[>31u'
printf 'on-second\n'
sleep 3
printf '\033[?1049l'
printf 'on-first\n'
sleep 3
printf '\033[<u'
EOF
o=$(R "$B" --theme aurora --script "ready;keys:bash exactkeys/screens.sh;press:Enter;until:on-second;prog?;until:on-first;prog?;quit")
ek_s1=$(echo "$o" | grep '^PROG' | sed -n 1p)
ek_s2=$(echo "$o" | grep '^PROG' | sed -n 2p)
chk ek-screens "$ek_s1" "keys=31"
chk ek-screens-alt "$ek_s2" "keys=1"

# --- 3. ek-reset: RIS clears the keys flag while the program still runs --------------------
cat > "$ek_dir/reset.sh" <<'EOF'
printf '\033[>31u'
printf 'reset-a\n'
sleep 3
printf '\033c'
printf 'reset-b\n'
sleep 3
EOF
o=$(R "$B" --theme aurora --script "ready;keys:bash exactkeys/reset.sh;press:Enter;until:reset-a;prog?;until:reset-b;prog?;quit")
ek_r1=$(echo "$o" | grep '^PROG' | sed -n 1p)
ek_r2=$(echo "$o" | grep '^PROG' | sed -n 2p)
chk ek-reset "$ek_r1" "keys=31"
chk ek-reset-end "$ek_r2" "keys=0"

# --- 4. ek-die: killed program leaves no keys or size flags --------------------------------
cat > "$ek_dir/die.sh" <<'EOF'
printf '\033[>31u\033[?2048h'
stty raw -echo min 0 time 5
head -c 64 >/dev/null
stty sane
printf 'die-ready\n'
sleep 0.5
kill -9 $$
EOF
o=$(R "$B" --theme aurora --script "ready;keys:bash exactkeys/die.sh;press:Enter;until:die-ready;wait:1500;prog?;keys:echo ek-\$((40+2));press:Enter;until:ek-42;lines?;quit")
ek_d1=$(echo "$o" | grep '^PROG' | sed -n 1p)
chk ek-die "$ek_d1" "keys=0 size=off"
chk ek-die-echo "$o" "ek-42"

# --- 5. ek-die-nomarks: same with a shell that has no marks --------------------------------
o=$(R "$B" --theme aurora --exec "/bin/bash --norc --noprofile" --script "wait:1500;keys:bash exactkeys/die.sh;press:Enter;until:die-ready;wait:1500;prog?;keys:echo ek-\$((40+2));press:Enter;until:ek-42;lines?;quit")
ek_dn=$(echo "$o" | grep '^PROG' | sed -n 1p)
chk ek-die-nomarks "$ek_dn" "keys=0 size=off"
chk ek-die-nomarks-echo "$o" "ek-42"

# --- 6. ek-cell: CSI 16 t cell size answer ------------------------------------------------
cat > "$ek_dir/cell.sh" <<'EOF'
printf '\033[16t'
stty raw -echo min 0 time 10
ans=$(head -c 64)
stty sane
printf '%s' "$ans" | tr '\033' 'E'
printf '\n'
printf 'cell-end\n'
EOF
o=$(R "$B" --theme aurora --script "ready;keys:bash exactkeys/cell.sh;press:Enter;until:cell-end;lines?;quit")
chk ek-cell "$o" 'E\[6;[1-9][0-9]*;[1-9][0-9]*t'

# --- 7. ek-news: mode 2048 report, then a split changes the size ---------------------------
cat > "$ek_dir/news.sh" <<'EOF'
printf '\033[?2048h'
stty raw -echo min 0 time 10
a=$(head -c 64)
printf '%s\n' "$a" | tr '\033' 'E' > exactkeys/news.txt
stty size >> exactkeys/news.txt
printf 'news-on\n'
sleep 3
b=$(head -c 64)
printf '%s\n' "$b" | tr '\033' 'E' >> exactkeys/news.txt
stty sane
printf '\033[?2048l'
EOF
o=$(R "$B" --theme aurora --script "ready;keys:bash exactkeys/news.sh;press:Enter;until:news-on;prog?;act:split-right;wait:4500;quit")
ek_n1=$(echo "$o" | grep '^PROG' | sed -n 1p)
chk ek-news-on "$ek_n1" "size=on"
ek_nf="$ek_dir/news.txt"
ek_l1=$(sed -n 1p "$ek_nf" 2>/dev/null)
ek_l3=$(sed -n 3p "$ek_nf" 2>/dev/null)
if echo "$ek_l1" | grep -q '^E\[48;'; then p=$((p+1)); else f=$((f+1)); echo "FAIL ek-news-first: '$ek_l1'"; fi
if echo "$ek_l3" | grep -q '^E\[48;'; then p=$((p+1)); else f=$((f+1)); echo "FAIL ek-news-second: '$ek_l3'"; fi
if [ -n "$ek_l1" ] && [ -n "$ek_l3" ] && [ "$ek_l1" != "$ek_l3" ]; then p=$((p+1)); else f=$((f+1)); echo "FAIL ek-news-diff: '$ek_l1' vs '$ek_l3'"; fi

# --- 8. ek-off: program_keys false -> no keys flag -----------------------------------------
printf '{"relay": true, "program_keys": false}' > "$T/config.json"
o=$(R "$B" --theme aurora --script "ready;keys:bash exactkeys/flags.sh;press:Enter;until:flags-on;prog?;quit")
ek_o1=$(echo "$o" | grep '^PROG' | sed -n 1p)
chk ek-off "$ek_o1" "keys=0"

# --- 9. ek-real: real terminal exact keys, only on the private screen ----------------------
if [ "${WAYLAND_DISPLAY:-}" != "" ] && case "$WAYLAND_DISPLAY" in vaanam-test*) true;; *) false;; esac; then
    o=$(/usr/bin/python3 -B "$REPO/tools/exactkeys.py" --binary "$B" 2>&1)
    chk ek-real "$o" "RESULT exact keys: [1-9][0-9]* ok, 0 failed"
    if ! echo "$o" | grep -q "RESULT exact keys: [1-9][0-9]* ok, 0 failed"; then
        echo "$o" | grep '^FAIL' | sed 's/^/    /' || true
    fi
else
    echo "note: ek-real skipped (needs a private screen)"
fi

# --- 10. ek-show: keyshow self-test --------------------------------------------------------
o=$(/usr/bin/python3 -B "$REPO/tools/keyshow.py" --self-test 2>&1)
chk ek-show "$o" "OK"

# --- cleanup -------------------------------------------------------------------------------
rm -f "$T/config.json"
rm -rf "$ek_dir"
