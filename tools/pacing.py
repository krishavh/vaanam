#!/usr/bin/python3
"""Measure backdrop animation pacing: frame intervals, animation rate, phase step, jitter."""
import os
import sys
import time
import math
import tempfile
import argparse
import statistics

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, ROOT)
os.environ["XDG_CONFIG_HOME"] = tempfile.mkdtemp(prefix="vaanam-pace-")
os.environ["HISTFILE"] = "/dev/null"

import gi

gi.require_version("Gtk", "3.0")
gi.require_version("Gdk", "3.0")

from gi.repository import Gtk, Gio, GLib

from vaanam import config
from vaanam.window import VaanamWindow


def parse_args():
    ap = argparse.ArgumentParser(description="Measure backdrop animation pacing.")
    ap.add_argument("--theme", default="aurora")
    ap.add_argument("--idle", type=float, default=8.0)
    ap.add_argument("--typing", type=float, default=8.0)
    ap.add_argument("--after", type=float, default=6.0)
    return ap.parse_args()


ARGS = parse_args()

opts = argparse.Namespace(
    theme=ARGS.theme,
    working_directory=os.path.expanduser("~"),
    execute=None,
    screenshot=None,
    delay=3.0,
    demo=False,
)

app = Gtk.Application(application_id="net.hd.VaanamPace", flags=Gio.ApplicationFlags.NON_UNIQUE)

STATE = {
    "win": None,
    "phase": None,       # list of records for the current phase
    "recording": False,
    "phases": [],        # list of (name, records)
    "flag": False,       # set by wrapper, consumed by render handler
    "typing_timer": 0,
    "typing_active": False,
    "pane": None,
}


def _record():
    win = STATE["win"]
    if win is None or not STATE["recording"] or STATE["phase"] is None:
        return
    try:
        t = time.monotonic()
        bt = float(getattr(win.bg, "_time", 0.0))
        en = float(getattr(win.bg, "_energy_shown", 0.0))
        STATE["phase"].append((t, bt, en))
    except Exception as exc:
        print("vaanam-pace: record: %s" % exc, file=sys.stderr)
    STATE["flag"] = True


def _install_hooks(win):
    orig = getattr(win.bg, "_render_impl", None)
    if orig is not None:
        def wrapped(*a, **kw):
            res = orig(*a, **kw)
            _record()
            return res
        try:
            win.bg._render_impl = wrapped
        except Exception as exc:
            print("vaanam-pace: wrap: %s" % exc, file=sys.stderr)

    def on_render(widget, cr):
        if not STATE["flag"]:
            _record()
        STATE["flag"] = False
        return False

    try:
        win.bg.connect("render", on_render)
    except Exception as exc:
        print("vaanam-pace: connect render: %s" % exc, file=sys.stderr)


def _info():
    win = STATE["win"]
    print("INFO focused=%s fps_attr=%s" % (
        getattr(win, "_focused", None),
        getattr(win.bg, "_fps", None),
    ), flush=True)


def _active_pane():
    win = STATE["win"]
    try:
        grp = win._active_group()
        return grp.active
    except Exception:
        return None


def _typing_tick():
    if not STATE["typing_active"]:
        return False
    pane = STATE["pane"]
    if pane is None:
        pane = _active_pane()
        STATE["pane"] = pane
    if pane is not None:
        try:
            pane.feed_input("x")
        except Exception as exc:
            print("vaanam-pace: feed_input: %s" % exc, file=sys.stderr)
    return True


def _start_typing():
    STATE["typing_active"] = True
    STATE["pane"] = _active_pane()
    STATE["typing_timer"] = GLib.timeout_add(110, _typing_tick)


def _stop_typing():
    STATE["typing_active"] = False
    if STATE["typing_timer"]:
        try:
            GLib.source_remove(STATE["typing_timer"])
        except Exception:
            pass
        STATE["typing_timer"] = 0
    pane = STATE["pane"] or _active_pane()
    if pane is not None:
        try:
            pane.feed_input("\x15")
        except Exception as exc:
            print("vaanam-pace: ctrl-u: %s" % exc, file=sys.stderr)


def _begin_phase(name, duration_ms):
    recs = []
    STATE["phases"].append((name, recs))
    STATE["phase"] = recs
    STATE["recording"] = True
    _info()
    GLib.timeout_add(int(duration_ms), lambda: _end_phase(name, duration_ms))


def _end_phase(name, duration_ms):
    STATE["recording"] = False
    if name == "typing":
        _stop_typing()
    STATE["phase"] = None
    return False


