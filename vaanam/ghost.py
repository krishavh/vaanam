"""Ghost text after the cursor (type-ahead) and plain-English requests."""

import os
import sys
import threading
import time
import unicodedata

import gi

gi.require_version("Gtk", "3.0")
gi.require_version("Gdk", "3.0")
gi.require_version("Vte", "2.91")
gi.require_version("Pango", "1.0")

from gi.repository import Gdk, GLib, Gtk, Pango, Vte

from . import hosts
from .suggest import SuggestEngine

try:
    from .nl import Router, shortcut_request
except Exception:
    def shortcut_request(line):
        return None

    class Router(object):
        """Fallback when vaanam.nl is not available."""

        def __init__(self, *args, **kwargs):
            pass

        def quick(self, line):
            return None

        def resolve(self, line):
            return None

        def looks_like_request(self, line, is_command=None):
            return False


PROMPT_CHARS = "$#%>\u276f\u279c\u00bb\u03bb"
LOCAL_SHELLS = {"bash", "zsh", "sh", "dash", "ksh"}
REMOTE_SHELLS = {"ssh", "mosh", "mosh-client"}
ELLIPSIS = "\u2026"
CTRL_RET = "\u2303\u23ce"

_engine = None
_router = None
_ai_handler = None
_intent_handler = None
_command_listener = None


def _has_control(s):
    for ch in s:
        o = ord(ch)
        if o < 32 or o == 127:
            return True
    return False


def shared_engine():
    """Return the process-wide SuggestEngine, loading it once."""
    global _engine
    if _engine is None:
        try:
            eng = SuggestEngine()
            eng.load_async()
            try:
                names = [h.alias for h in hosts.load_hosts()]
                eng.set_hosts(names)
            except Exception:
                pass
            _engine = eng
        except Exception as exc:
            print("vaanam: ghost engine: %s" % exc, file=sys.stderr)
            _engine = SuggestEngine()
    return _engine


def shared_router():
    """Return the process-wide plain-English Router."""
    global _router
    if _router is None:
        try:
            _router = Router()
        except Exception as exc:
            print("vaanam: ghost router: %s" % exc, file=sys.stderr)
            _router = Router.__new__(Router)
    return _router


def set_ai_handler(fn):
    """Install the window's AI fallback: fn(line, context, on_done)."""
    global _ai_handler
    _ai_handler = fn


def _get_ai_handler():
    return _ai_handler


def set_intent_handler(fn):
    """Install the window's intent runner: fn(intent_dict)."""
    global _intent_handler
    _intent_handler = fn


def _get_intent_handler():
    return _intent_handler


def set_command_listener(fn):
    """Install a listener called with (line, cwd) when the user runs a typed line."""
    global _command_listener
    _command_listener = fn


def _notify_command(line, cwd):
    fn = _command_listener
    if fn is None:
        return
    try:
        fn(line, cwd)
    except Exception as exc:
        print("vaanam: ghost command listener: %s" % exc, file=sys.stderr)


