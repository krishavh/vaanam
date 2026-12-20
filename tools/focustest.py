#!/usr/bin/python3
"""Scripted test of focus mode in the real window.
usage: focustest.py OUTDIR"""
import os, sys, tempfile, argparse, shutil, time, json
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__))); sys.path.insert(0, ROOT)
OUT = os.path.abspath(sys.argv[1]); os.makedirs(OUT, exist_ok=True)
H = tempfile.mkdtemp(prefix="vaanam-focus-")
os.makedirs(H + "/.config/vaanam", exist_ok=True)
os.makedirs(H + "/.local/share", exist_ok=True)
os.makedirs(H + "/.cache", exist_ok=True)
os.makedirs(H + "/work", exist_ok=True)
open(H + "/.bashrc", "w").write("PS1='\\[\\e[1;38;5;121m\\]vaanam\\[\\e[0m\\] \\[\\e[38;5;111m\\]\\W\\[\\e[0m\\] \\$ '\nalias ls='ls --color=auto'\n")
json.dump({"theme": "aurora", "ai": {"enabled": False}, "restore_session": False, "hud": True,
           "voice": {"speak": False},
           "focus": {"time_scale": 60, "sprint_minutes": 15, "break_minutes": 5,
                     "speak": False, "notify": False, "sound": "off"}},
          open(H + "/.config/vaanam/config.json", "w"))
os.environ.update(HOME=H, XDG_CONFIG_HOME=H + "/.config", XDG_DATA_HOME=H + "/.local/share",
                  XDG_CACHE_HOME=H + "/.cache", HISTFILE="/dev/null")
os.chdir(H + "/work")


class Tee:
    def __init__(self, orig):
        self.orig = orig
        self.buf = ""
        self.lines = []

    def write(self, s):
        try:
            self.orig.write(s)
        except Exception:
            pass
        self.buf += s
        while "\n" in self.buf:
            line, self.buf = self.buf.split("\n", 1)
            self.lines.append(line)
        return len(s)

    def flush(self):
        try:
            self.orig.flush()
        except Exception:
            pass

    def isatty(self):
        return False

    def fileno(self):
        return self.orig.fileno()


TEE = Tee(sys.stderr)
sys.stderr = TEE

import gi
gi.require_version("Gtk", "3.0"); gi.require_version("Gdk", "3.0")
from gi.repository import Gtk, Gdk, Gio, GLib
from vaanam import config
from vaanam.window import VaanamWindow

opts = argparse.Namespace(theme="aurora", working_directory=H + "/work", execute=None,
                          screenshot=None, delay=3.0, demo=False)
app = Gtk.Application(application_id="net.hd.VaanamFocus", flags=Gio.ApplicationFlags.NON_UNIQUE)
results = []
S = {}


def check(name, cond, extra=""):
    results.append((name, bool(cond)))
    print(("PASS " if cond else "FAIL ") + name + (("  :: " + str(extra)[:260]) if not cond else ""), flush=True)


def key(win, keyval, state=0):
    seat = Gdk.Display.get_default().get_default_seat(); kb = seat.get_keyboard()
    for t in (Gdk.EventType.KEY_PRESS, Gdk.EventType.KEY_RELEASE):
        ev = Gdk.Event.new(t); ev.window = win.get_window(); ev.keyval = keyval; ev.state = state
        ev.time = Gtk.get_current_event_time(); ev.set_device(kb)
        try:
            km = Gdk.Keymap.get_for_display(Gdk.Display.get_default())
            okk, keys = km.get_entries_for_keyval(keyval)
            if okk and keys:
                ev.hardware_keycode = keys[0].keycode
        except Exception:
            pass
        Gtk.main_do_event(ev)


def poll(cond, timeout_ms, on_result):
    deadline = time.monotonic() + timeout_ms / 1000.0

    def tick():
        try:
            ok = bool(cond())
        except Exception:
            ok = False
        if ok or time.monotonic() >= deadline:
            try:
                on_result(ok)
            except Exception as exc:
                check("poll callback crashed: %s" % exc, False)
            return False
        return True

    GLib.timeout_add(250, tick)


