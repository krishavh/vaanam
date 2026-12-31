# Quick window checks: one window, two calls, hidden rest, kill -9, settings, move/drop, workspaces, closed panes.
QK=$(mktemp -d)
printf 'PS1="$ "\n' > "$QK/.bashrc"
mkdir -p "$QK/run"
printf '{"quick_hide": false}\n' > "$QK/config.json"

qk_now(){ python3 -c 'import time;print(int(time.monotonic()*1000))'; }
qk_env(){ env HOME="$QK" VAANAM_CONFIG_DIR="$QK" XDG_DATA_HOME="$QK/data" VAANAM_ANCHOR_DIR="$QK/run" SHELL=/bin/bash VAANAM_TRACE_QUICK=1 "$@"; }
qk_run(){ qk_o=$1; shift; env HOME="$QK" VAANAM_CONFIG_DIR="$QK" XDG_DATA_HOME="$QK/data" VAANAM_ANCHOR_DIR="$QK/run" SHELL=/bin/bash VAANAM_TRACE_QUICK=1 "$@" >"$qk_o" 2>&1 & qk_new=$!; }
qk_child(){ qk_cp=$1; qk_cd=$(( $(qk_now) + 5000 )); while [ "$(qk_now)" -lt "$qk_cd" ]; do qk_cc=$(pgrep -P "$qk_cp" 2>/dev/null | head -n 1); if [ -n "$qk_cc" ]; then printf '%s\n' "$qk_cc"; return 0; fi; sleep 0.05; done; return 1; }
qk_poll=
qk_i=0
while [ "$qk_i" -lt 500 ]; do
    qk_poll="${qk_poll}wait:250;quick?;pids?;"
    qk_i=$((qk_i+1))
done
qk_last(){ grep "^$2" "$1" 2>/dev/null | tail -n 1; }
qk_is(){
    qk_file=$1
    qk_pat=$2
    qk_secs=${3:-15}
    qk_deadline=$(( $(qk_now) + qk_secs * 1000 ))
    while :; do
        qk_line=$(qk_last "$qk_file" "QUICK ")
        if printf '%s\n' "$qk_line" | grep -q -- "$qk_pat"; then
            return 0
        fi
        [ "$(qk_now)" -ge "$qk_deadline" ] && return 1
        sleep 0.1
    done
}
qk_call(){ qk_env timeout -k 2 20 "$B" --quick </dev/null >>"$QK/calls" 2>&1; }
qk_end(){ kill -TERM "$1" 2>/dev/null || true; wait "$1" 2>/dev/null || true; }
qk_wait_file(){ qk_file=$1; qk_pat=$2; qk_secs=${3:-15}; qk_deadline=$(( $(qk_now) + qk_secs * 1000 )); while [ "$(qk_now)" -lt "$qk_deadline" ]; do grep -q -- "$qk_pat" "$qk_file" 2>/dev/null && return 0; sleep 0.1; done; return 1; }
qk_wait_quick(){ qk_file=$1; qk_pat=$2; qk_secs=${3:-15}; qk_deadline=$(( $(qk_now) + qk_secs * 1000 )); while [ "$(qk_now)" -lt "$qk_deadline" ]; do grep -q "^QUICK .*$qk_pat" "$qk_file" 2>/dev/null && return 0; sleep 0.1; done; return 1; }
qk_wait_frame(){ qk_file=$1; qk_before=$2; qk_secs=${3:-15}; qk_deadline=$(( $(qk_now) + qk_secs * 1000 )); while [ "$(qk_now)" -lt "$qk_deadline" ]; do qk_n=$(grep -c '^QUICK-FRAME ' "$qk_file" 2>/dev/null || true); [ "${qk_n:-0}" -gt "$qk_before" ] && return 0; sleep 0.05; done; return 1; }

