import os, sys, tempfile, argparse
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__))); sys.path.insert(0, ROOT)
os.environ["XDG_CONFIG_HOME"] = tempfile.mkdtemp(prefix="vaanam-p-")
import gi
gi.require_version("Gtk", "3.0")
from gi.repository import Gtk, Gio, GLib
from vaanam import config
from vaanam.window import VaanamWindow
opts = argparse.Namespace(theme="sky", working_directory=os.path.expanduser("~"), execute=None, screenshot=None, delay=3.0, demo=False)
app = Gtk.Application(application_id="net.hd.VaanamP", flags=Gio.ApplicationFlags.NON_UNIQUE)
def activate(a):
    win = VaanamWindow(app, config.load(), opts); win.present(); T = GLib.timeout_add
    def st(tag):
        p = win.palette; l = p._list; sel = l.get_selected_row(); rows = l.get_children()
        print(tag, "rows", len(rows), "selected index", rows.index(sel) if sel in rows else None)
        for r in rows[:2]:
            sc = r.get_style_context(); fl = r.get_state_flags()
            bg = sc.get_background_color(sc.get_state()); print("   flags", [f for f in fl.value_names], "ctx-state", sc.get_state().value_names, "bg", round(bg.red, 2), round(bg.green, 2), round(bg.blue, 2), round(bg.alpha, 2), "path", sc.get_path().to_string()[-90:])
        return False
    T(1500, lambda: (win.open_ssh() if sys.argv[1:2] == ["ssh"] else win.open_palette(sys.argv[1] if len(sys.argv) > 1 else "actions"), False)[1])
    q = sys.argv[2] if len(sys.argv) > 2 else ""
    for i in range(1, len(q) + 1):
        T(1900 + 90 * i if "--slow" in sys.argv else 1900, lambda i=i: (win.palette.entry.set_text(q[:i]), False)[1])
    T(3000, lambda: st("open"))
    T(3100, lambda: (win.screenshot("shots/paldbg.png"), False)[1])
    T(3900, lambda: (app.quit(), False)[1])
app.connect("activate", activate); app.run([])
