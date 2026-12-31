# Window checks of pictures in the text (part two). Sourced by tools/rscheck.sh.
# Helpers: pics_*; no exit, no set, no cd. Cleans up $T/config.json and $T/pics.

pics_dir="$T/pics"
mkdir -p "$pics_dir"

cat > "$pics_dir/show.py" <<'EOF'
import base64
import sys
import time
import zlib

ESC = "\x1b"
ST = ESC + "\\"


def kitty(control, data=None):
    if data is None:
        sys.stdout.write(ESC + "_G" + control + ST)
        sys.stdout.flush()
        return
    b64 = base64.b64encode(data).decode("ascii")
    parts = [b64[i:i + 4096] for i in range(0, len(b64), 4096)]
    if not parts:
        parts = [""]
    for n, part in enumerate(parts):
        if n == 0:
            head = control + ",m=" + ("1" if len(parts) > 1 else "0") + ";"
        else:
            head = "m=" + ("1" if n < len(parts) - 1 else "0") + ";"
        sys.stdout.write(ESC + "_G" + head + part + ST)
    sys.stdout.flush()


def raw_picture():
    return bytes((200, 40, 40, 255)) * (40 * 20)


def packed_picture():
    return zlib.compress(raw_picture())


def main():
    mode = sys.argv[1] if len(sys.argv) > 1 else "packed"

    if mode == "packed":
        kitty("q=2,a=T,i=5,f=32,s=40,v=20,o=z,c=10,r=2", packed_picture())

    elif mode == "bomb":
        data = zlib.compress(b"\0" * 5000000)
        kitty("q=2,a=T,i=5,f=32,s=10,v=10,o=z", data)
        sys.stdout.write("bomb-sent\n")
        sys.stdout.flush()

    elif mode == "part":
        kitty("q=2,a=t,i=5,f=32,s=40,v=20,o=z", packed_picture())
        kitty("q=2,a=p,i=5,x=20,y=0,w=20,h=20,c=4,r=2,z=-1")

    elif mode == "marks":
        kitty("q=2,a=t,i=66051,f=32,s=40,v=20,o=z", packed_picture())
        kitty("q=2,a=p,U=1,i=66051,c=10,r=2")
        for row in range(2):
            sys.stdout.write(ESC + "[38;2;1;2;3m")
            for col in range(10):
                ch = "\U0010EEEE"
                if col == 0:
                    ch += "\u0305" if row == 0 else "\u030d"
                    ch += "\u0305"
                sys.stdout.write(ch)
            sys.stdout.write(ESC + "[39m\n")
        sys.stdout.flush()

    elif mode == "delete":
        kitty("q=2,a=T,i=5,f=32,s=40,v=20,o=z,c=4,r=2", packed_picture())
        kitty("q=2,a=T,i=6,f=32,s=40,v=20,o=z,c=4,r=2", packed_picture())
        time.sleep(1.0)
        kitty("q=2,a=d,d=i,i=5")

    elif mode == "over":
        sys.stdout.write(ESC + "[?1049h" + ESC + "[2J" + ESC + "[H")
        sixel = ESC + 'Pq"1;1;100;60#1;2;80;20;20#1' + ("!100~-" * 10) + ST
        sys.stdout.write(sixel)
        sys.stdout.write(ESC + "[2;3HOVER")
        sys.stdout.flush()
        time.sleep(1.5)
        sys.stdout.write(ESC + "[?1049l")
        sys.stdout.flush()

    elif mode == "home":
        kitty("q=2,a=T,i=5,f=32,s=40,v=20,o=z,c=4,r=2", packed_picture())
        sys.stdout.write("\n")
        sys.stdout.flush()
        time.sleep(0.8)
        sys.stdout.write(ESC + "[H" + ESC + "[J")
        sys.stdout.flush()

    elif mode == "wrap":
        sys.stdout.write(("a" * 150 + "\n") * 3)
        kitty("q=2,a=T,i=5,f=32,s=40,v=20,o=z,c=6,r=2", packed_picture())
        sys.stdout.write("\n")
        sys.stdout.write(("b" * 150 + "\n") * 2)
        sys.stdout.flush()

    else:
        sys.stderr.write("unknown mode: " + mode + "\n")


if __name__ == "__main__":
    main()
EOF

# --- 1. pics-packed: a packed RGBA picture is shown with its cell size ---------------
rm -f "$T/config.json"
o=$(R "$B" --theme aurora --script "ready;keys:/usr/bin/python3 pics/show.py packed;press:Enter;wait:900;pics?;quit")
chk pics-packed "$o" "shown=1 visible=1 .*cells=10x2 .*last=40x20 "

# --- 2. pics-bomb: a huge zlib payload is refused, the shell keeps going -------------
o=$(R "$B" --theme aurora --script "ready;keys:/usr/bin/python3 pics/show.py bomb;press:Enter;wait:900;pics?;lines?;quit")
pics_bomb=$(echo "$o" | grep -m1 '^PICS')
chk pics-bomb "$pics_bomb" "shown=0"
chk pics-bomb-text "$o" "bomb-sent"