def finish():
    if S.get("done"):
        return
    S["done"] = True
    app.quit()


def activate(a):
    cfg = config.load()
    win = VaanamWindow(app, cfg, opts)
    win.present()
    S["win"] = win

    def shot(n):
        return lambda: win.screenshot(OUT + "/" + n + ".png")

    steps = []

    def step(ms, fn):
        steps.append((ms, fn))

    def run(i=0):
        if i >= len(steps):
            finish(); return False
        ms, fn = steps[i]

        def go():
            delay = None
            try:
                delay = fn()
            except Exception as exc:
                import traceback
                traceback.print_exc(limit=4)
                check("step %d crashed: %s" % (i, exc), False)
            if callable(delay):
                try:
                    delay(lambda: run(i + 1))
                except Exception as exc:
                    check("step %d waiter crashed: %s" % (i, exc), False)
                    run(i + 1)
                return False
            if isinstance(delay, (int, float)):
                def later():
                    run(i + 1); return False
                GLib.timeout_add(int(delay), later)
            else:
                run(i + 1)
            return False

        GLib.timeout_add(ms, go)
        return False

    # 1. off at start
    def s1():
        check("focus: off at start", win.focus.state == "off", win.focus.state)
        check("focus: pill hidden at start", win.focusbar.shape() == "hidden", win.focusbar.shape())
        S["hud_before"] = win._hud_shown()
    step(1500, s1)

    # 2. start a sprint
    step(600, lambda: win.focus_start("write the release notes"))

    def s2b():
        check("focus: sprint running", win.focus.state == "sprint", win.focus.state)
        check("focus: pill shown", win.focusbar.shape() == "pill", win.focusbar.shape())
        check("focus: hud hidden in calm mode", not win._hud_shown(), win._hud_shown())
        check("focus: reactive off", win._reactive() is False, win._reactive())
    step(600, s2b)
    step(1400, shot("focus-pill"))

    # 3. park a thought
    def s3():
        win.focus_jot("email the landlord")
        path = H + "/.local/share/vaanam/parking-lot.md"
        ok = os.path.exists(path)
        text = ""
        mode = 0
        if ok:
            try:
                text = open(path, "r", encoding="utf-8", errors="replace").read()
                mode = os.stat(path).st_mode & 0o777
            except Exception:
                ok = False
        check("focus: thought parked", ok and "email the landlord" in text and mode == 0o600,
              (ok, text[:120], oct(mode)))
    step(400, s3)

    # 4. steps
    def s4():
        win.focus.set_steps(["open the changelog", "list the three big changes", "write one line each"])
        win.focus_next_step()
        cs = win.focus.current_step()
        check("focus: step checked", cs is not None and cs[2] == "list the three big changes" and cs[0] == 2, cs)
    step(400, s4)
    step(400, shot("focus-steps"))

    # 5. Ctrl+Shift+K starts a break
    def s5():
        key(win, Gdk.KEY_K, Gdk.ModifierType.CONTROL_MASK | Gdk.ModifierType.SHIFT_MASK)
    step(300, s5)

    def s5b():
        check("focus: key starts break", win.focus.state == "break", win.focus.state)
        check("focus: break card shown", win.focusbar.shape() == "card", win.focusbar.shape())
    step(600, s5b)
    step(1200, shot("focus-break"))

    # 6. Ctrl+Shift+K ends the break
    def s6():
        key(win, Gdk.KEY_K, Gdk.ModifierType.CONTROL_MASK | Gdk.ModifierType.SHIFT_MASK)
    step(300, s6)

    def s6b():
        check("focus: key ends break", win.focus.state == "sprint", win.focus.state)
    step(600, s6b)

    # 7. sprint runs out into a break by itself
    def s7():
        def waiter(done):
            def on_result(ok):
                check("focus: sprint ends in a break by itself", ok, win.focus.state)
                snap = win.focus.snapshot()
                check("focus: sprint counted", snap["sprints_today"] >= 1, snap)
                done()
            poll(lambda: win.focus.state == "break", 20000, on_result)
        return waiter
    step(300, s7)

    # 8. next sprint starts by itself
    def s8():
        def waiter(done):
            def on_result(ok):
                check("focus: next sprint starts by itself", ok, win.focus.state)
                done()
            poll(lambda: win.focus.state == "sprint", 9000, on_result)
        return waiter
    step(300, s8)

    # 9. where was I
    def s9():
        win.focus.note_command("git status", "/tmp")
        win.focus_where()
        info = win.focus.where_was_i()
        check("focus: where was I", info.get("last_command") == "git status", info)
    step(400, s9)

    # 10. Ctrl+Shift+J opens the input palette
    def s10():
        key(win, Gdk.KEY_J, Gdk.ModifierType.CONTROL_MASK | Gdk.ModifierType.SHIFT_MASK)
    step(300, s10)

    def s10b():
        check("focus: jot palette opens", win.palette.is_open(), win.palette.is_open())
    step(600, s10b)

    def s10c():
        key(win, Gdk.KEY_Escape)
    step(200, s10c)

    def s10d():
        check("focus: jot palette closes on Escape", not win.palette.is_open(), win.palette.is_open())
    step(500, s10d)

    # 10e. goal prompt opens the one-line input palette
    def s10e():
        win.focus_goal_prompt()
    step(300, s10e)

    def s10f():
        check("focus: goal prompt opens input palette",
              win.palette.is_open() and win.palette._mode == "input",
              (win.palette.is_open(), win.palette._mode))
        win.palette.close()
    step(600, s10f)

    def s10g():
        check("focus: goal prompt palette closed", not win.palette.is_open(), win.palette.is_open())
    step(400, s10g)

    # 10h. jot without text opens the input palette; typing and activating stores it
    def s10h():
        win.focus_jot()
    step(300, s10h)

    def s10i():
        check("focus: jot opens input palette",
              win.palette.is_open() and win.palette._mode == "input",
              (win.palette.is_open(), win.palette._mode))
        win.palette.entry.set_text("call the bank")
        win.palette.entry.emit("activate")
    step(600, s10i)

    def s10j():
        check("focus: jot palette closed after submit", not win.palette.is_open(), win.palette.is_open())
        path = H + "/.local/share/vaanam/parking-lot.md"
        text = ""
        try:
            text = open(path, "r", encoding="utf-8", errors="replace").read()
        except Exception:
            pass
        check("focus: jot stored from palette", "call the bank" in text, text[:200])
    step(600, s10j)

    # 11. stop
    step(300, lambda: win.focus_stop())

    def s11():
        def waiter(done):
            def on_result(ok):
                check("focus: stopped", ok and win.focus.state == "off", (ok, win.focus.state))
                check("focus: hud restored", win._hud_shown() == S.get("hud_before"),
                      (win._hud_shown(), S.get("hud_before")))
                check("focus: reactive back", win._reactive() is True, win._reactive())
                done()
            poll(lambda: win.focus.state == "off" and win.focusbar.shape() == "hidden", 1000, on_result)
        return waiter
    step(300, s11)

    # 12. voice intent path
    def s12():
        win.run_intent({"intent": "focus", "op": "start", "text": "ship it"})
        check("focus: intent starts", win.focus.state == "sprint" and win.focus.goal == "ship it",
              (win.focus.state, win.focus.goal))
    step(400, s12)

    def s12b():
        win.run_intent({"intent": "focus", "op": "stop"})
        check("focus: intent stops", win.focus.state == "off", win.focus.state)
    step(600, s12b)

    # 13. stderr check
    def s13():
        bad = []
        for line in TEE.lines:
            if line.startswith("vaanam: GL"):
                continue
            if line.startswith("vaanam:") or "Traceback" in line:
                bad.append(line)
        check("focus: no stderr errors", not bad, bad[:5])
    step(600, s13)

    run()


def hard_stop():
    if S.get("done"):
        return False
    check("focus: hard stop (90 s)", False, "timeout")
    finish()
    return False


GLib.timeout_add(90000, hard_stop)
app.connect("activate", activate)
app.run([])
bad = [n for n, okk in results if not okk]
print("RESULT focus %d of %d" % (len(results) - len(bad), len(results)), flush=True)
shutil.rmtree(H, ignore_errors=True)
sys.exit(len(bad))
