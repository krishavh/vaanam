#!/usr/bin/python3
"""Send synthetic GTK key events through the real window: typing must reach the shell, shortcuts must work."""
import os, sys, tempfile, argparse
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__))); sys.path.insert(0, ROOT)
os.environ["XDG_CONFIG_HOME"] = tempfile.mkdtemp(prefix="vaanam-key-")
try:
    import json as _j; os.environ.setdefault("VAANAM_AI_URL", _j.load(open(os.path.expanduser("~/.config/vaanam/config.json")))["ai"]["base_url"])
except Exception: pass
import gi
gi.require_version("Gtk", "3.0"); gi.require_version("Gdk", "3.0")
from gi.repository import Gtk, Gdk, Gio, GLib
from vaanam import config
from vaanam.window import VaanamWindow
opts = argparse.Namespace(theme=None, working_directory=os.path.expanduser("~"), execute=None, screenshot=None, delay=3.0, demo=False)
app = Gtk.Application(application_id="net.hd.VaanamKey", flags=Gio.ApplicationFlags.NON_UNIQUE)
C, S, A = Gdk.ModifierType.CONTROL_MASK, Gdk.ModifierType.SHIFT_MASK, Gdk.ModifierType.MOD1_MASK
results = []; win = None
NP = [0]
def key(keyval, state=0):
    km = Gdk.Keymap.get_for_display(Gdk.Display.get_default()); ok, keys = km.get_entries_for_keyval(keyval)
    for t in (Gdk.EventType.KEY_PRESS, Gdk.EventType.KEY_RELEASE):
        ev = Gdk.Event.new(t); ev.window = win.get_window(); ev.keyval = keyval; ev.state = state; ev.time = Gtk.get_current_event_time()
        ev.hardware_keycode = keys[0].keycode if ok and keys else 0; ev.send_event = True
        seat = Gdk.Display.get_default().get_default_seat(); ev.set_device(seat.get_keyboard())
        Gtk.main_do_event(ev)
def typ(text):
    for ch in text: key(Gdk.unicode_to_keyval(ord(ch)) if ch != "\n" else Gdk.KEY_Return)
def check(name, cond): results.append((name, bool(cond))); print(("PASS " if cond else "FAIL ") + name)
steps = []
def step(ms, fn): steps.append((ms, fn))
def run():
    if not steps:
        bad = [n for n, ok in results if not ok]; print("RESULT", len(results) - len(bad), "of", len(results), "passed", bad); app.quit(); return False
    ms, fn = steps.pop(0)
    def go():
        try: fn()
        except Exception:
            import traceback; traceback.print_exc(); results.append(("exception", False))
        run(); return False
    GLib.timeout_add(ms, go); return False
