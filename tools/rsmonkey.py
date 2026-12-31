#!/usr/bin/python3
"""Stress test of the Rust window: random actions, one seed = one run that can be repeated.
Runs only on a private headless screen (WAYLAND_DISPLAY must not be wayland-0; see docs/TESTING.md).
usage: rsmonkey.py [--runs N] [--seed S] [--steps N] [--mac] [--die] [--binary PATH] [--out DIR]
--die: the window is killed at the end; a second window must show all its shells again.
Reports per run: exit code, panics, GTK criticals, memory, threads, open files and children at the start and the end."""
import argparse, json, os, random, re, shutil, subprocess, sys, tempfile, time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
p = argparse.ArgumentParser()
p.add_argument("--runs", type=int, default=4); p.add_argument("--seed", type=int, default=1)
p.add_argument("--steps", type=int, default=160); p.add_argument("--mac", action="store_true"); p.add_argument("--die", action="store_true")
p.add_argument("--binary", default=ROOT + "/rust/app/target/release/vaanam-rs"); p.add_argument("--out", default="")
A = p.parse_args()
if not os.environ.get("WAYLAND_DISPLAY", "").startswith("vaanam-test"):
    sys.exit("this needs a private headless screen, see docs/TESTING.md")
SKIP = {"quit", "voice", "update", "goto-tab", "new-window", "open-link"}
keymap = json.load(open(ROOT + "/rust/app/data/keymap.json")); IDS = []
def walk(o):
    if isinstance(o, dict):
        if isinstance(o.get("id"), str) and o["id"] not in SKIP: IDS.append(o["id"])
        for v in o.values(): walk(v)
    elif isinstance(o, list):
        for v in o: walk(v)
walk(keymap)
TYPED = ["echo hi", "ls -la /usr/bin | head -40", "seq 1 3000", "printf '\\a'", "clear", "sleep 0.6", "false", "cat /etc/hostname",
         "echo வானம் கோலம் ☂ 👩‍👩‍👧 é", "echo 'வா", "git status", "cd /tmp", "cd ~", "printf 'a\\tb\\n%.0s' 1 2 3", "ls /nope",
         "who is using port 8080", "yes | head -20000", "python3 -c 'print(\"x\"*9000)'", "printf '\\033]0;tïtle வா\\007'",
         "printf '\\033[?1049h'", "printf '\\033[?1049l'", "for i in 1 2 3", "do echo $i", "done", "stty -echo", "stty echo", "cat <<X", "X",
         "printf '\\033[31mred\\033[0m \\033]8;;https://example.org\\007link\\033]8;;\\007\\n'",
         "printf '\\033Pq#1\\0732\\073100\\0730\\0730#1~~~~-~~~~\\033\\\\'",
         "printf '\\033]52\\073c\\073aGVsbG8=\\007'", "printf '\\033]9\\073hello\\007'"]
KEYS = ["Tab", "Right", "CtrlRight", "Esc", "Enter", "Enter", "Enter", "CtrlU", "Down", "Up", "CtrlEnter"]
SKIES = ["aurora", "ember", "nebula", "kolam", "void", "abyss", "sky", "ursid"]
def step(r):
    s = pick(r)  # a step that closes something gets a new tab first, so the window lives until the end
    return "newtab;wait:%d;%s" % (r.choice([0, 200, 600]), s) if s in ("act:close-pane", "closetab", "keys:exit") else s