class GhostController(object):
    """Draws type-ahead ghost text over one VTE terminal."""

    def __init__(self, pane, term, overlay, config):
        self.pane = pane
        self.term = term
        self.overlay = overlay
        self.config = config
        self._enabled = bool(config.get("suggest.enabled", True))
        self._plain = bool(config.get("suggest.plain_english", True))
        self._tab_accepts = bool(config.get("suggest.tab_accepts", True))
        self._fg = "#e6e6e6"
        self._accent = "#7aa2f7"
        try:
            self.y_nudge = int(config.get("suggest.y_nudge", 0) or 0)
        except Exception:
            self.y_nudge = 0

        self._prompt = None
        self._dirty = False
        self._blocked = False
        self._typed = None
        self._sug = None
        self._ans = None
        self._busy = False
        self._dismissed = False
        self._remote = False
        self._status = ""
        self._ask = False
        self._keys_req = False
        self._destroyed = False
        self._req_id = 0
        self._timeout_id = 0
        self._status_timeout = 0
        self._drop_timeout = 0

        self._last_markup = None
        self._last_ms = None
        self._last_mt = None
        self._last_attrs_key = None

        self.label = Gtk.Label()
        self.label.set_halign(Gtk.Align.START)
        self.label.set_valign(Gtk.Align.START)
        self.label.set_no_show_all(True)
        self.label.set_visible(False)
        self.label.set_use_markup(True)
        self.label.set_xalign(0.0)
        self.label.set_ellipsize(Pango.EllipsizeMode.NONE)
        try:
            self.label.get_style_context().add_class("vaanam-ghost")
        except Exception:
            pass
        try:
            overlay.add_overlay(self.label)
            overlay.set_overlay_pass_through(self.label, True)
        except Exception as exc:
            print("vaanam: ghost overlay: %s" % exc, file=sys.stderr)

        self._handlers = []
        if self._enabled:
            self._connect()

    # -- wiring --------------------------------------------------------

    def _connect(self):
        try:
            self._handlers.append((self.term, self.term.connect("key-press-event", self.on_key)))
            self._handlers.append((self.term, self.term.connect("contents-changed", self._on_changed)))
            self._handlers.append((self.term, self.term.connect("cursor-moved", self._on_changed)))
            self._handlers.append((self.term, self.term.connect("focus-out-event", self._on_focus_out)))
            self._handlers.append((self.term, self.term.connect("size-allocate", self._on_allocate)))
            adj = self.term.get_vadjustment()
            if adj is not None:
                self._handlers.append((adj, adj.connect("value-changed", self._on_changed)))
        except Exception as exc:
            print("vaanam: ghost connect: %s" % exc, file=sys.stderr)

    def set_colors(self, fg_hex, accent_hex):
        try:
            if fg_hex:
                self._fg = str(fg_hex)
            if accent_hex:
                self._accent = str(accent_hex)
            self._last_markup = None
        except Exception:
            pass

    def destroy(self):
        try:
            self._destroyed = True
            for obj, hid in self._handlers:
                try:
                    obj.disconnect(hid)
                except Exception:
                    pass
            self._handlers = []
            for tid in (self._timeout_id, self._status_timeout, self._drop_timeout):
                if tid:
                    try:
                        GLib.source_remove(tid)
                    except Exception:
                        pass
            self._timeout_id = 0
            self._status_timeout = 0
            self._drop_timeout = 0
            self._req_id += 1
            self._busy = False
            try:
                self.label.destroy()
            except Exception:
                pass
        except Exception as exc:
            print("vaanam: ghost destroy: %s" % exc, file=sys.stderr)

    # -- signal glue ---------------------------------------------------

    def _on_changed(self, *args):
        try:
            self._schedule()
        except Exception as exc:
            print("vaanam: ghost changed: %s" % exc, file=sys.stderr)

    def _on_allocate(self, *args):
        try:
            self._schedule()
        except Exception as exc:
            print("vaanam: ghost allocate: %s" % exc, file=sys.stderr)

    def _on_focus_out(self, *args):
        try:
            self._hide()
        except Exception as exc:
            print("vaanam: ghost focus out: %s" % exc, file=sys.stderr)
        return False

    # -- state ---------------------------------------------------------

    def _reset(self):
        self._prompt = None
        self._dirty = False
        self._blocked = False
        self._typed = None
        self._sug = None
        self._ans = None
        self._dismissed = False
        self._busy = False
        self._status = ""
        self._ask = False
        self._keys_req = False
        self._req_id += 1
        self._hide()

    def _hide(self):
        try:
            if self.label.get_visible():
                self.label.set_visible(False)
        except Exception:
            pass

    def _row_parts(self):
        try:
            col, row = self.term.get_cursor_position()
            cols = self.term.get_column_count()
            if cols <= 0 or col < 0 or row < 0:
                return (None, None)
            res = self.term.get_text_range_format(Vte.Format.TEXT, row, 0, row, cols)
            text = res[0] if isinstance(res, tuple) else res
            if text is None:
                return (None, None)
            if text.endswith("\n"):
                text = text[:-1]
            if text.endswith("\r"):
                text = text[:-1]
            if "\n" in text or "\t" in text:
                return (None, None)
            for ch in text:
                if unicodedata.east_asian_width(ch) in ("W", "F"):
                    return (None, None)
            line = text.ljust(col)
            return (line[:col], line[col:])
        except Exception:
            return (None, None)

    def _capture(self):
        try:
            if self._dirty or self._prompt is not None or self._blocked:
                return
            fg = hosts.foreground(self.pane.pid)
            if not fg:
                self._blocked = True
                return
            argv = fg[1]
            if not argv:
                self._blocked = True
                return
            name = os.path.basename(argv[0])
            if name.startswith("-"):
                name = name[1:]
            if name in LOCAL_SHELLS:
                self._remote = False
            elif name in REMOTE_SHELLS:
                self._remote = True
            else:
                self._blocked = True
                return
            before, after = self._row_parts()
            if before is None:
                self._blocked = True
                return
            if after.strip() != "" or before.strip() == "" or len(before) > 200:
                self._blocked = True
                return
            stripped = before.rstrip()
            if not stripped or stripped[-1] not in PROMPT_CHARS:
                self._blocked = True
                return
            self._prompt = before
        except Exception as exc:
            print("vaanam: ghost capture: %s" % exc, file=sys.stderr)
            self._blocked = True

    def note_external_input(self):
        try:
            if not self._enabled:
                return
            if not self._dirty and self._prompt is None and not self._blocked:
                self._capture()
            self._dirty = True
            self._hide()
        except Exception as exc:
            print("vaanam: ghost external: %s" % exc, file=sys.stderr)

    # -- refresh -------------------------------------------------------

    def _schedule(self):
        try:
            if self._destroyed or not self._enabled:
                return
            if self._timeout_id:
                return
            self._timeout_id = GLib.timeout_add(14, self._refresh)
        except Exception as exc:
            print("vaanam: ghost schedule: %s" % exc, file=sys.stderr)

    def _refresh(self):
        self._timeout_id = 0
        if self._destroyed:
            return False
        try:
            if not self._enabled or self._prompt is None or self._blocked:
                self._hide()
                return False
            try:
                if not self.term.has_focus():
                    self._hide()
                    return False
            except Exception:
                pass
            if self._busy and self._status:
                self._show()
                return False
            before, after = self._row_parts()
            if before is None or after.strip() != "" or not before.startswith(self._prompt):
                self._typed = None
                self._hide()
                return False
            typed = before[len(self._prompt):]
            if typed == "":
                self._typed = ""
                self._dismissed = False
                self._hide()
                return False
            if typed != self._typed:
                self._dismissed = False
            self._typed = typed

            cwd = None if self._remote else self.pane.get_cwd()
            eng = shared_engine()
            try:
                self._sug = eng.suggest(typed, cwd, remote=self._remote)
            except Exception:
                self._sug = None

            self._ans = None
            if self._plain:
                try:
                    ans = shared_router().quick(typed)
                except Exception:
                    ans = None
                if ans is not None and getattr(ans, "command", "") and getattr(ans, "confident", False):
                    self._ans = ans

            keys_req = False
            if self._plain and not self._remote:
                try:
                    if shortcut_request(typed) is not None:
                        parts = typed.split()
                        first = parts[0] if parts else ""
                        if not eng.is_command(first):
                            keys_req = True
                except Exception:
                    keys_req = False
            self._keys_req = keys_req

            ask = False
            if self._plain and self._ans is None and not keys_req and _get_ai_handler() is not None:
                try:
                    ask = bool(shared_router().looks_like_request(typed, eng.is_command))
                except Exception:
                    ask = False
            self._ask = ask

            if self._dismissed:
                self._hide()
                return False
            self._show()
        except Exception as exc:
            print("vaanam: ghost refresh: %s" % exc, file=sys.stderr)
            self._hide()
        return False

    # -- drawing -------------------------------------------------------

    def _build_parts(self):
        parts = []
        if self._sug is not None and self._sug.suffix:
            parts.append((self._sug.suffix, "g"))
        if self._sug is not None and self._sug.hint and self._sug.source in ("command", "sub"):
            parts.append(("   # " + self._sug.hint, "h"))
        if self._ans is not None:
            parts.append(("   " + CTRL_RET + "  " + self._ans.command, "a"))
            if self._ans.note:
                parts.append((" (" + self._ans.note + ")", "h"))
        elif getattr(self, "_keys_req", False):
            parts.append(("   \u23ce  show shortcuts", "h"))
        elif getattr(self, "_ask", False):
            parts.append(("   " + CTRL_RET + "  ask AI", "h"))
        if self._busy:
            parts.append(("   " + ELLIPSIS + self._status, "a"))
        return parts

    def _cut_parts(self, parts, room):
        total = 0
        for text, _cls in parts:
            total += len(text)
        if total <= room:
            return parts
        out = []
        remaining = room
        for text, cls in parts:
            if remaining <= 0:
                break
            if len(text) <= remaining:
                out.append((text, cls))
                remaining -= len(text)
            else:
                if remaining == 1:
                    out.append((ELLIPSIS, cls))
                else:
                    out.append((text[:remaining - 1] + ELLIPSIS, cls))
                remaining = 0
                break
        return out

    def _markup_for(self, parts):
        chunks = []
        for text, cls in parts:
            if cls == "g":
                color, alpha = self._fg, 42
            elif cls == "h":
                color, alpha = self._fg, 30
            else:
                color, alpha = self._accent, 85
            esc = GLib.markup_escape_text(text)
            chunks.append('<span foreground="%s" alpha="%d%%">%s</span>' % (color, alpha, esc))
        return "".join(chunks)

    def _scaled_desc(self):
        try:
            desc = self.term.get_font()
            if desc is None:
                return None
            desc = desc.copy()
            size = desc.get_size()
            try:
                scale = float(self.term.get_font_scale())
            except Exception:
                scale = 1.0
            if size and size > 0 and scale != 1.0:
                desc.set_size(max(1, int(size * scale)))
            return desc
        except Exception as exc:
            print("vaanam: ghost desc: %s" % exc, file=sys.stderr)
            return None

    def _apply_font(self):
        try:
            desc = self._scaled_desc()
            if desc is None:
                return
            key = desc.to_string()
            if key == self._last_attrs_key:
                return
            attrs = Pango.AttrList()
            attrs.insert(Pango.attr_font_desc_new(desc))
            self.label.set_attributes(attrs)
            self._last_attrs_key = key
        except Exception as exc:
            print("vaanam: ghost font: %s" % exc, file=sys.stderr)

    def _padding(self):
        try:
            sc = self.term.get_style_context()
            pad = sc.get_padding(Gtk.StateFlags.NORMAL)
            if hasattr(pad, "left"):
                return (int(pad.left), int(pad.top))
            return (int(pad[0]), int(pad[1]))
        except Exception:
            return (0, 0)

    def _show(self):
        try:
            if self._destroyed or not self._enabled:
                return
            parts = self._build_parts()
            if not parts:
                self._hide()
                return
            cw = self.term.get_char_width()
            ch = self.term.get_char_height()
            if cw <= 0 or ch <= 0:
                self._hide()
                return
            col, row = self.term.get_cursor_position()
            cols = self.term.get_column_count()
            rows = self.term.get_row_count()
            adj = self.term.get_vadjustment()
            top = int(adj.get_value()) if adj is not None else 0
            y_row = row - top
            if y_row < 0 or y_row >= rows:
                self._hide()
                return
            room = cols - col - 1
            if room < 2:
                self._hide()
                return
            parts = self._cut_parts(parts, room)
            if not parts:
                self._hide()
                return
            markup = self._markup_for(parts)
            if markup != self._last_markup:
                self.label.set_markup(markup)
                self._last_markup = markup
            self._apply_font()

            xpad, ypad = self._padding()
            ms = int(col * cw) + xpad
            cell_baseline = ch / 2.0
            desc = self._scaled_desc()
            if desc is not None:
                try:
                    ctx = self.term.get_pango_context()
                    m = ctx.get_metrics(desc, None)
                    if m is not None:
                        ascent = m.get_ascent() / Pango.SCALE
                        descent = m.get_descent() / Pango.SCALE
                        cell_baseline = (ch - (ascent + descent)) / 2.0 + ascent
                except Exception:
                    pass
            try:
                label_baseline = self.label.get_layout().get_baseline() / Pango.SCALE
            except Exception:
                label_baseline = 0.0
            mt = int(round(y_row * ch + ypad + cell_baseline - label_baseline)) + int(self.y_nudge)
            if mt < 0:
                mt = 0
            if ms != self._last_ms:
                self.label.set_margin_start(ms)
                self._last_ms = ms
            if mt != self._last_mt:
                self.label.set_margin_top(mt)
                self._last_mt = mt
            if not self.label.get_visible():
                self.label.set_visible(True)
        except Exception as exc:
            print("vaanam: ghost show: %s" % exc, file=sys.stderr)
            self._hide()

    # -- keys ----------------------------------------------------------

    def _accept_all(self):
        try:
            if self._sug is not None and self._sug.suffix:
                if not _has_control(self._sug.suffix):
                    self.pane.feed_input(self._sug.suffix)
            self._hide()
            self._schedule()
        except Exception as exc:
            print("vaanam: ghost accept: %s" % exc, file=sys.stderr)

    def on_key(self, term, event):
        try:
            if not self._enabled:
                return False
            keyval = event.keyval
            state = event.state & Gtk.accelerator_get_default_mod_mask()
            ctrl = bool(state & Gdk.ModifierType.CONTROL_MASK)
            alt = bool(state & Gdk.ModifierType.MOD1_MASK)
            shift = bool(state & Gdk.ModifierType.SHIFT_MASK)

            if (ctrl and shift) or alt:
                return False

            visible = bool(self.label.get_visible() and self._sug is not None)
            if keyval in (Gdk.KEY_Right, Gdk.KEY_End) and not ctrl and not shift and visible:
                self._accept_all()
                return True
            if keyval in (Gdk.KEY_Tab, Gdk.KEY_KP_Tab) and not ctrl and not alt and not shift:
                if visible and self._tab_accepts:
                    self._accept_all()
                    return True
                return False
            if keyval == Gdk.KEY_Right and ctrl and not shift and visible:
                try:
                    word = shared_engine().next_word(self._sug.suffix)
                except Exception:
                    word = ""
                if word and not _has_control(word):
                    self.pane.feed_input(word)
                self._schedule()
                return True
            if keyval == Gdk.KEY_Escape and self.label.get_visible():
                self._dismissed = True
                self._hide()
                return True

            if keyval in (Gdk.KEY_Return, Gdk.KEY_KP_Enter) and ctrl:
                if self._typed and self._plain:
                    self._resolve()
                    return True
                return False

            if keyval in (Gdk.KEY_Return, Gdk.KEY_KP_Enter) and not ctrl:
                if (self._plain and self._typed and self._prompt is not None
                        and not self._blocked and not self._remote and not shift):
                    try:
                        q = shortcut_request(self._typed)
                        if q is not None:
                            parts = self._typed.split()
                            first = parts[0] if parts else ""
                            if not shared_engine().is_command(first):
                                handler = _get_intent_handler()
                                if handler is not None:
                                    self.pane.feed_input("\x15")
                                    handler({"intent": "shortcuts", "query": q})
                                    self._reset()
                                    return True
                    except Exception as exc:
                        print("vaanam: ghost shortcuts: %s" % exc, file=sys.stderr)
                if self._typed and self._prompt is not None and not self._blocked:
                    try:
                        cwd = None if self._remote else self.pane.get_cwd()
                        line = self._typed.strip()
                        shared_engine().remember(line, cwd)
                        shared_engine().load_async()
                        _notify_command(line, cwd)
                    except Exception:
                        pass
                self._reset()
                return False

            if ctrl and not shift and keyval in (Gdk.KEY_c, Gdk.KEY_d, Gdk.KEY_z, Gdk.KEY_g):
                self._reset()
                return False

            if getattr(event, "is_modifier", False):
                return False

            if self._dirty is False and self._prompt is None and not self._blocked:
                self._capture()
            self._dirty = True

            ch = 0
            try:
                ch = Gdk.keyval_to_unicode(keyval)
            except Exception:
                ch = 0
            printable = False
            if ch and ch > 0:
                try:
                    printable = chr(ch).isprintable()
                except Exception:
                    printable = False
            if not printable:
                self._hide()
            else:
                if self._sug is not None and self._sug.suffix and chr(ch) == self._sug.suffix[0]:
                    pass
                else:
                    self._hide()
            return False
        except Exception as exc:
            print("vaanam: ghost key: %s" % exc, file=sys.stderr)
            return False

    # -- plain English -------------------------------------------------

    def _resolve(self):
        try:
            line = (self._typed or "").strip()
            if not line:
                return
            if self._ans is not None and self._ans.command:
                self._replace_line(line, self._ans.command)
                return
            if self._busy:
                return
            self._busy = True
            self._status = "looking up"
            self._req_id += 1
            rid = self._req_id
            self._show()
            self._arm_drop(rid)

            def worker():
                ans = None
                try:
                    ans = shared_router().resolve(line)
                except Exception as exc:
                    print("vaanam: ghost resolve: %s" % exc, file=sys.stderr)
                    ans = None
                GLib.idle_add(self._resolve_done, rid, line, ans,
                              priority=GLib.PRIORITY_DEFAULT)

            try:
                t = threading.Thread(target=worker, daemon=True)
                t.start()
            except Exception as exc:
                print("vaanam: ghost thread: %s" % exc, file=sys.stderr)
                self._busy = False
                self._status = ""
                self._schedule()
        except Exception as exc:
            print("vaanam: ghost resolve start: %s" % exc, file=sys.stderr)
            self._busy = False

    def _arm_drop(self, rid):
        if self._destroyed:
            return
        try:
            if self._drop_timeout:
                GLib.source_remove(self._drop_timeout)
        except Exception:
            pass
        self._drop_timeout = GLib.timeout_add(30000, self._drop_check, rid)

    def _drop_check(self, rid):
        self._drop_timeout = 0
        if self._destroyed:
            return False
        try:
            if rid == self._req_id and self._busy:
                self._busy = False
                self._status = ""
                self._schedule()
        except Exception as exc:
            print("vaanam: ghost drop: %s" % exc, file=sys.stderr)
        return False

    def _resolve_done(self, rid, line, ans):
        if self._destroyed:
            return False
        try:
            if rid != self._req_id or not self._busy:
                return False
            if ans is not None and getattr(ans, "source", "") in ("model-intent", "rule-intent"):
                self._intent_done(line, ans)
                return False
            if ans is not None and getattr(ans, "command", ""):
                self._replace_line(line, ans.command)
                return False
            handler = _get_ai_handler()
            if handler is not None:
                self._status = "asking AI"
                self._show()
                try:
                    handler(line, {"cwd": self.pane.get_cwd(), "shell": "bash"},
                            lambda cmd, err: GLib.idle_add(
                                self._ai_done, rid, line, cmd, err,
                                priority=GLib.PRIORITY_DEFAULT))
                except Exception as exc:
                    print("vaanam: ghost ai: %s" % exc, file=sys.stderr)
                    self._status_fail(rid, "no answer")
            else:
                self._status_fail(rid, "no match")
        except Exception as exc:
            print("vaanam: ghost resolve done: %s" % exc, file=sys.stderr)
            self._busy = False
        return False

    def _ai_done(self, rid, line, command, error):
        if self._destroyed:
            return False
        try:
            if rid != self._req_id or not self._busy:
                return False
            if command and not error:
                self._replace_line(line, command)
            else:
                self._status_fail(rid, "no answer")
        except Exception as exc:
            print("vaanam: ghost ai done: %s" % exc, file=sys.stderr)
            self._busy = False
        return False

    def _status_fail(self, rid, text):
        if self._destroyed:
            return
        try:
            if rid != self._req_id:
                return
            self._status = text
            self._show()
            if self._status_timeout:
                try:
                    GLib.source_remove(self._status_timeout)
                except Exception:
                    pass
            self._status_timeout = GLib.timeout_add(2500, self._status_end, rid)
        except Exception as exc:
            print("vaanam: ghost status: %s" % exc, file=sys.stderr)

    def _status_end(self, rid):
        self._status_timeout = 0
        if self._destroyed:
            return False
        try:
            if rid == self._req_id:
                self._busy = False
                self._status = ""
                self._schedule()
        except Exception as exc:
            print("vaanam: ghost status end: %s" % exc, file=sys.stderr)
        return False

    def _intent_done(self, line, ans):
        try:
            handler = _get_intent_handler()
            if handler is None:
                return
            intent = getattr(ans, "intent", None)
            if not intent:
                return
            def run_once():
                try:
                    handler(intent)
                except Exception as exc:
                    print("vaanam: ghost intent: %s" % exc, file=sys.stderr)
                return False
            try:
                GLib.idle_add(run_once, priority=GLib.PRIORITY_DEFAULT)
            except Exception as exc:
                print("vaanam: ghost intent: %s" % exc, file=sys.stderr)
            cur = (self._typed or "").strip()
            if cur == line:
                try:
                    self.pane.feed_input("\x15")
                except Exception as exc:
                    print("vaanam: ghost clear: %s" % exc, file=sys.stderr)
            self._req_id += 1
            rid = self._req_id
            self._busy = True
            desc = str(getattr(ans, "title", "") or "done")
            self._status = "done: " + desc
            self._show()
            if self._status_timeout:
                try:
                    GLib.source_remove(self._status_timeout)
                except Exception:
                    pass
            self._status_timeout = GLib.timeout_add(2500, self._status_end, rid)
        except Exception as exc:
            print("vaanam: ghost intent done: %s" % exc, file=sys.stderr)
            self._busy = False

    def _replace_line(self, line, command):
        try:
            if (not command or len(command) > 2000
                    or _has_control(command)):
                self._busy = True
                self._status_fail(self._req_id, "no answer")
                return
            cur = (self._typed or "").strip()
            if cur == line:
                self.pane.feed_input("\x15" + command)
            self._busy = False
            self._status = ""
            self._req_id += 1
            self._schedule()
        except Exception as exc:
            print("vaanam: ghost replace: %s" % exc, file=sys.stderr)
            self._busy = False
