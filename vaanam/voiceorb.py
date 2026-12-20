"""VoiceOrb: floating microphone indicator pill drawn with cairo."""

import collections
import math
import sys
import time

import cairo
import gi

gi.require_version("Gtk", "3.0")
gi.require_version("Gdk", "3.0")
gi.require_version("Pango", "1.0")

from gi.repository import Gdk, GLib, Gtk, Pango

from . import cairoshim, themes
from . import platform as _platform


class VoiceOrb(Gtk.DrawingArea):
    """Floating pill showing microphone state, level waveform and transcript text."""

    def __init__(self, theme):
        Gtk.DrawingArea.__init__(self)
        self.set_size_request(460, 64)
        self.set_halign(Gtk.Align.CENTER)
        self.set_valign(Gtk.Align.END)
        self.set_margin_bottom(78)
        self.set_no_show_all(True)
        self.hide()

        self._theme = theme
        self._accent = themes.hex_to_rgb(theme.accent)
        self._fg = themes.hex_to_rgb(theme.fg)

        self._state = "idle"
        self._text = ""
        self._levels = collections.deque(maxlen=48)
        self._level = 0.0
        self._phase = 0.0
        self._last_tick = time.monotonic()

        self._anim_id = 0
        self._hide_id = 0
        self._deadline = 0.0

        cairoshim.connect_draw(self, self._on_draw)
        self.connect("hide", self._on_hide)
        self.connect("destroy", self._on_destroy)

    # -- public API ----------------------------------------------------

    def set_theme(self, theme):
        self._theme = theme
        self._accent = themes.hex_to_rgb(theme.accent)
        self._fg = themes.hex_to_rgb(theme.fg)
        self.queue_draw()

    def set_state(self, state):
        if state not in ("listening", "thinking", "speaking", "error", "idle"):
            state = "idle"
        self._state = state
        if state == "idle":
            self._stop_anim()
            if not self._text:
                self._schedule_hide(0.4)
            self.queue_draw()
            return
        if state == "error":
            self.show()
            self._start_anim()
            if not self._text:
                self._schedule_hide(0.4)
            self.queue_draw()
            return
        self._deadline = 0.0
        self.show()
        self._start_anim()
        self.queue_draw()

    def push_level(self, level):
        try:
            level = float(level)
        except Exception:
            level = 0.0
        level = max(0.0, min(1.0, level))
        self._levels.append(level)
        self._level = 0.6 * self._level + 0.4 * level
        self.queue_draw()

    def set_text(self, text):
        self._text = text or ""
        self.queue_draw()

    def show_for(self, seconds):
        if self._hide_id:
            GLib.source_remove(self._hide_id)
            self._hide_id = 0
        try:
            seconds = float(seconds)
        except Exception:
            seconds = 0.0
        if seconds <= 0:
            self._deadline = 0.0
            self._maybe_hide()
            return
        self._deadline = time.monotonic() + seconds
        self._hide_id = GLib.timeout_add(int(seconds * 1000), self._maybe_hide)

    # -- timers --------------------------------------------------------

    def _start_anim(self):
        if self._anim_id:
            return
        self._last_tick = time.monotonic()
        self._anim_id = GLib.timeout_add(33, self._on_anim_tick)

    def _stop_anim(self):
        if self._anim_id:
            GLib.source_remove(self._anim_id)
            self._anim_id = 0

    def _on_anim_tick(self):
        if not self.get_visible():
            self._anim_id = 0
            return False
        now = time.monotonic()
        self._phase += now - self._last_tick
        self._last_tick = now
        self.queue_draw()
        return True

    def _schedule_hide(self, seconds):
        if self._hide_id:
            GLib.source_remove(self._hide_id)
            self._hide_id = 0
        self._hide_id = GLib.timeout_add(int(seconds * 1000), self._maybe_hide)

    def _maybe_hide(self):
        self._hide_id = 0
        if self._state not in ("idle", "error"):
            return False
        now = time.monotonic()
        if self._deadline and now < self._deadline:
            delay = int((self._deadline - now) * 1000) + 1
            self._hide_id = GLib.timeout_add(max(1, delay), self._maybe_hide)
            return False
        self._text = ""
        self._stop_anim()
        self.hide()
        return False

    def _on_hide(self, *_args):
        self._stop_anim()

    def _on_destroy(self, *_args):
        self._stop_anim()
        if self._hide_id:
            GLib.source_remove(self._hide_id)
            self._hide_id = 0

    # -- drawing -------------------------------------------------------

    def _on_draw(self, widget, cr):
        w = widget.get_allocated_width()
        h = widget.get_allocated_height()
        if w <= 0 or h <= 0:
            return False

        self._draw_pill(cr, w, h)
        self._draw_orb(cr, w, h)
        self._draw_middle(cr, w, h)
        return False

    def _draw_pill(self, cr, w, h):
        pad = 10.0
        px, py = pad, pad
        pw, ph = w - 2.0 * pad, h - 2.0 * pad
        pr = ph / 2.0
        ar, ag, ab = self._accent

        for alpha, lw in ((0.10, 2.0), (0.05, 5.0), (0.025, 9.0)):
            cr.set_source_rgba(ar, ag, ab, alpha)
            cr.set_line_width(lw)
            self._rounded_rect(cr, px, py, pw, ph, pr)
            cr.stroke()

        cr.set_source_rgba(9.0 / 255.0, 11.0 / 255.0, 19.0 / 255.0, 0.92)
        self._rounded_rect(cr, px, py, pw, ph, pr)
        cr.fill()

        cr.set_source_rgba(1.0, 1.0, 1.0, 0.12)
        cr.set_line_width(1.0)
        self._rounded_rect(cr, px + 0.5, py + 0.5, pw - 1.0, ph - 1.0, pr - 0.5)
        cr.stroke()

    def _draw_orb(self, cr, w, h):
        cx, cy = 36.0, h / 2.0
        r = 16.0 + 5.0 * self._level

        if self._state == "error":
            rgb = (1.0, 0x6b / 255.0, 0x6b / 255.0)
            alpha = 1.0
        elif self._state == "speaking":
            rgb = self._fg
            alpha = 0.6 + 0.4 * math.sin(self._phase * 2.0)
        elif self._state == "idle":
            rgb = self._accent
            alpha = 0.5
        else:
            rgb = self._accent
            alpha = 1.0

        grad = cairo.RadialGradient(cx, cy, 0.0, cx, cy, r * 1.6)
        grad.add_color_stop_rgba(0.0, rgb[0], rgb[1], rgb[2], 0.95 * alpha)
        grad.add_color_stop_rgba(1.0, rgb[0], rgb[1], rgb[2], 0.0)
        cr.set_source(grad)
        cr.arc(cx, cy, r * 1.6, 0.0, 2.0 * math.pi)
        cr.fill()

        cr.set_source_rgba(rgb[0], rgb[1], rgb[2], alpha)
        cr.arc(cx, cy, 7.0, 0.0, 2.0 * math.pi)
        cr.fill()

        if self._state == "thinking":
            angle = self._phase * 2.0 * math.pi
            cr.set_source_rgba(rgb[0], rgb[1], rgb[2], 0.9)
            cr.set_line_width(2.0)
            cr.arc(cx, cy, 20.0, angle, angle + math.pi / 2.0)
            cr.stroke()

    def _draw_middle(self, cr, w, h):
        if self._text and self._state != "listening":
            self._draw_text(cr, w, h)
            return

        x0 = 64.0
        x1 = w - 150.0
        if x1 <= x0:
            return
        cy = h / 2.0

        if self._state == "thinking":
            self._draw_thinking_bars(cr, x0, x1, cy)
        else:
            self._draw_level_bars(cr, x0, x1, cy)

        self._draw_state_label(cr, w, h)

    def _draw_level_bars(self, cr, x0, x1, cy):
        n = len(self._levels)
        if n == 0:
            return
        bar_w = 3.0
        gap = 4.0
        step = bar_w + gap
        total = n * step - gap
        start = x1 - total
        if start < x0:
            start = x0
        ar, ag, ab = self._accent
        for i, lv in enumerate(self._levels):
            x = start + i * step
            bh = 4.0 + lv * 22.0
            alpha = 0.35 + 0.65 * lv
            cr.set_source_rgba(ar, ag, ab, alpha)
            self._rounded_rect(cr, x, cy - bh / 2.0, bar_w, bh, bar_w / 2.0)
            cr.fill()

    def _draw_thinking_bars(self, cr, x0, x1, cy):
        bar_w = 3.0
        gap = 4.0
        step = bar_w + gap
        n = int((x1 - x0) / step)
        if n <= 0:
            return
        ar, ag, ab = self._accent
        t = self._phase * 2.0
        for i in range(n):
            x = x0 + i * step
            amp = 6.0 * abs(math.sin(t + i * 0.35))
            bh = 4.0 + amp
            if bh > 26.0:
                bh = 26.0
            alpha = 0.35 + 0.65 * (amp / 6.0)
            cr.set_source_rgba(ar, ag, ab, alpha)
            self._rounded_rect(cr, x, cy - bh / 2.0, bar_w, bh, bar_w / 2.0)
            cr.fill()

    @staticmethod
    def _font(spec):
        try:
            return _platform.ui_font(spec)
        except Exception:
            return spec

    def _draw_text(self, cr, w, h):
        layout = self.create_pango_layout(self._text)
        layout.set_font_description(Pango.FontDescription.from_string(self._font("Ubuntu Sans 12")))
        max_w = w - 62.0 - 30.0
        if max_w < 1.0:
            max_w = 1.0
        layout.set_width(int(max_w * Pango.SCALE))
        layout.set_ellipsize(Pango.EllipsizeMode.END)
        layout.set_single_paragraph_mode(True)
        _, lh = layout.get_pixel_size()
        cr.set_source_rgba(self._fg[0], self._fg[1], self._fg[2], 1.0)
        cr.move_to(62.0, (h - lh) / 2.0)
        cairoshim.show_layout(cr, layout)

    def _draw_state_label(self, cr, w, h):
        labels = {
            "listening": "L I S T E N I N G",
            "thinking": "T H I N K I N G",
            "speaking": "S P E A K I N G",
            "error": "E R R O R",
        }
        text = labels.get(self._state)
        if not text:
            return
        layout = self.create_pango_layout(text)
        layout.set_font_description(Pango.FontDescription.from_string(self._font("Ubuntu Sans 8")))
        lw, lh = layout.get_pixel_size()
        cr.set_source_rgba(self._fg[0], self._fg[1], self._fg[2], 0.55)
        cr.move_to(w - 30.0 - lw, (h - lh) / 2.0)
        cairoshim.show_layout(cr, layout)

    @staticmethod
    def _rounded_rect(cr, x, y, w, h, r):
        if r > w / 2.0:
            r = w / 2.0
        if r > h / 2.0:
            r = h / 2.0
        cr.new_sub_path()
        cr.arc(x + w - r, y + r, r, -math.pi / 2.0, 0.0)
        cr.arc(x + w - r, y + h - r, r, 0.0, math.pi / 2.0)
        cr.arc(x + r, y + h - r, r, math.pi / 2.0, math.pi)
        cr.arc(x + r, y + r, r, math.pi, 3.0 * math.pi / 2.0)
        cr.close_path()