def pick(r):
    k = r.random()
    if k < .01: return "keys:exit"
    if k < .22: return "keys:" + r.choice(TYPED).replace(";", " ")
    if k < .40: return "press:" + r.choice(KEYS)
    if k < .64: return "act:" + r.choice(IDS)
    if k < .70: return r.choice(["next", "prev", "closetab", "closetab", "goto:%d" % r.randint(1, 5), "tabs:move:1:2", "tabs:rename:வா ñ"])
    if k < .73: return "sky:" + r.choice(SKIES)
    if k < .76: return r.choice(["bar", "bar:split", "bar:key:Down", "bar:key:Enter", "bar:key:Esc", "bar:கோ"])
    if k < .79: return r.choice(["find:o", "find:வா", "find:[", "press:Esc", "peek", "peek:/etc/hostname", "peek:/usr/bin", "recap?"])
    if k < .82: return r.choice(["settings", "settings:find:font", "settings:page:look", "ssh", "ssh:or", "shortcuts", "filter:tab", "stars", "kolam:open", "kolam:key:n", "stars:key:Esc", "kolam:key:Esc"])
    if k < .85: return r.choice(["grab", "grab:letter:a", "complete", "pop:key:Down", "pop:key:Enter", "pop:key:Esc", "lens", "lens:find:a", "lens:sort:1", "postcard", "jump:-1", "jump:1"])
    if k < .87: return r.choice(["paste:one\ntwo\nthree", "paste:வானம் " * 40, "drop:/etc/hostname|/tmp/a b"])
    if k < .97: return r.choice(["act:copy-mode", "copy:v", "copy:V", "copy:k", "copy:g", "copy:G", "copy:y", "copy:/", "copy:Esc", "findopt:ra", "findopt:-", "hit:Ctrl+B", "hit:Z", "hit:[", "hit:C", "act:colours", "pick:key:Down", "pick:key:Enter", "pick:key:Esc", "pick:text:nord", "act:pane-zoom", "act:pane-turn", "act:pane-to-tab", "act:reopen-tab", "workspace-save:mk", "naming?", "name:mk2", "prog?", "pics?", "copy?"])
    return r.choice(["reload", "zoom+", "zoom-", "zoom0", "save", "state", "panes?", "hud?", "ghost", "lines?", "cmds?", "session?", "toast?"])
def script(seed):
    r = random.Random(seed); out = ["wait:900"]
    for _ in range(A.steps):
        out += [step(r), "wait:%d" % r.choice([0, 0, 10, 30, 80, 160, 320])]
        if r.random() < .08: out += ["press:Esc", "press:Esc"]
    end = ["wait:4500", "state", "die"] if A.die else ["state", "quit"]
    return ";".join(out + ["wait:500", "press:Esc", "press:Esc"] + end)
def home(seed):
    h = tempfile.mkdtemp(prefix="vaanam-mk-"); b = h + "/bin"; os.makedirs(b); os.makedirs(h + "/.ssh")
    for n in ("xdg-open", "notify-send", "ssh", "open", "osascript", "omarchy", "sudo", "paplay", "pw-play", "gio"):
        open(b + "/" + n, "w").write("#!/bin/sh\nexit 0\n"); os.chmod(b + "/" + n, 0o755)
    open(h + "/.ssh/config", "w").write("Host orion\n  HostName orion.example.org\nHost atlas\n  HostName atlas.example.org\n")
    open(h + "/.bashrc", "w").write("PS1='$ '\nPATH=%s:$PATH\n" % b); open(h + "/.bash_history", "w").write("echo vaanam\ngit status\necho கோலம்\n")
    cfg = {"voice": {"enabled": False, "speak": False}, "clusters": []}
    if seed % 2: cfg["key_set"] = "tmux"
    json.dump(cfg, open(h + "/config.json", "w"))
    return h
