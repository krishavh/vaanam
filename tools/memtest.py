#!/usr/bin/python3
"""Start the app, wait, print memory (anon/PSS) and CPU, run malloc_trim, print again. Args: [seconds] [theme]"""
import os, sys, tempfile, argparse, ctypes, time, resource
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__))); sys.path.insert(0, ROOT)
os.environ["XDG_CONFIG_HOME"] = tempfile.mkdtemp(prefix="vaanam-mem-")
def mem():
    d = {}
    for l in open("/proc/self/smaps_rollup"):
        p = l.split()
        if p[0] in ("Rss:", "Pss:", "Pss_Anon:", "Private_Dirty:"): d[p[0][:-1]] = int(p[1]) // 1024
    return d
def heap():
    tot = {}
    name = ""
    for l in open("/proc/self/smaps"):
        p = l.split()
        if len(p) >= 5 and "-" in p[0] and not p[0].endswith(":"): name = p[5] if len(p) > 5 else "anon"
        elif p[0] == "Private_Dirty:": tot[name] = tot.get(name, 0) + int(p[1])
    top = sorted(tot.items(), key=lambda kv: -kv[1])[:6]
    return ", ".join("%s %dM" % (os.path.basename(k)[:22], v // 1024) for k, v in top)
print("import start", mem())
import gi
gi.require_version("Gtk", "3.0")
from gi.repository import Gtk, Gio, GLib
from vaanam import config
from vaanam.window import VaanamWindow
print("after imports", mem())
secs = float(sys.argv[1]) if len(sys.argv) > 1 else 8
opts = argparse.Namespace(theme=sys.argv[2] if len(sys.argv) > 2 else "aurora", working_directory=os.path.expanduser("~"), execute=None, screenshot=None, delay=3.0, demo=False)
app = Gtk.Application(application_id="net.hd.VaanamMem", flags=Gio.ApplicationFlags.NON_UNIQUE)
def activate(a):
    cfg = config.load(); cfg.set("theme", opts.theme)
    for kv in os.environ.get("VCFG", "").split(","):
        if "=" in kv:
            k, v = kv.split("=", 1); cfg.set(k, {"true": True, "false": False}.get(v, float(v) if v.replace(".", "").isdigit() else v))
    win = VaanamWindow(app, cfg, opts); win.present()
    def report():
        t = resource.getrusage(resource.RUSAGE_SELF); c0 = t.ru_utime + t.ru_stime; t0 = time.time()
        print("running   ", mem(), "|", heap())
        def after():
            t = resource.getrusage(resource.RUSAGE_SELF); print("idle CPU %.1f%%" % (100 * (t.ru_utime + t.ru_stime - c0) / (time.time() - t0)))
            try: ctypes.CDLL("libc.so.6").malloc_trim(0)
            except Exception as e: print("trim failed", e)
            print("after trim", mem(), "|", heap()); app.quit(); return False
        GLib.timeout_add(6000, after); return False
    GLib.timeout_add(int(secs * 1000), report)
app.connect("activate", activate); app.run([])
