# Long-run checks: prompt rows, badges after a dead window, resize, live counts.
SK=$(mktemp -d)
printf 'PS1="$ "\n' > "$SK/.bashrc"
SK_PID=
sk_tr(){ HOME=$SK VAANAM_CONFIG_DIR=$SK XDG_DATA_HOME=$SK/data VAANAM_CTL_DIR=$SK/ctl SHELL=/bin/bash BASH_SILENCE_DEPRECATION_WARNING=1 timeout -k 5 90 "$@" 2>&1; }
sk_start(){ printf '%s\n' "$1" > "$SK/config.json"; rm -rf "$SK/ctl"; HOME=$SK VAANAM_CONFIG_DIR=$SK XDG_DATA_HOME=$SK/data VAANAM_CTL_DIR=$SK/ctl SHELL=/bin/bash BASH_SILENCE_DEPRECATION_WARNING=1 timeout -k 5 90 "$B" --theme aurora --no-hud --script "$2" > "$SK/out" 2>&1 & SK_PID=$!; }
sk_end(){ kill -TERM "$SK_PID" 2>/dev/null || true; wait "$SK_PID" 2>/dev/null || true; SK_OUT=$(cat "$SK/out" 2>/dev/null); }
sk_live_nums(){ printf '%s\n' "$1" | grep '^LIVE' | tail -n 1 | grep -o 'term=[0-9]*\|vte=[0-9]*\|wire=[0-9]*' | tr '\n' ' '; }

# 1. Five commands typed ahead: every prompt row is right.
o=$(sk_tr "$B" --theme aurora --no-hud --script "ready;keys:sleep 0.5
false
seq 3
ls /nope
echo la''st;press:Enter;until:last;ready;rows?;quit")
chk soak-ahead-rows "$o" "ROWS n=5 right=5"

# 2. A long wrapped command typed ahead behind sleep.
LONG=$(printf 'a%.0s' $(seq 1 300))
o=$(sk_tr "$B" --theme aurora --no-hud --script "ready;keys:sleep 0.4
echo $LONG
echo short;press:Enter;until:short;ready;rows?;quit")
chk soak-ahead-long "$o" "ROWS n=3 right=3"

# 3. A two-line prompt with three commands typed ahead.
cat > "$SK/.bashrc" <<'EOF'
PS1="top\n$ "
EOF
o=$(sk_tr "$B" --theme aurora --no-hud --script "ready;keys:echo one
echo two
echo three;press:Enter;until:three;ready;rows?;quit")
chk soak-ahead-twoline "$o" "ROWS n=3 right=3"
printf 'PS1="$ "\n' > "$SK/.bashrc"

# 4. Sixty commands typed ahead: the last eight rows are right.
MANY=
i=0
while [ $i -lt 60 ]; do MANY="${MANY}true
"; i=$((i+1)); done
MANY="${MANY}echo do''ne"
o=$(sk_tr "$B" --theme aurora --no-hud --script "ready;keys:${MANY};press:Enter;until:done;ready;rows?;quit")
chk soak-ahead-many "$o" "ROWS n=8 right=8"

# 5. A dead window leaves its badge row for the next window.
rm -rf "$SK/run5"; mkdir -p "$SK/run5"
printf '{}\n' > "$SK/config.json"
{ HOME=$SK VAANAM_CONFIG_DIR=$SK XDG_DATA_HOME=$SK/data VAANAM_ANCHOR_DIR=$SK/run5 VAANAM_RESTORE=1 SHELL=/bin/bash BASH_SILENCE_DEPRECATION_WARNING=1 timeout -k 5 90 "$B" --theme aurora --no-hud --script "ready;keys:seq 5 && sleep 6 && false;press:Enter;wait:1500;save;die" > "$SK/out5a" 2>&1; } 2>/dev/null
o=$(HOME=$SK VAANAM_CONFIG_DIR=$SK XDG_DATA_HOME=$SK/data VAANAM_ANCHOR_DIR=$SK/run5 VAANAM_RESTORE=1 SHELL=/bin/bash BASH_SILENCE_DEPRECATION_WARNING=1 timeout -k 5 90 "$B" --theme aurora --no-hud --script "wait:2500;until:\$ ;wait:5500;rows?;badges?;quit" 2>&1)
chk soak-dead-badge-row "$o" "ROWS n=1 right=1"
chk soak-dead-badge-exit "$o" "exit 1"

# 6. A resize while a command runs keeps the prompt row.
o=$(sk_tr "$B" --theme aurora --no-hud --script "ready;keys:sleep 3;press:Enter;wait:400;size:700x500;wait:3200;ready;rows?;quit")
chk soak-resize-row "$o" "ROWS n=1 right=1"

# 7. Closing panes and tabs gives the terminals back.
o=$(sk_tr "$B" --theme aurora --no-hud --script "ready;live?;newtab;ready;act:split-right;ready;act:close-pane;closetab;wait:1500;live?;quit")
l1=$(printf '%s\n' "$o" | grep '^LIVE' | sed -n '1p')
l2=$(printf '%s\n' "$o" | grep '^LIVE' | tail -n 1)
n1=$(sk_live_nums "$l1")
n2=$(sk_live_nums "$l2")
t1=$(printf '%s\n' "$n1" | grep -o 'term=[0-9]*' | cut -d= -f2)
t2=$(printf '%s\n' "$n2" | grep -o 'term=[0-9]*' | cut -d= -f2)
w1=$(printf '%s\n' "$n1" | grep -o 'wire=[0-9]*' | cut -d= -f2)
w2=$(printf '%s\n' "$n2" | grep -o 'wire=[0-9]*' | cut -d= -f2)
v1=$(printf '%s\n' "$n1" | grep -o 'vte=[0-9]*' | cut -d= -f2)
v2=$(printf '%s\n' "$n2" | grep -o 'vte=[0-9]*' | cut -d= -f2)
chk soak-live-back "$([ -n "$t1" ] && [ "$t1" = "$t2" ] && [ "$w1" = "$w2" ] && echo same || echo "term $t1/$t2 wire $w1/$w2")" "same"
dv=$((v2 - v1))
chk soak-live-vte "$([ -n "$v1" ] && [ "$dv" -ge 0 ] && [ "$dv" -le 2 ] && echo ok || echo "vte $v1 -> $v2")" "ok"

rm -rf "$SK"
