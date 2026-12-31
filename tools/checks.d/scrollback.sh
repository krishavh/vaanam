# Scrollback window checks.
export VAANAM_VIEW_DIR="$T/view"
mkdir -p "$T/sb"

# Save .bashrc for the save/log checks.
sb_had_rc=0
if [ -e "$T/.bashrc" ]; then
  cp "$T/.bashrc" "$T/sb/bashrc.orig"
  sb_had_rc=1
fi
printf "HISTCONTROL=ignoreboth\nPS1='$ '\n" > "$T/sb/rc"
printf 'source "%s"\n' "$T/sb/rc" > "$T/.bashrc"

# 1. Unlimited scrollback.
rm -f "$T/config.json"
printf '%s\n' '{"scrollback": -1}' > "$T/config.json"
o=$(R "$B" --theme aurora --script "ready;keys:seq 1 300000;press:Enter;until:300000;ready;find:^1$;findopt:r;wait:6000;find?;findinfo?;cfg?;quit")
chk sb-unlimited-cfg "$o" "scrollback=-1"
chk sb-first-line "$o" 'status="1 of 1"'
sb_ms=$(echo "$o" | grep -o 'ms=[0-9]*' | tail -1)
echo "note: search in 300000 lines: $sb_ms"

# 2. Default limit.
rm -f "$T/config.json"
o=$(R "$B" --theme aurora --script "ready;keys:seq 1 30000;press:Enter;until:30000;ready;find:^1$;findopt:r;wait:6000;find?;quit")
chk sb-limit "$o" 'status="no match"'

# 3. Wrong and word values.
rm -f "$T/config.json"
printf '%s\n' '{"scrollback": "many"}' > "$T/config.json"
o=$(R "$B" --theme aurora --script "ready;cfg?;quit")
chk sb-wrong "$o" "scrollback=10000"
rm -f "$T/config.json"
printf '%s\n' '{"scrollback": "unlimited"}' > "$T/config.json"
o=$(R "$B" --theme aurora --script "ready;cfg?;quit")
chk sb-word "$o" "scrollback=-1"

# 4. Settings window.
rm -f "$T/config.json"
o=$(R "$B" --theme aurora --script "settings:set:scrollback=-1;wait:500;settings?;quit")
sb_cfg=$(cat "$T/config.json" 2>/dev/null || true)
chk sb-settings "$sb_cfg" '"scrollback": -1'
rm -f "$T/config.json"
o=$(R "$B" --theme aurora --script "settings:set:scrollback=201000;wait:500;settings?;quit")
sb_cfg=$(cat "$T/config.json" 2>/dev/null || true)
chk sb-settings-slider "$sb_cfg" '"scrollback": -1'

# 5. Pager.
cat > "$T/sb/pager.sh" <<'EOF'
#!/bin/bash
sb_file="${!#}"
{
  printf 'FIRST=%s\n' "$(head -n 1 "$sb_file")"
  printf 'LAST=%s\n' "$(tail -n 1 "$sb_file")"
  printf 'LINES=%s\n' "$(wc -l < "$sb_file")"
  printf 'MODE=%s\n' "$(stat -c %a "$sb_file")"
  printf 'FILE=%s\n' "$sb_file"
  printf 'FIRSTSEEN=%s\n' "$(grep -c '^sb-first-line' "$sb_file")"
  printf 'LASTSEEN=%s\n' "$(grep -c '^sb-last-line' "$sb_file")"
} > "$HOME/sb/seen.txt"
echo PAGER-OPEN
read x
EOF
chmod +x "$T/sb/pager.sh"
cat > "$T/sb/out.sh" <<'EOF'
#!/bin/bash
echo sb-first-line
seq 1 2000
echo sb-last-line
EOF
rm -f "$T/sb/seen.txt"
rm -f "$T/config.json"
printf '{"scrollback": -1, "scrollback_command": "%s"}\n' "$T/sb/pager.sh" > "$T/config.json"
o=$(R "$B" --theme aurora --script "ready;keys:bash sb/out.sh;press:Enter;until:sb-last-line;ready;act:scrollback-pager;until:PAGER-OPEN;state;outfiles?;press:Enter;wait:1500;state;outfiles?;quit")
sb_seen=$(cat "$T/sb/seen.txt" 2>/dev/null || true)
chk sb-pager-first "$sb_seen" "FIRSTSEEN=1"
chk sb-pager-last "$sb_seen" "LASTSEEN=1"
chk sb-pager-mode "$sb_seen" "MODE=600"
sb_states=$(echo "$o" | grep '^STATE' || true)
sb_first_state=$(echo "$sb_states" | head -1)
sb_last_state=$(echo "$sb_states" | tail -1)
chk sb-pager-tab "$sb_first_state" "STATE tabs=2"
chk sb-pager-tab "$sb_last_state" "STATE tabs=1"
sb_outfiles=$(echo "$o" | grep '^OUTFILES' || true)
sb_first_out=$(echo "$sb_outfiles" | head -1)
sb_last_out=$(echo "$sb_outfiles" | tail -1)
chk sb-pager-file "$sb_first_out" "OUTFILES n=1 modes=600"
chk sb-pager-gone "$sb_last_out" "OUTFILES n=0"
sb_dir_mode=$(stat -c %a "$T/view" 2>/dev/null || true)
chk sb-pager-dir "MODE=$sb_dir_mode" "MODE=700"

