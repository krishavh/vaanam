#!/usr/bin/python3
"""Unit checks for the pure-Python modules (no window). Exit code = number of failures."""
import os, sys, tempfile, json, socket, threading, time, re, shutil, struct
import tmpbox; tmpbox.use("vaanam-unit")
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__))); sys.path.insert(0, ROOT)
os.environ["XDG_CONFIG_HOME"] = tempfile.mkdtemp(prefix="vaanam-unit-")
fails = []
def ok(name, cond, extra=""):
    print(("PASS " if cond else "FAIL ") + name + ((" :: " + str(extra)) if (extra and not cond) else ""))
    if not cond: fails.append(name)
def section(name, fn):
    try: fn()
    except Exception as exc:
        import traceback; traceback.print_exc(limit=3); ok(name + " (crashed: %s)" % exc, False)

def t_hosts():
    from vaanam import hosts
    d = tempfile.mkdtemp(); os.makedirs(d + "/conf.d")
    open(d + "/config", "w").write("""# test
Include conf.d/*.conf
ServerAliveInterval 30
Host atlas
    HostName 10.9.8.7
    User ops
    Port 2222
Host orion vega
  HostName=stars.example.org
  User = pilot
Host *.internal !bad *
    User nobody
Match host foo
    User matchuser
Host lyra
    HostName lyra.example.org
Host atlas
    HostName duplicate.example.org
""")
    open(d + "/conf.d/a.conf", "w").write("Host included\n  HostName inc.example.org\n  Port 2200\n")
    hs = hosts.load_hosts(d + "/config"); al = [h.alias for h in hs]
    ok("hosts: aliases and order", al == ["included", "atlas", "orion", "vega", "lyra"], al)
    by = {h.alias: h for h in hs}
    ok("hosts: fields", by.get("atlas") and by["atlas"].hostname == "10.9.8.7" and by["atlas"].user == "ops" and by["atlas"].port == 2222, by.get("atlas"))
    ok("hosts: '=' syntax", by.get("vega") and by["vega"].hostname == "stars.example.org" and by["vega"].user == "pilot", by.get("vega"))
    ok("hosts: default port/hostname", by.get("lyra") and by["lyra"].port == 22 and by["included"].port == 2200, by.get("lyra"))
    ok("hosts: missing file", hosts.load_hosts(d + "/nope") == [])
    hosts.remember("lyra"); hosts.remember("orion"); hosts.remember("lyra")
    ok("hosts: recent order", hosts.recent_aliases()[:2] == ["lyra", "orion"], hosts.recent_aliases())
    ok("hosts: sorted_hosts", [h.alias for h in hosts.sorted_hosts(hs)][:3] == ["lyra", "orion", "included"], [h.alias for h in hosts.sorted_hosts(hs)])
    ok("hosts: ssh_argv", hosts.ssh_argv("atlas") == ["ssh", "atlas"] and hosts.ssh_argv("-oProxyCommand=x") == [])
    class C:
        def get(self, k, d=None): return {"ssh.command": "ssh -A -o ConnectTimeout=5"}.get(k, d)
    ok("hosts: ssh.command", hosts.ssh_argv("atlas", C()) == ["ssh", "-A", "-o", "ConnectTimeout=5", "atlas"], hosts.ssh_argv("atlas", C()))
    c = hosts.host_color("atlas"); ok("hosts: color", isinstance(c, str) and len(c) == 7 and c[0] == "#" and c == hosts.host_color("atlas") and c != hosts.host_color("orion"), c)
    T = hosts.ssh_target
    ok("hosts: ssh_target simple", T(["ssh", "atlas"]) == "atlas")
    ok("hosts: ssh_target opts", T(["/usr/bin/ssh", "-A", "-p", "2222", "-o", "X=y", "ops@atlas", "uptime"]) == "ops@atlas", T(["/usr/bin/ssh", "-A", "-p", "2222", "-o", "X=y", "ops@atlas", "uptime"]))
    ok("hosts: ssh_target glued", T(["ssh", "-p2222", "-i", "k", "vega"]) == "vega", T(["ssh", "-p2222", "-i", "k", "vega"]))
    ok("hosts: ssh_target not ssh", T(["vim", "atlas"]) is None and T(None) is None and T([]) is None and T(["ssh"]) is None)
    fa = hosts.foreground_argv(os.getpid()); ok("hosts: foreground_argv no crash", fa is None or isinstance(fa, list), fa)
    ok("hosts: foreground_argv bad pid", hosts.foreground_argv(99999999) is None)

def t_close_guard():
    from vaanam import hosts
    ok("close_guard: empty", hosts.close_guard_text([]) == "")
    one = hosts.close_guard_text(["nvim"])
    ok("close_guard: one", one == "NVIM IS RUNNING  \u00b7  PRESS AGAIN TO CLOSE", one)
    many = hosts.close_guard_text(["make", "ssh", "top"])
    ok("close_guard: several", many == "3 PROGRAMS ARE RUNNING  \u00b7  PRESS AGAIN TO CLOSE", many)

def t_intents():
    from vaanam import intents
    cl = ["nova1", "nova2", "gpu-lab"]; hs = ["atlas", "orion", "tinypi", "nova1"]; th = ["aurora", "nebula", "horizon", "abyss", "ember", "void"]
    P = lambda s: intents.parse(s, cl, hs, th)
    ok("intents: normalize", intents.normalize(" Connect to Nova Two.") == "connect to nova 2", intents.normalize(" Connect to Nova Two."))
    ok("intents: best_match", intents.best_match("nova one", cl) == "nova1" and intents.best_match("tiny pie", hs) == "tinypi" and intents.best_match("zzz", cl) is None, (intents.best_match("nova one", cl), intents.best_match("tiny pie", hs)))
    cases = [
        (" Ping Nova One.", {"intent": "ping", "target": "nova1"}),
        ("ping nova 2", {"intent": "ping", "target": "nova2"}),
        ("Check all clusters.", {"intent": "ping", "target": "all"}),
        ("ping", {"intent": "ping", "target": "all"}),
        ("is the GPU lab up?", {"intent": "ping", "target": "gpu-lab"}),
        ("status of nova two", {"intent": "ping", "target": "nova2"}),
        (" Connect to Nova 2.", {"intent": "ssh", "target": "nova2"}),
        ("ssh atlas", {"intent": "ssh", "target": "atlas"}),
        ("log in to orion please", {"intent": "ssh", "target": "orion"}),
        ("switch to the nebula theme.", {"intent": "theme", "target": "nebula"}),
        ("ember", {"intent": "theme", "target": "ember"}),
        ("next theme", {"intent": "theme", "target": "next"}),
        ("Blit right.", {"intent": "action", "id": "split-right"}),
        ("split down", {"intent": "action", "id": "split-down"}),
        ("new tab", {"intent": "action", "id": "new-tab"}),
        ("open a new tab", None),
        ("zen mode", {"intent": "action", "id": "zen"}),
        ("full screen", {"intent": "action", "id": "fullscreen"}),
        ("explain this", {"intent": "action", "id": "explain"}),
        ("close this pane", {"intent": "action", "id": "close-pane"}),
        ("clear the screen", {"intent": "action", "id": "clear"}),
        ("", {"intent": "none"}),
    ]
    for s, want in cases:
        got = P(s)
        if want is None: ok("intents: %r gives a dict" % s, isinstance(got, dict) and "intent" in got, got)
        else: ok("intents: %r" % s, got == want, got)
    g = P("Find the five largest files in this folder.")
    ok("intents: free question -> ask", g.get("intent") == "ask" and "largest files" in g.get("text", ""), g)
    g = P("check how much disk space is left")
    ok("intents: 'check ...' question -> ask", g.get("intent") == "ask", g)
    g = P("how do I undo the last git commit")
    ok("intents: 'how ...' question -> ask", g.get("intent") == "ask", g)

    cl2 = ["nova1", "nova2", "tinypi", "atlas", "rpi4"]
    P2 = lambda s: intents.parse(s, cl2, cl2, th)
    cases2 = [
        ("Ting Tiny Pi.", {"intent": "ping", "target": "tinypi"}),
        ("Pay more clusters.", {"intent": "ping", "target": "all"}),
        ("Payne everything.", {"intent": "ping", "target": "all"}),
        ("Ping Raspberry Pi 4.", {"intent": "ping", "target": "rpi4"}),
        ("thing atlas", {"intent": "ping", "target": "atlas"}),
        ("cluster status", {"intent": "action", "id": "status"}),
        ("clusters status", {"intent": "action", "id": "status"}),
        ("Open all clusters.", {"intent": "action", "id": "cluster-grid"}),
        ("list the files here", {"intent": "ask", "text": "list the files here"}),
        ("Bing nova two", {"intent": "ping", "target": "nova2"}),
        ("list the files in the nova one folder please", {"intent": "ask", "text": "list the files in the nova one folder please"}),
        ("is Nova to Up.", {"intent": "ping", "target": "nova2"}),
        ("ping nova too", {"intent": "ping", "target": "nova2"}),
        ("connect to nova one", {"intent": "ssh", "target": "nova1"}),
        ("is nova up", {"intent": "ping", "target": "all"}),
        ("nova for", {"intent": "ping", "target": "all"}),
        ("Nova Up", {"intent": "ping", "target": "all"}),
        ("Ping Nova", {"intent": "ping", "target": "all"}),
        ("ping nova 2", {"intent": "ping", "target": "nova2"}),
        ("tiny pie", {"intent": "ping", "target": "tinypi"}),
    ]
    for s, want in cases2:
        got = P2(s)
        ok("intents: %r" % s, got == want, got)

    # focus phrases
    focus_cases = [
        ("start focus", {"intent": "focus", "op": "start", "text": ""}),
        ("focus mode", {"intent": "focus", "op": "start", "text": ""}),
        ("start a sprint", {"intent": "focus", "op": "start", "text": ""}),
        ("start sprint", {"intent": "focus", "op": "start", "text": ""}),
        ("start focus mode", {"intent": "focus", "op": "start", "text": ""}),
        ("focus on write the report", {"intent": "focus", "op": "start", "text": "write the report"}),
        ("lets focus on the tests", {"intent": "focus", "op": "start", "text": "the tests"}),
        ("i want to focus on the intro", {"intent": "focus", "op": "start", "text": "the intro"}),
        ("take a break", {"intent": "focus", "op": "break", "text": ""}),
        ("break time", {"intent": "focus", "op": "break", "text": ""}),
        ("i need a break", {"intent": "focus", "op": "break", "text": ""}),
        ("start a break", {"intent": "focus", "op": "break", "text": ""}),
        ("skip break", {"intent": "focus", "op": "skip", "text": ""}),
        ("skip the break", {"intent": "focus", "op": "skip", "text": ""}),
        ("back to work", {"intent": "focus", "op": "skip", "text": ""}),
        ("stop focus", {"intent": "focus", "op": "stop", "text": ""}),
        ("end focus", {"intent": "focus", "op": "stop", "text": ""}),
        ("stop focus mode", {"intent": "focus", "op": "stop", "text": ""}),
        ("end focus mode", {"intent": "focus", "op": "stop", "text": ""}),
        ("where was i", {"intent": "focus", "op": "where", "text": ""}),
        ("what was i doing", {"intent": "focus", "op": "where", "text": ""}),
        ("what was i working on", {"intent": "focus", "op": "where", "text": ""}),
        ("note buy milk", {"intent": "focus", "op": "jot", "text": "buy milk"}),
        ("note to self call bob", {"intent": "focus", "op": "jot", "text": "call bob"}),
        ("remember the deadline", {"intent": "focus", "op": "jot", "text": "the deadline"}),
        ("park the idea", {"intent": "focus", "op": "jot", "text": "the idea"}),
        ("jot down a thought", {"intent": "focus", "op": "jot", "text": "a thought"}),
        ("step done", {"intent": "focus", "op": "next", "text": ""}),
        ("next step", {"intent": "focus", "op": "next", "text": ""}),
        ("done with that step", {"intent": "focus", "op": "next", "text": ""}),
    ]
    for s, want in focus_cases:
        got = P(s)
        ok("intents focus: %r" % s, got == want, got)
    ok("intents focus: ping nova one still ping",
       P("ping nova one") == {"intent": "ping", "target": "nova1"}, P("ping nova one"))
    ok("intents focus: connect to orion still ssh",
       P("connect to orion") == {"intent": "ssh", "target": "orion"}, P("connect to orion"))
    ok("intents focus: switch to ember theme still theme",
       P("switch to the ember theme") == {"intent": "theme", "target": "ember"},
       P("switch to the ember theme"))

