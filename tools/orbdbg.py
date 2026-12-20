import os, sys, tempfile, argparse
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__))); sys.path.insert(0, ROOT)
os.environ["XDG_CONFIG_HOME"] = tempfile.mkdtemp(prefix="vaanam-o-")
import gi
gi.require_version("Gtk", "3.0")
from gi.repository import Gtk, Gio, GLib
from vaanam import config
from vaanam.window import VaanamWindow
from vaanam import voice as vm
opts = argparse.Namespace(theme="aurora", working_directory=os.path.expanduser("~"), execute=None, screenshot=None, delay=3.0, demo=False)
app = Gtk.Application(application_id="net.hd.VaanamO", flags=Gio.ApplicationFlags.NON_UNIQUE)
def activate(a):
    cfg = config.load(); cfg.set("voice.speak", False); win = VaanamWindow(app, cfg, opts); win.present()
    T = GLib.timeout_add
    def st(tag):
        o = win.orb; al = o.get_allocation()
        print(tag, "visible", o.get_visible(), "mapped", o.get_mapped(), "alloc", (al.x, al.y, al.width, al.height), "state", getattr(win, "voice", None) and win.voice.state, "parent", type(o.get_parent()).__name__, flush=True)
        return False
    T(2000, lambda: st("start"))
    T(2200, lambda: (win.orb.set_state("listening"), st("after set_state(listening)"))[1])
    T(2300, lambda: [win.orb.push_level(0.1 * i) for i in range(10)] and False)
    T(2900, lambda: (st("0.7s later"), win.screenshot("shots/t2/orb-listening.png"))[0])
    T(3000, lambda: (win.orb.set_state("thinking"), False)[1])
    T(3600, lambda: (st("thinking"), win.screenshot("shots/t2/orb-thinking.png"))[0])
    T(3700, lambda: (win.orb.set_state("idle"), win.orb.set_text("“ping nova one”"), win.orb.show_for(2.0), False)[-1])
    T(4300, lambda: (st("text"), win.screenshot("shots/t2/orb-text.png"))[0])
    T(6500, lambda: st("after show_for end"))
    T(6800, lambda: (app.quit(), False)[1])
app.connect("activate", activate); app.run([])
