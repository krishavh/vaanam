#!/usr/bin/python3
"""Scripted test of ghost text and plain-English requests in the real app.
usage: ghosttest.py OUTDIR"""
import os
import sys
import time
import tempfile
import argparse
import shutil

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, ROOT)

OUT = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else "/tmp/vaanam-ghost"
os.makedirs(OUT, exist_ok=True)

H = tempfile.mkdtemp(prefix="vaanam-ghost-")
os.makedirs(H + "/.ssh", exist_ok=True)
os.makedirs(H + "/.config/vaanam", exist_ok=True)
os.makedirs(H + "/work", exist_ok=True)
os.makedirs(H + "/bin", exist_ok=True)

# fake npm first in PATH so the codex recipe picks npm
npm = H + "/bin/npm"
with open(npm, "w") as f:
    f.write("#!/bin/sh\nexit 0\n")
os.chmod(npm, 0o755)

# history file the shell will read
hist = H + "/.bash_history"
with open(hist, "w") as f:
    f.write("git status\ngit commit -m \"wip\"\ndocker ps -a\nsystemctl status nginx\nls -la /var/log\n")

# bashrc: prompt + do not write the test history file
with open(H + "/.bashrc", "w") as f:
    f.write(
        "PS1='\\[\\e[1;38;5;121m\\]vaanam\\[\\e[0m\\] "
        "\\[\\e[38;5;111m\\]\\W\\[\\e[0m\\] \\$ '\n"
        "alias ls='ls --color=auto'\n"
        "unset HISTFILE\n"
    )

# config: aurora, no AI, no session restore
import json
with open(H + "/.config/vaanam/config.json", "w") as f:
    json.dump({"theme": "aurora", "ai": {"enabled": False}, "restore_session": False}, f)

os.environ.update(
    HOME=H,
    XDG_CONFIG_HOME=H + "/.config",
    HISTFILE=hist,
    PATH=H + "/bin:" + os.environ.get("PATH", ""),
)
os.chdir(H + "/work")

import gi
gi.require_version("Gtk", "3.0")
gi.require_version("Gdk", "3.0")
from gi.repository import Gtk, Gdk, Gio, GLib

from vaanam import config
from vaanam.window import VaanamWindow
from vaanam import ghost as ghostmod

opts = argparse.Namespace(
    theme="aurora",
    working_directory=H + "/work",
    execute=None,
    screenshot=None,
    delay=3.0,
    demo=False,
)

app = Gtk.Application(application_id="net.hd.VaanamGhost", flags=Gio.ApplicationFlags.NON_UNIQUE)
results = []
S = {}
FALLBACK = False


def check(name, cond, extra=""):
    results.append((name, bool(cond)))
    print(("PASS " if cond else "FAIL ") + name + (("  :: " + str(extra)[:260]) if not cond else ""), flush=True)


def key(win, keyval, state=0):
    seat = Gdk.Display.get_default().get_default_seat()
    kb = seat.get_keyboard()
    for t in (Gdk.EventType.KEY_PRESS, Gdk.EventType.KEY_RELEASE):
        ev = Gdk.Event.new(t)
        ev.window = win.get_window()
        ev.keyval = keyval
        ev.state = state
        ev.time = Gtk.get_current_event_time()
        ev.set_device(kb)
        try:
            km = Gdk.Keymap.get_for_display(Gdk.Display.get_default())
            okk, keys = km.get_entries_for_keyval(keyval)
            if okk and keys:
                ev.hardware_keycode = keys[0].keycode
        except Exception:
            pass
        Gtk.main_do_event(ev)


def pump(ms):
    """Run the main loop for ms milliseconds."""
    ctx = GLib.MainContext.default()
    end = time.monotonic() + ms / 1000.0
    while time.monotonic() < end:
        ctx.iteration(False)
        time.sleep(0.004)


def pane():
    return S["win"]._active_group().active


def ghost_text(p):
    try:
        lab = p.ghost.label
        if lab.get_visible():
            return lab.get_text() or ""
    except Exception:
        pass
    return ""


def rowtext(p):
    try:
        return p.get_recent_text(1)
    except Exception:
        return ""


def _synthetic_key(win, keyval, state=0):
    ev = Gdk.Event.new(Gdk.EventType.KEY_PRESS)
    ev.window = win.get_window()
    ev.keyval = keyval
    ev.state = state
    ev.time = Gtk.get_current_event_time()
    try:
        seat = Gdk.Display.get_default().get_default_seat()
        ev.set_device(seat.get_keyboard())
    except Exception:
        pass
    try:
        km = Gdk.Keymap.get_for_display(Gdk.Display.get_default())
        okk, keys = km.get_entries_for_keyval(keyval)
        if okk and keys:
            ev.hardware_keycode = keys[0].keycode
    except Exception:
        pass
    return ev