def _run_phases():
    # warmup: 5 s, not recorded
    _info()
    GLib.timeout_add(5000, lambda: _start_idle())

    def _start_idle():
        _begin_phase("idle", int(ARGS.idle * 1000))
        GLib.timeout_add(int(ARGS.idle * 1000), lambda: _start_typing_phase())
        return False

    def _start_typing_phase():
        _begin_phase("typing", int(ARGS.typing * 1000))
        _start_typing()
        GLib.timeout_add(int(ARGS.typing * 1000), lambda: _start_after())
        return False

    def _start_after():
        _begin_phase("after", int(ARGS.after * 1000))
        GLib.timeout_add(int(ARGS.after * 1000), lambda: _finish())
        return False

    def _finish():
        STATE["recording"] = False
        STATE["phase"] = None
        _report()
        app.quit()
        return False

    return False


def _stats(recs):
    n = len(recs)
    if n < 3:
        return None
    dts = []
    rates = []
    steps = []
    energies = []
    for i in range(1, n):
        t0, b0, e0 = recs[i - 1]
        t1, b1, e1 = recs[i]
        dt = t1 - t0
        if dt > 0:
            dts.append(dt)
            rates.append((b1 - b0) / dt)
        energies.append(e1)
        steps.append(abs((b1 * (1.0 + 0.6 * e1)) - (b0 * (1.0 + 0.6 * e0))))
    if not dts:
        return None
    dts_sorted = sorted(dts)
    p50 = dts_sorted[len(dts_sorted) // 2]
    p95 = dts_sorted[min(len(dts_sorted) - 1, int(len(dts_sorted) * 0.95))]
    mx = max(dts)
    late = sum(1 for d in dts if d > 1.5 * p50) if p50 > 0 else 0
    jitter = statistics.pstdev(dts) if len(dts) > 1 else 0.0
    rmin = min(rates) if rates else 0.0
    rmean = (sum(rates) / len(rates)) if rates else 0.0
    rmax = max(rates) if rates else 0.0
    emax = max(energies) if energies else 0.0
    step_max = max(steps) if steps else 0.0
    jerk = 0.0
    for i in range(1, len(rates)):
        d = abs(rates[i] - rates[i - 1])
        if d > jerk:
            jerk = d
    fps = (n - 1) / (recs[-1][0] - recs[0][0]) if recs[-1][0] > recs[0][0] else 0.0
    return {
        "frames": n,
        "fps": fps,
        "p50": p50,
        "p95": p95,
        "max": mx,
        "late": late,
        "jitter": jitter,
        "rmin": rmin,
        "rmean": rmean,
        "rmax": rmax,
        "emax": emax,
        "step_max": step_max,
        "jerk": jerk,
    }


def _report():
    total = 0
    worst_dt = 0.0
    worst_step = 0.0
    worst_late = 0
    for name, recs in STATE["phases"]:
        total += len(recs)
        st = _stats(recs)
        if st is None:
            print("PHASE %s frames=%d (too few)" % (name, len(recs)), flush=True)
            continue
        worst_dt = max(worst_dt, st["max"])
        worst_step = max(worst_step, st["step_max"])
        worst_late = max(worst_late, st["late"])
        print(
            "PHASE %s frames=%d fps=%.1f dt_ms p50=%.1f p95=%.1f max=%.1f late=%d jitter_ms=%.1f "
            "rate min=%.2f mean=%.2f max=%.2f energy max=%.2f phase_step_max=%.3f rate_jerk_max=%.3f" % (
                name, st["frames"], st["fps"],
                st["p50"] * 1000.0, st["p95"] * 1000.0, st["max"] * 1000.0,
                st["late"], st["jitter"] * 1000.0,
                st["rmin"], st["rmean"], st["rmax"],
                st["emax"], st["step_max"], st["jerk"],
            ),
            flush=True,
        )
    print("RESULT pacing frames=%d worst_dt_ms=%.1f worst_phase_step=%.3f worst_late=%d" % (
        total, worst_dt * 1000.0, worst_step, worst_late,
    ), flush=True)


def activate(a):
    cfg = config.load()
    cfg.set("theme", ARGS.theme)
    win = VaanamWindow(app, cfg, opts)
    STATE["win"] = win
    win.present()
    _install_hooks(win)
    GLib.timeout_add(500, _run_phases)
    GLib.timeout_add_seconds(60, lambda: (app.quit(), False)[1])


app.connect("activate", activate)
app.run([])