# 6. output-pager.
cat > "$T/sb/out2.sh" <<'EOF'
#!/bin/bash
echo only-this
EOF
rm -f "$T/sb/seen.txt"
rm -f "$T/config.json"
printf '{"scrollback": -1, "scrollback_command": "%s"}\n' "$T/sb/pager.sh" > "$T/config.json"
o=$(R "$B" --theme aurora --script "ready;keys:bash sb/out.sh;press:Enter;until:sb-last-line;ready;keys:bash sb/out2.sh;press:Enter;until:only-this;ready;act:output-pager;until:PAGER-OPEN;press:Enter;wait:1000;quit")
sb_seen2=$(cat "$T/sb/seen.txt" 2>/dev/null || true)
chk sb-output-pager "$sb_seen2" "LAST=only-this"
nochk sb-output-pager "$sb_seen2" "sb-first-line"

# 7. Stale view files.
mkdir -p "$T/view"
printf 'stale\n' > "$T/view/view-999999999-1.txt"
printf 'keep\n' > "$T/view/keep.txt"
rm -f "$T/config.json"
o=$(R "$B" --theme aurora --script "ready;quit")
if [ -e "$T/view/view-999999999-1.txt" ]; then sb_stale=present; else sb_stale=gone; fi
if [ -e "$T/view/keep.txt" ]; then sb_keep=present; else sb_keep=gone; fi
chk sb-stale "STATE=$sb_stale" "STATE=gone"
chk sb-stale-keep "STATE=$sb_keep" "STATE=present"

# 8. Save text.
cat > "$T/sb/plant.sh" <<'EOF'
#!/bin/bash
echo 'export API_TOKEN=tok_planted_12345'
echo 'password: planted-pass'
echo 'ghp_aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa'
echo 'plain-line-ok'
EOF
rm -f "$T/sb/save.txt" "$T/sb/plain.txt"
rm -f "$T/config.json"
o=$(R "$B" --theme aurora --script "ready;keys:bash sb/plant.sh;press:Enter;until:plain-line-ok;ready;keys: echo private-\$((40+2));press:Enter;until:private-42;ready;save-text:$T/sb/save.txt;wait:1500;save-text-plain:$T/sb/plain.txt;wait:1500;quit")
sb_save=$(cat "$T/sb/save.txt" 2>/dev/null || true)
sb_plain=$(cat "$T/sb/plain.txt" 2>/dev/null || true)
chk sb-save-ok "$sb_save" "plain-line-ok"
nochk sb-save-token "$sb_save" "tok_planted"
nochk sb-save-pass "$sb_save" "planted-pass"
nochk sb-save-ghp "$sb_save" "ghp_aaaa"
nochk sb-save-private "$sb_save" "private-42"
chk sb-save-mark "$sb_save" '\[hidden\]'
chk sb-save-private-mark "$sb_save" '\[private command\]'
chk sb-save-plain "$sb_plain" "tok_planted_12345"
sb_save_mode=$(stat -c %a "$T/sb/save.txt" 2>/dev/null || true)
chk sb-save-mode "MODE=$sb_save_mode" "MODE=600"

