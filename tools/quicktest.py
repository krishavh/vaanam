#!/usr/bin/python3
"""Test of the quick links: `--ssh HOST` and `--clusters` in an isolated HOME (fake ssh command). usage: quicktest.py"""
import os, sys, tempfile, argparse, socket, threading, json, subprocess
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
MODE = os.environ.get("QT_MODE")
if not MODE:                                  # parent: run each mode in its own process
    rc = 0
    for m in ("ssh", "clusters", "picker"):
        r = subprocess.run([sys.executable, __file__], env=dict(os.environ, QT_MODE=m), capture_output=True, text=True, timeout=60)
        line = [l for l in r.stdout.splitlines() if l.startswith(("PASS", "FAIL"))]
        print("\n".join(line) or "FAIL %s: no result  :: %s" % (m, r.stderr[-300:])); rc |= 0 if line and all(l.startswith("PASS") for l in line) else 1
    r = subprocess.run([sys.executable, "-m", "vaanam", "--ssh", "x;reboot"], cwd=ROOT, capture_output=True, text=True, timeout=30)
    ok = r.returncode == 2 and "bad ssh target" in r.stderr; print(("PASS" if ok else "FAIL"), "bad target is refused before the window opens"); rc |= 0 if ok else 1
    sys.exit(rc)
sys.path.insert(0, ROOT)
H = tempfile.mkdtemp(prefix="vaanam-qt-"); os.makedirs(H + "/.ssh"); os.makedirs(H + "/.config/vaanam"); os.makedirs(H + "/work")
open(H + "/.ssh/config", "w").write("Host orion\n  HostName orion.example.org\n  User ops\n")
open(H + "/.bashrc", "w").write("PS1='$ '\n")
srv = socket.socket(); srv.bind(("127.0.0.1", 0)); srv.listen(16); PORT = srv.getsockname()[1]
threading.Thread(target=lambda: [srv.accept()[0].close() for _ in iter(int, 1)], daemon=True).start()
json.dump({"clusters": [{"name": "alpha%d" % i, "host": "127.0.0.1", "port": PORT} for i in (1, 2, 3)], "ssh": {"command": "echo SSH-WOULD-RUN"},
           "voice": {"speak": False}}, open(H + "/.config/vaanam/config.json", "w"))
os.environ.update(HOME=H, XDG_CONFIG_HOME=H + "/.config", HISTFILE="/dev/null"); os.chdir(H + "/work")
import gi
gi.require_version("Gtk", "3.0")
from gi.repository import Gtk, Gio, GLib
from vaanam import config
from vaanam.window import VaanamWindow
opts = argparse.Namespace(theme=None, working_directory=None, execute=None, screenshot=None, delay=3.0, demo=False,
                          ssh="ops@orion" if MODE == "ssh" else None, clusters=MODE == "clusters", ssh_picker=MODE == "picker")
app = Gtk.Application(application_id="net.hd.VaanamQT", flags=Gio.ApplicationFlags.NON_UNIQUE)
def activate(_a):
    win = VaanamWindow(app, config.load(), opts); win.present()
    def text(p): return p.get_recent_text(40) or ""
    def done():
        try: return _done()
        except Exception as exc:
            print("FAIL %s: %s" % (MODE, exc)); app.quit(); return False
    def _done():
        g = win._active_group(); panes = g.panes()
        if MODE == "ssh":
            t = text(panes[0]); ok = "SSH-WOULD-RUN ops@orion" in t; print(("PASS" if ok else "FAIL"), "--ssh connects the first terminal", "" if ok else ":: " + t[-200:])
        elif MODE == "clusters":
            ts = [text(p) for p in panes]; ok = len(panes) == 3 and all("SSH-WOULD-RUN" in t for t in ts)
            print(("PASS" if ok else "FAIL"), "--clusters opens one connected pane per cluster", "" if ok else ":: panes %d %s" % (len(panes), [t[-80:] for t in ts]))
        else:
            ok = win.palette.is_open() and win.palette._mode == "ssh"; print(("PASS" if ok else "FAIL"), "--ssh-picker opens the SSH picker")
        app.quit(); return False
    GLib.timeout_add(3200, done)
app.connect("activate", activate); app.run([])
