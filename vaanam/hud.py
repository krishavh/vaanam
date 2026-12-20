"""HUD side panel: clock, system gauges, AI cluster status, top processes and session info (cairo drawn)."""

import collections
import math
import os
import sys
import time

import cairo
import gi

gi.require_version("Gtk", "3.0")
gi.require_version("Pango", "1.0")
from gi.repository import Gdk, GLib, GObject, Gtk, Pango

from . import cairoshim
from . import platform as _platform
from . import themes
from .sysmon import ServerMon, SysMon

UI_FONT = "Ubuntu Sans"
MONO_FONT = "Ubuntu Mono"

HIST = 60
PAD = 18.0
SECTION_GAP = 20.0
LABEL_GAP = 10.0

GREEN = (0.373, 0.890, 0.631)
AMBER = (1.000, 0.820, 0.400)
RED = (1.000, 0.420, 0.420)


def human_bytes(n):
    """Format a byte count with binary units."""
    try:
        n = float(n)
    except (TypeError, ValueError):
        return "0 B"
    if n < 0 or n != n:
        n = 0.0
    units = ("B", "kB", "MB", "GB", "TB")
    i = 0
    while n >= 1024.0 and i < len(units) - 1:
        n /= 1024.0
        i += 1
    if i == 0:
        return "%d B" % int(n)
    return "%.1f %s" % (n, units[i])


def human_rate(bps):
    """Format a byte-per-second rate."""
    try:
        v = float(bps)
    except (TypeError, ValueError):
        v = 0.0
    if v < 0 or v != v:
        v = 0.0
    return human_bytes(v) + "/s"


def _round_rect(cr, x, y, w, h, r):
    """Append a rounded rectangle path to the current path."""
    if w <= 0 or h <= 0:
        return
    r = max(0.0, min(float(r), w / 2.0, h / 2.0))
    cr.new_sub_path()
    cr.arc(x + w - r, y + r, r, -math.pi / 2.0, 0.0)
    cr.arc(x + w - r, y + h - r, r, 0.0, math.pi / 2.0)
    cr.arc(x + r, y + h - r, r, math.pi / 2.0, math.pi)
    cr.arc(x + r, y + r, r, math.pi, 3.0 * math.pi / 2.0)
    cr.close_path()


def _spark_path(cr, pts, x, y, w, h):
    """Build a smooth sparkline path from normalized samples (oldest first)."""
    n = len(pts)
    if n < 2 or w <= 0 or h <= 0:
        return False
    step = w / float(n - 1)
    coords = []
    for i, v in enumerate(pts):
        try:
            v = float(v)
        except (TypeError, ValueError):
            v = 0.0
        if v != v:
            v = 0.0
        v = max(0.0, min(1.0, v))
        coords.append((x + i * step, y + h - v * h))
    cr.move_to(coords[0][0], coords[0][1])
    for i in range(1, len(coords)):
        px, py = coords[i - 1]
        cx, cy = coords[i]
        mx = (px + cx) / 2.0
        cr.curve_to(mx, py, mx, cy, cx, cy)
    return True


def _spaced(text):
    """Letter-space a short label with thin spaces (fallback)."""
    return "\u2009".join(text.upper())


class _TopProcs:
    """Samples the busiest processes from /proc using utime+stime deltas."""

    def __init__(self):
        self._prev = {}
        self._prev_total = None
        self._prev_time = None
        self._top = []
        try:
            self._clk = float(os.sysconf("SC_CLK_TCK"))
        except (ValueError, OSError, AttributeError):
            self._clk = 100.0
        if self._clk <= 0.0:
            self._clk = 100.0
        try:
            self._ncpu = float(os.cpu_count() or 1)
        except Exception:  # noqa: BLE001
            self._ncpu = 1.0

    @staticmethod
    def _read_total():
        try:
            with open("/proc/stat", "r") as f:
                line = f.readline()
        except (OSError, ValueError):
            return None
        parts = line.split()
        if len(parts) < 5 or parts[0] != "cpu":
            return None
        try:
            vals = [int(p) for p in parts[1:9]]
        except ValueError:
            return None
        return sum(vals)

    def _sample_mac(self):
        """macOS sampler: platform.top_processes() for pid list and CPU seconds."""
        now = time.monotonic()
        total = None
        try:
            ct = _platform.Stats.cpu_times()
            if ct is not None:
                total = float(ct[1])
        except Exception:
            total = None
        cur = {}
        try:
            rows = _platform.top_processes() or []
        except Exception:
            rows = []
        for pid, secs, name in rows:
            if pid <= 0:
                continue
            cur[str(pid)] = (float(secs), name)

        out_list = []
        dt_wall = None
        if self._prev_time is not None:
            dt_wall = now - self._prev_time
        dtot = None
        if total is not None and self._prev_total is not None:
            dtot = total - self._prev_total
        if dt_wall is not None and dt_wall > 0.0:
            for pid, (secs, comm) in cur.items():
                prev = self._prev.get(pid)
                if prev is None:
                    continue
                d = secs - prev[0]
                if d <= 0.0:
                    continue
                if dtot is not None and dtot > 0.0:
                    ticks_per_sec = dtot / dt_wall
                    frac = (d * ticks_per_sec / dtot) * self._ncpu
                else:
                    frac = d / dt_wall
                if frac > 0.0:
                    out_list.append((comm, frac))
        self._prev = cur
        self._prev_total = total
        self._prev_time = now
        out_list.sort(key=lambda item: item[1], reverse=True)
        self._top = out_list[:4]
        return self._top

    def sample(self):
        """Update and return [(name, cpu_fraction)] for the busiest processes."""
        if _platform.IS_MAC:
            try:
                return self._sample_mac()
            except Exception as exc:  # noqa: BLE001
                print("hud: mac proc sample failed: %s" % (exc,), file=sys.stderr)
                return self._top
        total = self._read_total()
        cur = {}
        try:
            pids = [p for p in os.listdir("/proc") if p.isdigit()]
        except (OSError, ValueError):
            pids = []
        for pid in pids:
            try:
                with open("/proc/%s/stat" % pid, "r") as f:
                    raw = f.read()
            except (OSError, ValueError):
                continue
            lp = raw.find("(")
            rp = raw.rfind(")")
            if lp < 0 or rp <= lp:
                continue
            comm = raw[lp + 1:rp]
            rest = raw[rp + 2:].split()
            if len(rest) < 13:
                continue
            try:
                utime = int(rest[11])
                stime = int(rest[12])
            except ValueError:
                continue
            cur[pid] = (utime + stime, comm)

        out = []
        if total is not None and self._prev_total is not None:
            dtot = total - self._prev_total
            if dtot > 0:
                for pid, (ticks, comm) in cur.items():
                    prev = self._prev.get(pid)
                    if prev is None:
                        continue
                    d = ticks - prev[0]
                    if d <= 0:
                        continue
                    frac = (d / float(dtot)) * self._ncpu
                    if frac > 0.0:
                        out.append((comm, frac))
        self._prev = cur
        self._prev_total = total
        out.sort(key=lambda item: item[1], reverse=True)
        self._top = out[:4]
        return self._top

    def top(self):
        """Last sampled top list."""
        return self._top