# 9. Session log.
cat > "$T/sb/alt.sh" <<'EOF'
#!/bin/bash
printf '\033[?1049h\033[H'
echo alt-screen-text
sleep 1.5
printf '\033[?1049l'
echo after-alt
EOF
chmod +x "$T/sb/alt.sh"
rm -rf "$T/data/vaanam/logs"
rm -f "$T/config.json"
o=$(R "$B" --theme aurora --script "ready;act:session-log;wait:500;log?;toast?;keys:bash sb/plant.sh;press:Enter;until:plain-line-ok;ready;keys: echo private-\$((40+2));press:Enter;until:private-42;ready;keys:bash sb/alt.sh;press:Enter;until:after-alt;ready;act:session-log;wait:800;log?;quit")
sb_logs=$(ls "$T/data/vaanam/logs"/*.log 2>/dev/null || true)
sb_log=$(echo "$sb_logs" | head -1)
chk sb-log-on "$o" 'LOG tab=.* on=true'
chk sb-log-toast "$o" "SESSION LOG ON"
sb_logtext=$(cat "$sb_log" 2>/dev/null || true)
chk sb-log-text "$sb_logtext" "plain-line-ok"
nochk sb-log-token "$sb_logtext" "tok_planted"
nochk sb-log-pass "$sb_logtext" "planted-pass"
nochk sb-log-ghp "$sb_logtext" "ghp_aaaa"
nochk sb-log-private "$sb_logtext" "private-42"
sb_log_mode=$(stat -c %a "$sb_log" 2>/dev/null || true)
chk sb-log-mode "MODE=$sb_log_mode" "MODE=600"
sb_log_dir_mode=$(stat -c %a "$T/data/vaanam/logs" 2>/dev/null || true)
chk sb-log-dir "MODE=$sb_log_dir_mode" "MODE=700"
sb_last_log=$(echo "$o" | grep '^LOG' | tail -1)
chk sb-log-off "$sb_last_log" "on=false"
sb_esc=$(grep -c $'\033' "$sb_log" 2>/dev/null || true)
chk sb-log-noesc "ESC=$sb_esc" "ESC=0"
chk sb-log-after-alt "$sb_logtext" "after-alt"
chk sb-log-alt-cmd "$sb_logtext" "bash sb/alt.sh"
nochk sb-log-alt "$sb_logtext" "alt-screen-text"

# 10. Off by default.
rm -rf "$T/data/vaanam/logs"
rm -f "$T/config.json"
o=$(R "$B" --theme aurora --script "ready;quit")
sb_log_count=$(find "$T/data/vaanam/logs" -type f 2>/dev/null | wc -l)
chk sb-log-default "COUNT=$sb_log_count" "COUNT=0"

# 11. Log size limit.
rm -rf "$T/data/vaanam/logs"
rm -f "$T/config.json"
printf '%s\n' '{"session_log": true, "session_log_mb": 1}' > "$T/config.json"
o=$(R "$B" --theme aurora --script "ready;keys:seq 1 400000;press:Enter;until:400000;wait:4000;log?;toast?;quit")
sb_big=0
for sb_f in "$T"/data/vaanam/logs/*.log; do
  [ -e "$sb_f" ] || continue
  sb_sz=$(wc -c < "$sb_f" 2>/dev/null || echo 0)
  sb_sz=${sb_sz//[!0-9]/}
  [ -n "$sb_sz" ] || sb_sz=0
  if [ "$sb_sz" -gt "$sb_big" ]; then sb_big=$sb_sz; fi
done
if [ "$sb_big" -le 1048576 ] && [ "$sb_big" -gt 900000 ]; then sb_size_ok=yes; else sb_size_ok=no; fi
chk sb-log-size "SIZE=$sb_big OK=$sb_size_ok" "OK=yes"
sb_last_log=$(echo "$o" | grep '^LOG' | tail -1)
chk sb-log-stop "$sb_last_log" "on=false"

# 12. Old logs.
rm -rf "$T/data/vaanam/logs"
mkdir -p "$T/data/vaanam/logs"
printf 'old\n' > "$T/data/vaanam/logs/vaanam-2020-01-01-000000-tab1.log"
printf 'keep\n' > "$T/data/vaanam/logs/notes.log"
rm -f "$T/config.json"
printf '%s\n' '{"session_log": true}' > "$T/config.json"
o=$(R "$B" --theme aurora --script "ready;quit")
if [ -e "$T/data/vaanam/logs/vaanam-2020-01-01-000000-tab1.log" ]; then sb_old=present; else sb_old=gone; fi
if [ -e "$T/data/vaanam/logs/notes.log" ]; then sb_old_keep=present; else sb_old_keep=gone; fi
chk sb-log-old "STATE=$sb_old" "STATE=gone"
chk sb-log-old-keep "STATE=$sb_old_keep" "STATE=present"

# 12b. Old logs go even when the log is off.
rm -rf "$T/data/vaanam/logs"
mkdir -p "$T/data/vaanam/logs"
printf 'old\n' > "$T/data/vaanam/logs/vaanam-2020-01-02-000000-tab1.log"
rm -f "$T/config.json"
o=$(R "$B" --theme aurora --script "ready;quit")
if [ -e "$T/data/vaanam/logs/vaanam-2020-01-02-000000-tab1.log" ]; then sb_old_off=present; else sb_old_off=gone; fi
chk sb-log-old-off "STATE=$sb_old_off" "STATE=gone"

# 13. Real pointer events (private screen only).
case "${WAYLAND_DISPLAY:-}" in
  vaanam-test*)
    o=$(/usr/bin/python3 "$REPO/tools/pointertest.py" "$B" 2>/dev/null | grep '^REAL')
    chk sb-real-block "$o" "REAL block-primary ok"
    chk sb-real-mouse "$o" "REAL mouse-in-copy ok"
    chk sb-real-mouse-after "$o" "REAL mouse-after ok"
    ;;
  *)
    echo "note: no private screen, pointer test skipped"
    ;;
esac

# Cleanup.
if [ "$sb_had_rc" = 1 ]; then
  cp "$T/sb/bashrc.orig" "$T/.bashrc"
else
  rm -f "$T/.bashrc"
fi
rm -rf "$T/sb" "$T/view" "$T/config.json" "$T/data/vaanam/logs"
unset VAANAM_VIEW_DIR
