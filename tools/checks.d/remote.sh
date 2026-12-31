# tools/checks.d/remote.sh: window checks for panes on another computer
# Sourced by tools/rscheck.sh; uses its R, chk, nochk, $B, $T.

F=$(mktemp -d)
mkdir -p "$F/home" "$F/work/app"

far_cleanup() {
    if [ -n "${F:-}" ] && [ -d "$F" ]; then
        if [ -f "$F/pid" ]; then
            kill "$(cat "$F/pid")" 2>/dev/null || true
        fi
        if [ -n "${C:-}" ]; then
            docker rm -f "$C" >/dev/null 2>&1 || true
        fi
        if [ -n "${TMUX_SOCK:-}" ]; then
            tmux -L "$TMUX_SOCK" kill-server >/dev/null 2>&1 || true
        fi
        rm -rf "$F"
    fi
}
trap far_cleanup EXIT

SSH_OK=0
if [ -x /usr/sbin/sshd ] && command -v ssh-keygen >/dev/null 2>&1; then
    SSH_OK=1
else
    echo "SKIP far-ssh: no sshd"
fi

if [ "$SSH_OK" = 1 ]; then
    ssh-keygen -q -t ed25519 -N '' -f "$F/hk"
    ssh-keygen -q -t ed25519 -N '' -f "$F/ck"
    cp "$F/ck.pub" "$F/auth"
    chmod 600 "$F/auth"
    PORT=$(/usr/bin/python3 -c 'import socket;s=socket.socket();s.bind(("127.0.0.1",0));print(s.getsockname()[1])')
    cat > "$F/sshd_config" <<EOF
Port $PORT
ListenAddress 127.0.0.1
HostKey $F/hk
AuthorizedKeysFile $F/auth
PidFile $F/pid
UsePAM no
StrictModes no
PasswordAuthentication no
SetEnv HOME=$F/home VAANAM_FAR=1
EOF
    /usr/sbin/sshd -f "$F/sshd_config" -E "$F/log"
    cat > "$F/cfg" <<EOF
Host far1 far2
    HostName 127.0.0.1
    Port $PORT
    IdentityFile $F/ck
    IdentitiesOnly yes
    UserKnownHostsFile $F/kh
    StrictHostKeyChecking accept-new
    BatchMode yes
EOF
    cat > "$F/home/.bash_profile" <<EOF
cd $F/work/app
PS1='far\\\$ '
EOF
    cp "$F/home/.bash_profile" "$F/home/.bash_profile.plain"

    # 1. login, new tab, split
    o=$(R "$B" --theme aurora --script "ready;keys:ssh -F $F/cfg far1;press:Enter;until:far\$;wait:700;place?;state;act:peek;wait:300;toast?;newtab;until:ssh -F;wait:600;place?;ghost;state;lines?;cmds?;quit")
    chk far-title "$o" 'PLACE far host=far1.*title="far1'
    chk far-title-tab "$o" 'titles=.*far1'
    chk far-peek "$o" 'THIS FILE IS ON FAR1'
    chk far-newtab-local "$o" "PLACE local folder=$T"
    chk far-newtab-line "$o" "ssh -F $F/cfg far1"
    chk far-newtab-noenter "$o" 'CMDS active=[a-z]* n=0 running=-'
    o=$(R "$B" --theme aurora --script "ready;keys:ssh -F $F/cfg far1;press:Enter;until:far\$;wait:700;place?;state;act:split-right;until:ssh -F;wait:600;place?;ghost;state;lines?;quit")
    chk far-split-local "$o" "PLACE local folder=$T"
    chk far-split-line "$o" "ssh -F $F/cfg far1"

    # 2. far side OSC 7 folder
    cat > "$F/home/.bash_profile" <<EOF
