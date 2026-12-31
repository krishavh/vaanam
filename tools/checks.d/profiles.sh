# Window checks: profiles, rules and workspaces without JSON
# Sourced by tools/rscheck.sh; uses its R, chk, nochk, $B, $T.

PG=$(mktemp -d)
mkdir -p "$PG/live"
printf 'PS1="$ "\n' > "$PG/.bashrc"
PR(){ HOME=$PG VAANAM_CONFIG_DIR=$PG XDG_DATA_HOME=$PG/data SHELL=/bin/bash timeout -k 5 90 "$@" 2>&1; }
pg_last(){ printf '%s\n' "$1" | grep "^$2" | tail -n 1; }

# 1. New tab keeps the profile
printf '{"tab_keeps_profile":true,"profiles":[{"name":"Work","colours":"nord","env":{"PRF_MARK":"m-77"},"command":"echo ran-prof && exec bash"}]}\n' > "$PG/config.json"
o=$(PR "$B" --theme aurora --script 'ready;act:profile:Work;wait:1200;act:new-tab;wait:900;ready;keys:echo is-$PRF_MARK;press:Enter;wait:500;state;colours?;lines?;quit')
st=$(pg_last "$o" STATE)
chk prf-tab-keeps-state "$st" "tabs=3"
col=$(pg_last "$o" COLOURS)
chk prf-tab-keeps-colours "$col" "name=nord from=profile"
chk prf-tab-keeps-env "$o" "is-m-77"
after=$(printf '%s\n' "$o" | awk '/^COLOURS/{buf=""; next} {buf=buf $0 "\n"} END{printf "%s", buf}')
nochk prf-tab-keeps-norun "$after" "ran-prof"

printf '{"profiles":[{"name":"Work","colours":"nord","env":{"PRF_MARK":"m-77"},"command":"echo ran-prof && exec bash"}]}\n' > "$PG/config.json"
o=$(PR "$B" --theme aurora --script 'ready;act:profile:Work;wait:1200;act:new-tab;wait:900;state;colours?;quit')
col=$(pg_last "$o" COLOURS)
chk prf-tab-nokeeps-colours "$col" "name=sky"

printf '{"tab_keeps_profile":true,"profiles":[{"name":"Work","colours":"nord"}]}\n' > "$PG/config.json"
o=$(PR env VAANAM_RESTORE=1 "$B" --theme aurora --profile Work --script 'ready;save;wait:300;quit')
o=$(PR env VAANAM_RESTORE=1 "$B" --theme aurora --script 'ready;act:new-tab;wait:900;state;colours?;quit')
st=$(pg_last "$o" STATE)
chk prf-restore-state "$st" "tabs=2"
col=$(pg_last "$o" COLOURS)
chk prf-restore-colours "$col" "name=nord from=profile"

# 2. No profile yet
printf '{}\n' > "$PG/config.json"
o=$(PR "$B" --theme aurora --script 'ready;act:profiles;wait:500;toast?;prof?;quit')
toast=$(pg_last "$o" TOAST)
chk prf-noprofile-toast "$toast" "NO PROFILES YET"
prof=$(pg_last "$o" PROF)
chk prf-noprofile-prof "$prof" "form=profile"

# 3. Undo row
printf '{"profiles":[{"name":"Work","colours":"nord"}]}\n' > "$PG/config.json"
o=$(PR "$B" --theme aurora --script 'ready;act:settings;wait:300;settings:page:profiles;prof:undo?;prof:delete:Work;wait:400;prof:undo?;prof:back;wait:400;prof:undo?;quit')
u1=$(printf '%s\n' "$o" | grep '^PROFUNDO' | sed -n '1p')
u2=$(printf '%s\n' "$o" | grep '^PROFUNDO' | sed -n '2p')
u3=$(printf '%s\n' "$o" | grep '^PROFUNDO' | sed -n '3p')
chk prf-undo-1 "$u1" "shown=false"
chk prf-undo-2 "$u2" 'shown=true words="Work deleted"'
chk prf-undo-3 "$u3" "shown=false"
if grep -q '"Work"' "$PG/config.json" 2>/dev/null; then p=$((p+1)); else f=$((f+1)); echo "FAIL prf-undo-file: config.json does not contain Work"; fi

