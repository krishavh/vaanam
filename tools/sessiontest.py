#!/usr/bin/python3
"""Session restore check: run 1 opens 3 tabs in different folders and closes; run 2 must reopen them."""
import os, sys, tempfile, subprocess, json
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
if len(sys.argv) > 1:
    phase, H = sys.argv[1], sys.argv[2]
    sys.path.insert(0, ROOT); os.environ.update(HOME=H, XDG_CONFIG_HOME=H + "/.config"); os.chdir(H)
    import argparse, gi
    gi.require_version("Gtk", "3.0")
    from gi.repository import Gtk, Gio, GLib
    from vaanam import config
    from vaanam.window import VaanamWindow
    opts = argparse.Namespace(theme=None, working_directory=None, execute=None, screenshot=None, delay=3.0, demo=False)
    app = Gtk.Application(application_id="net.hd.VaanamS", flags=Gio.ApplicationFlags.NON_UNIQUE)
    def activate(a):
        win = VaanamWindow(app, config.load(), opts); win.present(); T = GLib.timeout_add
        if phase == "1":
            T(1500, lambda: (win.new_tab(cwd=H + "/a"), False)[1]); T(2200, lambda: (win.new_tab(cwd=H + "/b/c"), False)[1])
            T(2900, lambda: (win.topbar.emit("tab-selected", 1), False)[1]); T(3800, lambda: (win.close(), False)[1])
        else:
            def rep():
                cw = []
                for i in range(win.topbar.count()):
                    win.topbar.emit("tab-selected", i); cw.append(win._active_group().active.get_cwd())
                print("TABS", json.dumps(cw)); app.quit(); return False
            T(2500, rep)
    app.connect("activate", activate); app.run([]); sys.exit(0)
H = tempfile.mkdtemp(prefix="vaanam-s-"); os.makedirs(H + "/a"); os.makedirs(H + "/b/c"); os.makedirs(H + "/.config/vaanam")
open(H + "/.bashrc", "w").write("PS1='$ '\n")
for ph in ("1", "2"):
    r = subprocess.run([sys.executable, __file__, ph, H], capture_output=True, text=True, timeout=40)
    out = [l for l in (r.stdout + r.stderr).splitlines() if "GL 4.6" not in l and l.strip()]
    if ph == "1":
        try: print("session.json:", open(H + "/.config/vaanam/session.json").read()[:200])
        except Exception as e: print("no session.json:", e)
        if out: print("run1:", out[:4])
    else:
        tabs = [l for l in out if l.startswith("TABS")]; print("run2:", tabs or out[:6])
        want = [H, H + "/a", H + "/b/c"]; got = json.loads(tabs[0][5:]) if tabs else None
        ok = got == want; print("PASS session restore" if ok else "FAIL session restore :: want %s got %s" % (want, got)); sys.exit(0 if ok else 1)
