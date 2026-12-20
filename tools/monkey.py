#!/usr/bin/python3
"""Stress test: random UI actions for N seconds in an isolated HOME. Reports errors, frame cost per theme and memory growth.
usage: monkey.py [seconds=90] [seed=1]"""
import os, sys, tempfile, argparse, random, time, json, io, shutil, contextlib
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__))); sys.path.insert(0, ROOT)
SECS = float(sys.argv[1]) if len(sys.argv) > 1 else 90; random.seed(int(sys.argv[2]) if len(sys.argv) > 2 else 1)
H = tempfile.mkdtemp(prefix="vaanam-mk-"); os.makedirs(H + "/.ssh"); os.makedirs(H + "/.config/vaanam")
open(H + "/.ssh/config", "w").write("Host orion\n  HostName orion.example.org\nHost atlas\n  HostName atlas.example.org\n")
open(H + "/.bashrc", "w").write("PS1='$ '\n")
json.dump({"clusters": [{"name": "a", "host": "127.0.0.1", "port": 9}, {"name": "b", "host": "127.0.0.1", "port": 9}], "clusters_interval": 3,
           "ssh": {"command": "echo SSH"}, "voice": {"speak": False, "enabled": False}, "notify_after": 1}, open(H + "/.config/vaanam/config.json", "w"))
os.environ.update(HOME=H, XDG_CONFIG_HOME=H + "/.config", HISTFILE="/dev/null"); os.chdir(H)
errlog = open(H + "/stderr.log", "w+"); os.dup2(errlog.fileno(), 2)
import gi
gi.require_version("Gtk", "3.0"); gi.require_version("Gdk", "3.0")
from gi.repository import Gtk, Gdk, Gio, GLib
from vaanam import config, themes
from vaanam.window import VaanamWindow
opts = argparse.Namespace(theme="sky", working_directory=H, execute=None, screenshot=None, delay=3.0, demo=False)
app = Gtk.Application(application_id="net.hd.VaanamMk", flags=Gio.ApplicationFlags.NON_UNIQUE)
def anon():
    for l in open("/proc/self/status"):
        if l.startswith("RssAnon"): return int(l.split()[1]) // 1024
