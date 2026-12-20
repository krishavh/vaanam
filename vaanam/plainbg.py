"""Plain cairo backdrop: a still gradient sky, used when OpenGL does not work."""

import collections
import math
import os
import sys
import time

import cairo
import gi
gi.require_version("Gtk", "3.0")
from gi.repository import GLib, Gtk

from . import cairoshim


_NEUTRAL = {
    "c1": (0.10, 0.20, 0.30),
    "c2": (0.10, 0.15, 0.25),
    "c3": (0.20, 0.20, 0.30),
    "bg": (0.010, 0.012, 0.020),
    "dim": 0.45,
}


def _mix(a, b, t):
    return (a[0] + (b[0] - a[0]) * t,
            a[1] + (b[1] - a[1]) * t,
            a[2] + (b[2] - a[2]) * t)


def _clamp(v, lo=0.0, hi=1.0):
    return lo if v < lo else hi if v > hi else v


class PlainBackground(Gtk.DrawingArea):
    """The sky as a still gradient, drawn with cairo. Used when OpenGL does not work."""

    def __init__(self):
        super().__init__()
        self.frame_ms = 0.0
        self.frame_log = collections.deque(maxlen=900)
        self._theme = None
        self._opacity = 1.0
        self._corner = 0.0
        self._dim_override = None
        self._daytime_override = None
        self._accent_override = None
        self._visible_hint = True
        self._fps = 30
        self._render_scale = 0.5
        self._paused = False
        self._glass_rects = []
        self._trace = "sky" in (os.environ.get("VAANAM_TRACE") or "").lower().split()
        self._trace_t0 = time.monotonic()
        self._trace_draws = 0
        self._trace_id = 0
        try:
            self.set_has_alpha(True)
        except Exception:
            pass
        self.set_hexpand(True)
        self.set_vexpand(True)
        cairoshim.connect_draw(self, self._on_draw)
        self.connect("destroy", self._on_destroy)
        if self._trace:
            try:
                self._trace_id = GLib.timeout_add(2000, self._trace_tick)
            except Exception as exc:
                print("vaanam: trace plain timer: %s" % exc, file=sys.stderr)

    def __getattr__(self, name):
        if name.startswith("_"):
            raise AttributeError(name)

        def _noop(*args, **kwargs):
            return None

        return _noop

    def _on_destroy(self, widget):
        if self._trace_id:
            try:
                GLib.source_remove(self._trace_id)
            except Exception:
                pass
            self._trace_id = 0

    # public API mirroring ShaderBackground
    def set_theme(self, theme, animate: bool = True) -> None:
        self._theme = theme
        self.queue_draw()

    def add_energy(self, amount: float) -> None:
        pass

    def ripple(self, x: float, y: float, strength: float = 1.0) -> None:
        pass

    def set_cursor(self, x: float, y: float, visible: bool = True) -> None:
        pass

    def set_pointer(self, x: float, y: float) -> None:
        pass

    def set_glass_rects(self, rects) -> None:
        try:
            self._glass_rects = list(rects)[:6]
        except Exception:
            self._glass_rects = []

    def set_corner_radius(self, px: float) -> None:
        try:
            self._corner = max(0.0, float(px))
        except (TypeError, ValueError):
            self._corner = 0.0
        self.queue_draw()

    def set_opacity(self, alpha: float) -> None:
        try:
            a = float(alpha)
        except (TypeError, ValueError):
            return
        self._opacity = max(0.3, min(1.0, a))
        self.queue_draw()

    def set_dim(self, dim) -> None:
        if dim is None:
            self._dim_override = None
        else:
            try:
                self._dim_override = max(0.0, min(1.0, float(dim)))
            except (TypeError, ValueError):
                self._dim_override = None
        self.queue_draw()

    def set_daytime(self, frac) -> None:
        if frac is None:
            self._daytime_override = None
            return
        try:
            self._daytime_override = float(frac) % 1.0
        except (TypeError, ValueError):
            self._daytime_override = None

    def set_accent_override(self, rgb) -> None:
        if rgb is None:
            self._accent_override = None
            return
        try:
            r, g, b = rgb
            self._accent_override = (
                max(0.0, min(1.0, float(r))),
                max(0.0, min(1.0, float(g))),
                max(0.0, min(1.0, float(b))),
            )
        except Exception:
            self._accent_override = None

    def set_visible_hint(self, visible: bool) -> None:
        self._visible_hint = bool(visible)

    def set_fps(self, fps: int) -> None:
        try:
            self._fps = max(5, min(120, int(fps)))
        except (TypeError, ValueError):
            pass

    def set_render_scale(self, scale: float) -> None:
        try:
            self._render_scale = max(0.25, min(1.0, float(scale)))
        except (TypeError, ValueError):
            pass

    def set_paused(self, paused: bool) -> None:
        self._paused = bool(paused)

    def play_intro(self) -> None:
        pass

    # drawing
    def _rounded_rect(self, cr, x, y, w, h, r):
        if r <= 0.0:
            cr.rectangle(x, y, w, h)
            return
        r = min(r, w * 0.5, h * 0.5)
        cr.new_sub_path()
        cr.arc(x + w - r, y + r, r, -math.pi / 2.0, 0.0)
        cr.arc(x + w - r, y + h - r, r, 0.0, math.pi / 2.0)
        cr.arc(x + r, y + h - r, r, math.pi / 2.0, math.pi)
        cr.arc(x + r, y + r, r, math.pi, 3.0 * math.pi / 2.0)
        cr.close_path()

    def _on_draw(self, widget, cr):
        try:
            alloc = widget.get_allocation()
            w = float(alloc.width)
            h = float(alloc.height)
            if w <= 0.0 or h <= 0.0:
                return False
            if self._trace:
                self._trace_draws += 1
            theme = self._theme
            if theme is not None:
                c1 = theme.c1
                c2 = theme.c2
                c3 = theme.c3
                bg = theme.bg
                dim = theme.dim if self._dim_override is None else self._dim_override
            else:
                c1 = _NEUTRAL["c1"]
                c2 = _NEUTRAL["c2"]
                c3 = _NEUTRAL["c3"]
                bg = _NEUTRAL["bg"]
                dim = _NEUTRAL["dim"] if self._dim_override is None else self._dim_override
            try:
                dim = float(dim)
            except (TypeError, ValueError):
                dim = 0.0
            f = max(0.3, min(1.0, 1.0 - 0.5 * dim))
            op = max(0.0, min(1.0, float(self._opacity)))
            cr.save()
            if self._corner > 0.0:
                self._rounded_rect(cr, 0.0, 0.0, w, h, self._corner)
                cr.clip()
            top = _mix(bg, c2, 0.35)
            mid = bg
            bot = _mix(bg, c1, 0.22)
            grad = cairo.LinearGradient(0.0, 0.0, 0.0, h)
            grad.add_color_stop_rgba(0.0, _clamp(top[0] * f), _clamp(top[1] * f),
                                     _clamp(top[2] * f), op)
            grad.add_color_stop_rgba(0.5, _clamp(mid[0] * f), _clamp(mid[1] * f),
                                     _clamp(mid[2] * f), op)
            grad.add_color_stop_rgba(1.0, _clamp(bot[0] * f), _clamp(bot[1] * f),
                                     _clamp(bot[2] * f), op)
            cr.set_source(grad)
            cr.paint()
            gx = w * 0.25
            gy = h * 0.30
            gr = w * 0.55
            rg = cairo.RadialGradient(gx, gy, 0.0, gx, gy, gr)
            rg.add_color_stop_rgba(0.0, _clamp(c1[0] * f), _clamp(c1[1] * f),
                                   _clamp(c1[2] * f), 0.22 * op)
            rg.add_color_stop_rgba(1.0, _clamp(c1[0] * f), _clamp(c1[1] * f),
                                   _clamp(c1[2] * f), 0.0)
            cr.set_source(rg)
            cr.paint()
            gx = w * 0.78
            gy = h * 0.20
            gr = w * 0.40
            rg = cairo.RadialGradient(gx, gy, 0.0, gx, gy, gr)
            rg.add_color_stop_rgba(0.0, _clamp(c3[0] * f), _clamp(c3[1] * f),
                                   _clamp(c3[2] * f), 0.10 * op)
            rg.add_color_stop_rgba(1.0, _clamp(c3[0] * f), _clamp(c3[1] * f),
                                   _clamp(c3[2] * f), 0.0)
            cr.set_source(rg)
            cr.paint()
            cr.restore()
        except Exception as exc:
            print("vaanam: plain backdrop draw: %s" % exc, file=sys.stderr)
        return False

    def _trace_tick(self):
        try:
            t = time.monotonic() - self._trace_t0
            alloc = self.get_allocation()
            print("vaanam: trace plain t=%.1f draws=%d alloc=%dx%d" % (
                t, self._trace_draws, alloc.width, alloc.height), file=sys.stderr)
        except Exception:
            pass
        return True
