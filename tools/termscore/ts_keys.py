"""Real key presses on a headless GNOME screen via org.gnome.Mutter.RemoteDesktop.

PyGObject is imported inside the functions so this module imports without it.
"""

import json
import os
import re
import sys
import time


class Keys:
    """A RemoteDesktop session that can inject key presses."""

    def __init__(self):
        try:
            try:
                import ts_pipe
            except ImportError:
                from . import ts_pipe
            ts_pipe.need()
        except Exception:
            pass
        import gi
        gi.require_version("Gio", "2.0")
        from gi.repository import Gio, GLib

        self._Gio = Gio
        self._GLib = GLib
        self._bus = Gio.bus_get_sync(Gio.BusType.SESSION, None)
        self._rd_name = "org.gnome.Mutter.RemoteDesktop"
        self._rd_path = "/org/gnome/Mutter/RemoteDesktop"
        self._session_iface = "org.gnome.Mutter.RemoteDesktop.Session"
        self._stream = None

        res = self._bus.call_sync(
            self._rd_name,
            self._rd_path,
            self._rd_name,
            "CreateSession",
            None,
            GLib.VariantType.new("(o)"),
            Gio.DBusCallFlags.NONE,
            -1,
            None,
        )
        self._session_path = res.unpack()[0]

        try:
            prop = self._bus.call_sync(
                self._rd_name,
                self._session_path,
                "org.freedesktop.DBus.Properties",
                "Get",
                GLib.Variant("(ss)", (self._session_iface, "SessionId")),
                GLib.VariantType.new("(v)"),
                Gio.DBusCallFlags.NONE,
                -1,
                None,
            )
            session_id = prop.unpack()[0]
            sc_name = "org.gnome.Mutter.ScreenCast"
            sc_res = self._bus.call_sync(
                sc_name,
                "/org/gnome/Mutter/ScreenCast",
                sc_name,
                "CreateSession",
                GLib.Variant("(a{sv})", ({"remote-desktop-session-id": GLib.Variant("s", session_id)},)),
                GLib.VariantType.new("(o)"),
                Gio.DBusCallFlags.NONE,
                -1,
                None,
            )
            sc_path = sc_res.unpack()[0]
            rec = self._bus.call_sync(
                sc_name,
                sc_path,
                "org.gnome.Mutter.ScreenCast.Session",
                "RecordMonitor",
                GLib.Variant("(sa{sv})", ("Meta-0", {})),
                GLib.VariantType.new("(o)"),
                Gio.DBusCallFlags.NONE,
                -1,
                None,
            )
            self._stream = rec.unpack()[0]
        except Exception:
            self._stream = None

        self._bus.call_sync(
            self._rd_name,
            self._session_path,
            self._session_iface,
            "Start",
            None,
            None,
            Gio.DBusCallFlags.NONE,
            -1,
            None,
        )

    def tap(self, char):
        """Press and release one key; return monotonic_ns right before the press."""
        if char == "\n":
            keysym = 0xFF0D
        elif char == "\x1b":
            keysym = 0xFF1B
        else:
            keysym = ord(char)
        t = time.monotonic_ns()
        self._bus.call_sync(
            self._rd_name,
            self._session_path,
            self._session_iface,
            "NotifyKeyboardKeysym",
            self._GLib.Variant("(ub)", (keysym, True)),
            None,
            self._Gio.DBusCallFlags.NONE,
            -1,
            None,
        )
        time.sleep(0.008)
        self._bus.call_sync(
            self._rd_name,
            self._session_path,
            self._session_iface,
            "NotifyKeyboardKeysym",
            self._GLib.Variant("(ub)", (keysym, False)),
            None,
            self._Gio.DBusCallFlags.NONE,
            -1,
            None,
        )
        return t

    def move(self, x, y):
        """Move the pointer to an absolute position on the stream."""
        if not self._stream:
            return
        self._bus.call_sync(
            self._rd_name,
            self._session_path,
            self._session_iface,
            "NotifyPointerMotionAbsolute",
            self._GLib.Variant("(sdd)", (self._stream, float(x), float(y))),
            None,
            self._Gio.DBusCallFlags.NONE,
            -1,
            None,
        )

    def button(self, down):
        """Press or release the left button."""
        if not self._stream:
            return
        self._bus.call_sync(
            self._rd_name,
            self._session_path,
            self._session_iface,
            "NotifyPointerButton",
            self._GLib.Variant("(ib)", (272, bool(down))),
            None,
            self._Gio.DBusCallFlags.NONE,
            -1,
            None,
        )

    def _ctrl(self, down):
        self._bus.call_sync(
            self._rd_name,
            self._session_path,
            self._session_iface,
            "NotifyKeyboardKeysym",
            self._GLib.Variant("(ub)", (0xFFE3, bool(down))),
            None,
            self._Gio.DBusCallFlags.NONE,
            -1,
            None,
        )

    def ctrl_click(self, x, y):
        """Ctrl+click at an absolute position; Control is always released."""
        if not self._stream:
            return False
        self.move(x - 4, y)
        time.sleep(0.05)
        self.move(x, y)
        time.sleep(0.05)
        self._ctrl(True)
        try:
            time.sleep(0.4)
            self.button(True)
            time.sleep(0.05)
            self.button(False)
            time.sleep(0.2)
        finally:
            try:
                self._ctrl(False)
            except Exception:
                pass
        return True

    def combo(self, modifier, char):
        """Press modifier, then press and release char, then release modifier."""
        self._bus.call_sync(
            self._rd_name,
            self._session_path,
            self._session_iface,
            "NotifyKeyboardKeysym",
            self._GLib.Variant("(ub)", (modifier, True)),
            None,
            self._Gio.DBusCallFlags.NONE,
            -1,
            None,
        )
        try:
            time.sleep(0.05)
            keysym = ord(char)
            self._bus.call_sync(
                self._rd_name,
                self._session_path,
                self._session_iface,
                "NotifyKeyboardKeysym",
                self._GLib.Variant("(ub)", (keysym, True)),
                None,
                self._Gio.DBusCallFlags.NONE,
                -1,
                None,
            )
            time.sleep(0.008)
            self._bus.call_sync(
                self._rd_name,
                self._session_path,
                self._session_iface,
                "NotifyKeyboardKeysym",
                self._GLib.Variant("(ub)", (keysym, False)),
                None,
                self._Gio.DBusCallFlags.NONE,
                -1,
                None,
            )
        finally:
            try:
                self._bus.call_sync(
                    self._rd_name,
                    self._session_path,
                    self._session_iface,
                    "NotifyKeyboardKeysym",
                    self._GLib.Variant("(ub)", (modifier, False)),
                    None,
                    self._Gio.DBusCallFlags.NONE,
                    -1,
                    None,
                )
            except Exception:
                pass

    def close(self):
        """Stop the session; errors are ignored."""
        try:
            self._bus.call_sync(
                self._rd_name,
                self._session_path,
                self._session_iface,
                "Stop",
                None,
                None,
                self._Gio.DBusCallFlags.NONE,
                -1,
                None,
            )
        except Exception:
            pass