def t_clusters():
    import gi
    from vaanam import clusters
    srv = socket.socket(); srv.bind(("127.0.0.1", 0)); srv.listen(8); port = srv.getsockname()[1]
    threading.Thread(target=lambda: [srv.accept()[0].close() for _ in range(20)], daemon=True).start()
    dead = socket.socket(); dead.bind(("127.0.0.1", 0)); dport = dead.getsockname()[1]; dead.close()
    r = clusters.check({"name": "up", "host": "127.0.0.1", "port": port})
    ok("clusters: check up", r.get("ok") is True and isinstance(r.get("ms"), float) and r["ms"] < 500 and r.get("name") == "up", r)
    r = clusters.check({"name": "down", "host": "127.0.0.1", "port": dport})
    ok("clusters: check down", r.get("ok") is False and r.get("ms") is None and r.get("detail"), r)
    r = clusters.check({"name": "bad"}); ok("clusters: bad entry", r.get("ok") is False, r)
    class C:
        def __init__(s, d): s.d = d
        def get(s, k, d=None): return s.d.get(k, d)
    mon = clusters.ClusterMon(C({"clusters": [{"name": "alpha1", "host": "127.0.0.1", "port": port}, {"name": "beta", "host": "127.0.0.1", "port": dport}, {"oops": 1}], "clusters_interval": 3}))
    ok("clusters: names", mon.names() == ["alpha1", "beta"], mon.names())
    snap = mon.snapshot(); ok("clusters: snapshot before", len(snap) == 2 and snap[0]["ok"] is None and snap[0]["history"] == [], snap)
    ok("clusters: find", mon.find("alpha one") == "alpha1" and mon.find("qqqq") is None, mon.find("alpha one"))
    from gi.repository import GLib
    loop = GLib.MainLoop(); got = []
    mon.ping_now(None, lambda res: (got.append(res), loop.quit()))
    GLib.timeout_add(6000, loop.quit); loop.run()
    ok("clusters: ping_now all", bool(got) and len(got[0]) == 2 and {x["name"]: x["ok"] for x in got[0]} == {"alpha1": True, "beta": False}, got)
    snap = mon.snapshot(); ok("clusters: history filled", len(snap[0]["history"]) == 1 and snap[1]["history"] == [None], snap)
    mon.start(); time.sleep(1.0); mon.stop()
    snap = mon.snapshot(); ok("clusters: loop ran", len(snap[0]["history"]) >= 2, [len(s["history"]) for s in snap])
    ok("clusters: empty config", clusters.ClusterMon(C({})).names() == [])

def t_config_local():
    from vaanam import config as cfgmod
    old = os.environ.get("XDG_CONFIG_HOME")
    d = tempfile.mkdtemp(prefix="vaanam-local-")
    os.environ["XDG_CONFIG_HOME"] = d
    try:
        cdir = os.path.join(d, "vaanam")
        os.makedirs(cdir, exist_ok=True)
        cpath = os.path.join(cdir, "config.json")
        lpath = os.path.join(cdir, "local.json")
        with open(cpath, "w", encoding="utf-8") as fh:
            json.dump({"theme": "ember"}, fh)
        local_bytes = json.dumps({"clusters": [{"name": "a", "host": "127.0.0.1"}],
                                  "ai": {"label": "LAB"}}).encode("utf-8")
        with open(lpath, "wb") as fh:
            fh.write(local_bytes)
        cfg = cfgmod.load()
        ok("config: local theme", cfg.get("theme") == "ember", cfg.get("theme"))
        ok("config: default suggest.tab_accepts", cfg.get("suggest.tab_accepts") is True,
           cfg.get("suggest.tab_accepts"))
        cl = cfg.get("clusters") or []
        ok("config: local clusters", bool(cl) and cl[0].get("name") == "a", cl)
        ok("config: local ai label", cfg.get("ai.label") == "LAB", cfg.get("ai.label"))
        ok("config: has_local", cfg.has_local is True and cfg.local_path == lpath, (cfg.has_local, cfg.local_path))
        cfg.set("font_scale", 1.2)
        cfg.save()
        with open(cpath, "r", encoding="utf-8") as fh:
            disk = json.load(fh)
        ok("config: saved font_scale", disk.get("font_scale") == 1.2, disk)
        ok("config: saved theme", disk.get("theme") == "ember", disk)
        ok("config: no clusters in config.json", "clusters" not in disk, disk)
        ok("config: no ai in config.json", "ai" not in disk, disk)
        with open(lpath, "rb") as fh:
            ok("config: local.json unchanged", fh.read() == local_bytes)
        with open(lpath, "w", encoding="utf-8") as fh:
            fh.write("{not json")
        cfg2 = cfgmod.load()
        ok("config: broken local ignored", cfg2.get("theme") == "ember" and cfg2.has_local is False, cfg2.get("theme"))
        with open(lpath, "w", encoding="utf-8") as fh:
            fh.write("[1, 2]")
        cfg3 = cfgmod.load()
        ok("config: non-object local ignored", cfg3.has_local is False)
    finally:
        if old is None:
            os.environ.pop("XDG_CONFIG_HOME", None)
        else:
            os.environ["XDG_CONFIG_HOME"] = old

def t_config_persist():
    from vaanam import config as cfgmod
    old = os.environ.get("XDG_CONFIG_HOME")
    d = tempfile.mkdtemp(prefix="vaanam-persist-")
    os.environ["XDG_CONFIG_HOME"] = d
    try:
        cdir = os.path.join(d, "vaanam")
        os.makedirs(cdir, exist_ok=True)
        cpath = os.path.join(cdir, "config.json")
        cfg = cfgmod.load()
        cfg.set("theme", "ember", persist=False)
        ok("config: persist=False get", cfg.get("theme") == "ember", cfg.get("theme"))
        cfg.set("font_scale", 1.1)
        cfg.save()
        with open(cpath, "r", encoding="utf-8") as fh:
            disk = json.load(fh)
        ok("config: persist=False not saved",
           disk.get("font_scale") == 1.1 and "theme" not in disk, disk)
    finally:
        if old is None:
            os.environ.pop("XDG_CONFIG_HOME", None)
        else:
            os.environ["XDG_CONFIG_HOME"] = old

def t_suggest():
    from vaanam import suggest as sg
    home = tempfile.mkdtemp(prefix="vaanam-suggest-home-")
    hist = os.path.join(home, ".bash_history")
    lines = [
        "git status",
        'git commit -m "one"',
        "docker ps -a",
        "git status",
        "systemctl status nginx",
        "ls -la /var/log",
        "git push origin main",
    ]
    with open(hist, "w", encoding="utf-8") as fh:
        fh.write("\n".join(lines) + "\n")
    bindir = os.path.join(home, "bin")
    os.makedirs(bindir)
    for name in ("gitk", "grep", "python3", "docker"):
        p = os.path.join(bindir, name)
        with open(p, "w", encoding="utf-8") as fh:
            fh.write("#!/bin/sh\n")
        os.chmod(p, 0o755)
    work = os.path.join(home, "work")
    os.makedirs(os.path.join(work, "reports"))
    for name in ("README.md", "run.sh", ".hidden", "my file.txt"):
        with open(os.path.join(work, name), "w", encoding="utf-8") as fh:
            fh.write("x\n")
    eng = sg.SuggestEngine(history_file=hist, home=home, env={"PATH": bindir})
    eng.load()
    ok("suggest: empty", eng.suggest("", cwd=work) is None)
    ok("suggest: spaces", eng.suggest("   ", cwd=work) is None)
    ok("suggest: leading space", eng.suggest(" ls", cwd=work) is None)
    ok("suggest: newline", eng.suggest("ls\n", cwd=work) is None)
    ok("suggest: over 300", eng.suggest("a" * 301, cwd=work) is None)
    odd_ok = True
    for s in ("\x00", "'", '"', "a" * 1000, "cd ~nosuchuser/"):
        try:
            r = eng.suggest(s, cwd=work)
            if r is not None and not isinstance(r, sg.Suggestion):
                odd_ok = False
        except Exception:
            odd_ok = False
    ok("suggest: odd input no crash", odd_ok)
    r = eng.suggest("git p", cwd=work)
    ok("suggest: git p history", r is not None and r.text == "git push origin main"
       and r.source == "history" and r.text.startswith("git p")
       and r.suffix == r.text[len("git p"):], r)
    r = eng.suggest("git s", cwd=work)
    ok("suggest: git s history", r is not None and r.text == "git status"
       and r.source == "history", r)
    eng.remember("git stash pop", cwd=work)
    r = eng.suggest("git s", cwd=work)
    ok("suggest: session beats history", r is not None and r.text == "git stash pop"
       and r.source == "session", r)
    r = eng.suggest("gr", cwd=work)
    ok("suggest: gr command", r is not None and r.text == "grep"
       and r.source == "command", r)
    eng2 = sg.SuggestEngine(history_file=hist, home=home, env={"PATH": bindir})
    eng2.load()
    r = eng2.suggest("gi", cwd=work)
    ok("suggest: gi history", r is not None and r.source == "history"
       and r.text.startswith("gi"), r)
    r = eng.suggest("g", cwd=work)
    ok("suggest: one char no command", r is None or r.source != "command", r)
    if sg.COMMANDS:
        r = eng.suggest("systemctl re", cwd=work)
        ok("suggest: systemctl re", r is not None
           and r.text.startswith("systemctl restart"), r)
        r = eng.suggest("sudo systemctl re", cwd=work)
        ok("suggest: sudo systemctl re", r is not None
           and r.text.startswith("sudo systemctl restart"), r)
        ok("suggest: systemctl hint", r is not None and bool(r.hint), r)
    else:
        print("NOTE suggest: COMMANDS empty, skipping table checks")
    r = eng.suggest("cat RE", cwd=work)
    ok("suggest: cat RE", r is not None and r.text == "cat README.md", r)
    r = eng.suggest("cd re", cwd=work)
    ok("suggest: cd re", r is not None and r.text == "cd reports/", r)
    r = eng.suggest("cat my", cwd=work)
    ok("suggest: cat my", r is not None and r.text == "cat my\\ file.txt", r)
    r = eng.suggest("cat my\\ fi", cwd=work)
    ok("suggest: cat my\\ fi", r is not None and r.text == "cat my\\ file.txt", r)
    bad_names = ["x;rm -rf ~", "a$(id)", "b`c`", 'd"e', "-rf", "new\nline"]
    for nm in bad_names:
        with open(os.path.join(work, nm), "w", encoding="utf-8") as fh:
            fh.write("x\n")
    with open(os.path.join(work, "xylophone.txt"), "w", encoding="utf-8") as fh:
        fh.write("x\n")
    for typed, bad in (("cat x", "x;rm -rf ~"), ("cat a", "a$(id)"),
                       ("cat b", "b`c`"), ("cat d", 'd"e'),
                       ("cat -", "-rf")):
        r = eng.suggest(typed, cwd=work)
        ok("suggest: safe name %r" % typed,
           r is None or bad not in r.text, r)
    r = eng.suggest("cat xy", cwd=work)
    ok("suggest: xylophone", r is not None
       and r.text == "cat xylophone.txt", r)
    r = eng.suggest("ls .h", cwd=work)
    ok("suggest: ls .h", r is not None and r.text == "ls .hidden", r)
    ok("suggest: cat zz", eng.suggest("cat zz", cwd=work) is None)
    ok("suggest: remote no path", eng.suggest("cat RE", cwd=work, remote=True) is None)
    eng.set_hosts(["orion", "nova1", "nova2", "bad;host"])
    r = eng.suggest("ssh bad", cwd=work)
    ok("suggest: bad host skipped", r is None or "bad;host" not in r.text, r)
    r = eng.suggest("ssh or", cwd=work)
    ok("suggest: ssh or", r is not None and r.text.startswith("ssh orion")
       and r.source == "host", r)
    r = eng.suggest("ssh nov", cwd=work)
    ok("suggest: ssh nov", r is not None and r.text == "ssh nova"
       and r.source == "host", r)
    ok("suggest: next_word 1", eng.next_word("tatus --short") == "tatus ")
    ok("suggest: next_word 2", eng.next_word(" --short") == " --short")
    ok("suggest: is_command grep", eng.is_command("grep") is True)
    ok("suggest: is_command cd", eng.is_command("cd") is True)
    ok("suggest: is_command zzz", eng.is_command("zzzqqq") is False)
    st0 = os.stat(hist)
    t0 = time.perf_counter()
    for _ in range(300):
        eng.suggest("git s", cwd=work)
    dt = time.perf_counter() - t0
    ok("suggest: speed 300 calls", dt < 0.3, dt)
    st1 = os.stat(hist)
    ok("suggest: history untouched",
       st0.st_mtime_ns == st1.st_mtime_ns and st0.st_size == st1.st_size,
       (st0.st_mtime_ns, st1.st_mtime_ns, st0.st_size, st1.st_size))
    hist2 = os.path.join(home, ".bash_history2")
    with open(hist2, "w", encoding="utf-8") as fh:
        fh.write("echo \x1b[31mred\x1b[0m\n")
        fh.write("echo plain\n")
    eng3 = sg.SuggestEngine(history_file=hist2, home=home, env={"PATH": bindir})
    eng3.load()
    r = eng3.suggest("echo ", cwd=work)
    ok("suggest: control char history skipped",
       r is None or "\x1b" not in r.text, r)
    big = os.path.join(home, ".bash_history3")
    with open(big, "w", encoding="utf-8") as fh:
        chunk = "echo filler line %d\n"
        for i in range(150000):
            fh.write(chunk % i)
        fh.write("echo newestline\n")
    t0 = time.perf_counter()
    eng4 = sg.SuggestEngine(history_file=big, home=home, env={"PATH": bindir})
    eng4.load()
    dt = time.perf_counter() - t0
    ok("suggest: 3MB history fast", dt < 1.0, dt)
    r = eng4.suggest("echo newest", cwd=work)
    ok("suggest: newest line found", r is not None
       and r.text == "echo newestline", r)