# 1. Two first calls at the same moment give one window.
qk_run "$QK/a" VAANAM_RESTORE=1 VAANAM_SCRIPT_GAP=50 timeout -k 5 150 "$B" --quick --theme aurora --script "ready;$qk_poll"
qk_pa=$qk_new
qk_run "$QK/b" VAANAM_RESTORE=1 VAANAM_SCRIPT_GAP=50 timeout -k 5 150 "$B" --quick --theme aurora --script "ready;$qk_poll"
qk_pb=$qk_new
qk_deadline=$(( $(qk_now) + 20000 ))
while [ "$(qk_now)" -lt "$qk_deadline" ]; do
    if grep -q '^QUICK mine=true visible=true' "$QK/a" 2>/dev/null || grep -q '^QUICK mine=true visible=true' "$QK/b" 2>/dev/null; then
        break
    fi
    sleep 0.1
done
qk_deadline=$(( $(qk_now) + 15000 ))
while [ "$(qk_now)" -lt "$qk_deadline" ]; do
    qk_aa=0; kill -0 "$qk_pa" 2>/dev/null && qk_aa=1
    qk_ab=0; kill -0 "$qk_pb" 2>/dev/null && qk_ab=1
    [ "$qk_aa" -eq 0 ] || [ "$qk_ab" -eq 0 ] && break
    sleep 0.1
done
qk_aa=0; kill -0 "$qk_pa" 2>/dev/null && qk_aa=1
qk_ab=0; kill -0 "$qk_pb" 2>/dev/null && qk_ab=1
if [ "$qk_aa" -eq 1 ] && [ "$qk_ab" -eq 0 ]; then
    qk_f="$QK/a"; qk_pid=$qk_pa; qk_ended=$qk_pb
elif [ "$qk_ab" -eq 1 ] && [ "$qk_aa" -eq 0 ]; then
    qk_f="$QK/b"; qk_pid=$qk_pb; qk_ended=$qk_pa
else
    if grep -q '^QUICK ' "$QK/a" 2>/dev/null; then qk_f="$QK/a"; qk_pid=$qk_pa; qk_ended=$qk_pb; else qk_f="$QK/b"; qk_pid=$qk_pb; qk_ended=$qk_pa; fi
fi
qk_n=0
grep -q '^QUICK ' "$QK/a" 2>/dev/null && qk_n=$((qk_n+1))
grep -q '^QUICK ' "$QK/b" 2>/dev/null && qk_n=$((qk_n+1))
chk quick-one "files=$qk_n" "files=1"
qk_aa=0; kill -0 "$qk_pa" 2>/dev/null && qk_aa=1
qk_ab=0; kill -0 "$qk_pb" 2>/dev/null && qk_ab=1
qk_left=$((qk_aa + qk_ab))
wait "$qk_ended" 2>/dev/null; qk_rc=$?
chk quick-other-ended "left=$qk_left rc=$qk_rc" "left=1 rc=0"
qk_app=$(qk_child "$qk_pid")
sleep 1
qk_q=$(qk_last "$qk_f" "QUICK ")
chk quick-shown "$qk_q" "visible=true"
qk_w=$(printf '%s\n' "$qk_q" | sed -n 's/.*size=\([0-9][0-9]*\)x.*/\1/p')
qk_ok=no; [ "${qk_w:-0}" -ge 1000 ] && qk_ok=yes
chk quick-size "width=$qk_w ok=$qk_ok" "ok=yes"

# 2. Call, call, call: shown, hidden, shown, the same shell.
qk_pids_before=$(qk_last "$qk_f" "PIDS ")
qk_call
qk_is "$qk_f" 'visible=false' 15
chk quick-hides "$(qk_last "$qk_f" "QUICK ")" "visible=false"
qk_call
qk_is "$qk_f" 'visible=true' 15
chk quick-shows "$(qk_last "$qk_f" "QUICK ")" "visible=true"
qk_pids_after=$(qk_last "$qk_f" "PIDS ")
qk_same=no
[ "$qk_pids_before" = "$qk_pids_after" ] && printf '%s\n' "$qk_pids_after" | grep -q '[0-9]' && qk_same=yes
chk quick-same-shell "same=$qk_same pids=$qk_pids_after" "same=yes"
qk_times=
qk_i=0
while [ "$qk_i" -lt 5 ]; do
    sleep 0.3  # a call less than 120 ms after the last one is a bounce of the key
    qk_call
    qk_is "$qk_f" 'visible=false' 15
    sleep 0.3
    qk_before=$(grep -c '^QUICK-FRAME ' "$qk_f" 2>/dev/null || true)
    qk_t0=$(qk_now)
    qk_call
    qk_wait_frame "$qk_f" "${qk_before:-0}" 15
    qk_at=$(qk_last "$qk_f" "QUICK-FRAME " | sed -n 's/.*at=\([0-9][0-9]*\).*/\1/p')
    qk_dt=$(( ${qk_at:-$qk_t0} - qk_t0 ))
    [ "$qk_dt" -lt 0 ] && qk_dt=9999  # no new frame came
    qk_times="${qk_times}${qk_dt} "
    qk_i=$((qk_i+1))
