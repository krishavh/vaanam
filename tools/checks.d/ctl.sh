# Window checks of `vaanam ctl` (sourced by tools/rscheck.sh).
CT=$(mktemp -d)
printf 'PS1="$ "\n' > "$CT/.bashrc"
CT_PID=
CT_LOOP=
i=0
while [ $i -lt 30 ]; do
    CT_LOOP="${CT_LOOP}wait:1000;ctl?;state;"
    i=$((i+1))
done

ct_win(){
    printf '%s\n' "$1" > "$CT/config.json"
    HOME=$CT VAANAM_CONFIG_DIR=$CT XDG_DATA_HOME=$CT/data VAANAM_CTL_DIR=$CT/ctl SHELL=/bin/bash timeout -k 5 90 "$B" --theme aurora --no-hud --script "$2" > "$CT/out" 2>&1 &
    CT_PID=$!
}

ct(){
    HOME=$CT VAANAM_CONFIG_DIR=$CT XDG_DATA_HOME=$CT/data VAANAM_CTL_DIR=$CT/ctl timeout -k 2 30 "$B" ctl "$@" 2>&1
}

ct_up(){
    local i=0
    while [ $i -lt 75 ]; do
        if ct ls >/dev/null 2>&1; then
            return 0
        fi
        sleep 0.2
        i=$((i+1))
    done
    return 1
}

ct_end(){
    if [ "${1:-}" = wait ]; then
        wait "$CT_PID" 2>/dev/null || true
    else
        kill -TERM "$CT_PID" 2>/dev/null || true
        wait "$CT_PID" 2>/dev/null || true
    fi
    CT_OUT=$(cat "$CT/out" 2>/dev/null)
}

ct_pane(){
    ct ls 2>/dev/null | python3 -c 'import sys,json; d=json.load(sys.stdin); print([p["id"] for t in d[0]["tabs"] for p in t["panes"]][int(sys.argv[1])-1])' "$1" 2>/dev/null
}

ct_count(){
    ct ls 2>/dev/null | python3 -c 'import sys,json; d=json.load(sys.stdin); print(len([p["id"] for t in d[0]["tabs"] for p in t["panes"]]))' 2>/dev/null
}

ct_mode(){
    python3 -c 'import os,sys; print(oct(os.stat(sys.argv[1]).st_mode & 0o777)[2:])' "$1" 2>/dev/null
}

ct_seen(){
    local i=0
    while [ $i -lt 75 ]; do
        if grep -q -- "$1" "$CT/out" 2>/dev/null; then
            return 0
        fi
        sleep 0.2
        i=$((i+1))
    done
    return 1
}