def t_nl():
    from vaanam import nl
    from vaanam import recipes as recmod
    calls = []
    def fake_run(argv, timeout):
        calls.append(list(argv))
        if argv[:2] == ["apt-cache", "policy"]:
            name = argv[2]
            if name == "zzzpkg":
                return 0, "zzzpkg:\n  Installed: (none)\n  Candidate: 1.2-3\n"
            if name == "nonepkg":
                return 0, "nonepkg:\n  Installed: (none)\n  Candidate: (none)\n"
            return 0, ""
        if argv[:2] == ["snap", "info"]:
            name = argv[2]
            if name == "goodsnap":
                return 0, "name: goodsnap\npublisher: Canonical\u2713\nlatest/stable: 1.0\n"
            if name == "badsnap":
                return 0, "name: badsnap\npublisher: Random\nlatest/stable: 1.0\n"
            return 1, ""
        return 1, ""
    def mk(mapping):
        return nl.Router(which=lambda n: mapping.get(n), run=fake_run)
    base = {"npm": "/usr/bin/npm", "curl": "/usr/bin/curl",
            "apt-cache": "/usr/bin/apt-cache", "snap": "/usr/bin/snap"}
    r = mk(base)
    a = r.quick("install codex")
    ok("nl: install codex", a is not None
       and a.command == "npm install -g @openai/codex"
       and a.source == "recipe" and a.confident is True, a)
    a = r.quick("Install Claude Code please")
    ok("nl: install claude", a is not None
       and "claude.ai/install.sh" in a.command, a)
    r2 = mk(dict(base, claude="/usr/bin/claude"))
    a = r2.quick("install claude code")
    ok("nl: claude already installed", a is not None
       and "already installed" in a.note, a)
    a = r.quick("install codex and claude")
    ok("nl: multi install", a is not None
       and "npm install -g @openai/codex" in a.command
       and "claude.ai/install.sh" in a.command
       and " && " in a.command, a)
    a = r.quick("install codecs")
    ok("nl: install codecs", a is not None
       and a.command == "npm install -g @openai/codex", a)
    ok("nl: install cloud none", r.quick("install cloud") is None, r.quick("install cloud"))
    r3 = mk({})
    a = r3.quick("install codex")
    ok("nl: missing tool note", a is not None and "needs" in a.note, a)
    a = r.quick("uninstall codex")
    ok("nl: uninstall codex", a is not None
       and a.command == "npm uninstall -g @openai/codex", a)
    a = r.quick("what is using port 8080")
    ok("nl: port 8080", a is not None and "8080" in a.command, a)
    a = r.quick("what is using port 99999")
    ok("nl: port 99999", a is None or "rm" not in a.command, a)
    a = r.quick("what is using port 80; rm -rf /")
    ok("nl: port injection", a is None or "rm" not in a.command, a)
    a = r.quick("update my system")
    ok("nl: update system", a is not None and "apt update" in a.command, a)
    a = r.quick("disk space")
    ok("nl: disk space", a is not None and a.command == "df -h", a)
    a = r.quick("extract backup.tar.gz")
    ok("nl: extract tar", a is not None
       and "tar -xf backup.tar.gz" in a.command, a)
    a = r.quick("extract data.zip")
    ok("nl: unzip", a is not None and "unzip data.zip" in a.command, a)
    ok("nl: unzip typed", r.quick("unzip data.zip") is None, r.quick("unzip data.zip"))
    a = r.quick("extract my file; rm -rf ~")
    ok("nl: extract injection", a is None or ";" not in a.command, a)
    a = r.quick("unpack ~/Downloads/data.tar.gz")
    ok("nl: unpack tilde path keeps case and expands",
       a is not None and a.command == "tar -xf ~/Downloads/data.tar.gz", a)
    a = r.quick("extract Photos_2025.tar.bz2")
    ok("nl: extract keeps file case",
       a is not None and a.command == "tar -xf Photos_2025.tar.bz2", a)
    a = r.quick("extract ./dist/App-v3.zip")
    ok("nl: extract keeps path case",
       a is not None and a.command == "unzip ./dist/App-v3.zip", a)
    a = r.quick("restart NetworkManager")
    ok("nl: unit keeps case",
       a is not None and "NetworkManager" in a.command, a)
    import shlex
    a = r.quick("extract my file.zip")
    if a is None:
        ok("nl: file with space quoted", True)
    else:
        try:
            argv = shlex.split(a.command)
        except Exception:
            argv = []
        ok("nl: file with space quoted",
           argv.count("my file.zip") == 1, (a, argv))
    from vaanam import routermap
    q1 = routermap.quote_path("my file.zip")
    q2 = routermap.quote_path("it's.zip")
    q3 = routermap.quote_path("~/My Files/a.zip")
    def _one_arg(arg, text):
        try:
            return shlex.split(arg) == [text]
        except Exception:
            return False
    ok("nl: quote_path round trip",
       _one_arg(q1, "my file.zip") and _one_arg(q2, "it's.zip"), (q1, q2))
    ok("nl: quote_path tilde",
       q3.startswith("~/") and _one_arg(q3[2:], "My Files/a.zip"), q3)
    a = r.quick("extract it's.zip")
    ok("nl: file with quote quoted safely",
       a is not None and "it" in a.command and "s.zip" in a.command, a)
    ok("nl: ls -la none", r.quick("ls -la") is None)
    ok("nl: git status none", r.quick("git status") is None)
    for line in ("git status", "docker ps", "systemctl status nginx", "ip addr",
                 "df -h", "free -h", "ps aux", "git log", "docker system prune",
                 "apt update"):
        ok("nl: normal commands give None %r" % line, r.quick(line) is None, r.quick(line))
    a = r.quick("what's using port 22?")
    ok("nl: apostrophe", a is not None and "22" in a.command, a)
    for word in ("uptime", "gpu", "ram", "who", "reboot", "ls", "top", "git"):
        a = r.quick(word)
        ok("nl: one word never confident %r" % word, a is None or a.confident is False, a)
    ok("nl: empty none", r.quick("") is None)
    ok("nl: install alone none", r.quick("install") is None)
    ok("nl: quick never runs", calls == [], calls)
    a = r.resolve("install htop")
    ok("nl: resolve htop", a is not None
       and a.command == "sudo apt install htop" and a.source == "recipe", a)
    a = r.resolve("install zzzpkg")
    ok("nl: resolve apt", a is not None
       and a.command == "sudo apt install zzzpkg" and a.source == "apt", a)
    r4 = mk({"apt-cache": "/usr/bin/apt-cache"})
    a = r4.resolve("install nonepkg")
    ok("nl: resolve none", a is None, a)
    a = r.resolve("install goodsnap")
    ok("nl: resolve snap", a is not None
       and a.command == "sudo snap install goodsnap" and a.source == "snap", a)
    a = r.resolve("install badsnap")
    ok("nl: resolve bad snap", a is None, a)
    a = r.resolve("install some-random-npm-thing")
    ok("nl: resolve random", a is None or not any(
        x in a.command for x in ("npm ", "pip ", "curl ")), a)
    ok("nl: run argv shape", all(
        isinstance(c, list) and c and c[0] in ("apt-cache", "snap")
        for c in calls), calls)
    ok("nl: run never sudo", all(c and c[0] != "sudo" for c in calls), calls)
    calls.clear()
    ok("nl: bad name", r.resolve("install bad;name") is None)
    ok("nl: bad subst", r.resolve("install $(reboot)") is None)
    ok("nl: bad names no run", calls == [], calls)
    is_cmd = lambda n: bool(base.get(n))
    ok("nl: looks request 1", r.looks_like_request("how do i see open ports", is_cmd) is True)
    ok("nl: looks request 2", r.looks_like_request("ls -la /tmp", is_cmd) is False)
    ok("nl: looks request 3", r.looks_like_request("git commit -m fix", is_cmd) is False)
    ok("nl: looks request 4", r.looks_like_request("show me the biggest files here", is_cmd) is True)
    ok("nl: looks request 5", r.looks_like_request("install codex", is_cmd) is True)
    ok("nl: looks request 6", r.looks_like_request("cat a | grep b", is_cmd) is False)
    cmd_map = {"git": "/usr/bin/git", "ls": "/bin/ls", "python3": "/usr/bin/python3",
               "ssh": "/usr/bin/ssh", "make": "/usr/bin/make", "docker": "/usr/bin/docker",
               "find": "/usr/bin/find", "kill": "/bin/kill", "echo": "/bin/echo"}
    is_cmd2 = lambda n: bool(cmd_map.get(n))
    for line in ("decompress photos.tar.bz2", "wifi scan",
                 "kill whatever is on port 3001",
                 "unpack ~/Downloads/data.tar.gz", "unpack /tmp/dump.tar"):
        ok("nl: looks request yes %r" % line,
           r.looks_like_request(line, is_cmd2) is True,
           r.looks_like_request(line, is_cmd2))
    for line in ("git status", "ls -la", "cd projects", "echo hello world",
                 "make -j8", "python3 app.py", "ssh ops@orion",
                 "kill -9 1234", "find . -name x", "docker compose up -d"):
        ok("nl: looks request no %r" % line,
           r.looks_like_request(line, is_cmd2) is False,
           r.looks_like_request(line, is_cmd2))
    bad = []
    for rk, rec in recmod.RECIPES.items():
        if not rec.get("names") or not rec.get("desc"):
            bad.append((rk, "names/desc"))
        for m in rec.get("methods", []) or []:
            if not isinstance(m.get("cmd"), str) or not isinstance(m.get("need"), str):
                bad.append((rk, "method"))
        for key in ("uninstall", "update"):
            for m in rec.get(key, []) or []:
                if not isinstance(m.get("cmd"), str) or not isinstance(m.get("need"), str):
                    bad.append((rk, key))
    for pat in recmod.PATTERNS:
        try:
            rx = re.compile(pat["re"])
        except Exception as exc:
            bad.append((pat.get("id"), "regex %s" % exc))
            continue
        for field in re.findall(r"\{([a-zA-Z_][a-zA-Z0-9_]*)\}", pat.get("cmd", "")):
            if field not in rx.groupindex:
                bad.append((pat.get("id"), "field %s" % field))
    ok("nl: recipes well formed", not bad, bad)
    dangerous = []
    for rk, rec in recmod.RECIPES.items():
        for key in ("methods", "uninstall", "update"):
            for m in rec.get(key, []) or []:
                c = m.get("cmd", "")
                if c.startswith("rm ") or "rm -rf" in c or "mkfs" in c or "dd if=" in c or ":(){" in c:
                    dangerous.append((rk, c))
    for pat in recmod.PATTERNS:
        c = pat.get("cmd", "")
        if c.startswith("rm ") or "rm -rf" in c or "mkfs" in c or "dd if=" in c or ":(){" in c:
            dangerous.append((pat.get("id"), c))
    ok("nl: no dangerous commands", not dangerous, dangerous)