class Hud(Gtk.DrawingArea):
    """Cairo-drawn side panel with system, cluster and session information."""

    __gsignals__ = {
        "cluster-activated": (GObject.SignalFlags.RUN_FIRST, None, (str,)),
    }

    def __init__(self, config, theme):
        super().__init__()
        self.config = config
        self.set_size_request(264, -1)
        self.set_vexpand(True)
        self.set_hexpand(False)
        self.set_app_paintable(True)

        self._cluster_rows = []
        self._hover_cluster = None
        self._cursor_pointer = None
        self._cursor_default = None
        self.add_events(Gdk.EventMask.BUTTON_PRESS_MASK |
                        Gdk.EventMask.POINTER_MOTION_MASK |
                        Gdk.EventMask.LEAVE_NOTIFY_MASK)
        self.connect("button-press-event", self._on_button_press)
        self.connect("motion-notify-event", self._on_motion)
        self.connect("leave-notify-event", self._on_leave)

        self._accent = themes.hex_to_rgb(theme.accent)
        self._fg = themes.hex_to_rgb(theme.fg)
        self._cwd = None
        self._branch = None

        self._mon = SysMon()
        self._server = None
        self._ai_label = str(config.get("ai.label", "LOCAL AI") or "LOCAL AI").upper()
        self._clusters = []
        self._clusters_sig = None
        self._remote = None
        try:
            if config.get("ai.monitor", True):
                url = config.get("ai.health_url", "") or ""
                if url:
                    self._server = ServerMon(url)
                    self._server.start()
        except Exception as exc:  # noqa: BLE001
            print("hud: server monitor failed: %s" % (exc,), file=sys.stderr)
            self._server = None

        self._procs = _TopProcs()

        self._cpu_hist = collections.deque(maxlen=HIST)
        self._rx_hist = collections.deque(maxlen=HIST)
        self._tx_hist = collections.deque(maxlen=HIST)
        self._dec_hist = collections.deque(maxlen=HIST)

        self._disp = {"cpu": 0.0, "mem": 0.0, "disk": 0.0, "rx": 0.0, "tx": 0.0, "dec": 0.0}
        self._target = dict(self._disp)
        self._last = None
        self._anim_id = None
        self._anim_until = 0.0
        self._sample_id = None
        self._proc_id = None
        self._pulse = 0.0
        self._active = True
        self._idle_skip = 0
        self._last_sig = None
        self._anim_steps = 0

        # cached: the window repaints every frame, the HUD content changes about once a second
        self._cache = cairoshim.DrawCache(self, lambda cr, w, h: self._on_draw(self, cr))

        self.connect("map", self._on_map)
        self._sample_id = GLib.timeout_add(1000, self._tick)
        self._proc_id = GLib.timeout_add(3000, self._tick_procs)
        self._tick()
        self._tick_procs()

    # -- lifecycle ---------------------------------------------------------

    def stop(self):
        """Stop timers and the cluster poller."""
        for attr in ("_sample_id", "_anim_id", "_proc_id"):
            sid = getattr(self, attr, None)
            if sid is not None:
                try:
                    GLib.source_remove(sid)
                except Exception:  # noqa: BLE001
                    pass
                setattr(self, attr, None)
        if self._server is not None:
            try:
                self._server.stop()
            except Exception as exc:  # noqa: BLE001
                print("hud: server stop failed: %s" % (exc,), file=sys.stderr)
            self._server = None

    def set_activity(self, active):
        """Tell the HUD whether the user is active (typing/output) or idle."""
        active = bool(active)
        if active == self._active:
            return
        self._active = active
        self._idle_skip = 0
        self._reschedule_timers()

    def _reschedule_timers(self):
        """Re-arm the sampling and process timers with the current intervals."""
        try:
            if self._sample_id is not None:
                GLib.source_remove(self._sample_id)
        except Exception:  # noqa: BLE001
            pass
        self._sample_id = GLib.timeout_add(1000, self._tick)
        try:
            if self._proc_id is not None:
                GLib.source_remove(self._proc_id)
        except Exception:  # noqa: BLE001
            pass
        self._proc_id = GLib.timeout_add(3000 if self._active else 6000, self._tick_procs)

    def _on_map(self, widget):
        """Refresh immediately when the widget becomes mapped again."""
        try:
            self._tick()
            self._tick_procs()
        except Exception as exc:  # noqa: BLE001
            print("hud: map refresh failed: %s" % (exc,), file=sys.stderr)
        return False

    def _cluster_at(self, x, y):
        """Return the cluster name whose row contains the point, or None."""
        for rx, ry, rw, rh, name in self._cluster_rows:
            if rx <= x <= rx + rw and ry <= y <= ry + rh:
                return name
        return None

    def _set_cursor(self, pointer):
        """Set the pointer cursor on the HUD window."""
        win = self.get_window()
        if win is None:
            return
        try:
            display = self.get_display() or Gdk.Display.get_default()
            if display is None:
                return
            if pointer:
                if self._cursor_pointer is None:
                    self._cursor_pointer = Gdk.Cursor.new_from_name(display, "pointer")
                cur = self._cursor_pointer
            else:
                if self._cursor_default is None:
                    self._cursor_default = Gdk.Cursor.new_from_name(display, "default")
                cur = self._cursor_default
            win.set_cursor(cur)
        except Exception as exc:  # noqa: BLE001
            print("hud: cursor failed: %s" % (exc,), file=sys.stderr)

    def _on_motion(self, widget, event):
        try:
            x = float(event.x)
            y = float(event.y)
        except Exception:  # noqa: BLE001
            return False
        name = self._cluster_at(x, y)
        if name != self._hover_cluster:
            self._hover_cluster = name
            self._set_cursor(name is not None)
            self._maybe_redraw()
        return False

    def _on_leave(self, widget, event):
        if self._hover_cluster is not None:
            self._hover_cluster = None
            self._set_cursor(False)
            self._maybe_redraw()
        return False

    def _on_button_press(self, widget, event):
        try:
            if event.button != 1 or event.type != Gdk.EventType.BUTTON_PRESS:
                return False
            x = float(event.x)
            y = float(event.y)
        except Exception:  # noqa: BLE001
            return False
        name = self._cluster_at(x, y)
        if name is None:
            return False
        try:
            self.emit("cluster-activated", name)
        except Exception as exc:  # noqa: BLE001
            print("hud: cluster signal failed: %s" % (exc,), file=sys.stderr)
        return True

    def set_theme(self, theme):
        """Update accent and foreground colors."""
        self._accent = themes.hex_to_rgb(theme.accent)
        self._fg = themes.hex_to_rgb(theme.fg)
        self._last_sig = None
        self._cache.invalidate()

    def set_context(self, cwd, branch):
        """Store the active directory and git branch."""
        if cwd == self._cwd and branch == self._branch:
            return
        self._cwd = cwd
        self._branch = branch
        self._maybe_redraw()

    def set_clusters(self, snapshot):
        """Store the latest cluster snapshot; invalidate only when visible data changed."""
        try:
            items = list(snapshot or [])
        except Exception:  # noqa: BLE001
            items = []
        sig = []
        for c in items:
            try:
                name = str(c.get("name", ""))
                ok = c.get("ok")
                ms = c.get("ms")
                ms_r = None if ms is None else round(float(ms), 1)
                hist = c.get("history") or []
                sig.append((name, ok, ms_r, len(hist)))
            except Exception:  # noqa: BLE001
                sig.append(("", None, None, 0))
        sig = tuple(sig)
        if sig == self._clusters_sig:
            return
        self._clusters_sig = sig
        self._clusters = items
        self._maybe_redraw()

    def set_remote(self, host):
        """Show a remote host line in the footer instead of the local folder/branch."""
        if host == self._remote:
            return
        self._remote = host
        self._maybe_redraw()

    # -- sampling ----------------------------------------------------------

    def _tick_procs(self):
        if not self.get_mapped():
            return True
        try:
            self._procs.sample()
        except Exception as exc:  # noqa: BLE001
            print("hud: proc sample failed: %s" % (exc,), file=sys.stderr)
        self._maybe_redraw()
        return True

    def _tick(self):
        if not self.get_mapped():
            return True
        if not self._active:
            self._idle_skip += 1
            if self._idle_skip % 2 != 0:
                self._maybe_redraw()
                return True
        try:
            s = self._mon.sample()
        except Exception as exc:  # noqa: BLE001
            print("hud: sample failed: %s" % (exc,), file=sys.stderr)
            return True
        self._last = s
        self._cpu_hist.append(float(s.get("cpu", 0.0)))
        self._rx_hist.append(float(s.get("net_rx", 0.0)))
        self._tx_hist.append(float(s.get("net_tx", 0.0)))

        dec = 0.0
        if self._server is not None and self._server.latest is not None:
            dec = float(self._server.latest.get("decode_tps", 0.0) or 0.0)
        self._dec_hist.append(dec)

        mem_total = float(s.get("mem_total", 0) or 0)
        mem_used = float(s.get("mem_used", 0) or 0)
        disk_total = float(s.get("disk_total", 0) or 0)
        disk_used = float(s.get("disk_used", 0) or 0)

        self._target["cpu"] = max(0.0, min(1.0, float(s.get("cpu", 0.0))))
        self._target["mem"] = (mem_used / mem_total) if mem_total > 0 else 0.0
        self._target["disk"] = (disk_used / disk_total) if disk_total > 0 else 0.0
        self._target["rx"] = float(s.get("net_rx", 0.0))
        self._target["tx"] = float(s.get("net_tx", 0.0))
        self._target["dec"] = dec

        if not self._active:
            self._disp = dict(self._target)
            self._maybe_redraw()
            return True

        if self._visible_change():
            self._anim_steps = 3
            self._anim_until = time.monotonic() + 0.27
            if self._anim_id is None:
                self._anim_id = GLib.timeout_add(90, self._animate)
        else:
            self._disp = dict(self._target)
        self._maybe_redraw()
        return True

    def _visible_change(self):
        """True when any eased value moves by more than 1% of its display range."""
        ranges = {
            "cpu": 1.0,
            "mem": 1.0,
            "disk": 1.0,
            "rx": max(list(self._rx_hist) + [1.0]),
            "tx": max(list(self._tx_hist) + [1.0]),
            "dec": max(list(self._dec_hist) + [1.0]),
        }
        for key, cur in self._disp.items():
            tgt = self._target.get(key, 0.0)
            rng = ranges.get(key, 1.0)
            if rng <= 0.0:
                rng = 1.0
            if abs(tgt - cur) > 0.01 * rng:
                return True
        return False

    def _animate(self):
        now = time.monotonic()
        moving = False
        for key in self._disp:
            cur = self._disp[key]
            tgt = self._target.get(key, 0.0)
            d = tgt - cur
            if abs(d) > 1e-4:
                cur += d * 0.5
                if abs(tgt - cur) < 1e-4:
                    cur = tgt
                else:
                    moving = True
                self._disp[key] = cur
        self._pulse = (self._pulse + 0.08) % (2.0 * math.pi)
        self._anim_steps -= 1
        self._maybe_redraw()
        if moving and self._anim_steps > 0 and now < self._anim_until:
            return True
        self._anim_id = None
        return False

    def _signature(self):
        """Tuple of rounded visible values; used to skip redundant redraws."""
        now = time.localtime()
        clock = time.strftime("%H:%M:%S", now)
        s = self._last or {}
        cpu_pct = int(round(self._disp.get("cpu", 0.0) * 100.0))
        cores = s.get("cores") or []
        core_sig = tuple(int(round(float(v) * 20.0)) for v in cores[:32])
        mem_txt = "%s / %s" % (human_bytes(float(s.get("mem_used", 0) or 0)),
                               human_bytes(float(s.get("mem_total", 0) or 0)))
        disk_txt = "%s / %s" % (human_bytes(float(s.get("disk_used", 0) or 0)),
                                human_bytes(float(s.get("disk_total", 0) or 0)))
        rx_txt = human_rate(self._disp.get("rx", 0.0))
        tx_txt = human_rate(self._disp.get("tx", 0.0))
        cpu_last = round(self._cpu_hist[-1], 2) if self._cpu_hist else 0.0
        rx_last = round(self._rx_hist[-1], 2) if self._rx_hist else 0.0
        tx_last = round(self._tx_hist[-1], 2) if self._tx_hist else 0.0
        dec_last = round(self._dec_hist[-1], 2) if self._dec_hist else 0.0
        ai_sig = None
        if self._server is not None and self._server.latest is not None:
            latest = self._server.latest
            ai_sig = (bool(latest.get("ok")),
                      str(latest.get("model", "") or ""),
                      int(latest.get("connections", 0) or 0),
                      int(latest.get("waiting", 0) or 0),
                      str(latest.get("vision", "") or ""),
                      round(self._disp.get("dec", 0.0), 1))
        top_sig = tuple((str(n), int(round(f * 100.0))) for n, f in self._procs.top())
        ctx_sig = (self._cwd, self._branch, self._remote)
        return (clock, cpu_pct, core_sig, mem_txt, disk_txt, rx_txt, tx_txt,
                cpu_last, rx_last, tx_last, dec_last, ai_sig,
                self._clusters_sig, top_sig, ctx_sig, self._hover_cluster)

    def _maybe_redraw(self):
        """Invalidate the cache only when the visible signature changed."""
        try:
            sig = self._signature()
        except Exception as exc:  # noqa: BLE001
            print("hud: signature failed: %s" % (exc,), file=sys.stderr)
            self._cache.invalidate()
            return
        if sig == self._last_sig:
            return
        self._last_sig = sig
        self._cache.invalidate()

    # -- drawing helpers ---------------------------------------------------

    def _layout(self, text, font, width=None, ellipsize=False, spacing=None):
        layout = self.create_pango_layout(text)
        try:
            layout.set_font_description(
                Pango.FontDescription.from_string(_platform.ui_font(font)))
        except Exception:  # noqa: BLE001
            pass
        if spacing is not None:
            try:
                attrs = Pango.AttrList()
                attrs.insert(Pango.attr_letter_spacing_new(int(spacing)))
                layout.set_attributes(attrs)
            except Exception:  # noqa: BLE001
                pass
        if width is not None:
            layout.set_width(int(max(1.0, width) * Pango.SCALE))
            if ellipsize:
                layout.set_ellipsize(Pango.EllipsizeMode.END)
        return layout

    def _baseline(self, layout):
        try:
            return layout.get_baseline() / float(Pango.SCALE)
        except Exception:  # noqa: BLE001
            return layout.get_pixel_size()[1] * 0.8

    def _text(self, cr, text, font, x, y, color, alpha=1.0, width=None,
              ellipsize=False, align="left", spacing=None):
        layout = self._layout(text, font, width, ellipsize, spacing)
        pw, ph = layout.get_pixel_size()
        if align == "right":
            x = x - pw
        elif align == "center":
            x = x - pw / 2.0
        cr.set_source_rgba(color[0], color[1], color[2], alpha)
        cr.move_to(x, y)
        cairoshim.show_layout(cr, layout)
        return pw, ph

    def _section(self, cr, text, x, y):
        """Draw a small-caps section label; returns its pixel height."""
        layout = self._layout(text.upper(), UI_FONT + " 8.5", spacing=1800)
        pw, ph = layout.get_pixel_size()
        cr.set_source_rgba(self._fg[0], self._fg[1], self._fg[2], 0.50)
        cr.move_to(x, y)
        cairoshim.show_layout(cr, layout)
        return float(ph)

    def _sparkline(self, cr, hist, x, y, w, h, color, alpha=1.0, scale_max=None):
        pts = list(hist)
        if len(pts) < 2:
            return
        if scale_max is None:
            scale_max = max(pts) if pts else 0.0
        if scale_max <= 0.0:
            scale_max = 1.0
        norm = [max(0.0, min(1.0, float(v) / scale_max)) for v in pts]
        cr.save()
        cr.rectangle(x, y, w, h)
        cr.clip()
        if _spark_path(cr, norm, x, y, w, h):
            cr.set_line_width(1.5)
            cr.set_line_join(cairo.LINE_JOIN_ROUND)
            cr.set_source_rgba(color[0], color[1], color[2], alpha)
            cr.stroke()
            if _spark_path(cr, norm, x, y, w, h):
                cr.line_to(x + w, y + h)
                cr.line_to(x, y + h)
                cr.close_path()
                grad = cairo.LinearGradient(0.0, y, 0.0, y + h)
                grad.add_color_stop_rgba(0.0, color[0], color[1], color[2], 0.28 * alpha)
                grad.add_color_stop_rgba(1.0, color[0], color[1], color[2], 0.0)
                cr.set_source(grad)
                cr.fill()
        cr.restore()

    def _baseline_line(self, cr, x, y, w, h):
        """Faint horizontal baseline for an all-zero history."""
        cr.save()
        cr.set_source_rgba(1.0, 1.0, 1.0, 0.10)
        cr.set_line_width(1.0)
        cr.move_to(x, y + h - 0.5)
        cr.line_to(x + w, y + h - 0.5)
        cr.stroke()
        cr.restore()

    def _cluster_spark(self, cr, hist, x, y, w, h, color, alpha=0.8):
        """Draw a tiny sparkline; None values create gaps."""
        pts = list(hist or [])
        if len(pts) < 2 or w <= 0 or h <= 0:
            return
        vals = []
        for v in pts:
            if v is None:
                vals.append(None)
            else:
                try:
                    vals.append(float(v))
                except (TypeError, ValueError):
                    vals.append(None)
        nums = [v for v in vals if v is not None]
        if not nums:
            return
        smax = max(nums)
        if smax < 1.0:
            smax = 1.0
        n = len(vals)
        step = w / float(n - 1)
        cr.save()
        cr.rectangle(x, y, w, h)
        cr.clip()
        cr.set_line_width(1.2)
        cr.set_line_join(cairo.LINE_JOIN_ROUND)
        cr.set_source_rgba(color[0], color[1], color[2], alpha)
        started = False
        for i, v in enumerate(vals):
            if v is None:
                started = False
                continue
            px = x + i * step
            py = y + h - max(0.0, min(1.0, v / smax)) * h
            if not started:
                cr.move_to(px, py)
                started = True
            else:
                cr.line_to(px, py)
        cr.stroke()
        cr.restore()

    @staticmethod
    def _fmt_ms(ms):
        """Format a latency in milliseconds for the cluster rows."""
        try:
            v = float(ms)
        except (TypeError, ValueError):
            return "..."
        if v < 1.0:
            return "< 1 ms"
        if v > 999.0:
            return "%.1f s" % (v / 1000.0)
        return "%d ms" % int(round(v))

    def _cluster_row(self, cr, x0, x1, cw, y, c):
        """Draw one cluster status row."""
        try:
            name = str(c.get("name", "") or "")
            ok = c.get("ok")
            ms = c.get("ms")
            hist = c.get("history") or []
        except Exception:  # noqa: BLE001
            return
        self._cluster_rows.append((x0 - 4.0, y, cw + 8.0, 22.0, name))
        hovered = (name == self._hover_cluster)
        if hovered:
            _round_rect(cr, x0 - 4.0, y, cw + 8.0, 22.0, 6.0)
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.06)
            cr.fill()
        cy = y + 11.0
        if ok is True:
            col = (0.290, 0.871, 0.502)
            cr.set_source_rgba(col[0], col[1], col[2], 0.18)
            cr.new_sub_path()
            cr.arc(x0 + 4.0, cy, 7.0, 0.0, 2.0 * math.pi)
            cr.fill()
            cr.set_source_rgba(col[0], col[1], col[2], 0.95)
        elif ok is False:
            col = (1.000, 0.420, 0.420)
            cr.set_source_rgba(col[0], col[1], col[2], 0.95)
        else:
            col = self._fg
            cr.set_source_rgba(col[0], col[1], col[2], 0.35)
        cr.new_sub_path()
        cr.arc(x0 + 4.0, cy, 3.5, 0.0, 2.0 * math.pi)
        cr.fill()

        name_w = min(96.0, max(20.0, cw - 14.0 - 70.0 - 4.0 - 44.0))
        self._text(cr, name, UI_FONT + " 10", x0 + 14.0, y + 3.0,
                   self._fg, 0.85, width=name_w, ellipsize=True)

        spark_x = x0 + 14.0 + name_w + 4.0
        self._cluster_spark(cr, hist, spark_x, y + 5.0, 70.0, 12.0, self._accent, 0.8)

        if hovered:
            self._text(cr, "\u21c4", UI_FONT + " 11", x1, y + 3.0,
                       self._accent, 0.95, align="right")
        elif ok is False:
            self._text(cr, "down", MONO_FONT + " 10", x1, y + 3.0,
                       (1.000, 0.420, 0.420), 0.95, align="right")
        elif ok is None:
            self._text(cr, "...", MONO_FONT + " 10", x1, y + 3.0,
                       self._fg, 0.85, align="right")
        else:
            self._text(cr, self._fmt_ms(ms), MONO_FONT + " 10", x1, y + 3.0,
                       self._fg, 0.85, align="right")

    def _bar(self, cr, x, y, w, h, frac, color):
        frac = max(0.0, min(1.0, float(frac)))
        _round_rect(cr, x, y, w, h, h / 2.0)
        cr.set_source_rgba(1.0, 1.0, 1.0, 0.08)
        cr.fill()
        fw = w * frac
        if fw > 0.5:
            _round_rect(cr, x, y, max(fw, h), h, h / 2.0)
            grad = cairo.LinearGradient(x, y, x + max(fw, h), y)
            grad.add_color_stop_rgba(0.0, color[0], color[1], color[2], 0.95)
            grad.add_color_stop_rgba(1.0, min(1.0, color[0] + 0.25),
                                     min(1.0, color[1] + 0.25), min(1.0, color[2] + 0.25), 0.95)
            cr.set_source(grad)
            cr.fill()

    def _arrow(self, cr, x, y, up, color, alpha=0.75):
        cr.save()
        cr.set_source_rgba(color[0], color[1], color[2], alpha)
        cr.set_line_width(1.4)
        cr.set_line_cap(cairo.LINE_CAP_ROUND)
        cr.set_line_join(cairo.LINE_JOIN_ROUND)
        if up:
            cr.move_to(x, y + 5.0)
            cr.line_to(x, y)
            cr.move_to(x - 3.0, y + 3.0)
            cr.line_to(x, y)
            cr.line_to(x + 3.0, y + 3.0)
        else:
            cr.move_to(x, y)
            cr.line_to(x, y + 5.0)
            cr.move_to(x - 3.0, y + 2.0)
            cr.line_to(x, y + 5.0)
            cr.line_to(x + 3.0, y + 2.0)
        cr.stroke()
        cr.restore()

    def _branch_glyph(self, cr, x, y, color, alpha=0.7):
        cr.save()
        cr.set_source_rgba(color[0], color[1], color[2], alpha)
        cr.set_line_width(1.3)
        cr.set_line_cap(cairo.LINE_CAP_ROUND)
        cr.new_sub_path()
        cr.arc(x + 2.0, y + 1.5, 1.6, 0.0, 2.0 * math.pi)
        cr.stroke()
        cr.new_sub_path()
        cr.arc(x + 2.0, y + 9.5, 1.6, 0.0, 2.0 * math.pi)
        cr.stroke()
        cr.new_sub_path()
        cr.arc(x + 8.0, y + 5.5, 1.6, 0.0, 2.0 * math.pi)
        cr.stroke()
        cr.move_to(x + 2.0, y + 3.1)
        cr.line_to(x + 2.0, y + 7.9)
        cr.stroke()
        cr.move_to(x + 2.0, y + 5.5)
        cr.curve_to(x + 4.0, y + 5.5, x + 6.0, y + 5.5, x + 6.4, y + 5.5)
        cr.stroke()
        cr.restore()

    def _folder_glyph(self, cr, x, y, color, alpha=0.7):
        cr.save()
        cr.set_source_rgba(color[0], color[1], color[2], alpha)
        cr.set_line_width(1.3)
        cr.set_line_join(cairo.LINE_JOIN_ROUND)
        cr.move_to(x + 0.5, y + 2.5)
        cr.line_to(x + 4.0, y + 2.5)
        cr.line_to(x + 5.5, y + 4.0)
        cr.line_to(x + 10.5, y + 4.0)
        cr.line_to(x + 10.5, y + 10.5)
        cr.line_to(x + 0.5, y + 10.5)
        cr.close_path()
        cr.stroke()
        cr.restore()

    # -- main draw ---------------------------------------------------------

    def _on_draw(self, widget, cr):
        try:
            self._draw(cr)
        except Exception as exc:  # noqa: BLE001
            print("hud: draw failed: %s" % (exc,), file=sys.stderr)
        return False

    def _draw(self, cr):
        self._cluster_rows = []
        alloc = self.get_allocation()
        w = float(alloc.width)
        h = float(alloc.height)
        if w < 60.0 or h < 60.0:
            return
        x0 = PAD
        x1 = w - PAD
        cw = x1 - x0
        if cw < 40.0:
            return

        s = self._last or {}
        y = PAD

        # ---- CLOCK -------------------------------------------------------
        now = time.localtime()
        hhmm = time.strftime("%H:%M", now)
        t_layout = self._layout(hhmm, UI_FONT + " Light 40")
        tw, th = t_layout.get_pixel_size()
        tb = self._baseline(t_layout)
        cr.set_source_rgba(self._fg[0], self._fg[1], self._fg[2], 0.95)
        cr.move_to(x0, y)
        cairoshim.show_layout(cr, t_layout)

        sec_layout = self._layout(time.strftime("%S", now), UI_FONT + " 13")
        sw, sh = sec_layout.get_pixel_size()
        sb = self._baseline(sec_layout)
        cr.set_source_rgba(self._accent[0], self._accent[1], self._accent[2], 0.95)
        cr.move_to(x0 + tw + 6.0, y + tb - sb)
        cairoshim.show_layout(cr, sec_layout)

        date_layout = self._layout(time.strftime("%A %d %B", now), UI_FONT + " 10")
        dw, dh = date_layout.get_pixel_size()
        cr.set_source_rgba(self._fg[0], self._fg[1], self._fg[2], 0.60)
        cr.move_to(x0, y + th + 2.0)
        cairoshim.show_layout(cr, date_layout)
        y += th + 2.0 + dh + SECTION_GAP

        # ---- SYSTEM ------------------------------------------------------
        y += self._section(cr, "System", x0, y) + LABEL_GAP

        cpu = self._disp["cpu"]
        bar_h = 44.0
        bar_w = 8.0
        bar_gap = 5.0
        info_h = 14.0
        info_gap = 4.0
        content_h = bar_h + info_gap + info_h
        row_h = max(72.0, content_h + 24.0)
        if row_h < 86.0:
            row_h = 86.0

        ring_cx = x0 + 30.0
        ring_cy = y + row_h / 2.0
        ring_r = 30.0
        cr.set_line_width(5.0)
        cr.set_line_cap(cairo.LINE_CAP_ROUND)
        cr.set_source_rgba(1.0, 1.0, 1.0, 0.08)
        cr.new_sub_path()
        cr.arc(ring_cx, ring_cy, ring_r, 0.0, 2.0 * math.pi)
        cr.stroke()
        a0 = -math.pi / 2.0
        a1 = a0 + 2.0 * math.pi * max(0.0, min(1.0, cpu))
        if a1 > a0 + 0.01:
            cr.set_source_rgba(self._accent[0], self._accent[1], self._accent[2], 0.18)
            cr.set_line_width(11.0)
            cr.new_sub_path()
            cr.arc(ring_cx, ring_cy, ring_r, a0, a1)
            cr.stroke()
            cr.set_source_rgba(self._accent[0], self._accent[1], self._accent[2], 0.95)
            cr.set_line_width(5.0)
            cr.new_sub_path()
            cr.arc(ring_cx, ring_cy, ring_r, a0, a1)
            cr.stroke()

        pct = "%d" % int(round(cpu * 100.0))
        p_layout = self._layout(pct, MONO_FONT + " 15")
        pw, ph = p_layout.get_pixel_size()
        pb = self._baseline(p_layout)
        pct_layout = self._layout("%", UI_FONT + " 8")
        qw, qh = pct_layout.get_pixel_size()
        qb = self._baseline(pct_layout)
        total_w = pw + 1.0 + qw
        px = ring_cx - total_w / 2.0
        cr.set_source_rgba(self._fg[0], self._fg[1], self._fg[2], 0.92)
        cr.move_to(px, ring_cy - pb)
        cairoshim.show_layout(cr, p_layout)
        cr.set_source_rgba(self._fg[0], self._fg[1], self._fg[2], 0.55)
        cr.move_to(px + pw + 1.0, ring_cy - qb)
        cairoshim.show_layout(cr, pct_layout)

        bx = x0 + 76.0
        avail_bars = cw - 76.0
        max_bars = int((avail_bars + bar_gap) / (bar_w + bar_gap))
        if max_bars < 1:
            max_bars = 1
        cores = s.get("cores") or []
        bars_top = y + (row_h - content_h) / 2.0
        bars_bottom = bars_top + bar_h
        for i, val in enumerate(cores[:max_bars]):
            try:
                v = max(0.0, min(1.0, float(val)))
            except (TypeError, ValueError):
                v = 0.0
            bxx = bx + i * (bar_w + bar_gap)
            _round_rect(cr, bxx, bars_top, bar_w, bar_h, 3.0)
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.07)
            cr.fill()
            fh = bar_h * v
            if fh > 1.0:
                _round_rect(cr, bxx, bars_bottom - fh, bar_w, fh, 3.0)
                cr.set_source_rgba(self._accent[0], self._accent[1], self._accent[2],
                                   0.35 + 0.65 * v)
                cr.fill()

        load1 = float(s.get("load1", 0.0) or 0.0)
        temp = s.get("temp_c")
        info = "load %.2f" % load1
        if temp is not None:
            info += "  \u00b7  %d\u00b0C" % int(round(float(temp)))
        self._text(cr, info, UI_FONT + " 9", bx, bars_bottom + info_gap,
                   self._fg, 0.55)
        y += row_h + 10.0

        self._sparkline(cr, self._cpu_hist, x0, y, cw, 34.0, self._accent, 1.0, 1.0)
        y += 34.0 + 14.0

        # MEMORY
        mem_used = float(s.get("mem_used", 0) or 0)
        mem_total = float(s.get("mem_total", 0) or 0)
        self._text(cr, "Memory", UI_FONT + " 9", x0, y, self._fg, 0.55)
        self._text(cr, "%s / %s" % (human_bytes(mem_used), human_bytes(mem_total)),
                   MONO_FONT + " 9", x1, y, self._fg, 0.75, align="right")
        self._bar(cr, x0, y + 18.0, cw, 6.0, self._disp["mem"], self._accent)
        y += 24.0 + 12.0

        # DISK
        disk_used = float(s.get("disk_used", 0) or 0)
        disk_total = float(s.get("disk_total", 0) or 0)
        self._text(cr, "Disk", UI_FONT + " 9", x0, y, self._fg, 0.55)
        self._text(cr, "%s / %s" % (human_bytes(disk_used), human_bytes(disk_total)),
                   MONO_FONT + " 9", x1, y, self._fg, 0.75, align="right")
        self._bar(cr, x0, y + 18.0, cw, 6.0, self._disp["disk"], self._accent)
        y += 24.0 + 14.0

        # NETWORK
        rx = self._disp["rx"]
        tx = self._disp["tx"]
        self._arrow(cr, x0 + 4.0, y + 2.0, False, self._accent, 0.85)
        self._text(cr, human_rate(rx), MONO_FONT + " 9", x0 + 14.0, y, self._fg, 0.75)
        self._arrow(cr, x0 + 4.0, y + 20.0, True, self._fg, 0.6)
        self._text(cr, human_rate(tx), MONO_FONT + " 9", x0 + 14.0, y + 18.0, self._fg, 0.60)
        rxs = list(self._rx_hist)
        txs = list(self._tx_hist)
        smax = max(rxs + txs + [1.0])
        self._sparkline(cr, self._rx_hist, x0, y + 38.0, cw, 36.0, self._accent, 1.0, smax)
        self._sparkline(cr, self._tx_hist, x0, y + 38.0, cw, 36.0, self._fg, 0.60, smax)
        y += 38.0 + 36.0 + SECTION_GAP

        # ---- AI / SERVER -------------------------------------------------
        if self._server is not None:
            y += self._section(cr, self._ai_label, x0, y) + LABEL_GAP
            latest = self._server.latest
            if latest is None:
                cr.set_source_rgba(RED[0], RED[1], RED[2], 0.9)
                cr.new_sub_path()
                cr.arc(x0 + 5.0, y + 9.0, 4.0, 0.0, 2.0 * math.pi)
                cr.fill()
                self._text(cr, "offline", UI_FONT + " 10", x0 + 16.0, y + 1.0, self._fg, 0.60)
                y += 18.0
                self._text(cr, "offline", UI_FONT + " Light 28", x0, y, self._fg, 0.55)
                y += 40.0
                self._text(cr, "no cluster data", UI_FONT + " 9", x0, y, self._fg, 0.45)
                y += 18.0
            else:
                ok = bool(latest.get("ok"))
                stale = (time.time() - float(latest.get("ts", 0.0))) > 10.0
                if ok and not stale:
                    col = GREEN
                elif not ok:
                    col = RED
                else:
                    col = AMBER
                if ok and not stale:
                    halo = 0.5 + 0.5 * math.sin(self._pulse)
                    cr.set_source_rgba(col[0], col[1], col[2], 0.10 + 0.14 * halo)
                    cr.new_sub_path()
                    cr.arc(x0 + 5.0, y + 9.0, 8.0 + 2.0 * halo, 0.0, 2.0 * math.pi)
                    cr.fill()
                cr.set_source_rgba(col[0], col[1], col[2], 0.95)
                cr.new_sub_path()
                cr.arc(x0 + 5.0, y + 9.0, 4.0, 0.0, 2.0 * math.pi)
                cr.fill()
                model = str(latest.get("model", "") or "unknown")
                self._text(cr, model, UI_FONT + " 10", x0 + 16.0, y + 1.0,
                           self._fg, 0.85, width=cw - 16.0, ellipsize=True)
                y += 18.0

                dec = self._disp["dec"]
                d_layout = self._layout("%.1f" % dec, MONO_FONT + " 26")
                dw, dh = d_layout.get_pixel_size()
                db = self._baseline(d_layout)
                cr.set_source_rgba(self._fg[0], self._fg[1], self._fg[2], 0.95)
                cr.move_to(x0, y)
                cairoshim.show_layout(cr, d_layout)
                u_layout = self._layout("tok/s", UI_FONT + " 9")
                uw, uh = u_layout.get_pixel_size()
                ub = self._baseline(u_layout)
                cr.set_source_rgba(self._fg[0], self._fg[1], self._fg[2], 0.55)
                cr.move_to(x0 + dw + 6.0, y + db - ub)
                cairoshim.show_layout(cr, u_layout)
                y += dh + 2.0

                conns = int(latest.get("connections", 0) or 0)
                waiting = int(latest.get("waiting", 0) or 0)
                vision = str(latest.get("vision", "") or "")
                sub = "%d active \u00b7 %d waiting" % (conns, waiting)
                if vision:
                    sub += " \u00b7 vision " + vision
                self._text(cr, sub, UI_FONT + " 9", x0, y, self._fg, 0.55)
                y += 18.0

            dec_pts = list(self._dec_hist)
            if dec_pts and max(dec_pts) > 0.0:
                smax = max(dec_pts)
                self._sparkline(cr, self._dec_hist, x0, y, cw, 34.0, self._accent, 1.0, smax)
            else:
                self._baseline_line(cr, x0, y, cw, 34.0)
            y += 34.0

        # ---- SESSION geometry (bottom aligned) ---------------------------
        if self._remote:
            session_h = 20.0
        elif self._branch:
            session_h = 40.0
        else:
            session_h = 20.0
        footer_top = h - PAD - session_h
        sy = footer_top
        if sy < y:
            sy = y

        # ---- CLUSTERS ----------------------------------------------------
        if self._clusters:
            title_layout = self._layout("CLUSTERS", UI_FONT + " 8.5", spacing=1800)
            title_h = float(title_layout.get_pixel_size()[1])
            rows_avail = int((footer_top - y - title_h - LABEL_GAP) // 22.0)
            if rows_avail > 0:
                y += self._section(cr, "Clusters", x0, y) + LABEL_GAP
                total = len(self._clusters)
                max_rows = 6 if rows_avail > 6 else rows_avail
                if max_rows < 1:
                    max_rows = 1
                if total <= max_rows:
                    show = total
                    more = 0
                else:
                    show = max_rows - 1
                    if show < 0:
                        show = 0
                    more = total - show
                for i in range(show):
                    self._cluster_row(cr, x0, x1, cw, y, self._clusters[i])
                    y += 22.0
                if more > 0:
                    self._text(cr, "+%d more" % more, UI_FONT + " 9", x0 + 14.0, y + 3.0,
                               self._fg, 0.45)
                    y += 22.0

        # ---- TOP processes (only when there is room) ---------------------
        top_avail = sy - y - SECTION_GAP
        top_list = self._procs.top()
        if top_avail >= 120.0 and top_list:
            y += SECTION_GAP
            y += self._section(cr, "Top", x0, y) + LABEL_GAP
            row_h = 22.0
            for name, frac in top_list[:4]:
                if y + row_h > sy:
                    break
                pct_txt = "%d%%" % int(round(frac * 100.0))
                self._text(cr, name, UI_FONT + " 9", x0, y, self._fg, 0.75,
                           width=cw - 44.0, ellipsize=True)
                self._text(cr, pct_txt, MONO_FONT + " 9", x1, y, self._fg, 0.75,
                           align="right")
                bw = cw * max(0.0, min(1.0, frac))
                if bw > 0.5:
                    _round_rect(cr, x0, y + 16.0, bw, 2.0, 1.0)
                    cr.set_source_rgba(self._accent[0], self._accent[1], self._accent[2], 0.35)
                    cr.fill()
                y += row_h

        # ---- SESSION -----------------------------------------------------
        up_s = float(s.get("uptime_s", 0.0) or 0.0)
        days = int(up_s // 86400)
        hours = int((up_s % 86400) // 3600)
        mins = int((up_s % 3600) // 60)
        if days > 0:
            uptime = "up %dd %dh" % (days, hours)
        elif hours > 0:
            uptime = "up %dh %dm" % (hours, mins)
        else:
            uptime = "up %dm" % mins

        up_layout = self._layout(uptime, UI_FONT + " 9")
        uw, uh = up_layout.get_pixel_size()

        if self._remote:
            self._text(cr, "\u21c4 " + str(self._remote), UI_FONT + " 9", x0, sy,
                       self._accent, 0.90, width=cw - uw - 8.0, ellipsize=True)
            cr.set_source_rgba(self._fg[0], self._fg[1], self._fg[2], 0.50)
            cr.move_to(x1 - uw, sy)
            cairoshim.show_layout(cr, up_layout)
        else:
            cwd = self._cwd
            if cwd:
                try:
                    home = os.path.expanduser("~")
                except Exception:  # noqa: BLE001
                    home = None
                if home and (cwd == home or cwd.startswith(home + "/")):
                    cwd = "~" + cwd[len(home):]
            else:
                cwd = "~"

            up_y = sy + (20.0 if self._branch else 0.0)

            self._folder_glyph(cr, x0, sy + 2.0, self._accent, 0.85)
            path_w = cw - 18.0
            if not self._branch:
                path_w -= uw + 8.0
            path_layout = self._layout(cwd, UI_FONT + " 9", path_w, True)
            try:
                path_layout.set_ellipsize(Pango.EllipsizeMode.MIDDLE)
            except Exception:  # noqa: BLE001
                pass
            cr.set_source_rgba(self._fg[0], self._fg[1], self._fg[2], 0.70)
            cr.move_to(x0 + 18.0, sy)
            cairoshim.show_layout(cr, path_layout)

            if self._branch:
                self._branch_glyph(cr, x0, sy + 21.0, self._accent, 0.85)
                self._text(cr, self._branch, UI_FONT + " 9", x0 + 18.0, sy + 20.0,
                           self._accent, 0.85, width=cw - 18.0 - uw - 8.0, ellipsize=True)

            cr.set_source_rgba(self._fg[0], self._fg[1], self._fg[2], 0.50)
            cr.move_to(x1 - uw, up_y)
            cairoshim.show_layout(cr, up_layout)