def look(pid):
    try:
        st = open("/proc/%d/status" % pid).read()
        return (int(re.search(r"RssAnon:\s+(\d+)", st)[1]) // 1024, int(re.search(r"Threads:\s+(\d+)", st)[1]), len(os.listdir("/proc/%d/fd" % pid)))
    except (OSError, TypeError): return None
bad = 0; out = A.out or tempfile.mkdtemp(prefix="vaanam-mk-out-"); os.makedirs(out, exist_ok=True)
for seed in range(A.seed, A.seed + A.runs):
    h = home(seed); s = script(seed)
    # tab-window and workspace opening start extra windows that outlive the run (and with --die their shells
    # look like shells that did not come back); new-window is skipped for the same reason. Tab moves between
    # windows are checked in tools/checks.d/panes.sh and together.sh, so the program only prints what it would start.
    env = dict(os.environ, HOME=h, VAANAM_CONFIG_DIR=h, XDG_DATA_HOME=h + "/data", XDG_CONFIG_HOME=h + "/.config", SHELL="/bin/bash", VAANAM_RESTORE="1",
               VAANAM_TEST_FLOW="1", VAANAM_SCRIPT_GAP="20", PATH=h + "/bin:" + os.environ["PATH"], RUST_BACKTRACE="1", G_ENABLE_DIAGNOSTIC="0", VAANAM_ANCHOR_DIR=h + "/run",
               VAANAM_NEW_WINDOW_DRY="1")
    env.pop("DISPLAY", None); env["GDK_BACKEND"] = "wayland"
    if A.mac: env["VAANAM_TEST_OS"] = "macos"
    log = open("%s/%d.log" % (out, seed), "w+"); t = time.time()
    c = subprocess.Popen([A.binary, "--theme", "kolam", "--script", s], env=env, cwd=h, stdout=log, stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL)
    seen = []; late = False
    while c.poll() is None:
        time.sleep(.5); v = look(c.pid)
        if v: seen.append(v)
        if time.time() - t > 60 + A.steps * .6: late = True; c.kill(); c.wait(); break
    log.flush(); log.seek(0); text = log.read()
    lines = [l for l in text.splitlines() if re.search(r"panicked|already (mutably )?borrowed|CRITICAL|assertion .* failed|SIG|stack backtrace|not saved|poison", l)]
    ended = "STATE tabs=" in text[-600:]
    ok = c.returncode == (-9 if A.die else 0) and not lines and not late
    if A.die and ok:
        def shells():  # the shells of this run: their home is the temp folder
            n = set()
            for q in os.listdir("/proc"):
                try:
                    if q.isdigit() and b"--rcfile" in open("/proc/%s/cmdline" % q, "rb").read() and h.encode() in open("/proc/%s/cmdline" % q, "rb").read(): n.add(int(q))
                except OSError: pass
            return n
        before = shells(); time.sleep(1); held = shells()
        o = subprocess.run([A.binary, "--script", "wait:3000;state;toast?;panes?;save;wait:200;quit"], env=env, cwd=h, stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=90)
        try: back = {q for t in json.load(open(h + "/session.json"))["pids"] for q in t}
        except (OSError, KeyError, ValueError): back = set()
        time.sleep(1.5); left = shells()
        good = before and before == held and held <= back and not left and o.returncode == 0 and "panicked" not in o.stderr + o.stdout
        print("     killed with %d shells, %d lived on, %d came back, %d left after a normal end%s" % (len(before), len(held), len(held & back), len(left), "" if good else "  <-- WRONG"))
        ok = bool(good); open("%s/%d.after" % (out, seed), "w").write(o.stdout + o.stderr)
    bad += not ok
    a = seen[min(3, len(seen) - 1)] if seen else (0, 0, 0); z = seen[-1] if seen else (0, 0, 0)
    print("%s seed %d rc=%s %.0fs%s memory %d->%d MB (top %d) threads %d->%d files %d->%d%s" % ("ok  " if ok else "FAIL", seed, c.returncode, time.time() - t,
          " HANG" if late else "", a[0], z[0], max((x[0] for x in seen), default=0), a[1], z[1], a[2], z[2], "" if ended or not ok else " (window closed early)"), flush=True)
    for l in sorted(set(lines), key=lines.index)[:8]: print("     " + l[:260])
    if not ok: open("%s/%d.script" % (out, seed), "w").write(s)
    shutil.rmtree(h, ignore_errors=True)
print("RESULT rsmonkey: %d runs, %d bad, logs in %s" % (A.runs, bad, out)); sys.exit(1 if bad else 0)