def sendkey(win, keyval, state=0, fallback_bytes=None):
    """Send a special key. In FALLBACK mode call ghost.on_key directly and feed bytes if unhandled."""
    global FALLBACK
    p = pane()
    if not FALLBACK:
        key(win, keyval, state)
        return
    ev = _synthetic_key(win, keyval, state)
    handled = False
    try:
        handled = bool(p.ghost.on_key(p.term, ev))
    except Exception:
        handled = False
    if not handled and fallback_bytes:
        try:
            p.ghost.note_external_input()
        except Exception:
            pass
        p.feed_input(fallback_bytes)


def typekeys(win, text):
    """Type text with real key events; fall back to feed_input if keys do not reach the terminal."""
    global FALLBACK
    p = pane()
    if FALLBACK:
        for c in text:
            try:
                p.ghost.note_external_input()
            except Exception:
                pass
            p.feed_input(c)
        return
    for c in text:
        key(win, Gdk.unicode_to_keyval(ord(c)))
    pump(400)
    row = rowtext(p)
    if text not in row:
        FALLBACK = True
        print("NOTE key events do not reach the terminal: using feed_input", flush=True)
        try:
            p.feed_input("\x15")
        except Exception:
            pass
        for c in text:
            try:
                p.ghost.note_external_input()
            except Exception:
                pass
            p.feed_input(c)


def _search_strings(obj, needle, depth=0, seen=None):
    """Recursively search every str inside lists/tuples/dicts for needle."""
    if seen is None:
        seen = set()
    if depth > 8:
        return False
    oid = id(obj)
    if oid in seen:
        return False
    seen.add(oid)
    if isinstance(obj, str):
        return needle in obj
    if isinstance(obj, (list, tuple, set)):
        for x in obj:
            if _search_strings(x, needle, depth + 1, seen):
                return True
        return False
    if isinstance(obj, dict):
        for k, v in obj.items():
            if _search_strings(k, needle, depth + 1, seen):
                return True
            if _search_strings(v, needle, depth + 1, seen):
                return True
        return False
    return False


def engine_has(needle):
    try:
        eng = ghostmod.shared_engine()
        attrs = vars(eng)
    except Exception:
        return False
    for name, val in attrs.items():
        if name.startswith("__"):
            continue
        try:
            if _search_strings(val, needle):
                return True
        except Exception:
            continue
    return False


def _tab_unhandled():
    p = pane()
    ev = _synthetic_key(S["win"], Gdk.KEY_Tab, 0)
    try:
        handled = bool(p.ghost.on_key(p.term, ev))
    except Exception:
        handled = False
    check("ghost: tab without ghost goes to the shell", handled is False, handled)


