# Window checks: keyboard use, screen readers, less motion, high contrast, Profiles page
# Sourced by tools/rscheck.sh; uses its R, chk, nochk, $B, $T, $REPO.

acc_diff() {
/usr/bin/python3 -B - "$1" "$2" <<'PY'
import sys
import gi
gi.require_version("GdkPixbuf", "2.0")
from gi.repository import GdkPixbuf
a=GdkPixbuf.Pixbuf.new_from_file(sys.argv[1])
b=GdkPixbuf.Pixbuf.new_from_file(sys.argv[2])
w=min(a.get_width(),b.get_width()); h=min(a.get_height(),b.get_height())
pa=a.get_pixels(); pb=b.get_pixels(); sa=a.get_rowstride(); sb=b.get_rowstride(); ca=a.get_n_channels(); cb=b.get_n_channels()
x0=0; x1=int(w*0.70); y0=60; y1=h-60
if y1<=y0: y0=0; y1=h
n=0; d=0
for y in range(y0,y1):
    ra=y*sa; rb=y*sb
    for x in range(x0,x1):
        ia=ra+x*ca; ib=rb+x*cb
        if abs(pa[ia]-pb[ib])>2 or abs(pa[ia+1]-pb[ib+1])>2 or abs(pa[ia+2]-pb[ib+2])>2:
            d+=1
        n+=1
print("DIFF %.4f" % (d/n if n else 0.0))
PY
}

# 1. a11y tool self-test and tree
ACC=$(/usr/bin/python3 -B "$REPO/tools/a11y.py" --bin "$B" --self-test 2>&1)
chk access-tool "$ACC" "SELFTEST a11y \([0-9]*\)/\1$"
ACC=$(/usr/bin/python3 -B "$REPO/tools/a11y.py" --bin "$B" 2>&1)
chk access-tree "$ACC" "RESULT a11y: [0-9]* cards, 0 problems"
if ! printf '%s\n' "$ACC" | grep -q "RESULT a11y: [0-9]* cards, 0 problems"; then
  printf '%s\n' "$ACC" | grep "PROBLEM" | head -n 8 | sed 's/^/  /'
fi

# 2. key-only tool
KO=$(/usr/bin/python3 -B "$REPO/tools/keyonly.py" --bin "$B" 2>&1)
chk access-keys "$KO" "RESULT keyonly: [0-9]* passed, 0 failed"
if ! printf '%s\n' "$KO" | grep -q "RESULT keyonly: [0-9]* passed, 0 failed"; then
  printf '%s\n' "$KO" | grep "FAIL" | sed 's/^/  /'
fi

# 3. areas by script
o=$(R "$B" --theme aurora --script "ready;area?;act:next-area;wait:200;area?;area:key:Esc;wait:200;area?;quit")
chk access-area-1 "$(printf '%s\n' "$o" | sed -n '/^AREA /p' | sed -n '1p')" "AREA terminal"
chk access-area-2 "$(printf '%s\n' "$o" | sed -n '/^AREA /p' | sed -n '2p')" "AREA top"
chk access-area-3 "$(printf '%s\n' "$o" | sed -n '/^AREA /p' | sed -n '3p')" "AREA terminal"

# 4. tab order
o=$(R "$B" --theme aurora --script "ready;newtab;wait:300;tabs?;act:tab-left;wait:200;tabs?;quit")
t1=$(printf '%s\n' "$o" | sed -n 's/^TABS [^|]*| \([0-9]*\):.*/\1/p' | sed -n '1p')
t2=$(printf '%s\n' "$o" | sed -n 's/^TABS [^|]*| \([0-9]*\):.*/\1/p' | sed -n '2p')
chk access-tab-order-1 "$t1" "^1$"
chk access-tab-order-2 "$t2" "^2$"

# 5. said
o=$(R "$B" --theme aurora --script "ready;act:zen;wait:200;said?;quit")
chk access-said-zen "$o" "SAID Z[Ee][Nn]"
o=$(R "$B" --theme aurora --script "ready;keys:echo needle;press:Enter;until:needle;find:needle;wait:300;said?;quit")
chk access-said-find "$o" "SAID 2 of 2"
o=$(R "$B" --theme aurora --exec "sleep 30" --script "wait:1200;act:close-pane;wait:200;said?;quit")
chk access-said-guard "$o" "SAID Sleep is running"
# The GTK of Homebrew has only the test backend, and that one cannot announce. Every note ended the window on a Mac.
for a in test none; do
  o=$(R env GTK_A11Y=$a "$B" --theme aurora --script "ready;act:zen;wait:300;said?;state;quit")
  chk access-said-backend-$a "$o" "SAID Z[Ee][Nn]"
  chk access-alive-backend-$a "$o" "^STATE "