done
qk_sorted=$(printf '%s\n' $qk_times | sort -n)
qk_best=$(printf '%s\n' "$qk_sorted" | sed -n '1p')
qk_mid=$(printf '%s\n' "$qk_sorted" | sed -n '3p')
echo "note: quick window, call to first frame: best $qk_best ms, middle $qk_mid ms of 5"
qk_fast=no; [ "${qk_best:-9999}" -lt 1000 ] && qk_fast=yes
chk quick-fast "best=$qk_best fast=$qk_fast" "fast=yes"

# 3. Two calls at the same moment while it is hidden.
sleep 0.3  # not a bounce of the last call of the loop above
qk_call
qk_is "$qk_f" 'visible=false' 15
sleep 0.3  # not a bounce of the last call
qk_call & qk_c1=$!
qk_call & qk_c2=$!
wait "$qk_c1" 2>/dev/null || true
wait "$qk_c2" 2>/dev/null || true
sleep 1
chk quick-two-calls "$(qk_last "$qk_f" "QUICK ")" "visible=true"

# 4. A hidden window rests.
qk_call
qk_is "$qk_f" 'visible=false' 15
sleep 1
qk_q1=$(qk_last "$qk_f" "QUICK ")
qk_frames1=$(printf '%s\n' "$qk_q1" | sed -n 's/.*frames=\([0-9][0-9]*\).*/\1/p')
qk_sky1=$(printf '%s\n' "$qk_q1" | sed -n 's/.*sky=\([0-9][0-9]*\).*/\1/p')
qk_cpu1=
if [ -r "/proc/$qk_app/stat" ]; then
    qk_cpu1=$(awk '{print $14+$15}' "/proc/$qk_app/stat" 2>/dev/null)
fi
qk_cnt1=$(grep -c '^QUICK ' "$qk_f" 2>/dev/null || true)
sleep 20
qk_q2=$(qk_last "$qk_f" "QUICK ")
qk_frames2=$(printf '%s\n' "$qk_q2" | sed -n 's/.*frames=\([0-9][0-9]*\).*/\1/p')
qk_sky2=$(printf '%s\n' "$qk_q2" | sed -n 's/.*sky=\([0-9][0-9]*\).*/\1/p')
qk_cpu2=
if [ -r "/proc/$qk_app/stat" ]; then
    qk_cpu2=$(awk '{print $14+$15}' "/proc/$qk_app/stat" 2>/dev/null)
fi
qk_cnt2=$(grep -c '^QUICK ' "$qk_f" 2>/dev/null || true)
qk_same=no; [ "$qk_frames1" = "$qk_frames2" ] && [ "$qk_sky1" = "$qk_sky2" ] && qk_same=yes
chk quick-no-frames "frames=$qk_frames1/$qk_frames2 sky=$qk_sky1/$qk_sky2 same=$qk_same" "same=yes"
qk_cpu=0
if [ -n "$qk_cpu1" ] && [ -n "$qk_cpu2" ]; then
    qk_clk=$(getconf CLK_TCK 2>/dev/null || echo 100)
    qk_cpu=$(awk -v a="$qk_cpu1" -v b="$qk_cpu2" -v c="$qk_clk" 'BEGIN{printf "%.2f", (b-a)/20/c*100}')
fi
echo "note: hidden quick window: $qk_cpu % CPU"
qk_low=no; awk -v v="$qk_cpu" 'BEGIN{exit !(v < 1.0)}' && qk_low=yes
chk quick-no-cpu "cpu=$qk_cpu low=$qk_low" "low=yes"
qk_grew=no; [ "${qk_cnt2:-0}" -gt "${qk_cnt1:-0}" ] && qk_grew=yes
chk quick-alive "before=$qk_cnt1 after=$qk_cnt2 grew=$qk_grew" "grew=yes"