def t_routermodel():
    from vaanam import routermodel, routermap, nl
    import stat

    tmp = tempfile.mkdtemp(prefix="vaanam-router-unit-")
    model_dir = os.path.join(tmp, "model")
    os.makedirs(model_dir)
    for name in ("config.json", "tokenizer.json", "model.safetensors"):
        with open(os.path.join(model_dir, name), "w", encoding="utf-8") as fh:
            fh.write("{}")
    bin_dir = os.path.join(tmp, "bin")
    os.makedirs(bin_dir)
    helper = os.path.join(bin_dir, "vaanam-router")
    script = r'''#!/usr/bin/python3
import sys, json, time, os
args = sys.argv[1:]
model_dir = None
for i, a in enumerate(args):
    if a == "--model" and i + 1 < len(args):
        model_dir = args[i + 1]
if not model_dir:
    print(json.dumps({"ready": False, "error": "no model"}))
    sys.exit(1)
print(json.dumps({"ready": True, "load_ms": 1.0}))
sys.stdout.flush()
behavior_file = os.path.join(model_dir, "behavior.txt")
resp_file = os.path.join(model_dir, "response.json")
for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    behavior = "ok"
    try:
        with open(behavior_file) as f:
            behavior = f.read().strip()
    except Exception:
        pass
    if behavior == "timeout":
        time.sleep(10)
        continue
    if behavior == "badjson":
        print("not json")
        sys.stdout.flush()
        continue
    if behavior == "crash":
        sys.exit(1)
    try:
        with open(resp_file) as f:
            resp = json.load(f)
    except Exception:
        resp = {"name": "install", "args": {"name": "codex"}, "ms": 1.0, "raw": "..."}
    print(json.dumps(resp))
    sys.stdout.flush()
'''
    with open(helper, "w", encoding="utf-8") as fh:
        fh.write(script)
    os.chmod(helper, 0o755)

    old_bin = os.environ.get("VAANAM_ROUTER_BIN")
    old_model = os.environ.get("VAANAM_ROUTER_MODEL")
    old_data = os.environ.get("XDG_DATA_HOME")
    try:
        os.environ["VAANAM_ROUTER_BIN"] = helper
        os.environ["VAANAM_ROUTER_MODEL"] = model_dir
        found = routermodel.find()
        ok("routermodel: find env", found == (helper, model_dir), found)
        os.environ.pop("VAANAM_ROUTER_BIN", None)
        os.environ.pop("VAANAM_ROUTER_MODEL", None)
        data_home = os.path.join(tmp, "data")
        os.makedirs(os.path.join(data_home, "vaanam", "bin"))
        os.makedirs(os.path.join(data_home, "vaanam", "models", "router"))
        for name in ("config.json", "tokenizer.json", "model.safetensors"):
            with open(os.path.join(data_home, "vaanam", "models", "router", name), "w", encoding="utf-8") as fh:
                fh.write("{}")
        shutil.copy(helper, os.path.join(data_home, "vaanam", "bin", "vaanam-router"))
        os.environ["XDG_DATA_HOME"] = data_home
        found = routermodel.find()
        ok("routermodel: find data", found is not None and found[0].endswith("vaanam-router"), found)
        os.environ["XDG_DATA_HOME"] = old_data if old_data is not None else ""
        if old_data is None:
            os.environ.pop("XDG_DATA_HOME", None)
    finally:
        if old_bin is not None:
            os.environ["VAANAM_ROUTER_BIN"] = old_bin
        else:
            os.environ.pop("VAANAM_ROUTER_BIN", None)
        if old_model is not None:
            os.environ["VAANAM_ROUTER_MODEL"] = old_model
        else:
            os.environ.pop("VAANAM_ROUTER_MODEL", None)
        if old_data is not None:
            os.environ["XDG_DATA_HOME"] = old_data
        else:
            os.environ.pop("XDG_DATA_HOME", None)

    mr = routermodel.ModelRouter(helper, model_dir, idle_seconds=0)
    ok("routermodel: available", mr.available() is True)
    with open(os.path.join(model_dir, "response.json"), "w", encoding="utf-8") as fh:
        json.dump({"name": "install", "args": {"name": "codex"}, "ms": 1.0, "raw": "..."}, fh)
    res = mr.ask("install codex")
    ok("routermodel: ask returns call", res == ("install", {"name": "codex"}), res)
    with open(os.path.join(model_dir, "behavior.txt"), "w", encoding="utf-8") as fh:
        fh.write("timeout")
    res = mr.ask("install codex", timeout=0.5)
    ok("routermodel: timeout returns None", res is None, res)
    with open(os.path.join(model_dir, "behavior.txt"), "w", encoding="utf-8") as fh:
        fh.write("badjson")
    res = mr.ask("install codex")
    ok("routermodel: bad json returns None", res is None, res)
    with open(os.path.join(model_dir, "behavior.txt"), "w", encoding="utf-8") as fh:
        fh.write("ok")
    res = mr.ask("install codex")
    ok("routermodel: restart works", res == ("install", {"name": "codex"}), res)
    st = mr.stats()
    ok("routermodel: stats restarts", st.get("restarts", 0) >= 1, st)
    mr.close()

    class FakeModel:
        def __init__(self, result):
            self.result = result
            self.calls = 0
        def ask(self, text, timeout=4.0):
            self.calls += 1
            return self.result

    fake = FakeModel(("top_mem", {}))
    r = nl.Router(which=lambda n: None, run=lambda argv, timeout: (1, ""), model=fake)
    a = r.resolve("which thing is hogging all my memory right now")
    ok("routermodel: resolve uses model", a is not None and a.source == "model", a)
    ok("routermodel: resolve model called", fake.calls == 1, fake.calls)
    ok("routermodel: resolve model top_mem command",
       a is not None and a.command == routermap._pattern("top-mem"), a)
    fake2 = FakeModel(("install", {"name": "codex"}))
    r2 = nl.Router(which=lambda n: None, run=lambda argv, timeout: (1, ""), model=fake2)
    a = r2.resolve("install codex")
    ok("routermodel: resolve rules before model", a is not None and a.source == "recipe", a)
    ok("routermodel: resolve model not called when rules confident", fake2.calls == 0, fake2.calls)

    class FakeRouter:
        timeout = 2.5
        def _has(self, exe):
            return exe in ("nvidia-smi", "sensors")
        def _run(self, argv, timeout):
            return 1, ""
        def _install(self, name, confident):
            return nl.Answer("sudo apt install %s" % name, "install %s" % name, "", "recipe", confident, [])
        def _uninstall(self, name, confident):
            return nl.Answer("sudo apt remove %s" % name, "uninstall %s" % name, "", "recipe", confident, [])
        def _update(self, name, confident):
            return nl.Answer("sudo apt install --only-upgrade %s" % name, "update %s" % name, "", "recipe", confident, [])
        def _check_installed(self, name):
            return nl.Answer("command -v %s" % name, "check %s" % name, "", "recipe", True, [])

    fr = FakeRouter()
    ok("routermap: guard rejects made-up", routermap.to_answer(fr, "port_user", {"port": "8080"}, "what uses port 9999") is None)
    ok("routermap: port 70000 rejected", routermap.to_answer(fr, "port_user", {"port": "70000"}, "what uses port 70000") is None)
    ok("routermap: unit with ; rejected", routermap.to_answer(fr, "unit_status", {"unit": "nginx;rm"}, "status of nginx;rm") is None)
    a = routermap.to_answer(fr, "extract", {"file": "my file.zip"}, "extract my file.zip")
    ok("routermap: file quoted", a is not None and "'my file.zip'" in a.command, a)
    a = routermap.to_answer(fr, "extract", {"file": "~/Downloads/site_v2.zip"}, "extract ~/Downloads/site_v2.zip")
    ok("routermap: tilde path", a is not None and a.command == "unzip ~/Downloads/site_v2.zip", a)
    a = routermap.to_answer(fr, "extract", {"file": "~/my site.zip"}, "extract ~/my site.zip")
    ok("routermap: tilde path with space", a is not None and a.command == "unzip ~/'my site.zip'", a)
    ok("routermap: shell None", routermap.to_answer(fr, "shell", {}, "ls -la") is None)
    ok("routermap: ask None", routermap.to_answer(fr, "ask", {}, "why") is None)
    ok("routermap: intent theme", routermap.to_intent("theme", {"name": "aurora"}, "switch to aurora theme") == {"intent": "theme", "target": "aurora"})
    ok("routermap: intent ssh", routermap.to_intent("ssh", {"host": "nas"}, "ssh nas") == {"intent": "ssh", "target": "nas"})
    ok("routermap: intent ping all", routermap.to_intent("ping_clusters", {"target": "all"}, "ping all clusters") == {"intent": "ping", "target": "all"})
    ok("routermap: intent focus start", routermap.to_intent("focus_start", {"goal": "write"}, "focus on write") == {"intent": "focus", "op": "start", "text": "write"})
    ok("routermap: intent focus break", routermap.to_intent("focus_break", {}, "take a break") == {"intent": "focus", "op": "break", "text": ""})

    class AptRouter(FakeRouter):
        def _install(self, name, confident):
            return None
        def _apt_lookup(self, name):
            if name == "lazygit":
                return nl.Answer("sudo apt install lazygit",
                                 "lazygit: Ubuntu package 0.57.0+ds1-1",
                                 "", "apt", True, [])
            return None
        def _snap_lookup(self, name):
            return None

    ar = AptRouter()
    a = routermap.to_answer(ar, "install", {"name": "lazygit"}, "throw lazygit on here")
    ok("routermap: install apt fallback",
       a is not None and a.command == "sudo apt install lazygit", a)

    class UnRouter(FakeRouter):
        def _uninstall(self, name, confident):
            return None
        def _uninstall_lookup(self, name):
            if name == "gimp":
                return nl.Answer("sudo apt remove gimp",
                                 "gimp: remove the Ubuntu package",
                                 "", "apt", False, [])
            return None

    ur = UnRouter()
    a = routermap.to_answer(ur, "uninstall", {"name": "gimp"}, "take gimp off")
    ok("routermap: uninstall lookup fallback",
       a is not None and a.command == "sudo apt remove gimp", a)

    schema_funcs = [
        ("install", {"name": "codex"}, "install codex"),
        ("uninstall", {"name": "codex"}, "uninstall codex"),
        ("update_tool", {"name": "codex"}, "update codex"),
        ("is_installed", {"name": "codex"}, "is codex installed"),
        ("update_system", {}, "update the system"),
        ("reboot", {}, "reboot"),
        ("port_user", {"port": "8080"}, "what uses port 8080"),
        ("kill_port", {"port": "8080"}, "kill port 8080"),
        ("open_ports", {}, "open ports"),
        ("my_ip", {}, "my ip"),
        ("public_ip", {}, "public ip"),
        ("default_route", {}, "default route"),
        ("wifi_networks", {}, "wifi networks"),
        ("ping_host", {"host": "example.com"}, "ping example.com"),
        ("disk_space", {}, "disk space"),
        ("biggest_files", {}, "biggest files"),
        ("folder_sizes", {}, "folder sizes"),
        ("memory_usage", {}, "memory usage"),
        ("cpu_info", {}, "cpu info"),
        ("gpu_status", {}, "gpu status"),
        ("temperature", {}, "temperature"),
        ("uptime", {}, "uptime"),
        ("kernel_version", {}, "kernel version"),
        ("os_version", {}, "os version"),
        ("top_mem", {}, "top mem"),
        ("top_cpu", {}, "top cpu"),
        ("extract", {"file": "a.zip"}, "extract a.zip"),
        ("unit_status", {"unit": "nginx"}, "status of nginx"),
        ("unit_restart", {"unit": "nginx"}, "restart nginx"),
        ("unit_logs", {"unit": "nginx"}, "logs nginx"),
        ("failed_services", {}, "failed services"),
        ("list_services", {}, "list services"),
        ("who", {}, "who"),
        ("list_usb", {}, "list usb"),
        ("list_disks", {}, "list disks"),
        ("show_path", {}, "show path"),
        ("git_undo_commit", {}, "git undo last commit"),
        ("git_changes", {}, "git changes"),
        ("git_log", {"n": "5"}, "git last 5 commits"),
        ("find_files", {"name": "foo"}, "find files named foo"),
        ("grep_files", {"name": "foo"}, "grep for foo in files"),
        ("docker_ps", {}, "docker ps"),
        ("docker_ps_all", {}, "docker ps all"),
        ("docker_cleanup", {}, "docker cleanup"),
        ("python_venv", {}, "python venv"),
    ]
    bad = []
    for name, args, line in schema_funcs:
        a = routermap.to_answer(fr, name, args, line)
        if a is None:
            bad.append((name, "None"))
        elif not isinstance(a, nl.Answer):
            bad.append((name, "not Answer"))
    ok("routermap: all shell functions give Answer", not bad, bad)

    # Ghost intent handler: model-intent answers must call the registered handler
    # and clear the typed line. No GTK display is needed for this check.
    from vaanam import ghost as ghostmod

    class FakePane:
        def __init__(self):
            self.fed = []
        def feed_input(self, text):
            self.fed.append(text)

    class FakeLabel:
        def __init__(self):
            self.visible = False
            self.markup = ""
        def get_visible(self):
            return self.visible
        def set_visible(self, v):
            self.visible = v
        def set_markup(self, m):
            self.markup = m
        def set_margin_start(self, v):
            pass
        def set_margin_top(self, v):
            pass
        def set_attributes(self, a):
            pass
        def get_layout(self):
            class L:
                def get_baseline(self):
                    return 0
            return L()
        def destroy(self):
            pass

    class FakeTerm:
        def __init__(self):
            self.focus = True
        def has_focus(self):
            return self.focus
        def get_cursor_position(self):
            return (0, 0)
        def get_column_count(self):
            return 80
        def get_row_count(self):
            return 24
        def get_char_width(self):
            return 8
        def get_char_height(self):
            return 16
        def get_vadjustment(self):
            class A:
                def get_value(self):
                    return 0
            return A()
        def get_font(self):
            return None
        def get_font_scale(self):
            return 1.0
        def get_style_context(self):
            class S:
                def get_padding(self, st):
                    return (0, 0)
            return S()
        def get_pango_context(self):
            class C:
                def get_metrics(self, d, n):
                    return None
            return C()
        def get_text_range_format(self, fmt, r1, c1, r2, c2):
            return ("$ ",)
        def connect(self, *a):
            return 0
        def disconnect(self, *a):
            pass

    class FakeOverlay:
        def add_overlay(self, w):
            pass
        def set_overlay_pass_through(self, w, v):
            pass

    class FakeConfig:
        def get(self, k, d=None):
            return {"suggest.enabled": True, "suggest.plain_english": True}.get(k, d)

    called = []
    def fake_intent(intent):
        called.append(intent)
    ghostmod.set_intent_handler(fake_intent)
    pane = FakePane()
    term = FakeTerm()
    g = ghostmod.GhostController(pane, term, FakeOverlay(), FakeConfig())
    g.label = FakeLabel()
    g._typed = "switch to aurora theme"
    g._prompt = "$ "
    g._busy = True
    g._req_id = 1
    ans = nl.Answer("", "theme", "picked by the on-device model",
                    "model-intent", False, [], intent={"intent": "theme", "target": "aurora"})
    from gi.repository import GLib
    g._resolve_done(1, "switch to aurora theme", ans)
    ctx = GLib.MainContext.default()
    while ctx.pending():
        ctx.iteration(False)
    ok("ghost: intent handler called", called == [{"intent": "theme", "target": "aurora"}], called)
    ok("ghost: typed line cleared", pane.fed == ["\x15"], pane.fed)
    ok("ghost: status shows done", "done: theme" in g._status, g._status)

    called2 = []
    def true_intent(intent):
        called2.append(intent)
        return True
    ghostmod.set_intent_handler(true_intent)
    g2 = ghostmod.GhostController(FakePane(), FakeTerm(), FakeOverlay(), FakeConfig())
    g2.label = FakeLabel()
    g2._typed = "switch to aurora theme"
    g2._prompt = "$ "
    g2._busy = True
    g2._req_id = 1
    g2._resolve_done(1, "switch to aurora theme", ans)
    for _ in range(5):
        while ctx.pending():
            ctx.iteration(False)
    ok("ghost: handler returning True called once",
       called2 == [{"intent": "theme", "target": "aurora"}], called2)
    ghostmod.set_intent_handler(None)

    # Stale spoken results are dropped: simulate the window's sequence counter.
    seq = [0]
    results = []
    def voice_resolved(s, line, ans):
        if s != seq[0]:
            return
        results.append((s, line, ans))
    seq[0] += 1
    first = seq[0]
    seq[0] += 1
    second = seq[0]
    voice_resolved(first, "old", "old-ans")
    voice_resolved(second, "new", "new-ans")
    ok("voice: stale result dropped", results == [(second, "new", "new-ans")], results)


