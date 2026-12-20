#!/usr/bin/python3
"""Profile the idle app for N seconds; print the top functions by own time and by cumulative time."""
import os, sys, tempfile, argparse, cProfile, pstats, io
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__))); sys.path.insert(0, ROOT)
os.environ["XDG_CONFIG_HOME"] = tempfile.mkdtemp(prefix="vaanam-p-")
import gi
gi.require_version("Gtk", "3.0")
from gi.repository import Gtk, Gio, GLib
from vaanam import config
from vaanam.window import VaanamWindow
secs = float(sys.argv[1]) if len(sys.argv) > 1 else 15
opts = argparse.Namespace(theme=sys.argv[2] if len(sys.argv) > 2 else "sky", working_directory=os.path.expanduser("~"), execute=None, screenshot=None, delay=3.0, demo=False)
app = Gtk.Application(application_id="net.hd.VaanamP", flags=Gio.ApplicationFlags.NON_UNIQUE)
pr = cProfile.Profile()
def activate(a):
    cfg = config.load(); cfg.set("theme", opts.theme); win = VaanamWindow(app, cfg, opts); win.present()
    GLib.timeout_add(6000, lambda: (pr.enable(), False)[1])
    GLib.timeout_add(int(6000 + secs * 1000), lambda: (pr.disable(), app.quit(), False)[-1])
app.connect("activate", activate); app.run([])
for key in ("tottime", "cumulative"):
    s = io.StringIO(); pstats.Stats(pr, stream=s).strip_dirs().sort_stats(key).print_stats(14)
    lines = [l for l in s.getvalue().splitlines() if l.strip() and not l.startswith(("   Ordered", "   List"))]
    print("== by", key, "(profiled %.0f s)" % secs); print("\n".join(l[:118] for l in lines[2:18]))
