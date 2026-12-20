"""TerminalPane: one VTE terminal with theme, signals and context menu."""

import os
import sys
import time

import gi

gi.require_version("Gtk", "3.0")
gi.require_version("Gdk", "3.0")
gi.require_version("Vte", "2.91")
gi.require_version("Pango", "1.0")

from gi.repository import Gdk, GLib, GObject, Gtk, Pango, Vte

from . import platform as _platform
from . import themes

try:
    from . import ghost
except Exception as _exc:
    ghost = None
    print(f"vaanam: ghost import: {_exc}", file=sys.stderr)

PCRE2_MULTILINE = 0x00000400
URL_PATTERN = r"(?:https?|file)://[^\s<>\"'`]+"


def _transparent():
    c = Gdk.RGBA()
    c.red = 0.0
    c.green = 0.0
    c.blue = 0.0
    c.alpha = 0.0
    return c


class TerminalPane(Gtk.Box):
    """A single VTE terminal inside a scrolled window."""

    __gsignals__ = {
        "activity": (GObject.SignalFlags.RUN_FIRST, None, (float,)),
        "typed": (GObject.SignalFlags.RUN_FIRST, None, ()),
        "bell": (GObject.SignalFlags.RUN_FIRST, None, ()),
        "title-changed": (GObject.SignalFlags.RUN_FIRST, None, (str,)),
        "exited": (GObject.SignalFlags.RUN_FIRST, None, (int,)),
        "focused": (GObject.SignalFlags.RUN_FIRST, None, ()),
        "menu-action": (GObject.SignalFlags.RUN_FIRST, None, (str,)),
        "input": (GObject.SignalFlags.RUN_FIRST, None, (str,)),
    }

    def __init__(self, config, theme, cwd=None, command=None):
        Gtk.Box.__init__(self, orientation=Gtk.Orientation.VERTICAL)
        self.set_hexpand(True)
        self.set_vexpand(True)
        self._config = config
        self._theme = theme
        self.pid = -1
        self._last_activity = 0.0
        self._menu = None
        self._badge_text = None
        self._badge_color = None
        self._flag_text = None
        self._feeding = False
        self.ghost = None

        self.term = Vte.Terminal()
        self.term.set_hexpand(True)
        self.term.set_vexpand(True)

        sw = Gtk.ScrolledWindow()
        sw.set_policy(Gtk.PolicyType.NEVER, Gtk.PolicyType.AUTOMATIC)
        sw.set_overlay_scrolling(True)
        sw.set_shadow_type(Gtk.ShadowType.NONE)
        sw.set_margin_start(14)
        sw.set_margin_end(14)
        sw.set_margin_top(10)
        sw.set_margin_bottom(10)
        try:
            sw.get_style_context().add_class("vaanam-scroll")
        except Exception:
            pass
        self._overlay = Gtk.Overlay()
        self._overlay.set_hexpand(True)
        self._overlay.set_vexpand(True)
        self._overlay.add(self.term)

        self._badge = Gtk.Label()
        self._badge.set_halign(Gtk.Align.END)
        self._badge.set_valign(Gtk.Align.START)
        self._badge.set_margin_top(2)
        self._badge.set_margin_end(4)
        self._badge.set_no_show_all(True)
        self._badge.set_visible(False)
        try:
            self._badge.get_style_context().add_class("vaanam-badge")
        except Exception:
            pass
        self._overlay.add_overlay(self._badge)
        try:
            self._overlay.set_overlay_pass_through(self._badge, True)
        except Exception:
            pass

        self._flag = Gtk.Label()
        self._flag.set_halign(Gtk.Align.END)
        self._flag.set_valign(Gtk.Align.END)
        self._flag.set_margin_bottom(4)
        self._flag.set_margin_end(6)
        self._flag.set_no_show_all(True)
        self._flag.set_visible(False)
        try:
            self._flag.get_style_context().add_class("vaanam-flag")
        except Exception:
            pass
        self._overlay.add_overlay(self._flag)
        try:
            self._overlay.set_overlay_pass_through(self._flag, True)
        except Exception:
            pass

        sw.add(self._overlay)
        self.pack_start(sw, True, True, 0)

        self._setup_terminal()
        self.apply_theme(theme)
        self.set_font_scale(float(config.get("font_scale", 1.0) or 1.0))
        self._connect_signals()
        if ghost is not None:
            try:
                self.ghost = ghost.GhostController(self, self.term, self._overlay, self._config)
            except Exception as exc:
                print(f"vaanam: ghost init: {exc}", file=sys.stderr)
                self.ghost = None
        self._spawn(cwd, command)

    # -- setup ---------------------------------------------------------

    def _setup_terminal(self):
        t = self.term
        try:
            t.set_clear_background(False)
            t.set_color_background(_transparent())
        except Exception as exc:
            print(f"vaanam: terminal background: {exc}", file=sys.stderr)

        def opt(fn, *args):
            try:
                fn(*args)
            except Exception:
                pass

        opt(t.set_scrollback_lines, int(self._config.get("scrollback", 20000) or 20000))
        opt(t.set_scroll_on_keystroke, True)
        opt(t.set_scroll_on_output, False)
        opt(t.set_mouse_autohide, True)
        opt(t.set_allow_hyperlink, True)
        opt(t.set_audible_bell, False)
        opt(t.set_bold_is_bright, False)
        opt(t.set_cell_height_scale, 1.12)

        shape = str(self._config.get("cursor_shape", "ibeam") or "ibeam").lower()
        shapes = {
            "block": Vte.CursorShape.BLOCK,
            "ibeam": Vte.CursorShape.IBEAM,
            "underline": Vte.CursorShape.UNDERLINE,
        }
        opt(t.set_cursor_shape, shapes.get(shape, Vte.CursorShape.IBEAM))

        blink = bool(self._config.get("cursor_blink", True))
        opt(t.set_cursor_blink_mode,
            Vte.CursorBlinkMode.ON if blink else Vte.CursorBlinkMode.OFF)

        try:
            regex = Vte.Regex.new_for_match(URL_PATTERN, -1, PCRE2_MULTILINE)
            tag = t.match_add_regex(regex, 0)
            t.match_set_cursor_name(tag, "pointer")
        except Exception as exc:
            print(f"vaanam: url regex: {exc}", file=sys.stderr)

    def _connect_signals(self):
        t = self.term
        t.connect("commit", self._on_commit)
        t.connect("contents-changed", self._on_contents_changed)
        t.connect("bell", self._on_bell)
        t.connect("child-exited", self._on_child_exited)
        t.connect("focus-in-event", self._on_focus_in)
        t.connect("button-press-event", self._on_button_press)
        try:
            t.connect("window-title-changed", self._on_title_changed)
        except Exception:
            pass
        try:
            t.connect("termprop-changed", self._on_termprop_changed)
        except Exception:
            pass
        try:
            self.connect("destroy", self._on_destroy)
        except Exception:
            pass

    def _spawn(self, cwd, command):
        shell = self._config.get("shell") or os.environ.get("SHELL")
        if not shell:
            if _platform.IS_MAC:
                shell = "/bin/zsh"
            else:
                shell = "/bin/bash"
        if command:
            argv = [str(a) for a in command]
        else:
            argv = [str(shell)]
            if _platform.IS_MAC:
                try:
                    argv.append("-l")
                except Exception:
                    pass

        env = dict(os.environ)
        env["TERM"] = "xterm-256color"
        env["COLORTERM"] = "truecolor"
        env["TERM_PROGRAM"] = "vaanam"
        env["TERM_PROGRAM_VERSION"] = "0.1.0"
        envv = [f"{k}={v}" for k, v in env.items()]

        workdir = cwd if (cwd and os.path.isdir(cwd)) else os.path.expanduser("~")
        try:
            self.term.spawn_async(
                Vte.PtyFlags.DEFAULT,
                workdir,
                argv,
                envv,
                GLib.SpawnFlags.DEFAULT,
                None,
                None,
                -1,
                None,
                self._on_spawned,
            )
        except Exception as exc:
            print(f"vaanam: spawn failed: {exc}", file=sys.stderr)
            self.pid = -1

    def _on_spawned(self, terminal, pid, error, *user_data):
        if error is not None:
            self.pid = -1
            print(f"vaanam: failed to spawn shell: {error}", file=sys.stderr)
        else:
            try:
                self.pid = int(pid)
            except Exception:
                self.pid = -1

    # -- VTE signal handlers -------------------------------------------

    def _on_commit(self, terminal, text, size):
        self.emit("typed")
        if not self._feeding:
            try:
                self.emit("input", text)
            except Exception as exc:
                print(f"vaanam: input signal: {exc}", file=sys.stderr)

    def _on_contents_changed(self, terminal):
        now = time.monotonic()
        if now - self._last_activity < 0.05:
            return
        self._last_activity = now
        self.emit("activity", 0.06)

    def _on_bell(self, terminal):
        self.emit("bell")

    def _on_title_changed(self, terminal, *args):
        self.emit("title-changed", self.get_title())

    def _on_termprop_changed(self, terminal, *args):
        self.emit("title-changed", self.get_title())

    def _on_child_exited(self, terminal, status):
        if self.ghost is not None:
            try:
                self.ghost.destroy()
            except Exception as exc:
                print(f"vaanam: ghost destroy: {exc}", file=sys.stderr)
        self.emit("exited", int(status))

    def _on_focus_in(self, terminal, event):
        self.emit("focused")
        return False

    def _on_destroy(self, widget):
        if self.ghost is not None:
            try:
                self.ghost.destroy()
            except Exception as exc:
                print(f"vaanam: ghost destroy: {exc}", file=sys.stderr)
            self.ghost = None

    # -- theme / font --------------------------------------------------

    def apply_theme(self, theme):
        self._theme = theme
        t = self.term
        try:
            fg = themes.rgba(theme.fg)
            bg = _transparent()
            pal = [themes.rgba(h) for h in theme.palette]
            t.set_colors(fg, bg, pal)
        except Exception as exc:
            print(f"vaanam: terminal colors: {exc}", file=sys.stderr)
        try:
            t.set_color_cursor(themes.rgba(theme.cursor))
        except Exception:
            pass
        try:
            t.set_color_cursor_foreground(themes.rgba("#05060a"))
        except Exception:
            pass
        try:
            t.set_color_highlight(themes.rgba(theme.accent, 0.35))
        except Exception:
            pass
        try:
            t.set_color_highlight_foreground(None)
        except Exception:
            pass
        try:
            t.set_color_bold(None)
        except Exception:
            pass
        if self.ghost is not None:
            try:
                self.ghost.set_colors(theme.fg, theme.accent)
            except Exception as exc:
                print(f"vaanam: ghost colors: {exc}", file=sys.stderr)

    def set_font_scale(self, scale):
        try:
            base = str(self._config.get("font") or _platform.default_term_font())
            base = _platform.ui_font(base)
            fd = Pango.FontDescription.from_string(base)
            size = fd.get_size()
            if size and size > 0:
                fd.set_size(max(1, int(size * float(scale))))
            self.term.set_font(fd)
        except Exception as exc:
            print(f"vaanam: terminal font: {exc}", file=sys.stderr)

    def set_badge(self, text, color):
        try:
            if text == self._badge_text and color == self._badge_color:
                return
            self._badge_text = text
            self._badge_color = color
            if not text:
                self._badge.set_visible(False)
                return
            safe = GLib.markup_escape_text(str(text))
            if color:
                safe_color = GLib.markup_escape_text(str(color))
                markup = f'<span foreground="{safe_color}">\u21c4 {safe}</span>'
            else:
                markup = f'\u21c4 {safe}'
            self._badge.set_markup(markup)
            self._badge.set_visible(True)
        except Exception as exc:
            print(f"vaanam: badge: {exc}", file=sys.stderr)

    def set_flag(self, text):
        try:
            if text == self._flag_text:
                return
            self._flag_text = text
            if not text:
                self._flag.set_visible(False)
                return
            safe = GLib.markup_escape_text(str(text))
            self._flag.set_markup(f"\u25c9 {safe}")
            self._flag.set_visible(True)
        except Exception as exc:
            print(f"vaanam: flag: {exc}", file=sys.stderr)

    # -- info ----------------------------------------------------------

    def get_cwd(self):
        if self.pid and self.pid > 0:
            try:
                path = _platform.pid_cwd(self.pid)
                if path:
                    return path
            except Exception:
                pass
        try:
            uri = self.term.get_current_directory_uri()
            if uri:
                ok, path = GLib.filename_from_uri(uri)
                if ok and path:
                    return path
        except Exception:
            pass
        return None

    def get_title(self):
        try:
            title = self.term.get_window_title()
        except Exception:
            title = None
        if title:
            return str(title)
        cwd = self.get_cwd()
        if cwd:
            base = os.path.basename(cwd.rstrip("/"))
            if base:
                return base
        return "shell"

    # -- clipboard / input ---------------------------------------------

    def copy(self):
        try:
            self.term.copy_clipboard_format(Vte.Format.TEXT)
        except Exception as exc:
            print(f"vaanam: copy: {exc}", file=sys.stderr)

    def paste(self):
        if self.ghost is not None:
            try:
                self.ghost.note_external_input()
            except Exception:
                pass
        try:
            self.term.paste_clipboard()
        except Exception as exc:
            print(f"vaanam: paste: {exc}", file=sys.stderr)

    def select_all(self):
        try:
            self.term.select_all()
        except Exception as exc:
            print(f"vaanam: select all: {exc}", file=sys.stderr)

    def feed_text(self, text):
        if self.ghost is not None:
            try:
                self.ghost.note_external_input()
            except Exception:
                pass
        self._feeding = True
        try:
            self.term.feed_child(text.encode("utf-8"))
        except TypeError:
            try:
                self.term.feed_child(text, len(text))
            except Exception as exc:
                print(f"vaanam: feed_text: {exc}", file=sys.stderr)
        except Exception as exc:
            print(f"vaanam: feed_text: {exc}", file=sys.stderr)
        finally:
            self._feeding = False

    def feed_input(self, text):
        if self.ghost is not None:
            try:
                self.ghost.note_external_input()
            except Exception:
                pass
        self._feeding = True
        try:
            self.term.feed_child(text.encode("utf-8"))
        except TypeError:
            try:
                self.term.feed_child(text, len(text))
            except Exception as exc:
                print(f"vaanam: feed_input: {exc}", file=sys.stderr)
        except Exception as exc:
            print(f"vaanam: feed_input: {exc}", file=sys.stderr)
        finally:
            self._feeding = False

    def get_selection(self):
        try:
            if not self.term.get_has_selection():
                return None
            return self.term.get_text_selected(Vte.Format.TEXT)
        except Exception:
            return None

    def get_recent_text(self, max_lines=60):
        text = None
        try:
            cols = self.term.get_column_count()
            col, row = self.term.get_cursor_position()
            start = max(0, row - max_lines + 1)
            res = self.term.get_text_range_format(
                Vte.Format.TEXT, start, 0, row + 1, cols
            )
            if isinstance(res, tuple):
                text = res[0]
            else:
                text = res
        except Exception:
            text = None
        if text is None:
            try:
                res = self.term.get_text(None, None)
                text = res[0] if isinstance(res, tuple) else res
            except Exception:
                text = ""
        if not text:
            return ""
        lines = text.split("\n")
        while lines and not lines[-1].strip():
            lines.pop()
        return "\n".join(lines)

    def cursor_pos_in(self, widget):
        try:
            if not self.term.get_realized() or not widget.get_realized():
                return None
            col, row = self.term.get_cursor_position()
            adj = self.term.get_vadjustment()
            top = int(adj.get_value()) if adj is not None else 0
            cw = self.term.get_char_width()
            ch = self.term.get_char_height()
            x = (col + 0.5) * cw
            y = (row - top + 0.5) * ch
            res = self.term.translate_coordinates(widget, int(x), int(y))   # PyGObject: (x, y) or None
            if not res:
                return None
            tx, ty = res[-2], res[-1]
            alloc = widget.get_allocation()
            if tx < 0 or ty < 0 or tx > alloc.width or ty > alloc.height:
                return None
            return (tx, ty)
        except Exception:
            return None

    def focus(self):
        try:
            self.term.grab_focus()
        except Exception as exc:
            print(f"vaanam: focus: {exc}", file=sys.stderr)

    # -- mouse: links and context menu ---------------------------------

    def _open_uri(self, uri, timestamp):
        try:
            top = self.get_toplevel()
            win = top if isinstance(top, Gtk.Window) else None
            Gtk.show_uri_on_window(win, uri, timestamp)
        except Exception as exc:
            print(f"vaanam: open uri: {exc}", file=sys.stderr)

    def _on_button_press(self, term, event):
        try:
            if event.type != Gdk.EventType.BUTTON_PRESS:
                return False
            if event.button == 1 and (event.state & Gdk.ModifierType.CONTROL_MASK):
                uri = None
                try:
                    uri = term.hyperlink_check_event(event)
                except Exception:
                    uri = None
                if not uri:
                    try:
                        res = term.match_check_event(event)
                        if res:
                            uri = res[0]
                    except Exception:
                        uri = None
                if uri:
                    self._open_uri(uri, event.time)
                    return True
            if event.button == 3:
                self._show_menu(event)
                return True
        except Exception as exc:
            print(f"vaanam: terminal mouse: {exc}", file=sys.stderr)
        return False

    def _show_menu(self, event):
        try:
            menu = Gtk.Menu()
            menu.set_accel_group(None)

            item = Gtk.MenuItem(label="Copy")
            item.set_sensitive(bool(self.get_selection()))
            item.connect("activate", lambda *a: self.copy())
            menu.append(item)

            item = Gtk.MenuItem(label="Paste")
            item.connect("activate", lambda *a: self.paste())
            menu.append(item)

            item = Gtk.MenuItem(label="Select All")
            item.connect("activate", lambda *a: self.select_all())
            menu.append(item)

            menu.append(Gtk.SeparatorMenuItem())

            for label, action in (
                ("Split Right", "split-right"),
                ("Split Down", "split-down"),
                ("Close Pane", "close"),
            ):
                item = Gtk.MenuItem(label=label)
                item.connect("activate", self._on_menu_action, action)
                menu.append(item)

            menu.show_all()
            self._menu = menu
            menu.connect("hide", lambda m: GLib.idle_add(m.destroy))
            try:
                menu.attach_to_widget(self.term, None)
            except Exception:
                pass
            try:
                menu.popup_at_pointer(event)
            except Exception:
                menu.popup(None, None, None, None, event.button, event.time)
        except Exception as exc:
            print(f"vaanam: context menu: {exc}", file=sys.stderr)

    def _on_menu_action(self, item, action):
        try:
            self.emit("menu-action", action)
        except Exception as exc:
            print(f"vaanam: menu action: {exc}", file=sys.stderr)
