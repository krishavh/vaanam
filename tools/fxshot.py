#!/usr/bin/python3
"""Screenshots of the reactive effects: intro iris, bell ripple, typing glow."""
import os, sys, tempfile, argparse
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__))); sys.path.insert(0, ROOT)
os.environ["XDG_CONFIG_HOME"] = tempfile.mkdtemp(prefix="vaanam-fx-")
import gi
gi.require_version("Gtk", "3.0")
from gi.repository import Gtk, Gio, GLib
from vaanam import config
from vaanam.window import VaanamWindow
out = sys.argv[1]; os.makedirs(out, exist_ok=True)
opts = argparse.Namespace(theme=sys.argv[2] if len(sys.argv) > 2 else "nebula", working_directory=os.path.expanduser("~"), execute=None, screenshot=None, delay=3.0, demo=False)
app = Gtk.Application(application_id="net.hd.VaanamFx", flags=Gio.ApplicationFlags.NON_UNIQUE)
def activate(a):
    cfg = config.load(); cfg.set("theme", opts.theme); win = VaanamWindow(app, cfg, opts); win.present(); g = lambda: win._active_group()
    T = GLib.timeout_add
    T(750, lambda: (win.screenshot(out + "/fx-intro.png"), False)[1])
    T(2500, lambda: (g().active.feed_text("clear; ls --color=always /usr | head -5\n"), False)[1])
    T(3500, lambda: (g().active.feed_text("printf '\\a'\n"), False)[1])
    T(3950, lambda: (win.screenshot(out + "/fx-bell.png"), False)[1])
    def burst():
        for i in range(8): win._on_group_typed(g())
        return False
    T(6500, burst); T(6700, lambda: (win.screenshot(out + "/fx-typing.png"), False)[1])
    T(7300, lambda: (app.quit(), False)[1])
app.connect("activate", activate); app.run([])
