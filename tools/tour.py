#!/usr/bin/python3
"""Scripted tour: drive the real window through its features and save a screenshot per step.
usage: tour.py OUTDIR [theme]   (uses a temp config dir so the user's config is untouched)"""
import os, sys, tempfile, argparse
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__))); sys.path.insert(0, ROOT)
os.environ["XDG_CONFIG_HOME"] = tempfile.mkdtemp(prefix="vaanam-tour-")
try:
    import json as _j; os.environ.setdefault("VAANAM_AI_URL", _j.load(open(os.path.expanduser("~/.config/vaanam/config.json")))["ai"]["base_url"])
except Exception: pass
import gi
gi.require_version("Gtk", "3.0"); gi.require_version("Gdk", "3.0")
from gi.repository import Gtk, Gio, GLib
from vaanam import config, themes
from vaanam.window import VaanamWindow

outdir = sys.argv[1]; theme = sys.argv[2] if len(sys.argv) > 2 else "aurora"; os.makedirs(outdir, exist_ok=True)
opts = argparse.Namespace(theme=theme, working_directory=os.path.expanduser("~/projects/vaanam"), execute=None, screenshot=None, delay=3.0, demo=False)
app = Gtk.Application(application_id="net.hd.VaanamTour", flags=Gio.ApplicationFlags.NON_UNIQUE)
steps = []; win = None
def step(delay_ms, fn): steps.append((delay_ms, fn))
def run_next():
    if not steps:
        app.quit(); return False
    delay, fn = steps.pop(0)
    def go():
        try: fn()
        except Exception as e:
            import traceback; traceback.print_exc()
        run_next(); return False
    GLib.timeout_add(delay, go); return False
def shot(name): return lambda: print(name, win.screenshot(os.path.join(outdir, name + ".png")))
def typ(text): return lambda: win._active_group().active.feed_text(text)
def activate(a):
    global win
    cfg = config.load(); win = VaanamWindow(app, cfg, opts); win.present()
    step(1800, typ("clear; git log --oneline --color=always | head -8; ls --color=always\n"))
    step(1500, shot("1-main"))
    step(100, lambda: win._split(Gtk.Orientation.HORIZONTAL))
    step(900, typ("clear; python3 -c \"import this\" | head -12\n"))
    step(300, lambda: win._split(Gtk.Orientation.VERTICAL))
    step(900, typ("clear; df -h | head -8\n"))
    step(1200, shot("2-splits"))
    step(100, lambda: win.new_tab())
    step(900, typ("clear; echo second tab\n"))
    step(900, shot("3-tabs"))
    step(100, lambda: win.open_palette("actions"))
    step(900, shot("4-palette"))
    step(100, lambda: (win.palette.entry.set_text("the") if hasattr(win.palette, "entry") else None))
    step(700, shot("5-palette-filter"))
    step(100, lambda: win.palette.close())
    step(200, lambda: win.open_palette("ai"))
    step(300, lambda: (win.palette.entry.set_text("show the 5 largest files in this folder"), win.palette.entry.emit("activate") ))
    step(6000, shot("6-ai"))
    step(100, lambda: win.palette.close())
    step(200, lambda: win._cycle_tab(-1))
    step(300, lambda: win._explain())
    step(9000, shot("7-explain"))
    step(100, lambda: win.palette.close())
    step(100, lambda: win.toggle_hud())
    step(900, shot("8-nohud"))
    step(100, lambda: win.toggle_hud())
    step(300, lambda: win.open_search())
    step(300, lambda: win.search._entry.set_text("tmpfs"))
    step(700, shot("8b-search"))
    step(100, lambda: win.search.close())
    step(200, lambda: win.toggle_zen())
    step(1000, shot("8c-zen"))
    step(100, lambda: win.toggle_zen())
    for i, name in enumerate(themes.ORDER):
        if name == theme: continue
        step(200, (lambda n: (lambda: win.set_theme(n)))(name))
        step(1900, shot("9-theme-" + name))
    run_next()
app.connect("activate", activate); app.run([])