def t_mac_parsers():
    from vaanam import platform as plat
    text = (
        "  1   0:12.34 /sbin/launchd\n"
        "412  12:34.56 /Applications/Some App.app/Contents/MacOS/Some App\n"
        " 77 1:02:03.45 zsh\n"
        "garbage line\n"
    )
    rows = plat._parse_ps_rows(text)
    ok("mac parser: ps rows", rows == [
        (1, 12.34, "launchd"),
        (412, 754.56, "Some App"),
        (77, 3723.45, "zsh"),
    ], rows)
    raw = (struct.pack("i", 3) + b"/bin/sleep\0\0\0\0" +
           b"sleep\0" + b"100\0" + b"x y\0" + b"ENV=1\0")
    args = plat._parse_procargs2(raw)
    ok("mac parser: procargs2", args == ["sleep", "100", "x y"], args)
    ok("mac parser: procargs2 empty", plat._parse_procargs2(b"") is None)
    ok("mac parser: procargs2 broken", plat._parse_procargs2(b"\x01\x02") is None)
    ok("mac parser: fork_count pair",
       isinstance(plat.fork_count(), tuple) and len(plat.fork_count()) == 2
       and all(isinstance(x, int) for x in plat.fork_count()),
       plat.fork_count())


def t_mac_identity():
    from vaanam import platform as plat
    ok("mac identity: linux false", plat.mac_app_identity("Vaanam", None) is False)
    ok("mac identity: linux icon path none", plat.mac_icon_path() is None)
    st = plat.mac_identity_state()
    ok("mac identity: state dict or none", st is None or isinstance(st, dict), st)
    old = os.environ.get("VAANAM_TEST_OS")
    os.environ["VAANAM_TEST_OS"] = "macos"
    try:
        try:
            r = plat.mac_app_identity("Vaanam", "/nonexistent.icns")
            ok("mac identity: test os no raise", r is False, r)
        except Exception as exc:
            ok("mac identity: test os no raise", False, exc)
        st2 = plat.mac_identity_state()
        ok("mac identity: state after call", st2 is None or isinstance(st2, dict), st2)
    finally:
        if old is None:
            os.environ.pop("VAANAM_TEST_OS", None)
        else:
            os.environ["VAANAM_TEST_OS"] = old


def t_mac_test_switch():
    from vaanam import platform as plat
    old = os.environ.get("VAANAM_TEST_OS")
    os.environ["VAANAM_TEST_OS"] = "macos"
    try:
        t0 = time.perf_counter()
        try:
            plat.Stats.mem()
            plat.Stats.net()
            plat.top_processes()
            plat.foreground_cmd(os.getpid())
            ok("mac switch: no exception", True)
        except Exception as exc:
            ok("mac switch: no exception", False, exc)
        dt = time.perf_counter() - t0
        ok("mac switch: fast", dt < 0.5, dt)
        try:
            res = plat.foreground(os.getpid())
            ok("mac foreground: shape",
               res is None or (isinstance(res, tuple) and len(res) == 2
                               and isinstance(res[0], int) and isinstance(res[1], list)),
               res)
        except Exception as exc:
            ok("mac foreground: shape", False, exc)
        before = plat.fork_count()[0]
        for _ in range(20):
            try:
                plat.foreground(os.getpid())
            except Exception:
                pass
        after = plat.fork_count()[0]
        ok("mac foreground: main forks bounded", after - before <= 4, (before, after))
        try:
            r = plat.mac_app_identity("Vaanam", None)
            ok("mac identity: none icon no raise", r is False, r)
        except Exception as exc:
            ok("mac identity: none icon no raise", False, exc)
    finally:
        if old is None:
            os.environ.pop("VAANAM_TEST_OS", None)
        else:
            os.environ["VAANAM_TEST_OS"] = old