# 4. Copy
printf '{"profiles":[{"name":"Work","colours":"nord"}]}\n' > "$PG/config.json"
o=$(PR "$B" --theme aurora --script 'ready;act:settings;wait:300;settings:page:profiles;prof:copy:Work;wait:300;prof:draft?;prof:save;wait:400;quit')
draft=$(pg_last "$o" PROFDRAFT)
chk prf-copy-draft "$draft" 'name="Work 2".*colours="nord"'
n=$(/usr/bin/python3 -c 'import json,sys; d=json.load(open(sys.argv[1])); print(len(d.get("profiles",[])))' "$PG/config.json" 2>/dev/null)
chk prf-copy-count "n=$n" "n=2"

# 5. From this tab
printf '{}\n' > "$PG/config.json"
o=$(PR "$B" --theme aurora --script 'ready;keys:cd ~/live;press:Enter;ready;act:settings;wait:300;settings:page:profiles;prof:from-tab;wait:300;prof:draft?;rule:from-tab;wait:300;prof:draft?;quit')
draft=$(pg_last "$o" PROFDRAFT)
chk prf-fromtab-folder "$draft" 'folder="~/live"'
rdraft=$(pg_last "$o" RULEDRAFT)
chk prf-fromtab-rule "$rdraft" 'host=false pattern="~/live"'

o=$(PR "$B" --theme aurora --script 'ready;keys:sleep 33.5;press:Enter;wait:800;act:settings;wait:300;settings:page:profiles;prof:from-tab;wait:300;prof:draft?;quit')
draft=$(pg_last "$o" PROFDRAFT)
chk prf-fromtab-program "$draft" 'program="sleep 33.5"'

o=$(PR "$B" --theme aurora --script 'ready;keys:GITHUB_TOKEN=abc123secret sleep 33.5;press:Enter;wait:800;act:settings;wait:300;settings:page:profiles;prof:from-tab;wait:300;prof:draft?;quit')
draft=$(pg_last "$o" PROFDRAFT)
nochk prf-fromtab-secret "$draft" "abc123secret"

# 6. Workspaces in the settings
printf '{"keys":{"workspace:duo":"Ctrl+Alt+2","new-tab":"Ctrl+Shift+T"}}\n' > "$PG/config.json"
o=$(PR "$B" --theme aurora --script 'ready;act:settings;wait:300;settings:page:profiles;ws?;ws:add;ws:press;ws?;ws:text:duo;ws:press;wait:600;ws?;ws:add;ws:text:DUO;ws:press;wait:200;ws?;ws:press;wait:600;ws?;quit')
v1=$(printf '%s\n' "$o" | grep '^WSVIEW' | sed -n '1p')
v2=$(printf '%s\n' "$o" | grep '^WSVIEW' | sed -n '2p')
v3=$(printf '%s\n' "$o" | grep '^WSVIEW' | sed -n '3p')
v4=$(printf '%s\n' "$o" | grep '^WSVIEW' | sed -n '4p')
v5=$(printf '%s\n' "$o" | grep '^WSVIEW' | sed -n '5p')
chk prf-ws-view1 "$v1" "form=none"
chk prf-ws-view2 "$v2" 'problem="Give it a name"'
chk prf-ws-view3 "$v3" "form=none"
chk prf-ws-view4 "$v4" 'problem="duo is there already'
chk prf-ws-view5 "$v5" "form=none"
wsl=$(pg_last "$o" WSLIST)
chk prf-ws-list "$wsl" 'items=duo \[1 window, 1 tab'
if printf '%s\n' "$wsl" | grep -q ' | '; then f=$((f+1)); echo "FAIL prf-ws-list-one: multiple items"; else p=$((p+1)); fi

o=$(PR "$B" --theme aurora --script 'ready;act:settings;wait:300;settings:page:profiles;ws:edit:duo;ws:text:trio;ws:press;wait:600;ws?;ws:delete:trio;wait:500;ws?;ws:undo;wait:500;ws?;quit')
w1=$(printf '%s\n' "$o" | grep '^WSLIST' | sed -n '1p')
w2=$(printf '%s\n' "$o" | grep '^WSLIST' | sed -n '2p')
w3=$(printf '%s\n' "$o" | grep '^WSLIST' | sed -n '3p')
chk prf-ws-edit "$w1" "items=trio"
chk prf-ws-delete "$w2" 'undo=trio items=$'
chk prf-ws-undo "$w3" 'undo=- items=trio'
if /usr/bin/python3 -c 'import json,sys; d=json.load(open(sys.argv[1])); k=d.get("keys",{}); sys.exit(0 if k.get("workspace:trio")=="Ctrl+Alt+2" and "workspace:duo" not in k and "new-tab" in k else 1)' "$PG/config.json" 2>/dev/null; then p=$((p+1)); else f=$((f+1)); echo "FAIL prf-ws-config: keys not as expected"; fi

