import os, sys, tempfile, argparse
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__))); sys.path.insert(0, ROOT)
os.environ["XDG_CONFIG_HOME"] = tempfile.mkdtemp(prefix="vaanam-x-")
import gi
gi.require_version("Gtk", "3.0")
from gi.repository import Gtk, Gio, GLib
from vaanam import config
from vaanam.window import VaanamWindow
opts = argparse.Namespace(theme=None, working_directory=os.path.expanduser("~"), execute=None, screenshot=None, delay=3.0, demo=False)
app = Gtk.Application(application_id="net.hd.VaanamX", flags=Gio.ApplicationFlags.NON_UNIQUE)
def activate(a):
    win = VaanamWindow(app, config.load(), opts); win.present(); g = lambda: win._active_group()
    GLib.timeout_add(1500, lambda: (win._split(Gtk.Orientation.HORIZONTAL), False)[1])
    GLib.timeout_add(2500, lambda: (print("panes", len(g().panes())), g().active.feed_text("exit\n"), False)[2])
    GLib.timeout_add(3500, lambda: (print("after exit: panes", len(g().panes())), g().active.feed_text("exit\n"), False)[2])
    GLib.timeout_add(4500, lambda: (print("after 2nd exit: window visible", win.get_visible(), "tabs", len(win.groups)), False)[1])
    GLib.timeout_add(5200, lambda: (app.quit(), False)[1])
app.connect("activate", activate); app.run([])
