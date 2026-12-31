# User keys: window checks. Sourced by tools/rscheck.sh.
KD=$(mktemp -d); printf 'PS1="$ "\n' > "$KD/.bashrc"
KR(){ HOME=$KD VAANAM_CONFIG_DIR=$KD XDG_DATA_HOME=$KD/data SHELL=/bin/bash timeout -k 5 60 "$B" --theme aurora --script "$1" 2>&1; }

# 1. wrong entries are named, the default stays
printf '{"keys":{"zen":"Ctrl+Alt+Z","new-tab":"Foo+Q","hud":"F3"}}\n' > "$KD/config.json"
o=$(KR "wait:1200;userkeys?;wait:3000;toast?;combo:Ctrl+Shift+T;quit")
chk keys-bad-wrong "$o" "wrong=2"
chk keys-bad-toast "$o" "KEYS"
chk keys-bad-default "$o" "COMBO Ctrl+Shift+T -> new-tab"

# 2. changed key, switched-off key, own text
printf '{"keys":{"new-tab":"F6","toggle-hud":"","own":[{"key":"Ctrl+Alt+G","text":"echo own-key-7\\nrm x"}]}}\n' > "$KD/config.json"
o=$(KR "wait:1200;hit:F6;wait:300;state;hit:Ctrl+Shift+T;hit:Ctrl+Shift+H;hit:Ctrl+Alt+G;wait:300;text?;lines?;quit")
chk keys-own-tab "$o" "STATE tabs=2"
chk keys-own-old-new "$o" "Ctrl+Shift+T -> Shell"
chk keys-own-old-hud "$o" "Ctrl+Shift+H -> Shell"
chk keys-own-text "$o" "echo own-key-7"
nochk keys-own-not-run "$o" "^| own-key-7$"

# 3. tmux set, prefix waiting, Esc, double prefix
printf '{"key_set":"tmux"}\n' > "$KD/config.json"
o=$(KR "wait:1200;hit:Ctrl+B;userkeys?;hit:C;userkeys?;state;hit:Ctrl+B;hit:%;panes?;hit:Ctrl+B;hit:Esc;userkeys?;hit:Ctrl+B;hit:Ctrl+B;hit:Ctrl+Shift+T;wait:300;state;quit")
chk keys-tmux-wait "$o" "waiting=true sign=true"
chk keys-tmux-c "$o" "waiting=false sign=false"
chk keys-tmux-tab "$o" "STATE tabs=2"
chk keys-tmux-split "$o" "PANES n=2"
chk keys-tmux-esc "$o" "waiting=false"
chk keys-tmux-double "$o" "Ctrl+B -> Shell"
chk keys-tmux-default "$o" "Ctrl+Shift+T -> Done"
chk keys-tmux-default-tab "$o" "STATE tabs=3"

# 3b. the lists show the user's keys
printf '{"keys":{"new-tab":"Ctrl+Alt+N","zen":""}}\n' > "$KD/config.json"
o=$(HOME=$KD VAANAM_CONFIG_DIR=$KD "$B" --keys 2>&1)
chk keys-list-new-tab "$o" "New tab.*Ctrl+Alt+N \*"
chk keys-list-zen "$o" "Zen mode.*(no key) \*"
nochk keys-list-old "$o" "Ctrl+Shift+T\( \|$\)"

# 4. settings window: conflict, second press, file
printf '{}\n' > "$KD/config.json"
o=$(KR "wait:1200;settings:key:zen=Ctrl+Shift+T;wait:300;hit:Ctrl+Shift+T;wait:300;userkeys?;quit")
chk keys-settings-says "$o" 'says="Ctrl+Shift+T is New tab. Press it again'
chk keys-settings-mine "$o" "mine=zen"
chk keys-settings-ask "$o" "ask=-"
if grep -q '"zen": "Ctrl+Shift+T"' "$KD/config.json" 2>/dev/null; then p=$((p+1)); else f=$((f+1)); echo "FAIL keys-settings-file: no zen key in config.json"; fi

# 4b. settings window: a key after the prefix
printf '{"key_set":"tmux"}\n' > "$KD/config.json"
o=$(KR "wait:1200;settings:key:zen=Ctrl+B Q;wait:300;userkeys?;quit")
chk keys-settings-prefix-mine "$o" "mine=zen"
chk keys-settings-prefix-ask "$o" "ask=-"
if grep -q '"zen": "Prefix Q"' "$KD/config.json" 2>/dev/null; then p=$((p+1)); else f=$((f+1)); echo "FAIL keys-settings-prefix-file: no zen Prefix Q in config.json"; fi