o=$(PR env VAANAM_NEW_WINDOW_DRY=1 "$B" --theme aurora --script 'ready;hit:Ctrl+Alt+2;wait:300;act:settings;wait:300;settings:page:profiles;ws:open:trio;wait:300;settings?;quit')
n=$(printf '%s\n' "$o" | grep -c '^WORKSPACE-OPEN name=trio windows=1')
chk prf-ws-open-count "n=$n" "n=2"
sl=$(pg_last "$o" SETTINGS)
chk prf-ws-open-closed "$sl" "open=false"

o=$(PR env VAANAM_NEW_WINDOW_DRY=1 "$B" --keys)
chk prf-ws-keys-open "$o" "Open workspace trio"
chk prf-ws-keys-key "$o" "Ctrl+Alt+2"

# 7. Real buttons with the keyboard: rules
printf '{"profiles":[{"name":"Work","colours":"nord"}],"colour_rules":[{"host":"a1","colours":"nord"},{"host":"b2","colours":"nord"},{"host":"c3","colours":"nord"}]}\n' > "$PG/config.json"
o=$(PR "$B" --theme aurora --script 'ready;act:settings;wait:300;settings:page:profiles;wait:200;settings:focus:Move rule ssh c3 up;settings:focus?;settings:press;wait:500;settings:focus?;settings:focus:Delete the rule ssh b2;settings:press;wait:500;settings:focus?;settings:press;wait:500;prof:undo?;quit')
sf1=$(printf '%s\n' "$o" | grep '^SETTINGSFOCUS' | sed -n '1p')
sf2=$(printf '%s\n' "$o" | grep '^SETTINGSFOCUS' | sed -n '2p')
sf3=$(printf '%s\n' "$o" | grep '^SETTINGSFOCUS' | sed -n '3p')
chk prf-btn-focus1 "$sf1" 'name="Move rule ssh c3 up"'
chk prf-btn-focus2 "$sf2" 'name="Move rule ssh c3 up"'
chk prf-btn-focus3 "$sf3" 'name="undo-profile"'
nochk prf-btn-goto "$o" "ok=false"
pu=$(pg_last "$o" PROFUNDO)
chk prf-btn-undo "$pu" "shown=false"
hosts=$(/usr/bin/python3 -c 'import json,sys; d=json.load(open(sys.argv[1])); print(" ".join(r.get("host","") for r in d.get("colour_rules",[])))' "$PG/config.json" 2>/dev/null)
chk prf-btn-hosts "hosts=$hosts" "hosts=a1 c3 b2"

# 8. Real buttons with the keyboard: workspaces
printf '{}\n' > "$PG/config.json"
o=$(PR "$B" --theme aurora --script 'ready;act:settings;wait:300;settings:page:profiles;wait:200;settings:focus:Save all windows as a workspace;settings:press;wait:300;ws?;ws:text:solo;settings:focus:Save the workspace;settings:press;wait:600;ws?;settings:focus:Delete workspace solo;settings:press;wait:500;settings:focus?;settings:press;wait:500;ws?;quit')
wv1=$(printf '%s\n' "$o" | grep '^WSVIEW' | sed -n '1p')
chk prf-btn-ws-form "$wv1" "form=save"
wl2=$(printf '%s\n' "$o" | grep '^WSLIST' | sed -n '2p')
chk prf-btn-ws-saved "$wl2" 'solo \[1 window'
sf4=$(printf '%s\n' "$o" | grep '^SETTINGSFOCUS' | tail -n 1)
chk prf-btn-ws-focus "$sf4" 'name="undo-workspace"'
wl3=$(printf '%s\n' "$o" | grep '^WSLIST' | tail -n 1)
chk prf-btn-ws-undo "$wl3" 'undo=- items=.*solo'

