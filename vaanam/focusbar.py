"""FocusBar: calm focus-mode display drawn with cairo (pill for sprint, card for break)."""

import math
import sys
import time
import traceback

import cairo
import gi

gi.require_version("Gtk", "3.0")
gi.require_version("Gdk", "3.0")
gi.require_version("Pango", "1.0")

from gi.repository import Gdk, GLib, Gtk, Pango

from . import cairoshim, themes
from . import platform as _platform


class FocusBar(Gtk.DrawingArea):
    """Overlay widget showing the focus session state without stealing attention."""

    PILL_W = 420
    PILL_H = 30
    CARD_W = 520
    CARD_H = 230
    HALO_MARGIN = 18
    FADE_S = 0.5
    CELEBRATE_S = 0.9
    FLASH_IN_S = 0.4
    FLASH_OUT_S = 0.4

    def __init__(self, theme):
        Gtk.DrawingArea.__init__(self)
        self.set_no_show_all(True)
        self.set_halign(Gtk.Align.CENTER)
        self.set_valign(Gtk.Align.START)
        self.set_margin_top(52)
        self.set_size_request(self.PILL_W, self.PILL_H)
        self.hide()

        self._theme = theme
        self._accent = themes.hex_to_rgb(theme.accent)
        self._fg = themes.hex_to_rgb(theme.fg)

        self._snap = None
        self._shape = "hidden"
        self._prev_shape = None
        self._fade_start = 0.0
        self._fade_active = False
        self._fade_t = 1.0

        self._celebrate_start = 0.0
        self._flash_text = ""
        self._flash_start = 0.0
        self._flash_until = 0.0

        self._last_update = time.monotonic()
        self._remaining_at_update = 0.0
        self._total_s = 0
        self._glow = 0.0

        self._anim_id = 0
        self._anim_interval = 0
        self._last_tick = time.monotonic()
        self._destroyed = False

        self._animations_on = True
        try:
            settings = Gtk.Settings.get_default()
            if settings is not None:
                self._animations_on = bool(settings.get_property("gtk-enable-animations"))
        except Exception:
            self._animations_on = True

        cairoshim.connect_draw(self, self._on_draw)
        self.connect("destroy", self._on_destroy)

    # -- public API ----------------------------------------------------

    def set_theme(self, theme):
        self._theme = theme
        self._accent = themes.hex_to_rgb(theme.accent)
        self._fg = themes.hex_to_rgb(theme.fg)
        self.queue_draw()

    def update(self, snap):
        try:
            if not isinstance(snap, dict):
                return
            self._snap = snap
            state = snap.get("state", "off")
            if state == "off":
                self._set_shape("hidden")
                return
            if state == "break":
                self._set_shape("card")
            else:
                self._set_shape("pill")
            self._remaining_at_update = float(snap.get("remaining_s", 0) or 0)
            self._total_s = int(snap.get("total_s", 0) or 0)
            self._last_update = time.monotonic()
            self._ensure_timer()
            self.queue_draw()
        except Exception:
            traceback.print_exc(file=sys.stderr)

    def celebrate(self):
        try:
            self._celebrate_start = time.monotonic()
            self._ensure_timer()
            self.queue_draw()
        except Exception:
            traceback.print_exc(file=sys.stderr)

    def flash_text(self, text, seconds=4.0):
        try:
            text = "" if text is None else str(text)
            if not text:
                self._flash_text = ""
                self._flash_until = 0.0
                self.queue_draw()
                return
            now = time.monotonic()
            self._flash_text = text
            self._flash_start = now
            self._flash_until = now + max(0.5, float(seconds))
            self._ensure_timer()
            self.queue_draw()
        except Exception:
            traceback.print_exc(file=sys.stderr)

    def shape(self):
        return self._shape

    # -- shape / sizing ------------------------------------------------

    def _set_shape(self, shape):
        if shape == self._shape:
            return
        old = self._shape
        self._shape = shape
        if shape == "hidden":
            self._prev_shape = None
            self._fade_active = False
            self._fade_t = 1.0
            self._stop_timer()
            self.hide()
            return
        if old == "hidden":
            self._prev_shape = None
            self._fade_active = False
            self._fade_t = 1.0
        else:
            self._prev_shape = old
            self._fade_start = time.monotonic()
            self._fade_active = self._animations_on
            self._fade_t = 0.0 if self._animations_on else 1.0
        if shape == "pill":
            self.set_size_request(self.PILL_W, self.PILL_H)
            self.set_halign(Gtk.Align.CENTER)
            self.set_valign(Gtk.Align.START)
            self.set_margin_top(17)
        else:
            self.set_size_request(self.CARD_W + 2 * self.HALO_MARGIN,
                                  self.CARD_H + 2 * self.HALO_MARGIN)
            self.set_halign(Gtk.Align.CENTER)
            self.set_valign(Gtk.Align.CENTER)
            self.set_margin_top(0)
        self.show()
        self._ensure_timer()

    # -- timers --------------------------------------------------------

    def _desired_interval(self):
        if self._destroyed or self._shape == "hidden":
            return None
        if self._fade_active or self._celebrate_start or self._flash_until:
            return 50
        if self._shape == "card":
            return 50
        if self._shape == "pill" and self._snap and self._snap.get("state") == "sprint":
            return 250
        return None

    def _ensure_timer(self):
        if self._destroyed:
            return
        want = self._desired_interval()
        if want is None:
            self._stop_timer()
            return
        if self._anim_id and self._anim_interval == want:
            return
        self._stop_timer()
        self._anim_interval = want
        self._anim_id = GLib.timeout_add(want, self._on_tick)

    def _stop_timer(self):
        if self._anim_id:
            try:
                GLib.source_remove(self._anim_id)
            except Exception:
                pass
            self._anim_id = 0
        self._anim_interval = 0

    def _on_tick(self):
        self._anim_id = 0
        self._anim_interval = 0
        if self._destroyed:
            return False
        try:
            self._advance()
        except Exception:
            traceback.print_exc(file=sys.stderr)
        self._ensure_timer()
        self.queue_draw()
        return False

    def _advance(self):
        now = time.monotonic()
        if self._fade_active:
            t = (now - self._fade_start) / self.FADE_S
            if t >= 1.0:
                self._fade_active = False
                self._fade_t = 1.0
                self._prev_shape = None
            else:
                self._fade_t = max(0.0, t)
        if self._celebrate_start and now - self._celebrate_start > self.CELEBRATE_S:
            self._celebrate_start = 0.0
        if self._flash_until and now > self._flash_until:
            self._flash_until = 0.0
            self._flash_text = ""
        if self._snap:
            state = self._snap.get("state", "off")
            rem = self._current_remaining(now)
            target = 1.0 if (state == "sprint" and rem <= 60.0) else 0.0
            dt = min(0.25, max(0.0, now - self._last_tick))
            self._glow += (target - self._glow) * min(1.0, dt * 2.5)
        self._last_tick = now

    def _on_destroy(self, *_args):
        self._destroyed = True
        self._stop_timer()

    # -- time interpolation --------------------------------------------

    def _current_remaining(self, now=None):
        if now is None:
            now = time.monotonic()
        if not self._snap:
            return 0.0
        state = self._snap.get("state", "off")
        rem = self._remaining_at_update
        if state in ("sprint", "break"):
            rem -= max(0.0, now - self._last_update)
        if rem < 0.0:
            rem = 0.0
        return rem

    def _progress(self, now=None):
        rem = self._current_remaining(now)
        total = self._total_s
        if total <= 0:
            try:
                return max(0.0, min(1.0, float(self._snap.get("progress", 0.0))))
            except Exception:
                return 0.0
        return max(0.0, min(1.0, 1.0 - rem / float(total)))

    def _remaining_fraction(self, now=None):
        rem = self._current_remaining(now)
        total = self._total_s
        if total <= 0:
            return 0.0
        return max(0.0, min(1.0, rem / float(total)))

    # -- drawing -------------------------------------------------------

    def _on_draw(self, widget, cr):
        try:
            w = widget.get_allocated_width()
            h = widget.get_allocated_height()
            if w <= 0 or h <= 0 or self._shape == "hidden":
                return False
            now = time.monotonic()
            if self._fade_active and self._prev_shape:
                t = self._fade_t
                if self._prev_shape == "pill":
                    self._draw_pill(cr, w, h, now, 1.0 - t)
                elif self._prev_shape == "card":
                    self._draw_card(cr, w, h, now, 1.0 - t)
                if self._shape == "pill":
                    self._draw_pill(cr, w, h, now, t)
                elif self._shape == "card":
                    self._draw_card(cr, w, h, now, t)
            else:
                if self._shape == "pill":
                    self._draw_pill(cr, w, h, now, 1.0)
                elif self._shape == "card":
                    self._draw_card(cr, w, h, now, 1.0)
        except Exception:
            traceback.print_exc(file=sys.stderr)
        return False

    def _draw_pill(self, cr, w, h, now, alpha):
        if alpha <= 0.001:
            return
        paused = bool(self._snap and self._snap.get("state") == "paused")
        cr.save()
        if paused:
            cr.push_group()
        self._draw_pill_body(cr, w, h, now, alpha, paused)
        if paused:
            cr.pop_group_to_source()
            cr.paint_with_alpha(0.55 * alpha)
        cr.restore()

    def _draw_pill_body(self, cr, w, h, now, alpha, paused):
        ar, ag, ab = self._accent
        fr, fg, fb = self._fg
        pad = 14.0
        pr = h / 2.0

        # glass body fills the whole widget
        cr.set_source_rgba(9.0 / 255.0, 11.0 / 255.0, 19.0 / 255.0, 0.82 * alpha)
        self._rounded_rect(cr, 0.0, 0.0, w, h, pr)
        cr.fill()
        cr.set_source_rgba(1.0, 1.0, 1.0, 0.14 * alpha)
        cr.set_line_width(1.0)
        self._rounded_rect(cr, 0.5, 0.5, w - 1.0, h - 1.0, pr - 0.5)
        cr.stroke()

        # 2 px time line along the bottom, 14 px insets, round caps, clipped to the pill
        frac = self._remaining_fraction(now)
        glow = self._glow
        cr.save()
        self._rounded_rect(cr, 0.0, 0.0, w, h, pr)
        cr.clip()
        line_y = h - 3.0
        line_x0 = pad
        line_x1 = w - pad
        cr.set_line_cap(cairo.LINE_CAP_ROUND)
        cr.set_line_width(2.0)
        cr.set_source_rgba(1.0, 1.0, 1.0, 0.08 * alpha)
        cr.move_to(line_x0, line_y)
        cr.line_to(line_x1, line_y)
        cr.stroke()
        if frac > 0.001:
            cr.set_source_rgba(ar, ag, ab, (0.55 + 0.35 * glow) * alpha)
            cr.move_to(line_x0, line_y)
            cr.line_to(line_x0 + (line_x1 - line_x0) * frac, line_y)
            cr.stroke()
        cr.restore()

        # ring, fully inside the left padding
        r = 7.0
        cx = pad + r
        cy = h / 2.0
        cr.set_source_rgba(1.0, 1.0, 1.0, 0.18 * alpha)
        cr.set_line_width(1.5)
        cr.arc(cx, cy, r, 0.0, 2.0 * math.pi)
        cr.stroke()
        prog = self._progress(now)
        if prog > 0.001:
            cr.set_source_rgba(ar, ag, ab, (0.75 + 0.25 * glow) * alpha)
            cr.set_line_width(1.5)
            cr.arc(cx, cy, r, -math.pi / 2.0, -math.pi / 2.0 + 2.0 * math.pi * prog)
            cr.stroke()

        # celebrate ring, kept inside the pill (glow radius at most 9 px)
        if self._celebrate_start:
            age = now - self._celebrate_start
            if 0.0 <= age <= self.CELEBRATE_S:
                t = age / self.CELEBRATE_S
                rr = r + (9.0 - r) * t
                cr.set_source_rgba(ar, ag, ab, (1.0 - t) * 0.55 * alpha)
                cr.set_line_width(1.5)
                cr.arc(cx, cy, rr, 0.0, 2.0 * math.pi)
                cr.stroke()

        # right side: time, then dots
        sprints = int(self._snap.get("sprints_today", 0) or 0) if self._snap else 0
        dots_n = min(sprints, 8)
        plus_n = sprints - 8 if sprints > 8 else 0
        dots_w = dots_n * 8.0
        plus_layout = None
        plus_w = 0.0
        if plus_n > 0:
            plus_layout = self._layout("+%d" % plus_n, "Ubuntu Sans 8")
            plus_w, _ = plus_layout.get_pixel_size()
            dots_w += plus_w + 4.0

        if paused:
            reason = self._snap.get("reason", "") if self._snap else ""
            time_text = "away" if reason == "away" else "paused"
        else:
            rem = int(round(self._current_remaining(now)))
            if rem < 0:
                rem = 0
            time_text = "%d:%02d" % (rem // 60, rem % 60)
        time_layout = self._layout(time_text, "Ubuntu Sans 12", tabular=True)
        time_w, time_h = time_layout.get_pixel_size()

        right_x = w - pad
        if dots_w > 0:
            dots_x = right_x - dots_w
            dx = dots_x
            for i in range(dots_n):
                cr.set_source_rgba(ar, ag, ab, 0.75 * alpha)
                cr.arc(dx + 3.0, cy, 2.5, 0.0, 2.0 * math.pi)
                cr.fill()
                dx += 8.0
            if plus_layout is not None:
                cr.set_source_rgba(fr, fg, fb, 0.55 * alpha)
                cr.move_to(dx + 2.0, cy - time_h / 2.0)
                cairoshim.show_layout(cr, plus_layout)
            right_x = dots_x - 10.0
        time_x = right_x - time_w
        cr.set_source_rgba(fr, fg, fb, 0.92 * alpha)
        cr.move_to(time_x, cy - time_h / 2.0)
        cairoshim.show_layout(cr, time_layout)

        # goal / step / flash text
        text = ""
        if self._flash_text and self._flash_until:
            text = self._flash_text
            text_alpha = self._flash_alpha(now)
        else:
            text_alpha = 1.0
            if self._snap:
                step = self._snap.get("step", "") or ""
                step_idx = int(self._snap.get("step_index", 0) or 0)
                step_total = int(self._snap.get("step_total", 0) or 0)
                if step and step_idx > 0:
                    text = "%d/%d  %s" % (step_idx, step_total, step)
                else:
                    text = self._snap.get("goal", "") or ""
            if not text:
                text = "Focus"

        text_x = cx + r + 8.0
        max_w = time_x - 8.0 - text_x
        if max_w > 20.0 and text:
            layout = self._layout(text, "Ubuntu Sans 12")
            layout.set_width(int(max_w * Pango.SCALE))
            layout.set_ellipsize(Pango.EllipsizeMode.END)
            layout.set_single_paragraph_mode(True)
            _, lh = layout.get_pixel_size()
            cr.set_source_rgba(fr, fg, fb, 0.88 * text_alpha * alpha)
            cr.move_to(text_x, cy - lh / 2.0)
            cairoshim.show_layout(cr, layout)

    def _draw_card(self, cr, w, h, now, alpha):
        if alpha <= 0.001:
            return
        ar, ag, ab = self._accent
        fr, fg, fb = self._fg
        m = float(self.HALO_MARGIN)
        px, py = m, m
        pw, ph = w - 2.0 * m, h - 2.0 * m
        pr = 14.0

        # breathing halo, kept inside the halo margin
        if self._animations_on:
            phase = (now % 8.0) / 8.0
            s = 0.5 - 0.5 * math.cos(2.0 * math.pi * phase)
            expand = 2.0 + 10.0 * s
            halo_a = (0.04 + 0.14 * s) * alpha
            for lw, mul in ((2.0, 1.0), (5.0, 0.5), (9.0, 0.25)):
                cr.set_source_rgba(ar, ag, ab, halo_a * mul)
                cr.set_line_width(lw)
                self._rounded_rect(cr, px - expand, py - expand,
                                   pw + 2.0 * expand, ph + 2.0 * expand, pr + expand)
                cr.stroke()

        # glass
        cr.set_source_rgba(9.0 / 255.0, 11.0 / 255.0, 19.0 / 255.0, 0.78 * alpha)
        self._rounded_rect(cr, px, py, pw, ph, pr)
        cr.fill()
        cr.set_source_rgba(1.0, 1.0, 1.0, 0.12 * alpha)
        cr.set_line_width(1.0)
        self._rounded_rect(cr, px + 0.5, py + 0.5, pw - 1.0, ph - 1.0, pr - 0.5)
        cr.stroke()

        # caption
        long_break = bool(self._snap.get("long_break", False)) if self._snap else False
        caption = "L O N G   B R E A K" if long_break else "B R E A K"
        cap_layout = self._layout(caption, "Ubuntu Sans 10")
        cap_w, cap_h = self._measure(cap_layout)

        # message
        msg = ""
        if self._snap:
            msg = self._snap.get("message", "") or ""
        if not msg:
            msg = "Take a breath."
        msg_layout = self._layout(msg, "Ubuntu Sans 22")
        msg_w = pw - 64.0
        if msg_w < 40.0:
            msg_w = 40.0
        msg_layout.set_width(int(msg_w * Pango.SCALE))
        msg_layout.set_wrap(Pango.WrapMode.WORD_CHAR)
        msg_layout.set_alignment(Pango.Alignment.CENTER)
        msg_layout.set_ellipsize(Pango.EllipsizeMode.END)
        _, msg_h = self._measure(msg_layout)

        # countdown
        rem = int(round(self._current_remaining(now)))
        if rem < 0:
            rem = 0
        cd_text = "%d:%02d" % (rem // 60, rem % 60)
        cd_layout = self._layout(cd_text, "Ubuntu Sans Light 44", tabular=True)
        cd_w, cd_h = self._measure(cd_layout)

        # hint line
        hint = "Ctrl+Shift+K  back to work      Ctrl+Shift+G  more options"
        hint_layout = self._layout(hint, "Ubuntu Sans 10")
        hint_w, hint_h = self._measure(hint_layout)

        # vertical layout relative to the card rectangle
        y = py + 22.0
        cr.set_source_rgba(fr, fg, fb, 0.55 * alpha)
        cr.move_to(px + (pw - cap_w) / 2.0, y)
        cairoshim.show_layout(cr, cap_layout)
        y += cap_h + 14.0

        cr.set_source_rgba(fr, fg, fb, 0.94 * alpha)
        cr.move_to(px + (pw - msg_w) / 2.0, y)
        cairoshim.show_layout(cr, msg_layout)
        y += msg_h + 10.0

        cr.set_source_rgba(fr, fg, fb, 0.92 * alpha)
        cr.move_to(px + (pw - cd_w) / 2.0, y)
        cairoshim.show_layout(cr, cd_layout)
        y += cd_h + 16.0

        # progress line
        line_x = px + 40.0
        line_w = pw - 80.0
        prog_y = y
        if line_w > 10.0:
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.10 * alpha)
            self._rounded_rect(cr, line_x, prog_y, line_w, 3.0, 1.5)
            cr.fill()
            frac = self._remaining_fraction(now)
            if frac > 0.001:
                cr.set_source_rgba(ar, ag, ab, 0.65 * alpha)
                self._rounded_rect(cr, line_x, prog_y, line_w * frac, 3.0, 1.5)
                cr.fill()
        y += 3.0 + 16.0

        cr.set_source_rgba(fr, fg, fb, 0.45 * alpha)
        cr.move_to(px + (pw - hint_w) / 2.0, y)
        cairoshim.show_layout(cr, hint_layout)

        # sprint dots, top right of the card
        sprints = int(self._snap.get("sprints_today", 0) or 0) if self._snap else 0
        dots_n = min(sprints, 8)
        plus_n = sprints - 8 if sprints > 8 else 0
        dx = px + pw - 18.0 - dots_n * 8.0
        if plus_n > 0:
            dx -= 18.0
        for i in range(dots_n):
            cr.set_source_rgba(ar, ag, ab, 0.75 * alpha)
            cr.arc(dx + 3.0, py + 18.0, 2.5, 0.0, 2.0 * math.pi)
            cr.fill()
            dx += 8.0
        if plus_n > 0:
            pl = self._layout("+%d" % plus_n, "Ubuntu Sans 8")
            pw2, ph2 = self._measure(pl)
            cr.set_source_rgba(fr, fg, fb, 0.55 * alpha)
            cr.move_to(px + pw - 18.0 - pw2, py + 18.0 - ph2 / 2.0)
            cairoshim.show_layout(cr, pl)

    # -- helpers -------------------------------------------------------

    def _flash_alpha(self, now):
        if not self._flash_until:
            return 0.0
        if not self._animations_on:
            return 1.0
        if now < self._flash_start + self.FLASH_IN_S:
            return max(0.0, (now - self._flash_start) / self.FLASH_IN_S)
        if now > self._flash_until - self.FLASH_OUT_S:
            return max(0.0, (self._flash_until - now) / self.FLASH_OUT_S)
        return 1.0

    @staticmethod
    def _measure(layout):
        try:
            ink, logical = layout.get_pixel_extents()
            w = max(ink.width, logical.width)
            h = max(ink.height, logical.height)
            return float(w), float(h)
        except Exception:
            return tuple(float(v) for v in layout.get_pixel_size())

    def _layout(self, text, font, tabular=False):
        layout = self.create_pango_layout(text)
        try:
            font = _platform.ui_font(font)
        except Exception:
            pass
        fd = Pango.FontDescription.from_string(font)
        layout.set_font_description(fd)
        if tabular:
            try:
                attrs = Pango.AttrList()
                attrs.insert(Pango.attr_font_features_new("tnum"))
                layout.set_attributes(attrs)
            except Exception:
                pass
        return layout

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