def t_mac_requests():
    from vaanam import nl
    old = os.environ.get("VAANAM_TEST_OS")
    try:
        os.environ["VAANAM_TEST_OS"] = "linux"
        r = nl.Router(which=lambda n: None, run=lambda argv, timeout: (1, ""))
        cases = [
            ("battery-status", "battery status", "how much battery is left",
             'upower -i "$(upower -e | grep -m1 BAT)"', "pmset -g batt"),
            ("open-folder", "open this folder", "reveal in finder",
             "xdg-open .", "open ."),
            ("flush-dns", "flush dns", "clear the dns cache",
             "sudo resolvectl flush-caches",
             "sudo dscacheutil -flushcache; sudo killall -HUP mDNSResponder"),
            ("dns-servers", "dns servers", "which dns am i using",
             "resolvectl dns",
             "scutil --dns | grep 'nameserver\\[' | sort -u"),
            ("stay-awake", "stay awake", "don't sleep",
             "systemd-inhibit --what=idle:sleep --why=vaanam sleep infinity",
             "caffeinate -di"),
            ("hardware-info", "hardware info", "about this mac",
             "hostnamectl", "system_profiler SPHardwareDataType"),
            ("installed-packages", "installed packages", "what is installed",
             "apt list --installed 2>/dev/null | head -n 50", "brew list"),
            ("outdated-packages", "outdated packages", "what can be upgraded",
             "apt list --upgradable", "brew outdated"),
            ("package-cleanup", "clean package cache", "remove unused packages",
             "sudo apt autoremove && sudo apt clean", "brew cleanup"),
            ("system-updates", "check for updates", "list system updates",
             "apt list --upgradable", "softwareupdate -l"),
            ("copy-file-clipboard", "copy notes.txt to clipboard",
             "put notes.txt on the clipboard",
             "wl-copy < notes.txt", "pbcopy < notes.txt"),
        ]
        for pid, l1, l2, lcmd, mcmd in cases:
            for line in (l1, l2):
                a = r.quick(line)
                ok("mac requests linux: %s %r" % (pid, line),
                   a is not None and a.command == lcmd, a)
        os.environ["VAANAM_TEST_OS"] = "macos"
        for pid, l1, l2, lcmd, mcmd in cases:
            for line in (l1, l2):
                a = r.quick(line)
                ok("mac requests mac: %s %r" % (pid, line),
                   a is not None and a.command == mcmd, a)
        for line in ("macos version", "mac version", "show macos version",
                     "what version of macos", "which macos version"):
            a = r.quick(line)
            ok("mac requests os-version: %r" % line,
               a is not None and a.command == "sw_vers", a)
        a = r.quick("copy Notes.TXT to clipboard")
        ok("mac requests copy keeps case",
           a is not None and a.command == "pbcopy < Notes.TXT", a)
        new_cmds = set()
        for _, _, _, lcmd, mcmd in cases:
            new_cmds.add(lcmd)
            new_cmds.add(mcmd)
        for line in ("open ports", "battery of tests", "flush",
                     "copy to clipboard", "stay"):
            a = r.quick(line)
            ok("mac requests no new pattern: %r" % line,
               a is None or a.command not in new_cmds, a)
        try:
            from vaanam.cmdtable import COMMANDS
        except Exception as exc:
            ok("mac requests: cmdtable names", False, exc)
        else:
            names = ("open pbcopy pbpaste defaults mdfind caffeinate diskutil "
                     "hdiutil softwareupdate launchctl say networksetup scutil "
                     "sw_vers system_profiler osascript plutil pmset tmutil "
                     "dscacheutil ditto screencapture sips xattr security").split()
            missing = [n for n in names if n not in COMMANDS]
            ok("mac requests: cmdtable names", not missing, missing)
    finally:
        if old is None:
            os.environ.pop("VAANAM_TEST_OS", None)
        else:
            os.environ["VAANAM_TEST_OS"] = old


def t_mac():
    from vaanam import nl, recipes, platform as plat, routermap
    old = os.environ.get("VAANAM_TEST_OS")
    os.environ["VAANAM_TEST_OS"] = "macos"
    try:
        r = nl.Router(which=lambda n: None, run=lambda argv, timeout: (1, ""))
        cases = [
            ("what is using port 8080", "lsof -nP -iTCP:8080 -sTCP:LISTEN"),
            ("kill port 3000", "lsof -ti tcp:3000 -sTCP:LISTEN | xargs kill"),
            ("open ports", "lsof -nP -iTCP -sTCP:LISTEN"),
            ("update the system", "brew update && brew upgrade"),
            ("memory usage", "top -l 1 -s 0 | grep PhysMem; vm_stat"),
            ("os version", "sw_vers"),
            ("restart nginx", "brew services restart nginx"),
            ("list disks", "diskutil list"),
        ]
        for line, want in cases:
            a = r.quick(line)
            ok("mac: %r" % line, a is not None and a.command == want, a)
        p = {"id": "test-none", "re": r"^test none$", "cmd": "echo linux", "mac": None, "desc": "test"}
        recipes.PATTERNS.append(p)
        try:
            a = r.quick("test none")
            ok("mac: mac None gives no answer", a is None, a)
        finally:
            recipes.PATTERNS.remove(p)
        os.environ["VAANAM_TEST_OS"] = "linux"
        p2 = {"id": "update-system", "cmd": "sudo apt update && sudo apt upgrade", "mac": "brew update && brew upgrade"}
        ok("mac: pattern_cmd linux", recipes.pattern_cmd(p2) == "sudo apt update && sudo apt upgrade",
           recipes.pattern_cmd(p2))
        os.environ["VAANAM_TEST_OS"] = "macos"
        ok("mac: pattern_cmd mac", recipes.pattern_cmd(p2) == "brew update && brew upgrade",
           recipes.pattern_cmd(p2))
        orig_pm = plat.pkg_manager
        plat.pkg_manager = lambda: "brew"
        try:
            def fake_run(argv, timeout):
                if argv[:3] == ["brew", "info", "--json=v2"]:
                    name = argv[3]
                    if name == "foo":
                        return 0, json.dumps({"formulae": [{"versions": {"stable": "1.2.3"}}], "casks": []})
                    if name == "bar":
                        return 0, json.dumps({"formulae": [], "casks": [{"version": "4.5.6"}]})
                    return 0, json.dumps({"formulae": [], "casks": []})
                return 1, ""
            rb = nl.Router(which=lambda n: None, run=fake_run)
            a = rb._brew_lookup("foo")
            ok("mac: brew formula", a is not None and a.command == "brew install foo" and "1.2.3" in a.title, a)
            a = rb._brew_lookup("bar")
            ok("mac: brew cask", a is not None and a.command == "brew install --cask bar", a)
            a = rb._brew_lookup("nope")
            ok("mac: brew not found", a is None, a)
        finally:
            plat.pkg_manager = orig_pm
        a = routermap.to_answer(r, "unit_status", {"unit": "ngi'nx"}, "status of ngi'nx")
        ok("mac: unit with quote rejected", a is None, a)
        bad = []
        tokens = ("apt", "systemctl", "journalctl", "ss", "fuser", "lsblk", "lsusb",
                  "nmcli", "lscpu", "free", "sensors", "lsb_release", "nvidia-smi", "ip")
        for pat in recipes.PATTERNS:
            if "mac" in pat:
                continue
            cmd = pat.get("cmd", "")
            for tok in tokens:
                rx = r"(^|[\s|;&(])(sudo\s+)?" + re.escape(tok) + r"(\s|$)"
                if re.search(rx, cmd):
                    bad.append((pat.get("id"), tok, cmd))
                    break
        ok("mac: every Linux-only pattern has mac", not bad, bad)
    finally:
        if old is None:
            os.environ.pop("VAANAM_TEST_OS", None)
        else:
            os.environ["VAANAM_TEST_OS"] = old


def t_ai_router():
    from vaanam import ai as aimod
    from gi.repository import GLib
    s = socket.socket(); s.bind(("127.0.0.1", 0)); port = s.getsockname()[1]; s.close()
    class C:
        def __init__(self, d): self.d = d
        def get(self, k, d=None): return self.d.get(k, d)
    cfg = C({"ai.enabled": True, "ai.base_url": "http://127.0.0.1:%d" % port, "ai.model": "x"})
    client = aimod.AIClient(cfg)
    loop = GLib.MainLoop()
    got = {"done": [], "error": []}
    def on_done(text):
        got["done"].append(text)
        loop.quit()
    def on_error(msg):
        got["error"].append(msg)
        loop.quit()
    client.suggest_command("what is using port 8080", {}, None, on_done, on_error)
    tid = GLib.timeout_add(5000, loop.quit)
    loop.run()
    try:
        GLib.source_remove(tid)
    except Exception:
        pass
    ok("ai_router: done called", bool(got["done"]), got)
    ok("ai_router: command has 8080", bool(got["done"]) and "8080" in str(got["done"][0]), got)
    ok("ai_router: no error", not got["error"], got)
    ok("ai: clean_command fence",
       aimod._clean_command("```bash\necho `date`\n```") == "echo `date`",
       aimod._clean_command("```bash\necho `date`\n```"))
    ok("ai: clean_command backticks",
       aimod._clean_command("`ls -la`") == "ls -la",
       aimod._clean_command("`ls -la`"))


