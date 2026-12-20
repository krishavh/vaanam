"""Custom-drawn top bar: window buttons, tab pills, new-tab and right-side actions."""

import math
import time

import cairo
import gi

gi.require_version("Gtk", "3.0")
gi.require_version("Gdk", "3.0")
gi.require_version("Pango", "1.0")
from gi.repository import Gdk, GLib, GObject, Gtk, Pango

from . import cairoshim
from . import platform as _platform

WIN_COLORS = {
    "close": (1.0, 0.42, 0.42),
    "minimize": (1.0, 0.82, 0.40),
    "maximize": (0.37, 0.89, 0.63),
}
WIN_ACTIONS = ("close", "minimize", "maximize")
RIGHT_ACTIONS = ("keys", "ssh", "voice", "palette", "theme", "hud")

TAB_H = 30.0
TAB_R = 15.0
TAB_MIN = 120.0
TAB_MAX = 220.0
TAB_GAP = 6.0
WIN_R = 6.5
WIN_GAP = 8.0
NEW_R = 14.0
BTN_R = 15.0
BTN_GAP = 6.0
IND_DUR = 0.18
PULSE_DUR = 2.5


class TopBar(Gtk.Box):
    __gsignals__ = {
        "tab-selected": (GObject.SignalFlags.RUN_FIRST, None, (int,)),
        "tab-closed": (GObject.SignalFlags.RUN_FIRST, None, (int,)),
        "new-tab": (GObject.SignalFlags.RUN_FIRST, None, ()),
        "action": (GObject.SignalFlags.RUN_FIRST, None, (str,)),
    }

    def __init__(self, theme):
        super().__init__(orientation=Gtk.Orientation.HORIZONTAL)
        self.set_size_request(-1, 44)
        self.get_style_context().add_class("vaanam-topbar")
        self.set_hexpand(True)
        self.set_vexpand(False)

        self.theme = theme
        self._accent = (0.36, 1.0, 0.78)
        self._fg = (0.84, 0.96, 0.93)
        self._voice_active = False
        self._label_w_cache = None
        self._apply_theme_colors(theme)

        self.tabs = []          # [{"title": str, "pulse": float | None}]
        self.active = -1
        self.hover = None       # ("win", act) | ("tab", i) | ("tabclose", i) | ("new",) | ("right", act)
        self._last_click = None
        self._tooltips = {}

        self.ind_x = 0.0
        self.ind_w = 0.0
        self._animating = False
        self._anim_start = 0.0
        self._anim_from_x = 0.0
        self._anim_from_w = 0.0
        self._anim_to_x = 0.0
        self._anim_to_w = 0.0
        self._tick_id = None

        self.area = Gtk.DrawingArea()
        self.area.set_hexpand(True)
        self.area.set_vexpand(False)
        self.area.set_size_request(-1, 44)
        self.area.add_events(
            Gdk.EventMask.BUTTON_PRESS_MASK
            | Gdk.EventMask.BUTTON_RELEASE_MASK
            | Gdk.EventMask.POINTER_MOTION_MASK
            | Gdk.EventMask.LEAVE_NOTIFY_MASK
            | Gdk.EventMask.SCROLL_MASK
        )
        self.area.connect("button-press-event", self._on_press)
        self.area.connect("motion-notify-event", self._on_motion)
        self.area.connect("leave-notify-event", self._on_leave)
        self.area.connect("scroll-event", self._on_scroll)
        self.area.set_has_tooltip(True)
        self.area.connect("query-tooltip", self._on_query_tooltip)
        self._cache = cairoshim.DrawCache(self.area, lambda cr, w, h: self._on_draw(self.area, cr))
        self.pack_start(self.area, True, True, 0)
        self.show_all()

    # ---- theme ---------------------------------------------------------

    def _apply_theme_colors(self, theme):
        try:
            from .themes import hex_to_rgb
            self._accent = hex_to_rgb(theme.accent)
            self._fg = hex_to_rgb(theme.fg)
        except Exception:  # noqa: BLE001
            self._accent = (0.36, 1.0, 0.78)
            self._fg = (0.84, 0.96, 0.93)

    def set_theme(self, theme):
        self.theme = theme
        self._apply_theme_colors(theme)
        self._label_w_cache = None
        self._cache.invalidate()

    def set_voice_active(self, active: bool):
        active = bool(active)
        if active == self._voice_active:
            return
        self._voice_active = active
        self._cache.invalidate()

    def set_tooltips(self, mapping):
        try:
            self._tooltips = dict(mapping or {})
        except Exception:
            self._tooltips = {}

    _DEFAULT_TOOLTIPS = {
        "keys": "Keyboard shortcuts",
        "ssh": "Connect with SSH",
        "voice": "Voice command",
        "palette": "Command palette",
        "theme": "Next sky",
        "hud": "Side panel",
    }

    def _on_query_tooltip(self, widget, x, y, keyboard_mode, tooltip):
        try:
            geo = self._layout(widget.get_allocated_width(), widget.get_allocated_height())
            h = self._hit(x, y, geo)
            if h is not None and h[0] == "right":
                act = h[1]
                text = self._tooltips.get(act) or self._DEFAULT_TOOLTIPS.get(act, "")
                if text:
                    tooltip.set_text(text)
                    return True
            return False
        except Exception:
            return False

    # ---- tab API -------------------------------------------------------

    def add_tab(self, title: str) -> int:
        self.tabs.append({"title": title or "Terminal", "pulse": None})
        idx = len(self.tabs) - 1
        self._retarget_indicator(animate=False)
        self._cache.invalidate()
        return idx

    def remove_tab(self, index: int):
        if index < 0 or index >= len(self.tabs):
            return
        del self.tabs[index]
        if self.active > index:
            self.active -= 1
        elif self.active == index:
            self.active = min(index, len(self.tabs) - 1)
        if self.hover and self.hover[0] in ("tab", "tabclose"):
            hi = self.hover[1]
            if hi == index:
                self.hover = None
            elif hi > index:
                self.hover = (self.hover[0], hi - 1)
        self._retarget_indicator(animate=False)
        self._cache.invalidate()

    def set_title(self, index: int, title: str):
        if 0 <= index < len(self.tabs):
            self.tabs[index]["title"] = title or "Terminal"
            self._cache.invalidate()

    def set_active(self, index: int):
        if index < -1 or index >= len(self.tabs):
            return
        if index == self.active:
            return
        self.active = index
        self._retarget_indicator(animate=True)
        self._cache.invalidate()

    def pulse(self, index: int):
        if 0 <= index < len(self.tabs):
            self.tabs[index]["pulse"] = time.monotonic()
            self._ensure_tick()
            self._cache.invalidate()

    def count(self) -> int:
        return len(self.tabs)

    # ---- geometry ------------------------------------------------------

    @staticmethod
    def _font(spec):
        try:
            return _platform.ui_font(spec)
        except Exception:
            return spec

    def _label_width(self):
        if self._label_w_cache is not None:
            return self._label_w_cache
        label = getattr(self.theme, "label", "")
        if not label:
            self._label_w_cache = 0.0
            return 0.0
        text = " ".join(label.upper())
        layout = self.area.create_pango_layout(text)
        fd = Pango.FontDescription.from_string(self._font("Ubuntu Sans 8.5"))
        layout.set_font_description(fd)
        lw, lh = layout.get_pixel_size()
        self._label_w_cache = float(lw)
        return self._label_w_cache

    def _layout(self, w, h):
        cy = h / 2.0
        geo = {"win": [], "tabs": [], "tabclose": [], "new": None, "right": [],
               "label_right": 0.0, "show_label": False, "label_x": 0.0}

        x = 12.0
        for i, act in enumerate(WIN_ACTIONS):
            cx = x + WIN_R + i * (2 * WIN_R + WIN_GAP)
            geo["win"].append((cx, cy, WIN_R, act))
        x = x + 3 * (2 * WIN_R) + 2 * WIN_GAP + 18.0

        rx = w - 12.0
        right = []
        for act in reversed(RIGHT_ACTIONS):
            cx = rx - BTN_R
            right.append((cx, cy, BTN_R, act))
            rx = cx - BTN_R - BTN_GAP
        right.reverse()
        geo["right"] = right
        label_right = right[0][0] - BTN_R - 10.0 if right else w - 12.0
        geo["label_right"] = label_right

        tabs_x0 = x
        lw = self._label_width()
        show_label = lw > 0.0
        if show_label:
            label_x = label_right - lw
            n = len(self.tabs)
            min_tabs_end = tabs_x0 + 2 * NEW_R + TAB_GAP + 40.0 * max(1, n)
            if w < 760 and label_x - 10.0 < min_tabs_end:
                show_label = False
        geo["show_label"] = show_label
        if show_label:
            geo["label_x"] = label_right - lw
            tabs_x1 = geo["label_x"] - 10.0
        else:
            tabs_x1 = label_right - 10.0
        area_w = max(0.0, tabs_x1 - tabs_x0 - (2 * NEW_R + TAB_GAP))
        n = len(self.tabs)
        if n > 0:
            avail = (area_w - (n - 1) * TAB_GAP) / n
            tw = min(TAB_MAX, avail)
            if tw < TAB_MIN:
                tw = max(40.0, avail)
            tx = tabs_x0
            for _ in range(n):
                geo["tabs"].append((tx, cy - TAB_H / 2.0, tw, TAB_H))
                geo["tabclose"].append((tx + tw - 16.0, cy, 9.0))
                tx += tw + TAB_GAP
            nx = tx - TAB_GAP + TAB_GAP + NEW_R
        else:
            nx = tabs_x0 + NEW_R
        geo["new"] = (nx, cy, NEW_R)
        return geo

    def _current_geo(self):
        w = self.area.get_allocated_width()
        h = self.area.get_allocated_height()
        if w <= 1 or h <= 1:
            w, h = 800, 44
        return self._layout(w, h)

    def _indicator_target(self, geo):
        if 0 <= self.active < len(geo["tabs"]):
            tx, ty, tw, th = geo["tabs"][self.active]
            return tx + 14.0, max(0.0, tw - 28.0)
        return 0.0, 0.0

    def _retarget_indicator(self, animate: bool):
        geo = self._current_geo()
        tx, tw = self._indicator_target(geo)
        if not animate:
            self._animating = False
            self.ind_x, self.ind_w = tx, tw
            self._anim_to_x, self._anim_to_w = tx, tw
            return
        self._anim_from_x, self._anim_from_w = self.ind_x, self.ind_w
        self._anim_to_x, self._anim_to_w = tx, tw
        self._anim_start = time.monotonic()
        self._animating = True
        self._ensure_tick()

    # ---- animation -----------------------------------------------------

    def _ensure_tick(self):
        if self._tick_id is None:
            self._tick_id = GLib.timeout_add(16, self._tick)

    def _tick(self):
        now = time.monotonic()
        active = False
        if self._animating:
            t = (now - self._anim_start) / IND_DUR
            if t >= 1.0:
                self.ind_x, self.ind_w = self._anim_to_x, self._anim_to_w
                self._animating = False
            else:
                e = 1.0 - (1.0 - t) ** 3
                self.ind_x = self._anim_from_x + (self._anim_to_x - self._anim_from_x) * e
                self.ind_w = self._anim_from_w + (self._anim_to_w - self._anim_from_w) * e
                active = True
        for tab in self.tabs:
            p = tab.get("pulse")
            if p is not None:
                if now - p >= PULSE_DUR:
                    tab["pulse"] = None
                else:
                    active = True
        self._cache.invalidate()
        if active:
            return True
        self._tick_id = None
        return False

    # ---- drawing -------------------------------------------------------

    def _on_draw(self, widget, cr):
        w = widget.get_allocated_width()
        h = widget.get_allocated_height()
        if w <= 1 or h <= 1:
            return False
        geo = self._layout(w, h)
        now = time.monotonic()

        # keep indicator in sync with geometry
        tx, tw = self._indicator_target(geo)
        if self._animating:
            self._anim_to_x, self._anim_to_w = tx, tw
        elif (abs(self.ind_x - tx) > 0.01 or abs(self.ind_w - tw) > 0.01):
            self.ind_x, self.ind_w = tx, tw

        self._draw_win_buttons(cr, geo)
        self._draw_tabs(cr, geo, now)
        self._draw_new_button(cr, geo)
        self._draw_right(cr, geo)
        self._draw_label(cr, geo)
        return False

    def _draw_win_buttons(self, cr, geo):
        group_hover = self.hover is not None and self.hover[0] == "win"
        for cx, cy, r, act in geo["win"]:
            if group_hover:
                col = WIN_COLORS[act]
                cr.set_source_rgba(col[0], col[1], col[2], 0.92)
            else:
                cr.set_source_rgba(1.0, 1.0, 1.0, 0.18)
            cr.arc(cx, cy, r, 0, 2 * math.pi)
            cr.fill()
            if group_hover and self.hover == ("win", act):
                cr.set_source_rgba(0.06, 0.06, 0.08, 0.78)
                cr.set_line_width(1.4)
                cr.set_line_cap(cairo.LINE_CAP_ROUND)
                if act == "close":
                    d = 2.6
                    cr.move_to(cx - d, cy - d)
                    cr.line_to(cx + d, cy + d)
                    cr.move_to(cx + d, cy - d)
                    cr.line_to(cx - d, cy + d)
                    cr.stroke()
                elif act == "minimize":
                    cr.move_to(cx - 3.0, cy)
                    cr.line_to(cx + 3.0, cy)
                    cr.stroke()
                else:
                    cr.move_to(cx - 2.8, cy)
                    cr.line_to(cx + 2.8, cy)
                    cr.move_to(cx, cy - 2.8)
                    cr.line_to(cx, cy + 2.8)
                    cr.stroke()

    def _draw_tabs(self, cr, geo, now):
        n = len(geo["tabs"])
        for i, (tx, ty, tw, th) in enumerate(geo["tabs"]):
            if i >= len(self.tabs):
                break
            tab = self.tabs[i]
            is_active = i == self.active
            hovered = self.hover == ("tab", i) or self.hover == ("tabclose", i)
            cy = ty + th / 2.0

            # pill background
            if is_active:
                cr.set_source_rgba(1.0, 1.0, 1.0, 0.10)
                self._rounded_rect(cr, tx, ty, tw, th, TAB_R)
                cr.fill()
                cr.set_source_rgba(1.0, 1.0, 1.0, 0.16)
                cr.set_line_width(1.0)
                self._rounded_rect(cr, tx + 0.5, ty + 0.5, tw - 1.0, th - 1.0, TAB_R - 0.5)
                cr.stroke()
            elif hovered:
                cr.set_source_rgba(1.0, 1.0, 1.0, 0.05)
                self._rounded_rect(cr, tx, ty, tw, th, TAB_R)
                cr.fill()

            # pulse dot
            pulse = tab.get("pulse")
            pulse_alpha = 0.0
            if pulse is not None and not is_active:
                pulse_alpha = max(0.0, 1.0 - (now - pulse) / PULSE_DUR)
            text_x = tx + 14.0
            if pulse_alpha > 0.0:
                cr.set_source_rgba(self._accent[0], self._accent[1], self._accent[2], pulse_alpha)
                cr.arc(tx + 11.0, cy, 3.0, 0, 2 * math.pi)
                cr.fill()
                text_x = tx + 20.0

            # title
            show_close = hovered
            right_pad = 26.0 if show_close else 14.0
            text_w = max(10.0, tw - (text_x - tx) - right_pad)
            layout = self.area.create_pango_layout(tab.get("title", "Terminal"))
            fd = Pango.FontDescription.from_string(self._font("Ubuntu Sans 10.5"))
            layout.set_font_description(fd)
            layout.set_width(int(text_w * Pango.SCALE))
            layout.set_ellipsize(Pango.EllipsizeMode.END)
            lw, lh = layout.get_pixel_size()
            if is_active:
                cr.set_source_rgba(self._fg[0], self._fg[1], self._fg[2], 0.96)
            else:
                cr.set_source_rgba(self._fg[0], self._fg[1], self._fg[2], 0.55)
            cr.move_to(text_x, cy - lh / 2.0)
            cairoshim.show_layout(cr, layout)

            # close x
            if show_close:
                ccx, ccy, ccr = geo["tabclose"][i]
                if self.hover == ("tabclose", i):
                    cr.set_source_rgba(1.0, 1.0, 1.0, 0.14)
                    cr.arc(ccx, ccy, 8.0, 0, 2 * math.pi)
                    cr.fill()
                cr.set_source_rgba(self._fg[0], self._fg[1], self._fg[2], 0.75)
                cr.set_line_width(1.4)
                cr.set_line_cap(cairo.LINE_CAP_ROUND)
                d = 3.0
                cr.move_to(ccx - d, ccy - d)
                cr.line_to(ccx + d, ccy + d)
                cr.move_to(ccx + d, ccy - d)
                cr.line_to(ccx - d, ccy + d)
                cr.stroke()

        # active indicator (glow underline) drawn on top
        if 0 <= self.active < n and self.ind_w > 0.5:
            ix = self.ind_x
            iw = self.ind_w
            iy = geo["tabs"][self.active][1] + TAB_H - 5.0
            a = self._accent
            for lw, alpha in ((10.0, 0.06), (6.0, 0.10), (3.0, 0.16)):
                cr.set_source_rgba(a[0], a[1], a[2], alpha)
                cr.set_line_width(lw)
                cr.set_line_cap(cairo.LINE_CAP_ROUND)
                cr.move_to(ix + lw / 2.0, iy)
                cr.line_to(ix + iw - lw / 2.0, iy)
                cr.stroke()
            cr.set_source_rgba(a[0], a[1], a[2], 0.92)
            cr.set_line_width(2.0)
            cr.set_line_cap(cairo.LINE_CAP_ROUND)
            cr.move_to(ix + 1.0, iy)
            cr.line_to(ix + iw - 1.0, iy)
            cr.stroke()

    def _draw_new_button(self, cr, geo):
        nx, ny, nr = geo["new"]
        hovered = self.hover == ("new",)
        if hovered:
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.10)
            cr.arc(nx, ny, nr, 0, 2 * math.pi)
            cr.fill()
        a = self._accent if hovered else (1.0, 1.0, 1.0)
        alpha = 0.95 if hovered else 0.55
        cr.set_source_rgba(a[0], a[1], a[2], alpha)
        cr.set_line_width(1.6)
        cr.set_line_cap(cairo.LINE_CAP_ROUND)
        d = 5.0
        cr.move_to(nx - d, ny)
        cr.line_to(nx + d, ny)
        cr.move_to(nx, ny - d)
        cr.line_to(nx, ny + d)
        cr.stroke()

    def _draw_right(self, cr, geo):
        for cx, cy, r, act in geo["right"]:
            hovered = self.hover == ("right", act)
            if hovered:
                cr.set_source_rgba(1.0, 1.0, 1.0, 0.10)
                cr.arc(cx, cy, r, 0, 2 * math.pi)
                cr.fill()
            if hovered:
                col = self._accent
                alpha = 0.95
            else:
                col = (1.0, 1.0, 1.0)
                alpha = 0.62
            cr.set_source_rgba(col[0], col[1], col[2], alpha)
            cr.set_line_width(1.6)
            cr.set_line_cap(cairo.LINE_CAP_ROUND)
            cr.set_line_join(cairo.LINE_JOIN_ROUND)
            if act == "keys":
                # question mark: hook arc, stem, dot
                cr.new_sub_path()
                cr.arc(cx, cy - 2.5, 3.4, math.pi * 1.05, math.pi * 0.40)
                cr.stroke()
                cr.move_to(cx + 1.05, cy + 0.73)
                cr.line_to(cx, cy + 2.6)
                cr.stroke()
                cr.new_sub_path()
                cr.arc(cx, cy + 6.0, 1.0, 0, 2 * math.pi)
                cr.fill()
            elif act == "ssh":
                # two opposite horizontal arrows
                cr.set_line_width(1.5)
                cr.set_line_cap(cairo.LINE_CAP_ROUND)
                cr.set_line_join(cairo.LINE_JOIN_ROUND)
                # upper arrow pointing right
                cr.move_to(cx - 7.0, cy - 2.5)
                cr.line_to(cx + 7.0, cy - 2.5)
                cr.stroke()
                cr.move_to(cx + 7.0, cy - 2.5)
                cr.line_to(cx + 3.5, cy - 5.0)
                cr.stroke()
                cr.move_to(cx + 7.0, cy - 2.5)
                cr.line_to(cx + 3.5, cy + 0.0)
                cr.stroke()
                # lower arrow pointing left
                cr.move_to(cx + 7.0, cy + 2.5)
                cr.line_to(cx - 7.0, cy + 2.5)
                cr.stroke()
                cr.move_to(cx - 7.0, cy + 2.5)
                cr.line_to(cx - 3.5, cy + 0.0)
                cr.stroke()
                cr.move_to(cx - 7.0, cy + 2.5)
                cr.line_to(cx - 3.5, cy + 5.0)
                cr.stroke()
            elif act == "voice":
                if self._voice_active:
                    cr.set_source_rgba(self._accent[0], self._accent[1], self._accent[2], 0.18)
                    cr.new_sub_path()
                    cr.arc(cx, cy, 11.0, 0, 2 * math.pi)
                    cr.fill()
                    cr.set_source_rgba(self._accent[0], self._accent[1], self._accent[2], 0.95)
                else:
                    cr.set_source_rgba(col[0], col[1], col[2], alpha)
                cr.set_line_width(1.5)
                cr.set_line_cap(cairo.LINE_CAP_ROUND)
                cr.set_line_join(cairo.LINE_JOIN_ROUND)
                # capsule
                cr.new_sub_path()
                cr.arc(cx, cy - 4.0, 2.5, math.pi, 0.0)
                cr.line_to(cx + 2.5, cy + 1.5)
                cr.arc(cx, cy + 1.5, 2.5, 0.0, math.pi)
                cr.close_path()
                cr.stroke()
                # half ring below
                cr.new_sub_path()
                cr.arc(cx, cy + 1.5, 5.5, 0.0, math.pi)
                cr.stroke()
                # stem
                cr.move_to(cx, cy + 7.0)
                cr.line_to(cx, cy + 10.0)
                cr.stroke()
                # foot
                cr.move_to(cx - 3.0, cy + 10.0)
                cr.line_to(cx + 3.0, cy + 10.0)
                cr.stroke()
            elif act == "palette":
                # magnifier with a spark
                cr.arc(cx - 1.5, cy - 1.5, 5.0, 0, 2 * math.pi)
                cr.stroke()
                cr.move_to(cx + 2.2, cy + 2.2)
                cr.line_to(cx + 6.0, cy + 6.0)
                cr.stroke()
                cr.arc(cx - 1.5, cy - 1.5, 1.4, 0, 2 * math.pi)
                cr.fill()
            elif act == "theme":
                # half-filled circle
                cr.arc(cx, cy, 6.5, 0, 2 * math.pi)
                cr.stroke()
                cr.arc(cx, cy, 6.5, math.pi / 2.0, 3.0 * math.pi / 2.0)
                cr.close_path()
                cr.fill()
            else:
                # hud: side panel with gauge bars
                cr.rectangle(cx - 6.5, cy - 5.5, 13.0, 11.0)
                cr.stroke()
                cr.move_to(cx + 1.5, cy - 5.5)
                cr.line_to(cx + 1.5, cy + 5.5)
                cr.stroke()
                cr.move_to(cx - 4.5, cy + 2.0)
                cr.line_to(cx - 1.5, cy + 2.0)
                cr.move_to(cx - 4.5, cy - 1.0)
                cr.line_to(cx - 1.5, cy - 1.0)
                cr.stroke()

    def _draw_label(self, cr, geo):
        if not geo.get("show_label"):
            return
        label = getattr(self.theme, "label", "")
        if not label:
            return
        text = " ".join(label.upper())
        layout = self.area.create_pango_layout(text)
        fd = Pango.FontDescription.from_string(self._font("Ubuntu Sans 8.5"))
        layout.set_font_description(fd)
        lw, lh = layout.get_pixel_size()
        x = geo["label_x"]
        y = (self.area.get_allocated_height() - lh) / 2.0
        cr.set_source_rgba(self._fg[0], self._fg[1], self._fg[2], 0.45)
        cr.move_to(x, y)
        cairoshim.show_layout(cr, layout)

    @staticmethod
    def _rounded_rect(cr, x, y, w, h, r):
        r = min(r, w / 2.0, h / 2.0)
        cr.new_sub_path()
        cr.arc(x + w - r, y + r, r, -math.pi / 2.0, 0)
        cr.arc(x + w - r, y + h - r, r, 0, math.pi / 2.0)
        cr.arc(x + r, y + h - r, r, math.pi / 2.0, math.pi)
        cr.arc(x + r, y + r, r, math.pi, 3.0 * math.pi / 2.0)
        cr.close_path()

    # ---- hit testing ---------------------------------------------------

    def _hit(self, x, y, geo):
        for cx, cy, r, act in geo["win"]:
            if (x - cx) ** 2 + (y - cy) ** 2 <= (r + 2.0) ** 2:
                return ("win", act)
        for i, (tx, ty, tw, th) in enumerate(geo["tabs"]):
            if tx <= x <= tx + tw and ty <= y <= ty + th:
                ccx, ccy, ccr = geo["tabclose"][i]
                if (x - ccx) ** 2 + (y - ccy) ** 2 <= ccr * ccr:
                    return ("tabclose", i)
                return ("tab", i)
        nx, ny, nr = geo["new"]
        if (x - nx) ** 2 + (y - ny) ** 2 <= nr * nr:
            return ("new",)
        for cx, cy, r, act in geo["right"]:
            if (x - cx) ** 2 + (y - cy) ** 2 <= r * r:
                return ("right", act)
        return None

    # ---- events --------------------------------------------------------

    def _on_motion(self, widget, event):
        geo = self._layout(widget.get_allocated_width(), widget.get_allocated_height())
        h = self._hit(event.x, event.y, geo)
        if h != self.hover:
            self.hover = h
            self._cache.invalidate()
        return False

    def _on_leave(self, widget, event):
        if self.hover is not None:
            self.hover = None
            self._cache.invalidate()
        return False

    def _on_press(self, widget, event):
        geo = self._layout(widget.get_allocated_width(), widget.get_allocated_height())
        x, y = event.x, event.y
        if event.button == 1:
            for cx, cy, r, act in geo["win"]:
                if (x - cx) ** 2 + (y - cy) ** 2 <= (r + 2.0) ** 2:
                    self.emit("action", act)
                    return True
            for i, (tx, ty, tw, th) in enumerate(geo["tabs"]):
                if tx <= x <= tx + tw and ty <= y <= ty + th:
                    ccx, ccy, ccr = geo["tabclose"][i]
                    if (x - ccx) ** 2 + (y - ccy) ** 2 <= ccr * ccr:
                        self.emit("tab-closed", i)
                        return True
                    self.emit("tab-selected", i)
                    return True
            nx, ny, nr = geo["new"]
            if (x - nx) ** 2 + (y - ny) ** 2 <= nr * nr:
                self.emit("new-tab")
                return True
            for cx, cy, r, act in geo["right"]:
                if (x - cx) ** 2 + (y - cy) ** 2 <= r * r:
                    self.emit("action", act)
                    return True

            # empty space: double click maximizes, single press starts move drag
            now = time.monotonic()
            is_double = (
                self._last_click is not None
                and now - self._last_click[0] < 0.35
                and abs(x - self._last_click[1]) < 6.0
                and abs(y - self._last_click[2]) < 6.0
            )
            self._last_click = (now, x, y)
            if is_double:
                self._last_click = None
                self.emit("action", "maximize")
                return True
            top = self.get_toplevel()
            if top is not None and hasattr(top, "begin_move_drag"):
                try:
                    top.begin_move_drag(event.button, int(event.x_root), int(event.y_root), event.time)
                except Exception:  # noqa: BLE001
                    pass
            return True
        if event.button == 2:
            for i, (tx, ty, tw, th) in enumerate(geo["tabs"]):
                if tx <= x <= tx + tw and ty <= y <= ty + th:
                    self.emit("tab-closed", i)
                    return True
        return False

    def _on_scroll(self, widget, event):
        if not self.tabs:
            return False
        try:
            direction = event.direction
        except Exception:  # noqa: BLE001
            return False
        delta = 0
        if direction == Gdk.ScrollDirection.UP:
            delta = -1
        elif direction == Gdk.ScrollDirection.DOWN:
            delta = 1
        elif direction == Gdk.ScrollDirection.SMOOTH:
            ok, dx, dy = event.get_scroll_deltas()
            if ok and abs(dy) > 0.01:
                delta = 1 if dy > 0 else -1
        if delta == 0:
            return False
        cur = self.active if self.active >= 0 else 0
        nxt = (cur + delta) % len(self.tabs)
        self.emit("tab-selected", nxt)
        return True
