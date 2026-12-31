# Window checks: colours, profiles, import, text shape, omni
# Sourced by tools/rscheck.sh; uses its R, chk, nochk, $B, $T.

# 1. colours-sky: default colours without config
rm -f "$T/config.json"
o=$(R "$B" --theme aurora --script "wait:1200;colours?;quit")
chk colours-sky "$o" "COLOURS name=sky from=sky ground=0.00"

# 2. colours-config: colours from config
printf '{"colours": "gruvbox-light"}\n' > "$T/config.json"
o=$(R "$B" --theme aurora --script "wait:1200;colours?;quit")
chk colours-config "$o" "COLOURS name=gruvbox-light from=config ground=0.9"

# 3. colours-unknown: unknown name falls back to sky
printf '{"colours": "no-such"}\n' > "$T/config.json"
o=$(R "$B" --theme aurora --script "wait:1200;colours?;quit")
chk colours-unknown "$o" "name=sky from=sky"

# 4. colours-pick: picker preview and apply
rm -f "$T/config.json"
o=$(R "$B" --theme aurora --script "wait:1200;act:colours;wait:300;pick?;pick:text:nord;wait:200;colours?;pick:key:Enter;wait:500;colours?;pick?;quit")
chk colours-pick-open "$o" "PICK open=true rows="
chk colours-pick-preview "$o" "COLOURS name=nord from=preview"
chk colours-pick-config "$o" "COLOURS name=nord from=config"
chk colours-pick-closed "$o" "PICK open=false"
if grep -q '"colours": "nord"' "$T/config.json" 2>/dev/null; then p=$((p+1)); else f=$((f+1)); echo "FAIL colours-pick-file: config.json does not contain nord"; fi

# 5. colours-esc: preview then cancel
printf '{"colours": "nord"}\n' > "$T/config.json"
o=$(R "$B" --theme aurora --script "wait:1200;act:colours;wait:300;pick:key:Down;wait:200;colours?;pick:key:Esc;wait:200;colours?;state;quit")
chk colours-esc-preview "$o" "from=preview"
chk colours-esc-config "$o" "name=nord from=config"

# 6. colours-desk: desktop light/dark and desk step
printf '{"colours":"nord","colours_light":"one-light"}\n' > "$T/config.json"
o=$(R env VAANAM_TEST_DESKTOP=light "$B" --theme aurora --script "wait:1200;colours?;quit")
chk colours-desk-light "$o" "name=one-light from=desktop"
o=$(R env VAANAM_TEST_DESKTOP=dark "$B" --theme aurora --script "wait:1200;colours?;quit")
chk colours-desk-dark "$o" "name=nord from=config"
o=$(R "$B" --theme aurora --script "wait:1200;desk:light;wait:300;colours?;quit")
chk colours-desk-step "$o" "name=one-light"

# 7. colours-rule-ssh: host rule and alias
mkdir -p "$T/fakebin"
printf '#!/bin/bash\nsleep 2\n' > "$T/fakebin/ssh"
chmod +x "$T/fakebin/ssh"
printf '{"colour_rules":[{"host":"prod*","colours":"production"}]}\n' > "$T/config.json"
o=$(R env PATH="$T/fakebin:$PATH" "$B" --theme aurora --script "wait:1200;keys:ssh prod1.example.org;press:Enter;wait:900;colours?;wait:2500;colours?;quit")
chk colours-rule-ssh-on "$o" "name=production from=rule"
chk colours-rule-ssh-off "$o" "name=sky"
o=$(R env PATH="$T/fakebin:$PATH" "$B" --theme aurora --script "wait:1200;keys:alias p='ssh prod1';press:Enter;wait:400;keys:p;press:Enter;wait:1200;colours?;quit")
chk colours-rule-ssh-alias "$o" "name=production from=rule"

# 8. colours-rule-folder: folder rule
mkdir -p "$T/live"
printf '{"colour_rules":[{"folder":"~/live","colours":"production"}]}\n' > "$T/config.json"
o=$(R "$B" --theme aurora --script "wait:1200;keys:cd ~/live;press:Enter;wait:700;colours?;keys:cd ..;press:Enter;wait:700;colours?;quit")
chk colours-rule-folder-on "$o" "name=production from=rule"
chk colours-rule-folder-off "$o" "name=sky"