# 5. kill -9, then a new call.
qk_shell_pid=$(printf '%s\n' "$qk_pids_before" | grep -o '[0-9][0-9]*' | head -n 1)
kill -9 "$qk_app" 2>/dev/null || true
qk_deadline=$(( $(qk_now) + 10000 ))
while [ "$(qk_now)" -lt "$qk_deadline" ]; do
    kill -0 "$qk_pid" 2>/dev/null || break
    sleep 0.1
done
wait "$qk_pid" 2>/dev/null || true
qk_run "$QK/c" VAANAM_RESTORE=1 VAANAM_SCRIPT_GAP=50 timeout -k 5 150 "$B" --quick --theme aurora --script "ready;$qk_poll"
qk_cpid=$qk_new
qk_wait_quick "$QK/c" 'visible=true' 20
qk_wait_file "$QK/c" '^PIDS [0-9]' 20
chk quick-after-kill "$(qk_last "$QK/c" "QUICK ")" "visible=true"
qk_cpids=$(qk_last "$QK/c" "PIDS ")
qk_back=no
printf '%s\n' "$qk_cpids" | grep -q "[^0-9]$qk_shell_pid\([^0-9]\|$\)" && qk_back=yes
chk quick-shell-back "back=$qk_back pids=$qk_cpids" "back=yes"
if [ -e "$QK/session.json" ]; then qk_ns=no; else qk_ns=yes; fi
chk quick-no-session "no_session=$qk_ns" "no_session=yes"
qk_capp=$(qk_child "$qk_cpid")
kill -TERM "$qk_capp" 2>/dev/null || true
qk_deadline=$(( $(qk_now) + 5000 ))
qk_gone=no
while [ "$(qk_now)" -lt "$qk_deadline" ]; do
    if ! kill -0 "$qk_shell_pid" 2>/dev/null; then qk_gone=yes; break; fi
    sleep 0.1
done
chk quick-end "gone=$qk_gone" "gone=yes"
qk_end "$qk_cpid"
qk_env timeout -k 5 60 "$B" --theme aurora --script "ready;quick?;quit" >"$QK/normal" 2>&1
chk quick-not-asked "$(qk_last "$QK/normal" "QUICK ")" "mine=false"

# 6. The setting quick_size and the key text.
printf '{"quick_hide": false, "quick_size": "max"}\n' > "$QK/config.json"
qk_env timeout -k 5 60 "$B" --quick --theme aurora --script "ready;wait:500;quick?;quit" >"$QK/max" 2>&1
chk quick-max "$(qk_last "$QK/max" "QUICK ")" "max=true"
printf '{"quick_hide": false, "quick_key": "Shift+A"}\n' > "$QK/config.json"
qk_env timeout -k 5 60 "$B" --quick --theme aurora --script "ready;quickkey?;quit" >"$QK/key" 2>&1
chk quick-key-wrong "$(qk_last "$QK/key" "QUICKKEY ")" "state=off"
rm -f "$QK/config.json"

# 7. A tab goes to the next window (Ctrl+Alt+J) and a dropped tab.
qk_w2poll=
qk_i=0
while [ "$qk_i" -lt 300 ]; do qk_w2poll="${qk_w2poll}wait:250;state;pids?;"; qk_i=$((qk_i+1)); done
qk_run "$QK/w2" VAANAM_SCRIPT_GAP=50 timeout -k 5 120 "$B" --theme aurora --script "ready;$qk_w2poll"
qk_w2pid=$qk_new
qk_wait_file "$QK/w2" '^STATE ' 20
qk_run "$QK/q7" VAANAM_SCRIPT_GAP=50 timeout -k 5 150 "$B" --quick --theme aurora --script "ready;$qk_poll"
qk_q7pid=$qk_new
qk_wait_quick "$QK/q7" 'visible=true' 20
qk_call
qk_is "$QK/q7" 'visible=false' 15
qk_run "$QK/w1" VAANAM_SCRIPT_GAP=50 timeout -k 5 120 "$B" --theme aurora --script "ready;newtab;ready;keys:echo mo''ved-one;press:Enter;until:moved-one;keys:sleep 63.21;press:Enter;wait:600;pids?;act:tab-to-window;wait:2500;state;pids?;quit"
qk_w1pid=$qk_new
qk_wait_file "$QK/w1" '^STATE ' 20
qk_deadline=$(( $(qk_now) + 20000 ))
while [ "$(qk_now)" -lt "$qk_deadline" ]; do
    grep -q '^STATE .*tabs=2' "$QK/w2" 2>/dev/null && break
    sleep 0.1