def t_focus():
    from vaanam import focus as fm
    import stat

    class Cfg:
        def __init__(self, data):
            self.data = data

        def get(self, key, default=None):
            node = self.data
            for part in key.split("."):
                if not isinstance(node, dict) or part not in node:
                    return default
                node = node[part]
            return node

    def mk(scale=1.0, **over):
        data = {"focus": {"sprint_minutes": 15, "break_minutes": 2, "long_break_minutes": 10,
                          "sprints_per_set": 4, "auto_break": True, "auto_next": True,
                          "away_minutes": 5, "hyperfocus_minutes": 90, "time_scale": scale}}
        data["focus"].update(over)
        return Cfg(data)

    now = [1000.0]
    wall = [1766000000.0]
    tmp = tempfile.mkdtemp(prefix="vaanam-focus-unit-")
    sess = fm.FocusSession(mk(), clock=lambda: now[0], wall=lambda: wall[0], data_dir=tmp)

    def step(seconds=1.0):
        now[0] += seconds
        wall[0] += seconds
        return sess.tick()

    sess.start("write the report")
    ok("focus: start -> sprint", sess.state == "sprint", sess.state)
    ok("focus: goal kept", sess.goal == "write the report", sess.goal)

    # one event list for the whole first sprint
    evs1 = []
    for _ in range(2000):
        evs1.extend(step())
        if sess.state == "break":
            break
    names1 = [e[0] for e in evs1]
    half = [e for e in evs1 if e[0] == "halfway"]
    ok("focus: halfway once", len(half) == 1, half)
    ending = [e for e in evs1 if e[0] == "sprint-ending"]
    ok("focus: sprint-ending once", len(ending) == 1, ending)
    ok("focus: sprint-done", "sprint-done" in names1, names1)
    ok("focus: break-start after sprint",
       "break-start" in names1 and sess.state == "break"
       and names1.index("sprint-done") < names1.index("break-start"),
       (names1, sess.state))

    # break-done then sprint-start with auto_next
    evs = []
    for _ in range(300):
        evs.extend(step())
        if sess.state == "sprint":
            break
    names = [e[0] for e in evs]
    ok("focus: break-done", "break-done" in names, names)
    ok("focus: sprint-start after break", "sprint-start" in names and sess.state == "sprint", names)

    # messages never repeat twice in a row
    msgs = []
    for _ in range(6):
        sess.take_break()
        snap = sess.snapshot()
        msgs.append(snap["message"])
        sess.skip_break()
    ok("focus: messages rotate", all(msgs[i] != msgs[i + 1] for i in range(len(msgs) - 1)), msgs)

    # take_break before 60% does not count the sprint
    s2 = fm.FocusSession(mk(), clock=lambda: now[0], wall=lambda: wall[0], data_dir=tempfile.mkdtemp())
    s2.start("g")
    before = s2.snapshot()["sprints_today"]
    for _ in range(60):
        now[0] += 1.0
        wall[0] += 1.0
        s2.tick()
    s2.take_break()
    ok("focus: take_break before 60% no count", s2.snapshot()["sprints_today"] == before,
       s2.snapshot()["sprints_today"])

    # take_break after 60% counts the sprint
    s3 = fm.FocusSession(mk(), clock=lambda: now[0], wall=lambda: wall[0], data_dir=tempfile.mkdtemp())
    s3.start("g")
    for _ in range(600):
        now[0] += 1.0
        wall[0] += 1.0
        s3.tick()
    s3.take_break()
    ok("focus: take_break after 60% counts", s3.snapshot()["sprints_today"] == 1,
       s3.snapshot()["sprints_today"])

    # skip_break counts as skipped
    s4 = fm.FocusSession(mk(), clock=lambda: now[0], wall=lambda: wall[0], data_dir=tempfile.mkdtemp())
    s4.start("g")
    s4.take_break()
    s4.skip_break()
    ok("focus: skip_break skipped", s4.snapshot()["skipped_in_row"] == 1,
       s4.snapshot()["skipped_in_row"])

    # break with input in more than a third of its seconds is skipped
    s5 = fm.FocusSession(mk(), clock=lambda: now[0], wall=lambda: wall[0], data_dir=tempfile.mkdtemp())
    s5.start("g")
    s5.take_break()
    for _ in range(200):
        now[0] += 1.0
        wall[0] += 1.0
        s5.note_input()
        s5.tick()
        if s5.state != "break":
            break
    ok("focus: worked-through break skipped", s5.snapshot()["skipped_in_row"] >= 1,
       s5.snapshot()["skipped_in_row"])

    # hyperfocus event after 90 minutes of work with skipped breaks
    s6 = fm.FocusSession(mk(scale=60.0), clock=lambda: now[0], wall=lambda: wall[0],
                         data_dir=tempfile.mkdtemp())
    s6.start("g")
    evs = []
    for _ in range(4000):
        now[0] += 1.0
        wall[0] += 1.0
        if s6.state == "break":
            s6.skip_break()
        evs.extend(s6.tick())
    ok("focus: hyperfocus fires", any(e[0] == "hyperfocus" for e in evs),
       [e[0] for e in evs if e[0] == "hyperfocus"])

    # no hyperfocus when breaks are real
    s7 = fm.FocusSession(mk(scale=60.0), clock=lambda: now[0], wall=lambda: wall[0],
                         data_dir=tempfile.mkdtemp())
    s7.start("g")
    evs = []
    for _ in range(4000):
        now[0] += 1.0
        wall[0] += 1.0
        evs.extend(s7.tick())
    ok("focus: no hyperfocus with real breaks", not any(e[0] == "hyperfocus" for e in evs),
       [e[0] for e in evs if e[0] == "hyperfocus"])

    # away: unfocused + no input for 5 minutes pauses
    s8 = fm.FocusSession(mk(), clock=lambda: now[0], wall=lambda: wall[0], data_dir=tempfile.mkdtemp())
    s8.start("g")
    s8.note_command("ls -la", "/tmp")
    s8.note_window(False)
    evs = []
    for _ in range(400):
        now[0] += 1.0
        wall[0] += 1.0
        evs.extend(s8.tick())
        if s8.state == "paused":
            break
    ok("focus: away pauses", s8.state == "paused" and any(e[0] == "away" for e in evs),
       (s8.state, [e[0] for e in evs]))
    s8.note_input()
    ok("focus: welcome-back on input", s8.state == "sprint", s8.state)
    wb = s8.where_was_i()
    ok("focus: where_was_i goal", wb.get("goal") == "g", wb)
    ok("focus: where_was_i last_command", wb.get("last_command") == "ls -la", wb)

    # user pause is not ended by input
    s9 = fm.FocusSession(mk(), clock=lambda: now[0], wall=lambda: wall[0], data_dir=tempfile.mkdtemp())
    s9.start("g")
    s9.pause("user")
    s9.note_input()
    ok("focus: user pause stays paused", s9.state == "paused", s9.state)

    # late tick (20 minutes) gives no event burst
    s10 = fm.FocusSession(mk(), clock=lambda: now[0], wall=lambda: wall[0], data_dir=tempfile.mkdtemp())
    s10.start("g")
    now[0] += 1200.0
    wall[0] += 1200.0
    evs = s10.tick()
    ok("focus: late tick no burst", len(evs) <= 2 and s10.state == "paused",
       (len(evs), s10.state, [e[0] for e in evs]))

    # extend adds time
    s11 = fm.FocusSession(mk(), clock=lambda: now[0], wall=lambda: wall[0], data_dir=tempfile.mkdtemp())
    s11.start("g")
    before = s11.snapshot()["remaining_s"]
    s11.extend(5)
    ok("focus: extend adds time", s11.snapshot()["remaining_s"] > before,
       (before, s11.snapshot()["remaining_s"]))

    # steps: set, cut to 7, check_next order, current_step
    s12 = fm.FocusSession(mk(), clock=lambda: now[0], wall=lambda: wall[0], data_dir=tempfile.mkdtemp())
    s12.set_steps(["a", "b", "c", "d", "e", "f", "g", "h", "i"])
    ok("focus: steps cut to 7", len(s12.steps()) == 7, len(s12.steps()))
    cs1 = s12.current_step()
    ok("focus: current_step first", cs1 == (1, 7, "a"), cs1)
    n1 = s12.check_next()
    n2 = s12.check_next()
    ok("focus: check_next order", n1 == "a" and n2 == "b", (n1, n2))
    cs2 = s12.current_step()
    ok("focus: current_step after", cs2 == (3, 7, "c"), cs2)

    # jot: file line format, mode 0600, newline removed, empty ignored
    s13 = fm.FocusSession(mk(), clock=lambda: now[0], wall=lambda: wall[0], data_dir=tempfile.mkdtemp())
    p = s13.jot("hello\nworld")
    ok("focus: jot returns path", bool(p) and os.path.exists(p), p)
    with open(p, "r", encoding="utf-8") as fh:
        line = fh.read()
    ok("focus: jot line format", line.startswith("- ") and "  hello world" in line and "\n" in line,
       repr(line))
    ok("focus: jot mode 0600", stat.S_IMODE(os.stat(p).st_mode) == 0o600,
       oct(stat.S_IMODE(os.stat(p).st_mode)))
    ok("focus: jot empty ignored", s13.jot("   ") == "", s13.jot("   "))

    # parking newest first
    s13.jot("first")
    s13.jot("second")
    pk = s13.parking(10)
    ok("focus: parking newest first", len(pk) >= 2 and pk[0]["text"] == "second",
       pk[:2])

    # note_command ignores a line with a leading space
    s14 = fm.FocusSession(mk(), clock=lambda: now[0], wall=lambda: wall[0], data_dir=tempfile.mkdtemp())
    s14.note_command("secret", "/tmp")
    s14.note_command(" hidden", "/tmp")
    ok("focus: note_command leading space ignored",
       s14.where_was_i()["last_command"] == "secret", s14.where_was_i())

    # state file round trip (goal, steps, numbers) with a new object
    d15 = tempfile.mkdtemp()
    s15 = fm.FocusSession(mk(scale=60.0), clock=lambda: now[0], wall=lambda: wall[0], data_dir=d15)
    s15.set_goal("round trip")
    s15.set_steps(["one", "two"])
    s15.start("round trip")
    reached_break = False
    for _ in range(2000):
        now[0] += 1.0
        wall[0] += 1.0
        s15.tick()
        if s15.state == "break":
            reached_break = True
            break
    ok("focus: round trip reached break", reached_break, s15.state)
    s15.save()
    s16 = fm.FocusSession(mk(scale=60.0), clock=lambda: now[0], wall=lambda: wall[0], data_dir=d15)
    ok("focus: round trip goal", s16.goal == "round trip", s16.goal)
    ok("focus: round trip steps", [x["text"] for x in s16.steps()] == ["one", "two"],
       s16.steps())
    ok("focus: round trip numbers", s16.snapshot()["sprints_today"] >= 1,
       (s16.snapshot()["sprints_today"], s16.snapshot()["reason"], s16.snapshot()["state"]))

    # broken JSON file gives a fresh state
    d17 = tempfile.mkdtemp()
    with open(os.path.join(d17, "focus.json"), "w", encoding="utf-8") as fh:
        fh.write("{not json")
    s17 = fm.FocusSession(mk(), clock=lambda: now[0], wall=lambda: wall[0], data_dir=d17)
    ok("focus: broken json fresh", s17.state == "off" and s17.goal == "", (s17.state, s17.goal))

    # time_scale 60 makes a 15 minute sprint end after 15 s
    s18 = fm.FocusSession(mk(scale=60.0), clock=lambda: now[0], wall=lambda: wall[0],
                          data_dir=tempfile.mkdtemp())
    s18.start("g")
    for _ in range(16):
        now[0] += 1.0
        wall[0] += 1.0
        s18.tick()
    ok("focus: time_scale 60 sprint ends", s18.state != "sprint", s18.state)

    # snapshot has every key of the spec
    snap = s18.snapshot()
    keys = {"state", "reason", "remaining_s", "total_s", "progress", "goal", "step",
            "step_index", "step_total", "sprints_today", "minutes_today", "streak_days",
            "skipped_in_row", "long_break", "message", "sprint_no"}
    ok("focus: snapshot keys", keys.issubset(set(snap.keys())), sorted(snap.keys()))

    # sprint started with explicit minutes counts that length
    s20 = fm.FocusSession(mk(scale=1.0), clock=lambda: now[0], wall=lambda: wall[0],
                          data_dir=tempfile.mkdtemp())
    s20.start("g", minutes=5)
    for _ in range(400):
        now[0] += 1.0
        wall[0] += 1.0
        s20.tick()
        if s20.state != "sprint":
            break
    ok("focus: explicit minutes counted", s20.snapshot()["minutes_today"] == 5,
       s20.snapshot()["minutes_today"])

    # hyperfocus: at most one event per tick, fast with huge scale and stored value
    s21 = fm.FocusSession(mk(scale=10000.0), clock=lambda: now[0], wall=lambda: wall[0],
                          data_dir=tempfile.mkdtemp())
    s21.start("g")
    s21._since_real_break_s = 86400.0
    t0 = time.perf_counter()
    evs21 = s21.tick()
    dt21 = time.perf_counter() - t0
    hf21 = [e for e in evs21 if e[0] == "hyperfocus"]
    ok("focus: hyperfocus at most one per tick", len(hf21) <= 1, hf21)
    ok("focus: hyperfocus tick fast", dt21 < 0.2, dt21)

    # no method raises for None input
    s19 = fm.FocusSession(mk(), clock=lambda: now[0], wall=lambda: wall[0], data_dir=tempfile.mkdtemp())
    safe = True
    try:
        s19.start(None)
        s19.set_goal(None)
        s19.set_steps(None)
        s19.jot(None)
        s19.note_command(None)
        s19.note_window(None)
        s19.parking(None)
        s19.extend(None)
        s19.take_break(None)
        s19.snapshot()
        s19.where_was_i()
    except Exception:
        safe = False
    ok("focus: None input safe", safe)


def t_methods():
    from vaanam import nl
    old = os.environ.get("VAANAM_TEST_OS")
    try:
        os.environ["VAANAM_TEST_OS"] = "macos"
        r = nl.Router(which=lambda n: "/usr/bin/" + n if n in ("apt", "snap", "brew") else None,
                      run=lambda argv, timeout: (1, ""))
        a = r.quick("install htop")
        ok("methods mac: install htop", a is not None and a.command == "brew install htop", a)
        a = r.quick("uninstall htop")
        ok("methods mac: uninstall htop", a is not None and a.command == "brew uninstall htop", a)
        a = r.quick("update htop")
        ok("methods mac: update htop", a is not None and a.command == "brew upgrade htop", a)
        os.environ["VAANAM_TEST_OS"] = "linux"
        r = nl.Router(which=lambda n: "/usr/bin/" + n if n in ("apt", "snap", "brew") else None,
                      run=lambda argv, timeout: (1, ""))
        a = r.quick("install htop")
        ok("methods linux: install htop", a is not None and a.command == "sudo apt install htop", a)
        a = r.quick("uninstall htop")
        ok("methods linux: uninstall htop", a is not None and a.command == "sudo apt remove htop", a)
        a = r.quick("update htop")
        ok("methods linux: update htop", a is not None and a.command == "sudo apt install --only-upgrade htop", a)
    finally:
        if old is None:
            os.environ.pop("VAANAM_TEST_OS", None)
        else:
            os.environ["VAANAM_TEST_OS"] = old