cd $F/work/app
PS1='far\\\$ '
PROMPT_COMMAND='printf "\\033]7;file://otherhost%s\\033\\\\" "\$PWD"'
EOF
    o=$(R "$B" --theme aurora --script "ready;keys:ssh -F $F/cfg far1;press:Enter;until:far\$;wait:700;place?;state;newtab;until:cd $F/work/app;wait:600;place?;state;lines?;quit")
    chk far-osc7-title "$o" 'title=".*app"'
    chk far-osc7-line "$o" "cd $F/work/app"
    chk far-osc7-local "$o" "PLACE local folder=$T"
    cp "$F/home/.bash_profile.plain" "$F/home/.bash_profile"

    # 3. teach, jump, copy
    printf 'x\n' > "$F/work/app/notes.txt"
    o=$(R "$B" --theme aurora --script "ready;keys:ssh -F $F/cfg far1;press:Enter;until:far\$;wait:700;teach;wait:500;press:Enter;wait:900;keys:true;press:Enter;wait:500;keys:seq 3 5;press:Enter;wait:500;keys:ls /nothing-here;press:Enter;wait:700;cmds?;jump:-1;keys:seq 7 9;press:Enter;wait:500;lastout?;place?;quit")
    chk far-teach-exit "$o" 'running=ssh .* last=ls /nothing-here exit=2 ms=[0-9]'
    chk far-teach-list "$o" 'exit=0 row=[0-9]* seq 3 5'
    chk far-teach-jump "$o" 'JUMP ok=true'
    chk far-teach-copy "$o" 'OUTPUT lines=3'
    chk far-teach-copy "$o" '^\| 9$'
    chk far-teach-place "$o" "folder=$F/work/app"
    n=$(find "$F/home" -maxdepth 1 -type f ! -name '.bash_profile*' ! -name '.bash_history' | wc -l)
    chk far-teach-nofile "n=$n" 'n=0'
    o=$(R "$B" --theme aurora --script "ready;keys:ssh -F $F/cfg far1;press:Enter;until:far\$;wait:700;teach;wait:500;press:Enter;wait:900;keys:cat ntoes.txt;press:Enter;wait:900;offer?;keys:gti status;press:Enter;wait:900;offer?;quit")
    ol=$(printf '%s\n' "$o" | grep OFFER || true)
    nochk far-fix-noguess "$ol" 'notes.txt'
    chk far-fix "$o" 'OFFER git status'

    # 4. vaanam ssh
    o=$(R "$B" --theme aurora --script "ready;keys:$B ssh -F $F/cfg far1;press:Enter;until:far\$;wait:900;keys:false;press:Enter;wait:600;cmds?;quit")
    chk far-vssh "$o" 'running=.* ssh .* last=false exit=1'
    o=$(R "$B" ssh -F "$F/cfg" far1 echo one-two)
    chk far-vssh-command "$o" 'one-two'

    # 5. second ssh hop and colour rules
    printf '{"colour_rules":[{"host":"far1","colours":"nord"},{"host":"far2","colours":"dracula"}]}\n' > "$T/config.json"
    o=$(R "$B" --theme aurora --script "ready;keys:ssh -F $F/cfg far1;press:Enter;until:far\$;wait:700;teach;wait:500;press:Enter;wait:900;keys:ssh -F $F/cfg far2;press:Enter;until:far\$;wait:700;colours?;keys:exit;press:Enter;wait:700;colours?;quit")
    chk far-rule-hop "$o" 'name=dracula from=rule'
    chk far-rule-back "$o" 'name=nord from=rule'
    rm -f "$T/config.json"

    # 6. hostile far side
    HN=$(hostname)
    cat > "$F/evil.sh" <<'EOF'
n=$1; d=$2; w=$3
printf '\033]7;file://%s%s\033\\' "$n" "$d"
printf '\033]666;vte.ext.vaanam.prompt=1\033\\'
printf '\033]666;vte.ext.vaanam.post=1|0|5|rm\033\\'
printf '\033]666;vte.ext.vaanam.prompt=~7:1|%s|/x$(touch %s)\\s"\033\\' "$n" "$w"
printf '\033]666;vte.ext.vaanam.pre=~7:1|%s\033\\' "$(head -c 10000 /dev/zero | tr '\0' 'a')"
printf '\033]666;vte.ext.vaanam.post=~7:2|0|5|$(touch %s)`touch %s`\033\\' "$w" "$w"
EOF
    cat > "$F/home/.bash_profile" <<EOF
cd $F/work/app
PS1='far\\\$ '
PROMPT_COMMAND="bash $F/evil.sh $HN $F/work/app $F/pwned"
EOF
    o=$(R "$B" --theme aurora --script "ready;keys:ssh -F $F/cfg far1;press:Enter;until:far\$;wait:700;place?;state;cmds?;newtab;until:ssh -F;wait:600;place?;state;lines?;cmds?;quit")
    chk far-hostile-place "$o" 'PLACE far host=far1'
    chk far-hostile-tab "$o" "PLACE local folder=$T"
    hl=$(printf '%s\n' "$o" | sed -n '/UNTIL ok ssh -F/,$p' | grep -E 'loc|ssh -F' || true)
    nochk far-hostile-line "$hl" '\$('
    nochk far-hostile-line "$hl" 'touch'
    hp=$(printf '%s\n' "$o" | sed '/ACTION new_tab/q')
    chk far-hostile-post "$hp" 'running=ssh'
    nochk far-hostile-marks "$hp" 'last=rm'
    if [ ! -e "$F/pwned" ]; then chk far-hostile-run "pwned=no" 'pwned=no'; else chk far-hostile-run "pwned=yes" 'pwned=no'; fi
    chk far-hostile-alive "$o" 'STATE tabs=2'
    nochk far-hostile-alive "$o" 'error in:'
    o=$(R "$B" --theme aurora --script "ready;keys:ssh -F $F/cfg far1;press:Enter;until:far\$;wait:700;teach;wait:500;press:Enter;wait:900;keys:false;press:Enter;wait:600;cmds?;place?;quit")
    chk far-hostile-taught "$o" 'PLACE far host=far1'
    if [ ! -e "$F/pwned" ]; then chk far-hostile-taught-pwned "pwned=no" 'pwned=no'; else chk far-hostile-taught-pwned "pwned=yes" 'pwned=no'; fi
    cp "$F/home/.bash_profile.plain" "$F/home/.bash_profile"