done

# 6. still
printf '{"hud": false, "cursor_blink": false}\n' > "$T/config.json"
o=$(R env VAANAM_TEST_DESK=still "$B" --theme aurora --script "ready;wait:1500;calm?;shot:$T/s1.png;wait:2000;shot:$T/s2.png;quit")
chk access-still-calm "$o" "CALM still=true"
DIFF=$(acc_diff "$T/s1.png" "$T/s2.png")
chk access-still-diff "$DIFF" "DIFF 0\.000"
rm -f "$T/config.json"
o=$(R "$B" --theme aurora --script "ready;wait:1500;shot:$T/s1.png;wait:2000;shot:$T/s2.png;quit")
DIFF=$(acc_diff "$T/s1.png" "$T/s2.png")
chk access-still-moves "$DIFF" "DIFF 0\.[0-9]*[1-9]"
nochk access-still-moves-zero "$DIFF" "DIFF 0\.000"

# 7. contrast
rm -f "$T/config.json"
o=$(R env VAANAM_TEST_DESK=contrast "$B" --theme aurora --script "ready;colours?;quit")
chk access-contrast-default "$o" "COLOURS name=clear-dark from=contrast"
printf '{"colours":"nord"}\n' > "$T/config.json"
o=$(R env VAANAM_TEST_DESK=contrast "$B" --theme aurora --script "ready;colours?;quit")
chk access-contrast-config "$o" "name=nord from=config"
printf '{"high_contrast":"off"}\n' > "$T/config.json"
o=$(R env VAANAM_TEST_DESK=contrast "$B" --theme aurora --script "ready;colours?;quit")
chk access-contrast-off "$o" "name=sky"
rm -f "$T/config.json"
o=$(R env VAANAM_TEST_DESK=contrast VAANAM_TEST_DESKTOP=light "$B" --theme aurora --script "ready;colours?;quit")
chk access-contrast-light "$o" "name=clear-light from=contrast"

# 8. scale
o=$(R env VAANAM_TEST_DESK=scale=1.5 "$B" --theme aurora --script "ready;calm?;quit")
chk access-scale "$o" "scale=1.50"

# 9. profiles page
printf '{"my_own_key": 7}\n' > "$T/config.json"
o=$(R "$B" --theme aurora --script "ready;act:settings;wait:300;settings:page:profiles;prof:add;prof:field:name=Work;prof:field:program=echo hi;prof:field:env=GITHUB_TOKEN=abc123;prof?;prof:save;wait:500;prof:edit:Work;prof:field:font_size=99;prof:save;wait:300;prof?;prof:cancel;prof:delete:Work;wait:400;prof:back;wait:500;quit")
chk access-prof-problem "$o" "problems=1 first=\"font_size:"
nochk access-prof-secret "$o" "abc123"
/usr/bin/python3 -B - "$T/config.json" <<'PY' >/dev/null 2>&1
import json,sys
d=json.load(open(sys.argv[1]))
assert d.get("my_own_key")==7
ps=d.get("profiles",[])
assert len(ps)==1 and ps[0].get("name")=="Work" and ps[0].get("command")=="echo hi"
assert "font_size" not in ps[0]
PY
if [ $? -eq 0 ]; then chk access-prof-file "OK" "OK"; else chk access-prof-file "BAD" "OK"; fi
o=$(R "$B" --theme aurora --script "ready;act:settings;wait:300;settings:page:profiles;rule:add;prof:field:kind=host;prof:field:pattern=prod*;prof:field:colours=nord;rule:save;wait:300;quit")
/usr/bin/python3 -B - "$T/config.json" <<'PY' >/dev/null 2>&1
import json,sys
d=json.load(open(sys.argv[1]))
rs=d.get("colour_rules",[])
assert any(r.get("host")=="prod*" and r.get("colours")=="nord" for r in rs)
PY
if [ $? -eq 0 ]; then chk access-prof-rule "OK" "OK"; else chk access-prof-rule "BAD" "OK"; fi
rm -f "$T/config.json"

# 10. profile key
printf '{"profiles":[{"name":"Work","colours":"nord"}],"keys":{"profile:Work":"Ctrl+Alt+1"}}\n' > "$T/config.json"
o=$(R "$B" --theme aurora --script "ready;hit:Ctrl+Alt+1;wait:900;state;colours?;quit")
chk access-prof-key-tab "$o" "STATE tabs=2"
chk access-prof-key-colours "$o" "name=nord from=profile"
rm -f "$T/config.json"
