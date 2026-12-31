# Speed checks: config watch, early shell, late sky, end during start.
SP=$(mktemp -d)
SP_PID=
SP_SCRIPT=
printf 'PS1="$ "\n' > "$SP/.bashrc"

sp_win() {
    SP_SCRIPT=$1
    shift
    env HOME="$SP" VAANAM_CONFIG_DIR="$SP" XDG_DATA_HOME="$SP/data" \
        VAANAM_ANCHOR_DIR="$SP/run" SHELL=/bin/bash "$@" \
        timeout -k 5 60 "$B" --theme aurora --script "$SP_SCRIPT" \
        > "$SP/out" 2>&1 &
    SP_PID=$!
}

sp_wait() {
    wait "$SP_PID" 2>/dev/null
    return 0
}

# a) config watch sees a change
printf '{"font_scale": 1.0}\n' > "$SP/config.json"
sp_win "ready;cfg?;wait:500;cfg?;wait:500;cfg?;wait:500;cfg?;wait:500;cfg?;wait:500;cfg?;wait:500;cfg?;wait:500;cfg?;wait:500;cfg?;wait:500;cfg?;wait:500;cfg?;quit" \
    VAANAM_CONFIG_WATCH=look VAANAM_WATCH_MS=200
seen "$SP/out" "reloads=0" 20
printf '{"font_scale": 1.25}\n' > "$SP/config.json.tmp"
mv "$SP/config.json.tmp" "$SP/config.json"
sp_wait
chk speed-config-look "$(cat "$SP/out")" "scale=1.25 .*reloads=1"

# b) config watch off does not see it
printf '{"font_scale": 1.0}\n' > "$SP/config.json"
sp_win "ready;cfg?;wait:500;cfg?;wait:500;cfg?;wait:500;cfg?;wait:500;cfg?;wait:500;cfg?;wait:500;cfg?;wait:500;cfg?;wait:500;cfg?;wait:500;cfg?;wait:500;cfg?;quit" \
    VAANAM_CONFIG_WATCH=off VAANAM_WATCH_MS=200
seen "$SP/out" "reloads=0" 20
printf '{"font_scale": 1.25}\n' > "$SP/config.json.tmp"
mv "$SP/config.json.tmp" "$SP/config.json"
sp_wait
nochk speed-config-off "$(cat "$SP/out")" "reloads=1"

# c) early shell and early size
sp_win "ready;wait:1500;quit" VAANAM_TRACE=start
sp_wait
SP_ASK=$(grep -n "shell process asked for" "$SP/out" | head -1 | cut -d: -f1)
SP_SHOWN=$(grep -n "window shown" "$SP/out" | head -1 | cut -d: -f1)
if [ -n "$SP_ASK" ] && [ -n "$SP_SHOWN" ] && [ "$SP_ASK" -lt "$SP_SHOWN" ]; then
    chk speed-early-shell "order=ok" "order=ok"
else
    chk speed-early-shell "order=bad ask=$SP_ASK shown=$SP_SHOWN" "order=ok"
fi
SP_SIZE=$(grep "grid at the start" "$SP/out" | head -1 | sed -n 's/.*grid at the start \([0-9]*x[0-9]*\), now \([0-9]*x[0-9]*\).*/\1 \2/p')
SP_A=$(printf '%s' "$SP_SIZE" | cut -d' ' -f1)
SP_B=$(printf '%s' "$SP_SIZE" | cut -d' ' -f2)
if [ -n "$SP_A" ] && [ "$SP_A" = "$SP_B" ]; then
    chk speed-early-size "same" "same"
else
    chk speed-early-size "start=$SP_A now=$SP_B" "same"
fi

# d) late sky
if grep -q "shaders ready" "$SP/out"; then
    chk speed-late-sky "shaders ready" "shaders ready"
else
    chk speed-late-sky "no shaders ready" "shaders ready"
fi

# e) end during start
sp_win "wait:20000;quit" VAANAM_TRACE=start VAANAM_RESTORE=1
seen "$SP/out" "first tab made" 20
SP_WIN=$(pgrep -P "$SP_PID" | head -1)
if [ -n "$SP_WIN" ]; then
    kill -TERM "$SP_WIN" 2>/dev/null
fi
SP_ALIVE=1
SP_I=0
while [ $SP_I -lt 50 ]; do
    if ! kill -0 "$SP_WIN" 2>/dev/null; then
        SP_ALIVE=0
        break
    fi
    sleep 0.1
    SP_I=$((SP_I+1))
done
if [ "$SP_ALIVE" = "0" ]; then
    chk speed-end-in-start "ended=yes" "ended=yes"
else
    chk speed-end-in-start "ended=no" "ended=yes"
fi
SP_SOCKS=0
SP_J=0
while [ $SP_J -lt 30 ]; do
    SP_SOCKS=$(ls "$SP/run"/shells-* 2>/dev/null | wc -l)
    if [ "$SP_SOCKS" = "0" ]; then
        break
    fi
    sleep 0.1
    SP_J=$((SP_J+1))
done
chk speed-end-sockets "sockets=$SP_SOCKS" "sockets=0"

rm -rf "$SP"