def t_plainbg():
    from vaanam import shaderbg
    try:
        import gi
        gi.require_version("Gtk", "3.0")
        from gi.repository import Gtk  # noqa: F401
        have_gtk = True
    except Exception:
        have_gtk = False
    if have_gtk:
        try:
            from vaanam import plainbg
            names = set(
                n for n, v in vars(shaderbg.ShaderBackground).items()
                if not n.startswith("_") and callable(v)
            )
            missing = sorted(n for n in names if not hasattr(plainbg.PlainBackground, n))
            ok("plainbg: mirrors ShaderBackground public API", not missing, missing)
        except Exception as exc:
            ok("plainbg: import", False, exc)
    else:
        import re

        def defs(path):
            try:
                with open(path, "r", encoding="utf-8") as fh:
                    src = fh.read()
            except OSError:
                return set()
            return set(re.findall(r"^\s*def\s+([A-Za-z_][A-Za-z0-9_]*)\s*\(", src, re.M))

        sb = defs(os.path.join(ROOT, "vaanam", "shaderbg.py"))
        pb = defs(os.path.join(ROOT, "vaanam", "plainbg.py"))
        names = set(n for n in sb if n.startswith("set_") or n in ("ripple", "add_energy", "play_intro"))
        missing = sorted(n for n in names if n not in pb)
        ok("plainbg: mirrors ShaderBackground public API (text)", not missing, missing)


def t_keymap():
    from vaanam import keymap
    ok("keymap: check clean", keymap.check() == [], keymap.check())
    orig_shortcuts = keymap.SHORTCUTS
    try:
        keymap.SHORTCUTS = orig_shortcuts + (
            keymap.Shortcut("x-dup", "Start here", "x", "Ctrl+Shift+T", "", ""),)
        probs = keymap.check()
        ok("keymap: duplicate reported", any("x-dup" in p for p in probs), probs)
    finally:
        keymap.SHORTCUTS = orig_shortcuts
    ok("keymap: first_key linux", keymap.first_key("new-tab", mac=False) == "Ctrl+Shift+T",
       keymap.first_key("new-tab", mac=False))
    ok("keymap: first_key mac", keymap.first_key("new-tab", mac=True) == "Cmd+T",
       keymap.first_key("new-tab", mac=True))
    ok("keymap: pretty mac", keymap.pretty("Cmd+T or Ctrl+Shift+T", mac=True) == "\u2318T or \u2303\u21e7T",
       keymap.pretty("Cmd+T or Ctrl+Shift+T", mac=True))
    ok("keymap: caps", keymap.caps("Ctrl++", mac=False) == [["Ctrl", "+"]],
       keymap.caps("Ctrl++", mac=False))
    ok("keymap: search split",
       [s.id for s in keymap.search("split", mac=False)] == ["split-right", "split-down"],
       [s.id for s in keymap.search("split", mac=False)])
    text = keymap.as_text(mac=False)
    ok("keymap: as_text has New tab", "New tab" in text)
    ok("keymap: as_text no trailing spaces",
       all(line == line.rstrip() for line in text.splitlines()))
    path = os.path.join(ROOT, "vaanam", "window.py")
    try:
        with open(path, "r", encoding="utf-8") as fh:
            src = fh.read()
    except OSError:
        src = ""
    skip = {"ghost-accept", "ghost-word", "ghost-hide", "plain-english", "goto-tab", "new-window",
            "resolve", "open-link", "word-move", "line-move", "word-delete", "line-delete",
            "starmap", "kolam", "kolam-day", "settings", "complete", "grab", "postcard",
            "copy-mode", "lens", "save-snippet", "update", "cmd-prev", "cmd-next", "copy-output",
            "peek", "pane-zoom", "pane-left", "pane-right", "pane-up", "pane-down", "pane-equal",
            "pane-swap", "pane-turn", "pane-to-tab", "pane-to-next-tab", "find-tab",
            "reopen-tab", "tab-window", "tab-to-window", "save-workspace", "colours", "profiles",
            "scrollback-pager", "output-pager", "scrollback-save", "scrollback-save-plain", "session-log",
            "next-area", "tab-left", "tab-right", "rename-tab", "teach-shell"}
    missing = [sc.id for sc in keymap.SHORTCUTS
               if sc.id not in skip and ('Action("%s"' % sc.id) not in src]
    ok("keymap: window has actions for every shortcut", not missing, missing)
    ok("keymap: hint_line linux", keymap.hint_line(mac=False).startswith("F1"),
       keymap.hint_line(mac=False))
    ok("keymap: hint_line mac", keymap.hint_line(mac=True).startswith("\u2318/"),
       keymap.hint_line(mac=True))
    ok("keymap: first_key word-move mac",
       keymap.first_key("word-move", mac=True) == "Alt+Left",
       keymap.first_key("word-move", mac=True))
    ok("keymap: first_key line-delete mac",
       keymap.first_key("line-delete", mac=True) == "Cmd+Backspace",
       keymap.first_key("line-delete", mac=True))
    ok("keymap: first_key ghost-word mac",
       keymap.first_key("ghost-word", mac=True) == "Alt+Right",
       keymap.first_key("ghost-word", mac=True))
    ok("keymap: first_key ghost-word linux",
       keymap.first_key("ghost-word", mac=False) == "Ctrl+Right",
       keymap.first_key("ghost-word", mac=False))
    ok("keymap: pretty Alt+Backspace mac",
       keymap.pretty("Alt+Backspace", mac=True) == "\u2325\u232b",
       keymap.pretty("Alt+Backspace", mac=True))
    ok("keymap: pretty Cmd+Left mac",
       keymap.pretty("Cmd+Left", mac=True) == "\u2318\u2190",
       keymap.pretty("Cmd+Left", mac=True))
    mac_ids = [sc.id for _, rows in keymap.groups(mac=True) for sc in rows]
    linux_ids = [sc.id for _, rows in keymap.groups(mac=False) for sc in rows]
    new_ids = ("word-move", "line-move", "word-delete", "line-delete")
    ok("keymap: new rows on mac", all(i in mac_ids for i in new_ids), mac_ids)
    ok("keymap: new rows not on linux", all(i not in linux_ids for i in new_ids), linux_ids)

def t_shortcut_request():
    from vaanam import nl
    ok("shortcut_request: shortcuts", nl.shortcut_request("shortcuts") == "",
       nl.shortcut_request("shortcuts"))
    ok("shortcut_request: show me", nl.shortcut_request("Show me the shortcuts?") == "",
       nl.shortcut_request("Show me the shortcuts?"))
    ok("shortcut_request: split", nl.shortcut_request("how do i split") == "split",
       nl.shortcut_request("how do i split"))
    ok("shortcut_request: split pane", nl.shortcut_request("How do I split the pane?") == "split pane",
       nl.shortcut_request("How do I split the pane?"))
    ok("shortcut_request: copy", nl.shortcut_request("shortcut for copy") == "copy",
       nl.shortcut_request("shortcut for copy"))
    ok("shortcut_request: install docker", nl.shortcut_request("how do i install docker") is None,
       nl.shortcut_request("how do i install docker"))
    ok("shortcut_request: copy a file", nl.shortcut_request("how do i copy a file") is None,
       nl.shortcut_request("how do i copy a file"))
    ok("shortcut_request: ls -la", nl.shortcut_request("ls -la") is None,
       nl.shortcut_request("ls -la"))
    ok("shortcut_request: shell chars", nl.shortcut_request("shortcuts; rm -rf x") is None,
       nl.shortcut_request("shortcuts; rm -rf x"))
    r = nl.Router(which=lambda n: None, run=lambda argv, timeout: (1, ""))
    a = r.resolve("shortcuts")
    ok("shortcut_request: resolve shortcuts intent",
       a is not None and a.intent == {"intent": "shortcuts", "query": ""}
       and a.source == "rule-intent", a)
    a = r.resolve("how do i split")
    ok("shortcut_request: resolve split intent",
       a is not None and a.intent is not None and a.intent.get("query") == "split", a)
    ok("shortcut_request: looks_like_request shortcuts",
       r.looks_like_request("shortcuts") is True, r.looks_like_request("shortcuts"))
    ok("shortcut_request: looks_like_request command",
       r.looks_like_request("shortcuts", is_command=lambda n: n == "shortcuts") is False,
       r.looks_like_request("shortcuts", is_command=lambda n: n == "shortcuts"))
    path = os.path.join(ROOT, "vaanam", "topbar.py")
    try:
        with open(path, "r", encoding="utf-8") as fh:
            text = fh.read()
    except OSError:
        text = ""
    ok("shortcut_request: topbar has keys action", '"keys"' in text)
    from vaanam import keymap
    ok("shortcut_request: keymap resolve label",
       keymap.get("resolve").label == "Take the command for your words",
       keymap.get("resolve").label)
    ok("shortcut_request: keymap plain-english note",
       "Ctrl+Enter" in keymap.get("plain-english").note,
       keymap.get("plain-english").note)


def t_docs_rust_lessons():
    path = os.path.join(ROOT, "docs", "RUST-LESSONS.md")
    try:
        with open(path, "r", encoding="utf-8") as fh:
            text = fh.read()
    except OSError as exc:
        ok("docs: rust lessons have one number each", False, "missing file: %s" % exc)
        return
    nums = []
    for line in text.splitlines():
        m = re.match(r"^(\d+)\. ", line)
        if m:
            nums.append(int(m.group(1)))
    detail = ""
    for i, n in enumerate(nums, 1):
        if n != i:
            detail = str(n)
            break
    ok("docs: rust lessons have one number each", detail == "", detail)


def _counter_hit(line):
    cut = None
    for i, ch in enumerate(line):
        if ch == "#" and (i == 0 or line[i - 1].isspace()):
            cut = i
            break
    if cut is not None:
        line = line[:cut]
    line = re.sub(r"'[^']*'", "", line)
    line = line.replace("p=$((p+1))", "").replace("f=$((f+1))", "")
    rx = re.compile(r"(^|[;&|{(]\s*|\bdo\s+|\bthen\s+|\blocal\s+|\bfor\s+)(p|f)(=|\s+in\b)")
    return bool(rx.search(line))


def t_checks_no_counter():
    hits = ["p=1", "for f in a b; do", "x; f=$(ls)", "local p=3"]
    misses = ["grep -f=x", "cp=1", "then p=$((p+1)); else f=$((f+1)); fi",
              "python3 -c 'print([p for p in x])'", "# p=1"]
    ok("checks: the counter rule knows its examples",
       all(_counter_hit(x) for x in hits) and not any(_counter_hit(x) for x in misses),
       ([x for x in hits if not _counter_hit(x)], [x for x in misses if _counter_hit(x)]))
    d = os.path.join(ROOT, "tools", "checks.d")
    detail = ""
    if os.path.isdir(d):
        for name in sorted(os.listdir(d)):
            if not name.endswith(".sh"):
                continue
            path = os.path.join(d, name)
            try:
                with open(path, "r", encoding="utf-8") as fh:
                    lines = fh.readlines()
            except OSError:
                continue
            for lineno, raw in enumerate(lines, 1):
                if _counter_hit(raw.rstrip("\n")):
                    detail = "%s:%d" % (name, lineno)
                    break
            if detail:
                break
    ok("checks: no window check changes the counters of rscheck", detail == "", detail)


which = sys.argv[1:] or ["hosts", "close_guard", "intents", "clusters", "config_local", "config_persist", "suggest", "nl", "routermodel", "ai_router", "focus", "mac", "mac_parsers", "mac_identity", "mac_test_switch", "mac_requests", "methods", "keymap", "shortcut_request", "docs_rust_lessons", "checks_no_counter", "plainbg"]
for n in which: section(n, globals()["t_" + n])
print("RESULT %d failed" % len(fails)); sys.exit(len(fails))
