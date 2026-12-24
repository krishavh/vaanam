#!/bin/bash
# Runs inside the test container (see run.sh): every theme of Omarchy, switched with its own command while two
# Vaanam windows are open. Checks that both windows follow, how fast, and that an empty corner has the
# background of the theme, up to a faint line of the far kolam (the window opacity of Omarchy is switched off for this, or the desktop shines through).
. /share/env.sh
fail=0
echo 'o.window(".*", { opacity = "1 1" })' > ~/.local/state/omarchy/toggles/hypr/zz-test.lua
hyprctl clients -j | jq -r '.[].pid' | xargs -r kill 2>/dev/null
omarchy-theme-set tokyo-night < /dev/null > /dev/null 2>&1; hyprctl reload > /dev/null; sleep 0.5
for i in 1 2; do (setsid omarchy-launch-terminal --dir="$HOME" > "/tmp/t$i.log" 2>&1 &); sleep 2.5; done
mapfile -t at < <(hyprctl clients -j | jq -r '.[] | "\(.at[0] + 4),\(.at[1] + .size[1] - 5) 1x1"')
pixel() { grim -g "$1" -t ppm - | tail -c 3 | od -An -tu1 | xargs; }
near() { local a=($1) b=($2) d; for i in 0 1 2; do d=$((a[i] - b[i])); ((d < 0 ? -d : d)) ; [ "${d#-}" -le 16 ] || return 1; done; }
for t in $(ls /usr/share/omarchy/themes); do
    bg=$(omarchy-theme-color --file "/usr/share/omarchy/themes/$t/colors.toml" background)
    want="$((16#${bg:1:2})) $((16#${bg:3:2})) $((16#${bg:5:2}))"
    omarchy-theme-set "$t" < /dev/null > /dev/null 2>&1 &
    until [ "$(cat ~/.local/state/omarchy/current/theme.name)" = "$t" ]; do sleep 0.01; done
    start=$(date +%s%N) ms="-"
    for _ in $(seq 60); do
        if near "$(pixel "${at[0]}")" "$want" && near "$(pixel "${at[1]}")" "$want"; then ms=$((($(date +%s%N) - start) / 1000000)); break; fi
        sleep 0.02
    done
    wait
    [ "$ms" = "-" ] && fail=$((fail + 1))
    printf '%-18s %-8s in %s ms\n' "$t" "$bg" "$ms"
    [ -n "${SHOTS:-}" ] && { sleep 0.3; grim "$SHOTS/theme-$t.png"; }
done
rm ~/.local/state/omarchy/toggles/hypr/zz-test.lua; hyprctl reload > /dev/null
echo "RESULT themes: $fail did not follow"
[ "$fail" = 0 ]