done
wait "$qk_w1pid" 2>/dev/null || true
chk two-j-left "$(qk_last "$QK/w1" "STATE ")" "tabs=1"
qk_w2state=$(grep '^STATE .*tabs=2' "$QK/w2" 2>/dev/null | tail -n 1)
chk two-j-came "$qk_w2state" "tabs=2"
qk_w1pids=$(grep '^PIDS ' "$QK/w1" 2>/dev/null | head -n 1)
qk_w1last=$(printf '%s\n' "$qk_w1pids" | grep -o '[0-9][0-9]*' | tail -n 1)
qk_w2pids=$(qk_last "$QK/w2" "PIDS ")
qk_w2last=$(printf '%s\n' "$qk_w2pids" | grep -o '[0-9][0-9]*' | tail -n 1)
qk_jpid=no; [ -n "$qk_w1last" ] && [ "$qk_w1last" = "$qk_w2last" ] && qk_jpid=yes
chk two-j-pid "w1=$qk_w1last w2=$qk_w2last same=$qk_jpid" "same=yes"
qk_alive=no; pgrep -x sleep -a 2>/dev/null | grep -q '63.21' && qk_alive=yes
chk two-j-alive "alive=$qk_alive" "alive=yes"
qk_q7last=$(qk_last "$QK/q7" "QUICK ")
qk_q7pids=$(qk_last "$QK/q7" "PIDS ")
qk_q7n=$(printf '%s\n' "$qk_q7pids" | grep -o '[0-9][0-9]*' | wc -l | tr -d ' ')
qk_nq=no; printf '%s\n' "$qk_q7last" | grep -q 'visible=false' && [ "$qk_q7n" = "1" ] && qk_nq=yes
chk two-j-not-quick "visible=$qk_q7last pids=$qk_q7n ok=$qk_nq" "ok=yes"
qk_end "$qk_q7pid"
qk_w3poll=
qk_i=0
while [ "$qk_i" -lt 300 ]; do qk_w3poll="${qk_w3poll}wait:250;state;pids?;"; qk_i=$((qk_i+1)); done
qk_run "$QK/w3" VAANAM_SCRIPT_GAP=50 timeout -k 5 120 "$B" --theme aurora --script "ready;newtab;ready;pids?;tabs-of?;$qk_w3poll"
qk_w3pid=$qk_new
qk_wait_file "$QK/w3" '^STATE ' 20
qk_w3app=$(qk_child "$qk_w3pid")
qk_w3pids=$(grep '^PIDS ' "$QK/w3" 2>/dev/null | head -n 1)
qk_w3last=$(printf '%s\n' "$qk_w3pids" | grep -o '[0-9][0-9]*' | tail -n 1)
qk_run "$QK/w4" VAANAM_SCRIPT_GAP=50 timeout -k 5 120 "$B" --theme aurora --script "ready;drop-tab:vaanam-tab:2:$qk_w3app;wait:2500;state;pids?;quit"
qk_w4pid=$qk_new
qk_wait_file "$QK/w4" '^STATE ' 20
qk_deadline=$(( $(qk_now) + 20000 ))
while [ "$(qk_now)" -lt "$qk_deadline" ]; do
    grep -q '^STATE .*tabs=2' "$QK/w4" 2>/dev/null && break
    sleep 0.1
