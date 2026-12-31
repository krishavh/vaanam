#!/bin/bash
# Full regression: compile, unit tests, voice pipeline, UI tours. Prints one summary line per stage.
cd "$(dirname "$0")/.."
TMPBOX=$(mktemp -d "${TMPDIR:-/tmp}/vaanam-checkall.XXXXXX")
trap 'rm -rf "$TMPBOX"' EXIT
for f in vaanam/*.py tools/*.py; do /usr/bin/python3 -m py_compile "$f" || echo "COMPILE FAIL $f"; done
echo "unit:    $(XDG_DATA_HOME="$TMPBOX" /usr/bin/python3 tools/unit.py 2>&1 | tail -1)"
echo "voice:   $(timeout 90 /usr/bin/python3 tools/voicetest.py 2>&1 | tail -1)"
timeout 150 /usr/bin/python3 -u tools/tour.py shots/reg-tour aurora > tools/tour.out 2>&1; echo "tour:    rc=$? steps_true=$(grep -c True tools/tour.out) other=$(grep -v 'GL 4.6\|True\|^$' tools/tour.out | head -3 | tr '\n' '|' | cut -c1-200)"
timeout 150 /usr/bin/python3 -u tools/keytest.py > tools/keytest.out 2>&1; echo "keys:    $(grep RESULT tools/keytest.out | cut -c1-120)"
timeout 200 /usr/bin/python3 -u tools/tour2.py shots/t2 ${1:-} > tools/tour2.out 2>&1; echo "tour2:   $(grep RESULT tools/tour2.out | cut -c1-200)"
echo "quick:   $(timeout 200 /usr/bin/python3 tools/quicktest.py 2>&1 | grep -c "^PASS") of 4 pass"
echo "ghost:   $(timeout 90 /usr/bin/python3 -u tools/ghosttest.py shots/ghost 2>&1 | grep RESULT | cut -c1-120)"
echo "focus:   $(timeout 100 /usr/bin/python3 -u tools/focustest.py shots/focus 2>&1 | grep RESULT | cut -c1-120)"
echo "pacing:  $(timeout 60 /usr/bin/python3 -u tools/pacing.py --idle 4 --typing 5 --after 3 2>&1 | grep RESULT | cut -c1-120)"
echo "session: $(timeout 100 /usr/bin/python3 tools/sessiontest.py 2>&1 | tail -1 | cut -c1-120)"
echo "rsdata:  $(/usr/bin/python3 tools/gen_rust_data.py --check 2>&1 | tail -1 | cut -c1-120)"
[ -x rust/app/target/release/vaanam-rs ] && echo "rust:    $(bash tools/rscheck.sh 2>&1 | grep RESULT | cut -c1-120)"
grep -h "Traceback\|Error\|vaanam: " tools/tour.out tools/keytest.out tools/tour2.out | grep -v "Gdk-WARNING" | sort | uniq -c | head -8