# 5. live reload of keys
printf '{}\n' > "$KD/config.json"
( sleep 5; printf '{"keys":{"next-sky":"F7"}}\n' > "$KD/config.json.new"; mv "$KD/config.json.new" "$KD/config.json" ) &
o=$(KR "wait:9000;combo:F7;quit"); wait
chk keys-reload "$o" "COMBO F7 -> next-sky"

# 6. Mac path
printf '{"key_set":"tmux","keys":{"new-tab":"Cmd+Alt+T","word-delete":""}}\n' > "$KD/config.json"
o=$(VAANAM_TEST_OS=macos KR "wait:1200;hit:Cmd+Alt+T;wait:300;state;hit:Cmd+T;hit:Ctrl+B;hit:%;wait:500;panes?;hit:Alt+Backspace;combo:Cmd+Shift+];quit")
chk keys-mac-tab "$o" "STATE tabs=2"
chk keys-mac-old "$o" "Cmd+T -> Shell"
chk keys-mac-prefix "$o" "PANES n=2"
chk keys-mac-word "$o" "Alt+Backspace -> Shell"
chk keys-mac-next "$o" "COMBO Cmd+Shift+] -> next-tab"

# 7. --keys lists wrong entries and exits 1
printf '{"keys":{"zen":"Ctrl+Alt+Z","new-tab":"Foo+Q","hud":"F3"}}\n' > "$KD/config.json"
o=$(HOME=$KD VAANAM_CONFIG_DIR=$KD "$B" --keys 2>&1); rc=$?
chk keys-cli-wrong "$o" "wrong  new-tab: "
chk keys-cli-wrong-name "$o" "wrong  hud: no action has this name"
if [ "$rc" -eq 1 ]; then p=$((p+1)); else f=$((f+1)); echo "FAIL keys-cli-rc: --keys exit $rc, wanted 1"; fi
printf '{}\n' > "$KD/config.json"
o=$(HOME=$KD VAANAM_CONFIG_DIR=$KD "$B" --keys 2>&1); rc=$?
if [ "$rc" -eq 0 ]; then p=$((p+1)); else f=$((f+1)); echo "FAIL keys-cli-ok: --keys exit $rc, wanted 0"; fi

# 8. --import-terminals takes kitty keys
mkdir -p "$KD/.config/kitty"
printf 'map ctrl+shift+f9 new_tab\nmap ctrl+alt+x send_text all hello\\x20you\n' > "$KD/.config/kitty/kitty.conf"
printf '{}\n' > "$KD/config.json"
o=$(HOME=$KD VAANAM_CONFIG_DIR=$KD "$B" --import-terminals 2>&1)
if grep -q '"new-tab": "Ctrl+Shift+F9"' "$KD/config.json" 2>/dev/null; then p=$((p+1)); else f=$((f+1)); echo "FAIL keys-import: no new-tab key from kitty"; fi

# 8b. --import-terminals takes ghostty keys
mkdir -p "$KD/g/.config/ghostty"
printf 'keybind = ctrl+shift+f8=new_tab\n' > "$KD/g/.config/ghostty/config"
printf '{}\n' > "$KD/g/config.json"
o=$(HOME=$KD/g VAANAM_CONFIG_DIR=$KD/g "$B" --import-terminals 2>&1)
if grep -q '"new-tab": "Ctrl+Shift+F8"' "$KD/g/config.json" 2>/dev/null; then p=$((p+1)); else f=$((f+1)); echo "FAIL keys-import-ghostty: no new-tab key from ghostty"; fi

# 8c. --import-terminals takes wezterm keys
mkdir -p "$KD/w/.config/wezterm"
printf 'local leader = { key = "a", mods = "CTRL" }\nreturn {\n  leader = leader,\n  keys = {\n    { key = "v", mods = "LEADER", action = act.SplitHorizontal { domain = "CurrentPaneDomain" } },\n  },\n}\n' > "$KD/w/.config/wezterm/wezterm.lua"
printf '{}\n' > "$KD/w/config.json"
o=$(HOME=$KD/w VAANAM_CONFIG_DIR=$KD/w "$B" --import-terminals 2>&1)
if grep -q '"split-right": "Prefix V"' "$KD/w/config.json" 2>/dev/null; then p=$((p+1)); else f=$((f+1)); echo "FAIL keys-import-wezterm: no split-right key from wezterm"; fi
if grep -q '"key_prefix": "Ctrl+A"' "$KD/w/config.json" 2>/dev/null; then p=$((p+1)); else f=$((f+1)); echo "FAIL keys-import-wezterm-prefix: no key_prefix Ctrl+A from wezterm"; fi
rm -rf -- "$KD"
