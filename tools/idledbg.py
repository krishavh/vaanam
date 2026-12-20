import os, sys, tempfile, argparse, time, json
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__))); sys.path.insert(0, ROOT)
real = json.load(open(os.path.expanduser("~/.config/vaanam/config.json"))).get("ai", {}).get("base_url", "")
os.environ["XDG_CONFIG_HOME"] = tempfile.mkdtemp(prefix="vaanam-i-"); os.environ["VAANAM_AI_URL"] = real
import gi
gi.require_version("Gtk", "3.0")
from gi.repository import Gtk, Gio, GLib
from vaanam import config
from vaanam.window import VaanamWindow
opts = argparse.Namespace(theme="aurora", working_directory=os.path.expanduser("~"), execute=None, screenshot=None, delay=3.0, demo=False)
app = Gtk.Application(application_id="net.hd.VaanamI", flags=Gio.ApplicationFlags.NON_UNIQUE)
def activate(a):
    cfg = config.load(); win = VaanamWindow(app, cfg, opts); win.present(); t0 = time.time(); worst = [0.0]; phase = ["before"]
    def probe():
        t = time.time()
        def got():
            d = time.time() - t
            if d > 0.25: print("  idle callback late by %.2f s in phase %s at t=%.1f" % (d, phase[0], time.time() - t0), flush=True)
            worst[0] = max(worst[0], d); return False
        GLib.idle_add(got); return True
    GLib.timeout_add(100, probe)
    GLib.timeout_add(3000, lambda: (phase.__setitem__(0, "ai-open"), win.run_intent({"intent": "ask", "text": "Pinged out for one"}), False)[-1])
    GLib.timeout_add(9000, lambda: (print("palette open:", win.palette.is_open(), "worst idle delay so far %.2f" % worst[0]), phase.__setitem__(0, "closed"), win.palette.close(), False)[-1])
    GLib.timeout_add(12000, lambda: (print("worst idle delay overall %.2f" % worst[0]), app.quit(), False)[-1])
app.connect("activate", activate); app.run([])
