#!/usr/bin/python3
"""Show one scene alone (no glass, no dim) and save a PNG. usage: sceneshot.py OUT.png THEME [delay] [energy]"""
import os, sys
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__))); sys.path.insert(0, ROOT)
import gi
gi.require_version("Gtk", "3.0")
from gi.repository import Gtk, GLib
import cairo
from vaanam import themes, cairoshim
from vaanam.shaderbg import ShaderBackground
out, theme = sys.argv[1], themes.get(sys.argv[2]); delay = float(sys.argv[3]) if len(sys.argv) > 3 else 2.5
energy = float(sys.argv[4]) if len(sys.argv) > 4 else 0.0
win = Gtk.Window(title="scene"); win.set_default_size(1280, 720); win.set_decorated(False)
bg = ShaderBackground(os.path.join(ROOT, "vaanam", "shaders")); bg.set_theme(theme, animate=False); bg.set_dim(0.0); bg.set_corner_radius(0)
if len(sys.argv) > 5 and hasattr(bg, "set_daytime"): bg.set_daytime(float(sys.argv[5]))
bg.set_cursor(0.5, 0.5, False); win.add(bg)
def shot():
    w, h = bg.get_allocated_width(), bg.get_allocated_height()
    s = cairo.ImageSurface(cairo.FORMAT_ARGB32, w, h); cr = cairo.Context(s)
    cairoshim.draw_widget(bg, cr); s.write_to_png(out); print("saved", out, w, h, "frame_ms", round(bg.frame_ms, 2)); Gtk.main_quit(); return False
if energy: GLib.timeout_add(200, lambda: (bg.add_energy(energy), True)[1])
win.connect("destroy", Gtk.main_quit); win.show_all(); GLib.timeout_add(int(delay * 1000), shot); Gtk.main()