log = []; R = {}
def activate(a):
    win = VaanamWindow(app, config.load(), opts); win.present(); g = lambda: win._active_group()
    def act(name, fn):
        def run():
            log.append(name)
            try: fn()
            except Exception as exc:
                import traceback; print("MONKEY-EXC in %s: %s" % (name, exc), file=sys.stderr); traceback.print_exc(limit=5)
        return run
    def close_pal(): win.palette.close() if win.palette.is_open() else None
    def type_some(): g().active.feed_text(random.choice(["ls -la /usr | head -30\n", "seq 1 400\n", "printf '\\a'\n", "echo hi\n", "clear\n", "sleep 1.2; echo done\n"]))
    A = [
        act("new_tab", lambda: win.new_tab() if win.topbar.count() < 6 else None),
        act("split_r", lambda: win._split(Gtk.Orientation.HORIZONTAL) if len(g().panes()) < 5 else None),
        act("split_d", lambda: win._split(Gtk.Orientation.VERTICAL) if len(g().panes()) < 5 else None),
        act("close_pane", lambda: win._close_pane() if (len(g().panes()) > 1 or win.topbar.count() > 1) else None),
        act("next_tab", lambda: win.topbar.emit("tab-selected", random.randrange(win.topbar.count()))),
        act("theme", lambda: win.run_intent({"intent": "theme", "target": random.choice(themes.ORDER)})),
        act("palette", lambda: (win.open_palette(random.choice(["actions", "ai"])), GLib.timeout_add(350, lambda: (close_pal(), False)[1]))),
        act("ssh_pal", lambda: (win.open_ssh(), GLib.timeout_add(350, lambda: (close_pal(), False)[1]))),
        act("themes_pal", lambda: (win.run_intent({"intent": "action", "id": "themes"}), GLib.timeout_add(400, lambda: (close_pal(), False)[1]))),
        act("ssh_tab", lambda: win._ssh_connect("orion", random.choice(["tab", "split", "here"])) if win.topbar.count() < 6 and len(g().panes()) < 5 else None),
        act("broadcast", lambda: win.toggle_broadcast()),
        act("zen", lambda: win.toggle_zen()), act("hud", lambda: win.toggle_hud()),
        act("search", lambda: (win.open_search(), GLib.timeout_add(300, lambda: (win.search.close(), False)[1]))),
        act("ping", lambda: win.ping_clusters()), act("type", type_some), act("type", type_some), act("type", type_some),
        act("resize", lambda: win.resize(random.choice([760, 900, 1100, 1320, 1600]), random.choice([520, 640, 820, 900]))),
        act("fullscreen", lambda: win.run_intent({"intent": "action", "id": "fullscreen"})),
        act("zoom", lambda: win.run_intent({"intent": "action", "id": random.choice(["zoom-in", "zoom-out"])})),
        act("status", lambda: win.run_intent({"intent": "action", "id": "status"})),
        act("grid", lambda: win.open_all_clusters() if win.topbar.count() < 6 else None),
    ]
    t_end = time.time() + SECS
    def tick():
        if time.time() > t_end:
            R["anon_end"] = anon(); R["tabs"] = win.topbar.count(); shrink(); return False
        random.choice(A)(); return True
    def shrink(n=0):
        # leak check: close every tab and pane but one, trim, measure again
        try:
            if win.palette.is_open(): win.palette.close()
            if win.topbar.count() > 1 or len(g().panes()) > 1:
                win._close_pane(); GLib.timeout_add(120, lambda: (shrink(n + 1), False)[1]) if n < 80 else finish(); return
        except Exception as exc: print("MONKEY-EXC in shrink: %s" % exc, file=sys.stderr)
        def measure():
            import ctypes, gc; gc.collect(); ctypes.CDLL("libc.so.6").malloc_trim(0); R["anon_after_close"] = anon()
            cnt = {}
            for o in gc.get_objects():
                n = type(o).__name__
                if n in ("TerminalPane", "PaneGroup", "Terminal"): cnt[n] = cnt.get(n, 0) + 1
            R["live"] = cnt; finish(); return False
        GLib.timeout_add(2500, measure)
    def finish():
        # frame cost per theme at 1600x900, then a small-window screenshot
        win.unfullscreen() if hasattr(win, "unfullscreen") else None
        if getattr(win, "_zen", False): win.toggle_zen()
        win.resize(1600, 900); names = list(themes.ORDER); costs = {}
        def nxt(i=0, samples=None):
            if samples is not None: costs[names[i - 1]] = sum(samples) / max(1, len(samples))
            if i >= len(names):
                R["frame_ms"] = {k: round(v, 2) for k, v in costs.items()}
                win.resize(760, 480); GLib.timeout_add(1200, lambda: (win.screenshot(os.path.join(ROOT, "shots", "monkey-small.png")), app.quit(), False)[-1]); return False
            win.run_intent({"intent": "theme", "target": names[i]}); s = []
            GLib.timeout_add(900, lambda: (GLib.timeout_add(60, lambda: (s.append(win.bg.frame_ms), len(s) < 20)[1]), False)[1])
            GLib.timeout_add(2400, lambda: nxt(i + 1, s)); return False
        GLib.timeout_add(800, nxt)
    GLib.timeout_add(4000, lambda: (R.__setitem__("anon_start", anon()), GLib.timeout_add(260, tick), False)[-1])
app.connect("activate", activate); app.run([])
errlog.flush(); errlog.seek(0); err = [l.rstrip() for l in errlog if l.strip() and "GL 4.6" not in l and "Gdk-WARNING" not in l]
from collections import Counter
print("actions:", len(log), dict(Counter(log).most_common(6)))
print("anon MB start / end (%s tabs) / after closing all but one pane:" % R.get("tabs"), R.get("anon_start"), R.get("anon_end"), R.get("anon_after_close"))
print("live objects after closing:", R.get("live"))
print("frame ms per theme @1600x900:", R.get("frame_ms"))
print("stderr lines:", len(err)); c = Counter(l[:110] for l in err)
for l, n in c.most_common(12): print("  %3dx %s" % (n, l))
shutil.rmtree(H, ignore_errors=True)