def allowed(environ):
    """True only on a private headless screen, never on a real desktop."""
    wd = environ.get("WAYLAND_DISPLAY")
    if not wd:
        return False
    if re.match(r"^wayland-\d+$", wd):
        return False
    return True


def _read_json_lines(path):
    out = []
    try:
        with open(path, "r", encoding="utf-8") as f:
            for line in f:
                line = line.strip()
                if not line:
                    continue
                try:
                    out.append(json.loads(line))
                except Exception:
                    continue
    except OSError:
        pass
    return out


def _ready(path):
    for obj in _read_json_lines(path):
        if obj.get("ready") is True:
            return True
    return False


def _leave_overview(keys):
    keys.tap("\x1b")
    time.sleep(0.3)
    keys.tap("\x1b")
    time.sleep(0.5)


def leave_overview():
    """Two Esc presses leave the GNOME overview; False when not possible."""
    if not allowed(os.environ):
        return False
    try:
        import gi
        gi.require_version("Gio", "2.0")
        from gi.repository import Gio, GLib  # noqa: F401
    except Exception:
        return False
    try:
        keys = Keys()
    except Exception:
        return False
    try:
        _leave_overview(keys)
        return True
    except Exception:
        return False
    finally:
        try:
            keys.close()
        except Exception:
            pass


def minimize():
    """Minimize the window with Super+H; False when not possible."""
    if not allowed(os.environ):
        return False
    try:
        import gi
        gi.require_version("Gio", "2.0")
        from gi.repository import Gio, GLib  # noqa: F401
    except Exception:
        return False
    try:
        keys = Keys()
    except Exception:
        return False
    try:
        keys.combo(0xFFEB, "h")
        return True
    except Exception:
        return False
    finally:
        try:
            keys.close()
        except Exception:
            pass


def ctrl_click(x, y):
    """Ctrl+click at an absolute position; False when not possible."""
    if not allowed(os.environ):
        return False
    try:
        import gi
        gi.require_version("Gio", "2.0")
        from gi.repository import Gio, GLib  # noqa: F401
    except Exception:
        return False
    try:
        keys = Keys()
    except Exception:
        return False
    try:
        if not keys._stream:
            return False
        return bool(keys.ctrl_click(x, y))
    except Exception:
        return False
    finally:
        try:
            keys.close()
        except Exception:
            pass


def key_echo(start, path, n=30, gap=0.08):
    """Measure key-to-echo latency in ms; None when the screen is not private."""
    if not allowed(os.environ):
        print("keys: only on a private screen", file=sys.stderr)
        return None

    try:
        import gi
        gi.require_version("Gio", "2.0")
        from gi.repository import Gio, GLib  # noqa: F401
    except Exception as exc:
        print("keys: %s" % exc, file=sys.stderr)
        return None

    try:
        keys = Keys()
    except Exception as exc:
        print("keys: %s" % exc, file=sys.stderr)
        return None

    stop = None
    try:
        # GNOME starts in its overview; two ESC presses leave it.
        _leave_overview(keys)

        stop = start()

        deadline = time.monotonic() + 20.0
        while time.monotonic() < deadline:
            if _ready(path):
                break
            time.sleep(0.1)
        else:
            print("keys: terminal did not say ready", file=sys.stderr)
            return None

        time.sleep(1.0)

        letters = "abcdefghijklmnoprstuvwxyz"
        presses = []
        for i in range(n):
            ch = letters[i % len(letters)]
            t = keys.tap(ch)
            presses.append((ch, t))
            time.sleep(gap)

        time.sleep(0.5)

        lines = _read_json_lines(path)
        key_lines = []
        for obj in lines:
            k = obj.get("key", obj.get("char", obj.get("letter")))
            if k is not None:
                key_lines.append((k, obj))

        results = []
        li = 0
        for ch, press in presses:
            found = None
            for j in range(li, min(len(key_lines), li + 3)):
                k, obj = key_lines[j]
                if k == ch:
                    found = j
                    break
            if found is None:
                continue
            k, obj = key_lines[found]
            li = found + 1
            done = obj.get("done", obj.get("done_ns"))
            if done is None:
                continue
            results.append((done - press) / 1e6)

        if len(results) < n / 2:
            print("keys: too few matches", file=sys.stderr)
            return None
        return results
    finally:
        if stop is not None:
            try:
                stop()
            except Exception:
                pass
        try:
            keys.close()
        except Exception:
            pass
