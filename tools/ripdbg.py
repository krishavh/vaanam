import os, sys, tempfile, argparse
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__))); sys.path.insert(0, ROOT)
os.environ["XDG_CONFIG_HOME"] = tempfile.mkdtemp(prefix="vaanam-r-")
import gi
gi.require_version("Gtk", "3.0")
from gi.repository import Gtk, Gio, GLib
from vaanam import config
from vaanam.window import VaanamWindow
opts = argparse.Namespace(theme="void", working_directory=os.path.expanduser("~"), execute=None, screenshot=None, delay=3.0, demo=False)
app = Gtk.Application(application_id="net.hd.VaanamR", flags=Gio.ApplicationFlags.NON_UNIQUE)
def activate(a):
    cfg = config.load(); cfg.set("theme", "void"); win = VaanamWindow(app, cfg, opts); win.present(); g = lambda: win._active_group()
    orig = win._on_group_bell
    T = GLib.timeout_add
    g().connect("bell", lambda *a: print("bell signal seen, cursor", win._cursor_norm(g())))
    T(2500, lambda: (g().active.feed_text("printf '\\a'\n"), False)[1])
    T(3500, lambda: (win.bg.ripple(0.4, 0.5, 1.0), print("manual ripple", win.bg._ripples), False)[2])
    T(3900, lambda: (print("state", win.bg._ripples), win.screenshot("shots/fx/rip-manual.png"), False)[2])
    T(4300, lambda: (app.quit(), False)[1])
app.connect("activate", activate); app.run([])
