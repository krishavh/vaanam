# Window checks: long copies, saves and selections in slices.

export VAANAM_VIEW_DIR="$T/view"
mkdir -p "$T/bt"
bt_cfg="$T/config.json"
rm -f "$bt_cfg"
printf '%s\n' '{"scrollback": -1}' > "$bt_cfg"

# 1. Copy of everything.
# The steps come every 60 ms here: at the usual 600 ms a quick computer has finished the copy before the next step.
o=$(R env VAANAM_SCRIPT_GAP=60 "$B" --theme aurora --script "ready;keys:seq 1 1500000;press:Enter;until:1500000;ready;act:copy-mode;copy:g;copy:V;copy:G;copy:y;bulk?;wait:9000;bulk?;toast?;copy?;clip?;wait:2500;quit")
bt_bulks=$(echo "$o" | grep '^BULK' || true)
bt_b1=$(echo "$bt_bulks" | head -1)
bt_b2=$(echo "$bt_bulks" | tail -1)
chk bt-bulk-start "$bt_b1" 'running=1 what="COPYING"'
chk bt-bulk-end "$bt_b2" 'running=0'
chk bt-toast "$o" 'COPIED  ·  1 500 0[0-9][0-9] LINES'
bt_copies=$(echo "$o" | grep '^COPYMODE' || true)
bt_c_last=$(echo "$bt_copies" | tail -1)
chk bt-copy-closed "$bt_c_last" 'open=false'
chk bt-clip "$o" '1\\n2\\n3\\n'
bt_longest=$(echo "$bt_b2" | grep -o 'longest=[0-9]*' | tail -1 | cut -d= -f2)
bt_longest=${bt_longest//[!0-9]/}
[ -n "$bt_longest" ] || bt_longest=999
if [ "$bt_longest" -lt 100 ]; then bt_slice=yes; else bt_slice=no; fi
chk bt-slice-short "LONGEST=$bt_longest OK=$bt_slice" "OK=yes"

# 2. Esc stops the copy.
o=$(R env VAANAM_SCRIPT_GAP=60 "$B" --theme aurora --script "ready;keys:seq 1 1500000;press:Enter;until:1500000;ready;act:copy-mode;copy:g;copy:V;copy:G;copy:y;copy:Esc;wait:500;toast?;copy?;bulk?;copy:Esc;wait:300;copy?;quit")
chk bt-esc-toast "$o" "COPY STOPPED"
bt_c1=$(echo "$o" | grep '^COPYMODE' | head -1)
chk bt-esc-open "$bt_c1" 'open=true'
chk bt-esc-sel "$bt_c1" 'sel=lines'
bt_b=$(echo "$o" | grep '^BULK' | tail -1)
chk bt-esc-bulk "$bt_b" 'running=0'
bt_c2=$(echo "$o" | grep '^COPYMODE' | tail -1)
chk bt-esc-closed "$bt_c2" 'open=false'

# 3. The last output.
o=$(R "$B" --theme aurora --script "ready;keys:seq 1 300000;press:Enter;until:300000;ready;act:copy-output;wait:4000;toast?;quit")
chk bt-output-toast "$o" 'OUTPUT COPIED  ·  300 000 LINES'

# 4. Select all.
o=$(R "$B" --theme aurora --script "ready;keys:seq 1 300000;press:Enter;until:300000;ready;act:select-all;copy?;quit")
chk bt-select-all "$o" 'sel=lines'
chk bt-select-open "$o" 'open=true'
o=$(R "$B" --theme aurora --script "ready;keys:seq 1 20;press:Enter;until:20;ready;act:select-all;copy?;quit")
chk bt-select-short "$o" 'open=false'

# 5. A save can be stopped.
o=$(R env VAANAM_SCRIPT_GAP=60 "$B" --theme aurora --script "ready;keys:seq 1 1500000;press:Enter;until:1500000;ready;save-text-plain:$T/bt/a.txt;esc-bulk;wait:500;toast?;quit")
chk bt-save-esc "$o" "ESC-BULK true"
chk bt-save-stop-toast "$o" "NOT SAVED  ·  STOPPED"
o=$(R "$B" --theme aurora --script "ready;keys:seq 1 1500000;press:Enter;until:1500000;ready;save-text-plain:$T/bt/b.txt;bulk?;wait:12000;quit")
chk bt-save-bulk "$o" 'what="SAVING"'
bt_grep=$(grep -c '^1500000$' "$T/bt/b.txt" 2>/dev/null || true)
bt_grep=${bt_grep//[!0-9]/}
[ -n "$bt_grep" ] || bt_grep=0
chk bt-save-line "COUNT=$bt_grep" "COUNT=1"

# 6. A block selection of many rows.
o=$(R "$B" --theme aurora --script "ready;keys:seq 1 300000;press:Enter;until:300000;ready;act:copy-mode;copy:g;copy:0;copy:ctrl+v;copy:G;copy:0;copy:y;wait:3000;toast?;clip?;wait:2500;quit")
chk bt-block-toast "$o" 'COPIED  ·  .* LINES'
chk bt-block-clip "$o" '1\\n2\\n3\\n'

rm -rf "$T/bt" "$T/view" "$bt_cfg"
unset VAANAM_VIEW_DIR