done
wait "$qk_w4pid" 2>/dev/null || true
chk two-drop-came "$(qk_last "$QK/w4" "STATE ")" "tabs=2"
qk_w4pids=$(qk_last "$QK/w4" "PIDS ")
qk_w4last=$(printf '%s\n' "$qk_w4pids" | grep -o '[0-9][0-9]*' | tail -n 1)
qk_dpid=no; [ -n "$qk_w3last" ] && [ "$qk_w3last" = "$qk_w4last" ] && qk_dpid=yes
chk two-drop-pid "w3=$qk_w3last w4=$qk_w4last same=$qk_dpid" "same=yes"
qk_deadline=$(( $(qk_now) + 20000 ))
while [ "$(qk_now)" -lt "$qk_deadline" ]; do
    grep -q '^STATE .*tabs=1' "$QK/w3" 2>/dev/null && break
    sleep 0.1
done
chk two-drop-left "$(qk_last "$QK/w3" "STATE ")" "tabs=1"
qk_end "$qk_w1pid"
qk_end "$qk_w2pid"
qk_end "$qk_w3pid"
qk_end "$qk_w4pid"
pkill -f "sleep 63.21" 2>/dev/null || true

# 8. Workspaces with two and three windows.
qk_run "$QK/x2" VAANAM_SCRIPT_GAP=50 timeout -k 5 120 "$B" --theme aurora --cwd /usr/share --script "ready;newtab;ready;wait:60000;quit"
qk_x2pid=$qk_new
qk_run "$QK/x3" VAANAM_SCRIPT_GAP=50 timeout -k 5 120 "$B" --theme aurora --cwd /etc --script "ready;wait:60000;quit"
qk_x3pid=$qk_new
qk_i=0; while [ "$qk_i" -lt 100 ] && [ "$(grep -c '^READY ok' "$QK/x2" 2>/dev/null)" != 2 ]; do sleep 0.2; qk_i=$((qk_i+1)); done
qk_wait_file "$QK/x3" '^READY ok' 20
qk_env timeout -k 5 120 "$B" --theme aurora --cwd /usr --script "ready;workspace-save:trio;wait:300;workspaces?;quit" >"$QK/ws3" 2>&1
chk ws3-saved "$(qk_last "$QK/ws3" "WORKSPACES ")" "trio \[3 windows, 4 tabs\]"
qk_end "$qk_x3pid"
qk_env timeout -k 5 120 "$B" --theme aurora --cwd /usr --script "ready;workspace-save:duo;wait:300;workspaces?;quit" >"$QK/ws2" 2>&1
chk ws2-saved "$(qk_last "$QK/ws2" "WORKSPACES ")" "duo \[2 windows, 3 tabs\]"
qk_end "$qk_x2pid"
qk_env VAANAM_TAKE_SCRIPT="ready;state;quit" VAANAM_TAKE_OUT="$QK/t3" timeout -k 5 120 "$B" --theme aurora --workspace trio --script "ready;state;quit" >"$QK/t3.0" 2>&1 &
qk_t30=$!
qk_wait_file "$QK/t3.0" '^STATE ' 20
qk_wait_file "$QK/t3.1" '^STATE ' 20
qk_wait_file "$QK/t3.2" '^STATE ' 20
qk_pairs=
for qk_file in "$QK/t3.0" "$QK/t3.1" "$QK/t3.2"; do
    qk_st=$(qk_last "$qk_file" "STATE ")
    qk_tabs=$(printf '%s\n' "$qk_st" | sed -n 's/.*tabs=\([0-9][0-9]*\).*/\1/p')
    qk_cwd=$(printf '%s\n' "$qk_st" | sed -n 's/.*cwd=\([^ ]*\).*/\1/p')
    qk_pairs="${qk_pairs}tabs=$qk_tabs cwd=$qk_cwd