def activate(a):
    cfg = config.load()
    win = VaanamWindow(app, cfg, opts)
    win.present()
    S["win"] = win

    shot = lambda n: (lambda: win.screenshot(OUT + "/" + n + ".png"))
    steps = []
    step = lambda ms, fn: steps.append((ms, fn))

    def run(i=0):
        if i >= len(steps):
            app.quit()
            return False
        ms, fn = steps[i]

        def go():
            try:
                fn()
            except Exception as exc:
                import traceback
                traceback.print_exc(limit=4)
                check("step %d crashed: %s" % (i, exc), False)
            run(i + 1)
            return False

        GLib.timeout_add(ms, go)
        return False

    # 1. history suggestion
    step(2000, lambda: typekeys(win, "git s"))
    step(600, lambda: (
        check("ghost: history suggestion", ghost_text(pane()).startswith("tatus"), ghost_text(pane())),
        win.screenshot(OUT + "/ghost-1.png"),
    ))

    # 1b. real key event reaches the controller
    step(300, lambda: key(win, Gdk.KEY_Escape))
    step(300, lambda: check("ghost: real key event reaches the controller", ghost_text(pane()) == "", ghost_text(pane())))
    step(300, lambda: sendkey(win, Gdk.KEY_u, Gdk.ModifierType.CONTROL_MASK, "\x15"))
    step(300, lambda: typekeys(win, "git s"))
    step(500, lambda: None)

    # 2. Right accepts
    step(400, lambda: sendkey(win, Gdk.KEY_Right, 0, "\x1b[C"))
    step(400, lambda: check("ghost: right accepts", rowtext(pane()).endswith("git status"), rowtext(pane())))

    # 2b. Tab accepts the whole suggestion
    step(300, lambda: sendkey(win, Gdk.KEY_u, Gdk.ModifierType.CONTROL_MASK, "\x15"))
    step(300, lambda: typekeys(win, "git s"))
    step(500, lambda: None)
    step(300, lambda: sendkey(win, Gdk.KEY_Tab, 0, "\t"))
    step(400, lambda: check(
        "ghost: tab accepts",
        rowtext(pane()).endswith("git status") and "\t" not in rowtext(pane()),
        rowtext(pane()),
    ))

    # 2c. Tab without a ghost goes to the shell
    step(300, lambda: sendkey(win, Gdk.KEY_u, Gdk.ModifierType.CONTROL_MASK, "\x15"))
    step(300, lambda: typekeys(win, "git s"))
    step(500, lambda: None)
    step(300, lambda: sendkey(win, Gdk.KEY_Escape, 0, ""))
    step(300, lambda: _tab_unhandled())

    # 3. command from history
    step(300, lambda: sendkey(win, Gdk.KEY_u, Gdk.ModifierType.CONTROL_MASK, "\x15"))
    step(300, lambda: typekeys(win, "dock"))
    step(500, lambda: check("ghost: command from history", ghost_text(pane()).startswith("er ps -a"), ghost_text(pane())))

    # 4. Escape hides
    step(300, lambda: sendkey(win, Gdk.KEY_Escape, 0, ""))
    step(300, lambda: check("ghost: escape hides", ghost_text(pane()) == "", ghost_text(pane())))
    step(300, lambda: sendkey(win, Gdk.KEY_u, Gdk.ModifierType.CONTROL_MASK, "\x15"))

    # 5. Ctrl+Right takes one word
    step(300, lambda: typekeys(win, "sys"))
    step(500, lambda: (
        check("ghost: command from history (sys)", ghost_text(pane()).startswith("temctl status nginx"), ghost_text(pane())),
        win.screenshot(OUT + "/ghost-3.png"),
    ))
    step(300, lambda: sendkey(win, Gdk.KEY_Right, Gdk.ModifierType.CONTROL_MASK, "\x1b[1;5C"))
    step(400, lambda: check("ghost: ctrl-right takes one word", rowtext(pane()).endswith("systemctl "), rowtext(pane())))
    step(300, lambda: sendkey(win, Gdk.KEY_u, Gdk.ModifierType.CONTROL_MASK, "\x15"))

    # 6. plain-English request: install codex
    step(300, lambda: typekeys(win, "install codex"))
    step(600, lambda: (
        check("nl: hint shown", "npm install -g @openai/codex" in ghost_text(pane()), ghost_text(pane())),
        win.screenshot(OUT + "/ghost-2.png"),
    ))
    step(300, lambda: sendkey(win, Gdk.KEY_Return, Gdk.ModifierType.CONTROL_MASK, "\r"))
    step(600, lambda: check("nl: command inserted", "npm install -g @openai/codex" in rowtext(pane()), rowtext(pane())))
    step(700, lambda: check("nl: not executed", "npm install -g @openai/codex" in rowtext(pane()), rowtext(pane())))
    step(300, lambda: sendkey(win, Gdk.KEY_u, Gdk.ModifierType.CONTROL_MASK, "\x15"))

    # 7. secret safety
    step(300, lambda: typekeys(win, 'read -s -p "Password: " x'))
    step(300, lambda: sendkey(win, Gdk.KEY_Return, 0, "\r"))
    step(600, lambda: typekeys(win, "hunter2secret"))
    step(500, lambda: check("ghost: nothing shown at a password prompt", ghost_text(pane()) == "", ghost_text(pane())))
    step(300, lambda: sendkey(win, Gdk.KEY_Return, 0, "\r"))
    step(500, lambda: check("ghost: password not remembered", not engine_has("hunter2secret"), "hunter2secret found in engine memory"))

    # 8. silent inside another program
    step(300, lambda: typekeys(win, "cat"))
    step(300, lambda: sendkey(win, Gdk.KEY_Return, 0, "\r"))
    step(600, lambda: typekeys(win, "git s"))
    step(500, lambda: check("ghost: silent inside another program", ghost_text(pane()) == "", ghost_text(pane())))
    step(300, lambda: sendkey(win, Gdk.KEY_c, Gdk.ModifierType.CONTROL_MASK, "\x03"))
    step(300, lambda: sendkey(win, Gdk.KEY_u, Gdk.ModifierType.CONTROL_MASK, "\x15"))

    # 9. refresh cost
    step(300, lambda: sendkey(win, Gdk.KEY_Return, 0, "\r"))
    step(500, lambda: sendkey(win, Gdk.KEY_u, Gdk.ModifierType.CONTROL_MASK, "\x15"))
    step(300, lambda: typekeys(win, "git s"))
    step(500, lambda: _cost_check())

    def _cost_check():
        p = pane()
        if ghost_text(p) == "":
            check("ghost: refresh is cheap", False, "no ghost visible before timing")
            return
        try:
            t0 = time.perf_counter()
            for _ in range(200):
                p.ghost._refresh()
            dt = (time.perf_counter() - t0) * 1000.0 / 200.0
            print("INFO refresh_ms=%.3f" % dt, flush=True)
            check("ghost: refresh is cheap", dt < 2.0, "%.3f ms" % dt)
        except Exception as exc:
            check("ghost: refresh is cheap", False, str(exc))

    # 10. done
    step(300, lambda: None)

    run()


def _finish():
    bad = [n for n, okk in results if not okk]
    print("RESULT ghost %d of %d passed" % (len(results) - len(bad), len(results)), flush=True)
    app.quit()
    return False


app.connect("activate", activate)
GLib.timeout_add_seconds(60, lambda: (app.quit(), False)[1])
app.run([])

bad = [n for n, okk in results if not okk]
print("RESULT ghost %d of %d passed" % (len(results) - len(bad), len(results)), flush=True)
shutil.rmtree(H, ignore_errors=True)
sys.exit(len(bad))