def activate(a):
    global win
    win = VaanamWindow(app, config.load(), opts); win.present()
    g = lambda: win._active_group()
    step(1800, lambda: typ("echo key_$((40+2))\n"))
    step(900, lambda: check("typing reaches the shell", "key_42" in g().active.get_recent_text(10)))
    step(100, lambda: key(Gdk.KEY_T, C | S))
    step(600, lambda: check("Ctrl+Shift+T new tab", len(win.groups) == 2 and win.topbar.count() == 2))
    step(100, lambda: key(Gdk.KEY_D, C | S))
    step(600, lambda: check("Ctrl+Shift+D split right", len(g().panes()) == 2))
    step(100, lambda: key(Gdk.KEY_E, C | S))
    step(600, lambda: check("Ctrl+Shift+E split down", len(g().panes()) == 3))
    step(100, lambda: key(Gdk.KEY_W, C | S))
    step(600, lambda: check("Ctrl+Shift+W close pane", len(g().panes()) == 2))
    step(100, lambda: key(Gdk.KEY_Page_Up, C))
    step(400, lambda: check("Ctrl+PageUp previous tab", win._active_tab == 0))
    step(100, lambda: key(Gdk.KEY_2, A))
    step(400, lambda: check("Alt+2 tab 2", win._active_tab == 1))
    step(100, lambda: (NP.__setitem__(0, win._theme.name), key(Gdk.KEY_Y, C | S)))
    step(900, lambda: check("Ctrl+Shift+Y next theme", win._theme.name != NP[0]))
    step(100, lambda: key(Gdk.KEY_H, C | S))
    step(500, lambda: check("Ctrl+Shift+H hides HUD", not win.hud_revealer.get_reveal_child()))
    step(100, lambda: key(Gdk.KEY_plus, C))
    step(300, lambda: check("Ctrl++ zoom in", win._font_scale > 1.0))
    step(100, lambda: key(Gdk.KEY_0, C))
    step(300, lambda: check("Ctrl+0 zoom reset", abs(win._font_scale - 1.0) < 1e-6))
    step(100, lambda: key(Gdk.KEY_F1))
    step(600, lambda: check("F1 opens the shortcuts overlay", win.shortcuts is not None and win.shortcuts.is_open()))
    step(100, lambda: check("overlay lists the shortcuts", len(win.shortcuts.visible_ids()) >= 30))
    step(100, lambda: typ("split"))
    step(500, lambda: check("overlay filter 'split'", win.shortcuts.visible_ids() == ["split-right", "split-down"]) or print("  ids:", win.shortcuts.visible_ids()))
    step(100, lambda: win.screenshot(os.path.join(ROOT, "shots", "keys-filter.png")))
    step(100, lambda: key(Gdk.KEY_Escape))
    step(500, lambda: check("Esc closes the overlay", not win.shortcuts.is_open()))
    step(100, lambda: key(Gdk.KEY_question, C | S))
    step(700, lambda: check("Ctrl+Shift+/ opens the overlay", win.shortcuts.is_open()))
    step(300, lambda: win.screenshot(os.path.join(ROOT, "shots", "keys.png")))
    step(100, lambda: key(Gdk.KEY_question, C | S))
    step(500, lambda: check("Ctrl+Shift+/ closes it again", not win.shortcuts.is_open()))
    step(100, lambda: typ("echo after_$((1+1))\n"))
    step(700, lambda: check("typing reaches the shell after the overlay", "after_2" in g().active.get_recent_text(10)))
    step(100, lambda: typ("shortcuts"))
    step(500, lambda: key(Gdk.KEY_Return))
    step(1000, lambda: check("typing 'shortcuts' + Enter opens the overlay", win.shortcuts.is_open()) or print("  line:", repr(g().active.get_recent_text(3)[-160:])))
    step(100, lambda: key(Gdk.KEY_Escape))
    step(400, lambda: typ("how do i split"))
    step(500, lambda: key(Gdk.KEY_Return))
    step(1000, lambda: check("'how do i split' opens the overlay on split", win.shortcuts.is_open() and win.shortcuts.visible_ids() == ["split-right", "split-down"]) or print("  ids:", win.shortcuts.visible_ids()))
    step(100, lambda: key(Gdk.KEY_Escape))
    step(400, lambda: check("overlay closed again", not win.shortcuts.is_open()))
    step(100, lambda: key(Gdk.KEY_P, C | S))
    step(500, lambda: check("Ctrl+Shift+P opens palette", win.palette.is_open()))
    step(100, lambda: typ("split d"))
    step(400, lambda: key(Gdk.KEY_Return))
    step(700, lambda: check("palette runs 'Split Down' and closes", (not win.palette.is_open()) and len(g().panes()) == 3))
    step(100, lambda: key(Gdk.KEY_space, C | S))
    step(400, lambda: check("Ctrl+Shift+Space opens AI palette", win.palette.is_open()))
    step(100, lambda: typ("print the current date in ISO format\n"))
    step(7000, lambda: key(Gdk.KEY_Return))
    step(700, lambda: check("AI command inserted into the terminal", (not win.palette.is_open()) and "date" in g().active.get_recent_text(5)))
    step(100, lambda: print("  inserted line:", repr(g().active.get_recent_text(2)[-120:])))
    step(100, lambda: key(Gdk.KEY_c, C))
    step(300, lambda: key(Gdk.KEY_Escape))
    step(100, lambda: key(Gdk.KEY_F11))
    step(900, lambda: check("F11 fullscreen", bool(win.get_window().get_state() & Gdk.WindowState.FULLSCREEN)))
    step(100, lambda: key(Gdk.KEY_F11))
    step(900, lambda: (g().active.focus(), NP.__setitem__(0, len(g().panes()))))
    step(200, lambda: key(Gdk.KEY_u, C))
    step(300, lambda: typ("exit\n"))
    step(1500, lambda: check("exit closes the pane", len(g().panes()) == NP[0] - 1) or print("  panes before/after:", NP[0], len(g().panes())))
    run()
app.connect("activate", activate); app.run([])