"
done
qk_sorted=$(printf '%s' "$qk_pairs" | sort)
qk_expect='tabs=1 cwd=/etc
tabs=1 cwd=/usr
tabs=2 cwd=/usr/share'
qk_ok=no; [ "$qk_sorted" = "$qk_expect" ] && qk_ok=yes
chk ws3-windows "pairs=$qk_sorted ok=$qk_ok" "ok=yes"
qk_first=$(qk_last "$QK/t3.0" "STATE ")
chk ws3-first "$qk_first" "tabs=1 .*cwd=/usr"
qk_env VAANAM_TAKE_SCRIPT="ready;state;quit" VAANAM_TAKE_OUT="$QK/t2" timeout -k 5 120 "$B" --theme aurora --workspace duo --script "ready;state;quit" >"$QK/t2.0" 2>&1 &
qk_t20=$!
qk_wait_file "$QK/t2.0" '^STATE ' 20
qk_wait_file "$QK/t2.1" '^STATE ' 20
qk_pairs=
for qk_file in "$QK/t2.0" "$QK/t2.1"; do
    qk_st=$(qk_last "$qk_file" "STATE ")
    qk_tabs=$(printf '%s\n' "$qk_st" | sed -n 's/.*tabs=\([0-9][0-9]*\).*/\1/p')
    qk_cwd=$(printf '%s\n' "$qk_st" | sed -n 's/.*cwd=\([^ ]*\).*/\1/p')
    qk_pairs="${qk_pairs}tabs=$qk_tabs cwd=$qk_cwd
"
done
qk_sorted=$(printf '%s' "$qk_pairs" | sort)
qk_expect='tabs=1 cwd=/usr
tabs=2 cwd=/usr/share'
qk_ok=no; [ "$qk_sorted" = "$qk_expect" ] && qk_ok=yes
chk ws2-windows "pairs=$qk_sorted ok=$qk_ok" "ok=yes"
printf '{"control": "write", "control_text": "all"}\n' > "$QK/config.json"
qk_ctl_poll=
qk_i=0
while [ "$qk_i" -lt 300 ]; do qk_ctl_poll="${qk_ctl_poll}wait:250;state;"; qk_i=$((qk_i+1)); done
qk_run "$QK/ctlwin" VAANAM_CTL_DIR="$QK/ctl" VAANAM_SCRIPT_GAP=50 timeout -k 5 120 "$B" --theme aurora --script "ready;$qk_ctl_poll"
qk_ctlpid=$qk_new
qk_wait_file "$QK/ctlwin" '^STATE ' 20
qk_ctl_rc=1
qk_i=0
while [ "$qk_i" -lt 75 ]; do
    qk_ctl_out=$(qk_env VAANAM_CTL_DIR="$QK/ctl" timeout -k 2 30 "$B" ctl open trio 2>&1); qk_ctl_rc=$?
    [ "$qk_ctl_rc" -eq 0 ] && break
    sleep 0.2
    qk_i=$((qk_i+1))
done
qk_deadline=$(( $(qk_now) + 20000 ))
while [ "$(qk_now)" -lt "$qk_deadline" ]; do
    grep -q '^STATE .*tabs=5' "$QK/ctlwin" 2>/dev/null && break
    sleep 0.1
done
qk_ok=no; [ "$qk_ctl_rc" -eq 0 ] && grep -q '^STATE .*tabs=5' "$QK/ctlwin" 2>/dev/null && qk_ok=yes
chk ws3-ctl "rc=$qk_ctl_rc ok=$qk_ok" "ok=yes"
qk_end "$qk_ctlpid"
rm -f "$QK/config.json"