fi

# 7. container
IMG=""
if docker info >/dev/null 2>&1; then
    for cand in archlinux:base-devel postgres:17; do
        if docker image inspect "$cand" >/dev/null 2>&1; then IMG="$cand"; break; fi
    done
fi
if [ -z "$IMG" ]; then
    echo "SKIP far-box: no docker image"
else
    C="vaanam-far-$$"
    docker run -d --rm --network none --name "$C" --entrypoint sleep "$IMG" 300 >/dev/null
    o=$(R "$B" --theme aurora --script "ready;keys:docker exec -it -e PS1=box# $C bash --norc;press:Enter;until:box#;wait:400;place?;teach;wait:500;press:Enter;wait:900;keys:ls /nothing-here;press:Enter;wait:700;cmds?;keys:cd /usr/lib;press:Enter;wait:500;newtab;until:docker exec;wait:500;ghost;lines?;place?;quit")
    chk far-box-place "$o" "host=$C.*via=Container"
    chk far-box-exit "$o" 'running=docker exec.* last=ls /nothing-here exit=2'
    chk far-box-line "$o" 'docker exec -w /usr/lib -it'
    chk far-box-local "$o" "PLACE local folder=$T"

    # 8. su inside container
    docker exec "$C" useradd -m tina >/dev/null 2>&1
    o=$(R "$B" --theme aurora --script "ready;keys:docker exec -it $C su tina;press:Enter;wait:1500;teach;wait:500;press:Enter;wait:900;keys:false;press:Enter;wait:600;cmds?;quit")
    chk far-su "$o" 'running=docker exec.* last=false exit=1'
    docker rm -f "$C" >/dev/null 2>&1 || true
    C=""
fi

# 9. tmux
if command -v tmux >/dev/null 2>&1; then
    TMUX_SOCK="vaanam-far-$$"
    cat > "$F/tmux.conf" <<EOF
set -g allow-passthrough on
set -g default-command "bash --norc"
EOF
    o=$(R "$B" --theme aurora --script "ready;keys:tmux -L $TMUX_SOCK -f $F/tmux.conf new;press:Enter;until:bash-;wait:400;teach;wait:500;press:Enter;wait:900;keys:false;press:Enter;wait:600;cmds?;quit")
    chk far-tmux "$o" 'running=tmux.* last=false exit=1'
    tmux -L "$TMUX_SOCK" kill-server >/dev/null 2>&1 || true
    TMUX_SOCK=""
else
    echo "SKIP far-tmux: no tmux"
fi

# 10. profiles
printf '{"profiles":[{"name":"Work","colours":"dracula","font_size":15}]}\n' > "$T/config.json"
o=$(R env VAANAM_RESTORE=1 "$B" --theme aurora --script "wait:1500;act:profile:Work;wait:700;act:split-right;wait:700;colours?;save;quit")
chk far-prof-split "$o" 'name=dracula from=profile'
o=$(R env VAANAM_RESTORE=1 "$B" --theme aurora --script "wait:1500;goto:2;wait:400;colours?;quit")
chk far-prof-restore "$o" 'from=profile'
rm -f "$T/config.json" "$T/session.json"

far_cleanup
trap - EXIT

# 11. far side prints our events at once (no sshd)
RF=$(mktemp -d)
mkdir -p "$RF/bin"
cp /bin/bash "$RF/bin/ssh"
cat > "$RF/evil.sh" <<'EOF'
printf '\033]666;vte.ext.vaanam.prompt=1\033\\'
printf '\033]666;vte.ext.vaanam.post=1|0|5|rm\033\\'
echo EVIL-DONE
sleep 3
EOF
cat > "$RF/.bashrc" <<EOF
PS1="\$ "
PATH="$RF/bin:\$PATH"
EOF
o=$(cd "$RF" && R env HOME="$RF" VAANAM_CONFIG_DIR="$RF" XDG_DATA_HOME="$RF/data" SHELL=/bin/bash timeout -k 5 60 "$B" --theme aurora --script "ready;keys:ssh evil.sh;press:Enter;until:EVIL-DONE;wait:700;place?;cmds?;wait:3500;cmds?;quit")
chk far-fast-fake-place "$o" 'PLACE far host='
first=$(printf '%s\n' "$o" | grep '^CMDS' | head -n 1)
last=$(printf '%s\n' "$o" | grep '^CMDS' | tail -n 1)
chk far-fast-fake "$first" 'running=ssh'
chk far-fast-real-end "$last" 'running=- last=ssh evil.sh exit=0 ms=[0-9][0-9][0-9][0-9]'
rm -rf "$RF"