# 9. Every button that opens a form, pressed for real
printf '{"profiles":[{"name":"Work","colours":"nord"}],"colour_rules":[{"host":"a1","colours":"nord"}]}\n' > "$PG/config.json"
o=$(PR "$B" --theme aurora --script 'ready;act:settings;wait:300;settings:page:profiles;wait:200;settings:focus:Add a profile;settings:press;wait:500;prof?;prof:cancel;wait:200;settings:focus:New profile from the tab in front;settings:press;wait:500;prof?;prof:cancel;wait:200;settings:focus:Change profile Work;settings:press;wait:500;prof?;prof:cancel;wait:200;settings:focus:Copy profile Work;settings:press;wait:500;prof?;prof:cancel;wait:200;settings:focus:Add a rule;settings:press;wait:500;prof?;prof:cancel;wait:200;settings:focus:New rule for the place in front;settings:press;wait:500;prof?;prof:cancel;wait:200;settings:focus:Change rule ssh a1;settings:press;wait:500;prof?;prof:cancel;wait:200;quit')
p1=$(printf '%s\n' "$o" | grep '^PROF ' | sed -n '1p')
p2=$(printf '%s\n' "$o" | grep '^PROF ' | sed -n '2p')
p3=$(printf '%s\n' "$o" | grep '^PROF ' | sed -n '3p')
p4=$(printf '%s\n' "$o" | grep '^PROF ' | sed -n '4p')
p5=$(printf '%s\n' "$o" | grep '^PROF ' | sed -n '5p')
p6=$(printf '%s\n' "$o" | grep '^PROF ' | sed -n '6p')
p7=$(printf '%s\n' "$o" | grep '^PROF ' | sed -n '7p')
chk prf-press-1 "$p1" "form=profile"
chk prf-press-2 "$p2" "form=profile"
chk prf-press-3 "$p3" "form=profile"
chk prf-press-4 "$p4" "form=profile"
chk prf-press-5 "$p5" "form=rule"
chk prf-press-6 "$p6" "form=rule"
chk prf-press-7 "$p7" "form=rule"
nochk prf-press-goto "$o" "ok=false"

# 10. Keyboard after a save cannot delete.
printf '{"profiles":[{"name":"Work","colours":"nord"}]}\n' > "$PG/config.json"
o=$(PR "$B" --theme aurora --script 'ready;act:settings;wait:300;settings:page:profiles;wait:200;settings:focus:Add a profile;settings:press;wait:500;prof:field:name=Zed;settings:focus:Save the profile;settings:press;wait:700;settings:focus?;settings:press;wait:700;quit')
names=$(/usr/bin/python3 -c 'import json,sys; d=json.load(open(sys.argv[1])); print(" ".join(sorted(p.get("name","") for p in d.get("profiles",[]))))' "$PG/config.json" 2>/dev/null)
chk prf-save-names "names=$names" "names=Work Zed"
sf=$(pg_last "$o" SETTINGSFOCUS)
nochk prf-save-focus-delete "$sf" 'name="Delete'
nochk prf-save-focus-undo "$sf" 'name="undo'

# 11. A switch works at once: tab_keeps_profile.
# The first reload always sees a difference (--theme), so change something else first.
printf '{"tab_keeps_profile":false,"profiles":[{"name":"Work","colours":"nord","env":{"PRF_MARK":"m-77"}}]}\n' > "$PG/config.json"
o=$(PR "$B" --theme aurora --script 'ready;act:profile:Work;wait:1200;act:settings;wait:300;settings:set:badges=false;wait:600;settings:set:tab_keeps_profile=true;wait:600;act:new-tab;wait:900;ready;keys:echo is-$PRF_MARK;press:Enter;wait:500;state;colours?;lines?;quit')
chk prf-switch-tab-env "$o" "is-m-77"
col=$(pg_last "$o" COLOURS)
chk prf-switch-tab-colours "$col" "name=nord from=profile"

# 12. A switch works at once: session_log.
# The first reload always sees a difference (--theme), so change something else first.
rm -rf "$PG/data/vaanam/logs"
printf '{"session_log":false}\n' > "$PG/config.json"
o=$(PR "$B" --theme aurora --script 'ready;act:settings;wait:300;settings:set:badges=false;wait:600;settings:set:session_log=true;wait:600;act:new-tab;wait:900;quit')
n=$(find "$PG/data/vaanam/logs" -type f 2>/dev/null | wc -l)
if [ "$n" -ge 1 ]; then p=$((p+1)); else f=$((f+1)); echo "FAIL prf-switch-log: no log file"; fi

rm -rf "$PG"