# 1. off
ct_win '{}' 'wait:2500;ctl?;quit'
sleep 1
o=$(ct ls); rc=$?
chk ct-off-ls "rc=$rc $o" "rc=4 "
chk ct-off-msg "rc=$rc $o" "Settings, Privacy"
if ls "$CT/ctl"/*.sock >/dev/null 2>&1; then
    f=$((f+1)); echo "FAIL ct-off-sock: socket exists"
else
    p=$((p+1))
fi
ct_end wait; o=$CT_OUT
chk ct-off-line "$o" "CTL level=off open=false"

# 2. look
ct_win '{"control":"look"}' "wait:1500;keys:echo ct-own-mark;press:Enter;wait:300;keys:VAANAM_CTL_DIR=$CT/ctl $B ctl text > $CT/own.txt;press:Enter;wait:500;$CT_LOOP"
ct_up
o=$(ct ls); rc=$?
chk ct-look-ls "rc=$rc $o" "rc=0 "
chk ct-look-level "$o" '"level": "look"'
chk ct-look-panes "$o" '"panes"'
m=$(ct_mode "$CT/ctl")
chk ct-look-dir "mode=$m" "mode=700"
sock=$(ls "$CT/ctl"/*.sock 2>/dev/null | head -1)
if [ -n "$sock" ]; then
    sm=$(ct_mode "$sock")
    chk ct-look-sock "mode=$sm" "mode=600"
else
    f=$((f+1)); echo "FAIL ct-look-sock: no socket file"
fi
o=$(ct put hello); rc=$?
chk ct-look-put "rc=$rc $o" "rc=3 "
chk ct-look-put-msg "rc=$rc $o" "needs"
o=$(ct new-tab); rc=$?
chk ct-look-newtab "rc=$rc $o" "rc=3 "
o=$(ct run ls); rc=$?
chk ct-look-run "rc=$rc $o" "rc=3 "
o=$(ct text); rc=$?
chk ct-look-text "rc=$rc $o" "rc=3 "
chk ct-look-text-msg "rc=$rc $o" "own pane"
o=$(ct wait --next --timeout 1); rc=$?
chk ct-look-wait "rc=$rc $o" "rc=5 "
o=$(ct focus); rc=$?
chk ct-look-focus "rc=$rc $o" "rc=2 "
o=$(ct nosuch); rc=$?
chk ct-look-nosuch "rc=$rc $o" "rc=2 "
i=0
while [ $i -lt 50 ] && [ ! -s "$CT/own.txt" ]; do
    sleep 0.2
    i=$((i+1))
done
chk ct-look-own "$(cat "$CT/own.txt" 2>/dev/null)" "ct-own-mark"
ct_seen 'CTL level=look'
ct_end; o=$CT_OUT
chk ct-look-ctl "$o" "CTL level=look open=true"

# 3. write
ct_win '{"control":"write","control_text":"all"}' "$CT_LOOP"
ct_up
o=$(ct title ct-name); rc=$?
chk ct-write-title "rc=$rc $o" "rc=0 "
o=$(ct ls)
chk ct-write-title-ls "$o" "ct-name"
o=$(ct split --down); rc=$?
chk ct-write-split "rc=$rc $o" "rc=0 "
chk ct-write-split-num "$o" "[0-9]"
n=$(ct_count)
chk ct-write-two "n=$n" "n=2"
o=$(ct new-tab --title two); rc=$?
chk ct-write-newtab "rc=$rc $o" "rc=0 "
o=$(ct theme ember); rc=$?
chk ct-write-theme "rc=$rc $o" "rc=0 "
o=$(ct theme nosuch); rc=$?
chk ct-write-theme-bad "rc=$rc $o" "rc=[27] "
o=$(ct notice hello there); rc=$?
chk ct-write-notice "rc=$rc $o" "rc=0 "
ID=$(ct_pane 1)
ID2=$(ct_pane 2)
o=$(ct put --pane "$ID" $'touch ct-ran\n'); rc=$?
chk ct-write-put "rc=$rc $o" "rc=0 "
sleep 1
if [ -e "$CT/ct-ran" ]; then
    f=$((f+1)); echo "FAIL ct-write-put-ran: file exists"
else
    p=$((p+1))
fi
o=$(ct text --pane "$ID")
chk ct-write-put-text "$o" "touch ct-ran"
o=$(ct put --pane "$ID" $'x\n'); rc=$?
chk ct-write-put-again "rc=$rc $o" "rc=3 "
chk ct-write-put-again-msg "rc=$rc $o" "stands on the prompt"
o=$(ct put --pane "$ID2" $'ab\e[201~\rcd'); rc=$?
chk ct-write-put-esc "rc=$rc $o" "rc=0 "
o=$(ct text --pane "$ID2")
nochk ct-write-put-esc-noesc "$o" $'\e'
chk ct-write-put-esc-text "$o" "ab\[201~ cd"
o=$(ct run ls); rc=$?
chk ct-write-run "rc=$rc $o" "rc=3 "
o=$(ct new-tab ls); rc=$?
chk ct-write-newtab-cmd "rc=$rc $o" "rc=3 "
o=$(ct focus --tab 99); rc=$?
chk ct-write-focus-bad "rc=$rc $o" "rc=7 "
o=$(ct split --pane 1); rc=$?
chk ct-write-split-bad "rc=$rc $o" "rc=7 "
o=$(ct new-tab --cwd /no/such/folder); rc=$?
chk ct-write-newtab-cwd "rc=$rc $o" "rc=7 "
ID3=$(ct_pane 3)
printf '%s\n' '{"control":"run","control_text":"all"}' > "$CT/config.json"
sleep 2
o=$(ct run --pane "$ID3" --wait true); rc=$?
chk ct-write-reload-run "rc=$rc $o" "rc=0 "
ct_seen 'sign=true'
ct_end; o=$CT_OUT
chk ct-write-state "$o" "theme=ember"
chk ct-write-sign "$o" "sign=true"
chk ct-write-done "$o" "done=[1-9]"

# 4. run
mkdir -p "$CT/ct-keep"
ct_win '{"control":"run","control_text":"all"}' "$CT_LOOP"
ct_up
o=$(ct run --wait true); rc=$?
chk ct-run-true "rc=$rc $o" "rc=0 "
chk ct-run-true-msg "rc=$rc $o" "exit 0"
o=$(ct run --wait false); rc=$?
chk ct-run-false "rc=$rc $o" "rc=1 "
o=$(ct run --wait echo ct-hi); rc=$?
chk ct-run-echo "rc=$rc $o" "rc=0 "
o=$(ct text --last)
chk ct-run-echo-text "$o" "^ct-hi$"
o=$(ct run 'rm -rf ~'); rc=$?
chk ct-run-rm "rc=$rc $o" "rc=3 "
chk ct-run-rm-msg "rc=$rc $o" "waits for your Enter"
if [ -d "$CT/ct-keep" ]; then p=$((p+1)); else f=$((f+1)); echo "FAIL ct-run-rm-kept: folder gone"; fi
o=$(ct put x); rc=$?
chk ct-run-put "rc=$rc $o" "rc=3 "
o=$(ct new-tab 'touch ct-tab-ran'); rc=$?
chk ct-run-newtab "rc=$rc $o" "rc=0 "
ID3=$(printf '%s' "$o" | python3 -c 'import sys,re; m=re.search(r"[0-9]+", sys.stdin.read()); print(m.group(0) if m else "")' 2>/dev/null)
i=0
while [ $i -lt 25 ] && [ ! -e "$CT/ct-tab-ran" ]; do
    sleep 0.2
    i=$((i+1))
done
if [ -e "$CT/ct-tab-ran" ]; then p=$((p+1)); else f=$((f+1)); echo "FAIL ct-run-newtab-file: no file"; fi
i=0
while [ $i -lt 50 ]; do
    if ct wait --pane "$ID3" --timeout 1 >/dev/null 2>&1; then
        break
    fi
    sleep 0.2
    i=$((i+1))
done
o=$(ct run --pane "$ID3" --wait --timeout 1 'sleep 3'); rc=$?
chk ct-run-timeout "rc=$rc $o" "rc=5 "
i=0
while [ $i -lt 50 ]; do
    if ct wait --pane "$ID3" --timeout 1 >/dev/null 2>&1; then
        break
    fi
    sleep 0.2
    i=$((i+1))
done
o=$(ct run --pane "$ID3" 'sleep 30'); rc=$?
chk ct-run-sleep "rc=$rc $o" "rc=0 "
o=$(ct put --pane "$ID3" y); rc=$?
chk ct-run-sleep-put "rc=$rc $o" "rc=3 "
chk ct-run-sleep-put-msg "rc=$rc $o" "prompt"
o=$(ct wait --pane "$ID3" --timeout 1); rc=$?
chk ct-run-wait "rc=$rc $o" "rc=5 "
o=$(ct run $'ls\ntouch ct-two'); rc=$?
chk ct-run-two "rc=$rc $o" "rc=3 "
if [ -e "$CT/ct-two" ]; then f=$((f+1)); echo "FAIL ct-run-two-file: file exists"; else p=$((p+1)); fi
printf '{"control":"off"}\n' > "$CT/config.json"
sleep 2
o=$(ct ls); rc=$?
chk ct-run-off "rc=$rc $o" "rc=[34] "
sleep 1
o=$(ct ls); rc=$?
chk ct-run-off-again "rc=$rc $o" "rc=4 "
if ls "$CT/ctl"/*.sock >/dev/null 2>&1; then
    f=$((f+1)); echo "FAIL ct-run-off-sock: socket left"
else
    p=$((p+1))
fi
ct_end; o=$CT_OUT

# 5. open
ct_win '{"control":"write","control_text":"all"}' "$CT_LOOP"
ct_up
printf '%s\n' '{"tabs":[{"name":"lay","panes":[{"line":"echo ct-lay"},{"split":"down","size":0.3},{"split":"right"}]}]}' > "$CT/lay.json"
o=$(ct open "$CT/lay.json"); rc=$?
chk ct-open-ok "rc=$rc $o" "rc=0 "
o=$(ct ls)
chk ct-open-name "$o" "lay"
n=$(ct_count)
chk ct-open-four "n=$n" "n=4"
ID=$(ct_pane 2)
o=$(ct text --pane "$ID")
chk ct-open-line "$o" "echo ct-lay"
nochk ct-open-norun "$o" "^ct-lay$"
printf '%s\n' '{"tabs":[{"name":"lay","panes":[{"line":"echo ct-lay","enter":true}]}]}' > "$CT/lay2.json"
o=$(ct open "$CT/lay2.json"); rc=$?
chk ct-open-enter "rc=$rc $o" "rc=3 "
printf '%s\n' '{"tabs":[{"name":"lay","panes":[{"bogus":1}]}]}' > "$CT/lay3.json"
o=$(ct open "$CT/lay3.json"); rc=$?
chk ct-open-bad "rc=$rc $o" "rc=2 "
chk ct-open-bad-field "rc=$rc $o" "bogus"
ct_end; o=$CT_OUT
if ls "$CT/ctl"/*.sock >/dev/null 2>&1; then
    f=$((f+1)); echo "FAIL ct-open-sock: socket left"
else
    p=$((p+1))
fi

# 6. without a window
o=$("$B" --completions bash 2>&1)
chk ct-comp-bash "$o" "complete -F _vaanam"
o=$("$B" --completions nosuch 2>&1); rc=$?
chk ct-comp-bad "rc=$rc $o" "rc=2 "
o=$("$B" --man 2>&1)
chk ct-man "$o" "^\.TH VAANAM 1"
o=$("$B" ctl --help 2>&1)
chk ct-ctl-help-new "$o" "new-tab"
chk ct-ctl-help-write "$o" "write"
o=$("$B" --help 2>&1)
chk ct-help-wd "$o" "--working-directory"

rm -rf "$CT"