# --- 3. pics-part: transmit then place a part below the text -------------------------
o=$(R "$B" --theme aurora --script "ready;keys:/usr/bin/python3 pics/show.py part;press:Enter;wait:900;pics?;quit")
chk pics-part "$o" "cells=4x2 .*z=-1 .*below=1 above=0"

# --- 4. pics-marks: Unicode placeholder marks, then clear ----------------------------
o=$(R "$B" --theme aurora --script "ready;keys:/usr/bin/python3 pics/show.py marks;press:Enter;wait:900;pics?;keys:clear;press:Enter;wait:900;pics?;quit")
pics_m1=$(echo "$o" | grep '^PICS' | sed -n 1p)
pics_m2=$(echo "$o" | grep '^PICS' | sed -n 2p)
chk pics-marks "$pics_m1" "shown=0 .*virt=1 marks=2"
chk pics-marks-clear "$pics_m2" "marks=0"

# --- 5. pics-delete: delete one of two pictures by id --------------------------------
o=$(R "$B" --theme aurora --script "ready;keys:/usr/bin/python3 pics/show.py delete;press:Enter;wait:500;wait:1500;pics?;quit")
chk pics-delete "$o" "shown=1 "
chk pics-delete-kept "$o" "kept=2"

# --- 6. pics-over: a sixel picture on the alternate screen, gone after leaving -------
o=$(R "$B" --theme aurora --script "ready;keys:/usr/bin/python3 pics/show.py over;press:Enter;until:OVER;wait:200;pics?;wait:2000;pics?;quit")
pics_o1=$(echo "$o" | grep '^PICS' | sed -n 1p)
pics_o2=$(echo "$o" | grep '^PICS' | sed -n 2p)
chk pics-over "$pics_o1" "holes=4 "
chk pics-over-end "$pics_o2" "shown=0"

# --- 7. pics-home: ESC[H ESC[J clears the picture ------------------------------------
o=$(R "$B" --theme aurora --script "ready;keys:/usr/bin/python3 pics/show.py home;press:Enter;wait:1800;pics?;quit")
chk pics-home "$o" "shown=0"

# --- 8. pics-wrap: a picture after wrapped lines moves down --------------------------
o=$(R "$B" --theme aurora --script "ready;keys:/usr/bin/python3 pics/show.py wrap;press:Enter;wait:900;pics?;act:split-right;wait:900;act:prev-pane;wait:300;pics?;quit")
pics_w1=$(echo "$o" | grep '^PICS' | sed -n 1p)
pics_w2=$(echo "$o" | grep '^PICS' | sed -n 2p)
pics_r1=$(echo "$pics_w1" | sed -n 's/.* row=\([0-9][0-9]*\) .*/\1/p')
pics_r2=$(echo "$pics_w2" | sed -n 's/.* row=\([0-9][0-9]*\) .*/\1/p')
if [ -n "$pics_r1" ] && [ -n "$pics_r2" ] && [ "$pics_r2" -gt "$pics_r1" ]; then
    pics_moved="moved $pics_r1 $pics_r2"
else
    pics_moved="same $pics_r1 $pics_r2"
fi
chk pics-wrap "$pics_moved" "moved"
pics_dist=$((pics_r2 - pics_r1))
# 3 lines of 150 letters wrap to 2 rows before the split and 4 after: 6 rows, or 7 if the command line wraps too.
if [ -n "$pics_r1" ] && [ -n "$pics_r2" ] && { [ "$pics_dist" -eq 6 ] || [ "$pics_dist" -eq 7 ]; }; then
    pics_exact="exact $pics_dist"
else
    pics_exact="off $pics_dist"
fi
chk pics-wrap-exact "$pics_exact" "exact"

# --- 9. pics-tab: a picture survives a tab switch ------------------------------------
o=$(R "$B" --theme aurora --script "ready;keys:/usr/bin/python3 pics/show.py packed;press:Enter;wait:900;newtab;wait:600;prev;wait:600;pics?;quit")
chk pics-tab "$o" "shown=1 visible=1"

# --- 10. pics-off: program_pictures false -> no picture ------------------------------
printf '{"program_pictures": false}' > "$T/config.json"
o=$(R "$B" --theme aurora --script "ready;keys:/usr/bin/python3 pics/show.py packed;press:Enter;wait:900;pics?;quit")
pics_off=$(echo "$o" | grep -m1 '^PICS')
if echo "$pics_off" | grep -q 'shown=0\|off'; then p=$((p+1)); else f=$((f+1)); echo "FAIL pics-off: '$pics_off'"; fi
rm -f "$T/config.json"

# --- cleanup ------------------------------------------------------------------------
rm -f "$T/config.json"
rm -rf "$pics_dir"