# 9. Questions before a workspace is lost.
qk_env VAANAM_SCRIPT_GAP=20 timeout -k 5 120 "$B" --theme aurora --script "ready;workspace-save:duo;wait:200;act:save-workspace;wait:100;name:duo;wait:100;asks?;wait:500;asks:esc;wait:100;asks?;act:workspace-rename:duo;wait:100;asks?;name:solo;wait:300;workspaces?;act:workspace-delete:solo;wait:50;asks?;asks:enter;asks?;wait:700;asks:enter;wait:300;workspaces?;quit" >"$QK/asks" 2>&1
qk_a1=$(grep '^ASKS ' "$QK/asks" 2>/dev/null | sed -n '1p')
chk ws-asks-replace "$qk_a1" 'ASKS open=true kind=replace text="Workspace duo exists'
qk_a2=$(grep '^ASKS ' "$QK/asks" 2>/dev/null | sed -n '2p')
chk ws-esc "$qk_a2" "open=false"
qk_ren=$(grep '^ASKS ' "$QK/asks" 2>/dev/null | grep 'kind=rename' | head -n 1)
chk ws-rename "$qk_ren" "kind=rename"
qk_wslist=$(grep '^WORKSPACES ' "$QK/asks" 2>/dev/null | sed -n '1p')
qk_ok=no; printf '%s\n' "$qk_wslist" | grep -q 'solo' && ! printf '%s\n' "$qk_wslist" | grep -q 'duo \[' && qk_ok=yes
chk ws-rename-list "list=$qk_wslist ok=$qk_ok" "ok=yes"
qk_del=$(grep '^ASKS ' "$QK/asks" 2>/dev/null | grep 'kind=delete' | head -n 1)
chk ws-delete-kind "$qk_del" "kind=delete"
qk_asks=$(grep '^ASKS ' "$QK/asks" 2>/dev/null)
qk_del_slow=$(printf '%s\n' "$qk_asks" | grep 'kind=delete' | sed -n '2p')
chk ws-delete-slow "$qk_del_slow" "open=true"
qk_wsend=$(qk_last "$QK/asks" "WORKSPACES ")
qk_ok=no; ! printf '%s\n' "$qk_wsend" | grep -q 'solo' && qk_ok=yes
chk ws-delete "list=$qk_wsend ok=$qk_ok" "ok=yes"
qk_ok=no; printf '%s\n' "$qk_wsend" | grep -q 'trio' && qk_ok=yes
chk ws-delete-only-one "list=$qk_wsend ok=$qk_ok" "ok=yes"

# 10. A closed pane comes back.
qk_env timeout -k 5 120 "$B" --theme aurora --script "ready;act:split-right;wait:600;ready;act:split-down;wait:600;ready;keys:cd /usr/share;press:Enter;wait:300;keys:echo pa''ne-text;press:Enter;until:pane-text;panes?;act:close-pane;wait:400;panes?;closed-kinds?;act:reopen-tab;wait:900;panes?;state;lines?;act:reopen-tab;toast?;quit" >"$QK/pane" 2>&1
qk_p1=$(grep '^PANES ' "$QK/pane" 2>/dev/null | sed -n '1p')
qk_p2=$(grep '^PANES ' "$QK/pane" 2>/dev/null | sed -n '2p')
qk_p3=$(grep '^PANES ' "$QK/pane" 2>/dev/null | sed -n '3p')
qk_t1=$(printf '%s\n' "$qk_p1" | sed -n 's/.*tree=\([^ ]*\).*/\1/p')
qk_t3=$(printf '%s\n' "$qk_p3" | sed -n 's/.*tree=\([^ ]*\).*/\1/p')
qk_ok=no; [ -n "$qk_t1" ] && [ "$qk_t1" = "$qk_t3" ] && qk_ok=yes
chk pane-back-tree "tree=$qk_t1/$qk_t3 ok=$qk_ok" "ok=yes"
chk pane-back-n "$qk_p2" "n=2"
chk pane-back-kind "$(qk_last "$QK/pane" "CLOSEDKINDS ")" "CLOSEDKINDS pane"
chk pane-back-cwd "$(qk_last "$QK/pane" "STATE ")" "cwd=/usr/share"
chk pane-back-text "$(grep '^| pane-text' "$QK/pane" 2>/dev/null | tail -n 1)" "pane-text"
chk pane-back-none "$(qk_last "$QK/pane" "TOAST ")" "NO CLOSED TAB OR PANE"

# End every process started here and remove the temp folder.
for qk_p in "$qk_pa" "$qk_pb" "$qk_pid" "$qk_cpid" "$qk_w1pid" "$qk_w2pid" "$qk_w3pid" "$qk_w4pid" "$qk_q7pid" "$qk_x2pid" "$qk_x3pid" "$qk_t30" "$qk_t20" "$qk_ctlpid"; do
    [ -n "${qk_p:-}" ] && kill -TERM "$qk_p" 2>/dev/null || true
done
for qk_p in "$qk_pa" "$qk_pb" "$qk_pid" "$qk_cpid" "$qk_w1pid" "$qk_w2pid" "$qk_w3pid" "$qk_w4pid" "$qk_q7pid" "$qk_x2pid" "$qk_x3pid" "$qk_t30" "$qk_t20" "$qk_ctlpid"; do
    [ -n "${qk_p:-}" ] && wait "$qk_p" 2>/dev/null || true
done
rm -rf "$QK"