# 9. profile: profile applies colours, sky, font, env, folder
printf '{"profiles":[{"name":"Work","folder":"~/live","colours":"dracula","sky":"ember","font_size":15,"env":{"PROFILE_MARK":"mark-42"}}]}\n' > "$T/config.json"
o=$(R "$B" --theme aurora --profile Work --script "wait:1500;keys:echo is-\$PROFILE_MARK;press:Enter;wait:500;lines?;colours?;state;act:new-tab;wait:900;state;colours?;act:prev-tab;wait:600;state;quit")
chk profile-env "$o" "is-mark-42"
chk profile-colours "$o" "name=dracula from=profile"
chk profile-sky "$o" "theme=ember"
chk profile-folder "$o" "cwd=.*live"
chk profile-newtab-sky "$o" "theme=aurora"
chk profile-newtab-colours "$o" "name=sky"
chk profile-back-sky "$o" "theme=ember"
o=$(R "$B" --theme aurora --profile Work --script "wait:1500;act:colours;wait:300;pick:text:nord;wait:200;pick:key:Enter;wait:500;toast?;colours?;quit")
chk profile-keeps "$o" "KEEPS THE COLOURS"
chk profile-keeps-colours "$o" "name=dracula from=profile"

# 10. profile-list, profile-none, profile-unknown
o=$(R "$B" --theme aurora --script "wait:1200;act:profiles;wait:300;pick?;pick:key:Enter;wait:900;state;colours?;quit")
chk profile-list-open "$o" "PICK open=true rows=1 sel=Work"
chk profile-list-tabs "$o" "STATE tabs=2"
chk profile-list-colours "$o" "name=dracula"
rm -f "$T/config.json"
o=$(R "$B" --theme aurora --script "wait:1200;act:profiles;wait:200;toast?;quit")
chk profile-none "$o" "NO PROFILES YET"
printf '{"profiles":[{"name":"Work","folder":"~/live","colours":"dracula"}]}\n' > "$T/config.json"
o=$(R "$B" --theme aurora --profile Nope --script "wait:1200;toast?;state;quit")
chk profile-unknown-tabs "$o" "STATE tabs=1"
chk profile-unknown-toast "$o" "NO PROFILE NOPE"

# 11. profile-command: command runs only when profile chosen
printf '{"profiles":[{"name":"Cmd","command":"echo ran-here; sleep 3"}]}\n' > "$T/config.json"
o=$(R "$B" --theme aurora --script "wait:1200;act:profiles;wait:500;pick:key:Esc;lines?;quit")
nochk profile-command-not-run "$o" "ran-here"
o=$(R "$B" --theme aurora --script "wait:1200;act:profiles;wait:300;pick:key:Enter;wait:900;state;lines?;quit")
chk profile-command-tabs "$o" "STATE tabs=2"
chk profile-command-run "$o" "ran-here"

# 12. colours-import: kitty and iTerm2 import
mkdir -p "$T/imp"
printf 'background #282828\nforeground #ebdbb2\ncolor0 #282828\ncolor1 #cc241d\ncolor2 #98971a\ncolor3 #d79921\ncolor4 #458588\ncolor5 #b16286\ncolor6 #689d6a\ncolor7 #a89984\ncolor8 #928374\ncolor9 #fb4934\ncolor10 #b8bb26\ncolor11 #fabd2f\ncolor12 #83a598\ncolor13 #d3869b\ncolor14 #8ec07c\ncolor15 #ebdbb2\n' > "$T/imp/x.conf"
cat > "$T/imp/y.itermcolors" <<'EOF'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Background Color</key><dict><key>Red Component</key><real>0.1</real><key>Green Component</key><real>0.1</real><key>Blue Component</key><real>0.1</real></dict>
  <key>Foreground Color</key><dict><key>Red Component</key><real>0.9</real><key>Green Component</key><real>0.9</real><key>Blue Component</key><real>0.9</real></dict>
  <key>Ansi 0 Color</key><dict><key>Red Component</key><real>0.1</real><key>Green Component</key><real>0.1</real><key>Blue Component</key><real>0.1</real></dict>
  <key>Ansi 1 Color</key><dict><key>Red Component</key><real>0.8</real><key>Green Component</key><real>0.2</real><key>Blue Component</key><real>0.2</real></dict>
  <key>Ansi 2 Color</key><dict><key>Red Component</key><real>0.2</real><key>Green Component</key><real>0.8</real><key>Blue Component</key><real>0.2</real></dict>
  <key>Ansi 3 Color</key><dict><key>Red Component</key><real>0.8</real><key>Green Component</key><real>0.8</real><key>Blue Component</key><real>0.2</real></dict>
  <key>Ansi 4 Color</key><dict><key>Red Component</key><real>0.2</real><key>Green Component</key><real>0.2</real><key>Blue Component</key><real>0.8</real></dict>
  <key>Ansi 5 Color</key><dict><key>Red Component</key><real>0.8</real><key>Green Component</key><real>0.2</real><key>Blue Component</key><real>0.8</real></dict>
  <key>Ansi 6 Color</key><dict><key>Red Component</key><real>0.2</real><key>Green Component</key><real>0.8</real><key>Blue Component</key><real>0.8</real></dict>
  <key>Ansi 7 Color</key><dict><key>Red Component</key><real>0.8</real><key>Green Component</key><real>0.8</real><key>Blue Component</key><real>0.8</real></dict>
  <key>Ansi 8 Color</key><dict><key>Red Component</key><real>0.4</real><key>Green Component</key><real>0.4</real><key>Blue Component</key><real>0.4</real></dict>
  <key>Ansi 9 Color</key><dict><key>Red Component</key><real>1.0</real><key>Green Component</key><real>0.3</real><key>Blue Component</key><real>0.3</real></dict>
  <key>Ansi 10 Color</key><dict><key>Red Component</key><real>0.3</real><key>Green Component</key><real>1.0</real><key>Blue Component</key><real>0.3</real></dict>
  <key>Ansi 11 Color</key><dict><key>Red Component</key><real>1.0</real><key>Green Component</key><real>1.0</real><key>Blue Component</key><real>0.3</real></dict>
  <key>Ansi 12 Color</key><dict><key>Red Component</key><real>0.3</real><key>Green Component</key><real>0.3</real><key>Blue Component</key><real>1.0</real></dict>
  <key>Ansi 13 Color</key><dict><key>Red Component</key><real>1.0</real><key>Green Component</key><real>0.3</real><key>Blue Component</key><real>1.0</real></dict>
  <key>Ansi 14 Color</key><dict><key>Red Component</key><real>0.3</real><key>Green Component</key><real>1.0</real><key>Blue Component</key><real>1.0</real></dict>
  <key>Ansi 15 Color</key><dict><key>Red Component</key><real>1.0</real><key>Green Component</key><real>1.0</real><key>Blue Component</key><real>1.0</real></dict>
</dict>
</plist>
EOF
o=$(R "$B" --import-colours "$T/imp/x.conf" "$T/imp/y.itermcolors")
n=$(echo "$o" | grep -c "read ")
chk colours-import-read "n=$n" "n=2"
o=$(R "$B" --colours)
chk colours-import-list-x "$o" "^x  *dark"
chk colours-import-list-y "$o" "^y  *dark"
printf '{"colours":"x"}\n' > "$T/config.json"
o=$(R "$B" --theme aurora --script "wait:1200;colours?;quit")
chk colours-import-config "$o" "name=x from=config"
m=$(stat -c %a "$T/schemes/x.json" 2>/dev/null || stat -f %Lp "$T/schemes/x.json" 2>/dev/null)
chk colours-import-mode "m=$m" "m=600"
: > "$T/imp/empty.conf"
o=$(R "$B" --import-colours "$T/imp/empty.conf")
chk colours-import-empty "$o" "nothing found"

# 13. text-shape: text shaping options accepted
printf '{"line_height":1.4,"cell_width":1.2,"bold_bright":true,"font_weight":"bold","font_fallback":"Noto Sans Mono","text_blink":false,"cursor_colour":"#ff8800"}\n' > "$T/config.json"
o=$(R "$B" --theme aurora --script "wait:1200;colours?;state;quit")
chk text-shape-bold "$o" "bold_bright=true"
chk text-shape-state "$o" "STATE tabs=1"

# 14. omni: one bar finds colours
rm -f "$T/config.json"
o=$(R "$B" --theme aurora --script "wait:1200;act:palette;wait:300;bar:colours: dracula;wait:300;bar?;quit")
chk omni-colours "$o" "Colours: Dracula (text)"
printf '{"profiles":[{"name":"Work","command":"sleep 2"}]}\n' > "$T/config.json"
o=$(R "$B" --theme aurora --script "wait:1200;act:palette;wait:300;bar:work;wait:300;bar?;bar:key:Enter;wait:900;state;quit")
chk omni-profile "$o" "Profile: Work"
chk omni-profile-opens "$o" "STATE tabs=2"

# cleanup
rm -f "$T/config.json" "$T/sshcfg2"
rm -rf "$T/schemes" "$T/.config/kitty" "$T/live" "$T/imp" "$T/fakebin"
