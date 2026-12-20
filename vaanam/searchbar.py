"""SearchBar: floating scrollback search bar for a TerminalPane."""

import re
import sys

import gi

gi.require_version("Gtk", "3.0")
gi.require_version("Gdk", "3.0")
gi.require_version("Vte", "2.91")

from gi.repository import Gdk, GObject, Gtk, Vte

PCRE2_MULTILINE = 0x00000400
PCRE2_CASELESS = 0x00000008


class SearchBar(Gtk.Box):
    """Small floating search bar operating on a TerminalPane's VTE terminal."""

    __gsignals__ = {
        "closed": (GObject.SignalFlags.RUN_FIRST, None, ()),
    }

    def __init__(self):
        Gtk.Box.__init__(self, orientation=Gtk.Orientation.HORIZONTAL, spacing=6)
        self.set_no_show_all(True)
        self.set_valign(Gtk.Align.START)
        self.set_halign(Gtk.Align.END)
        try:
            self.get_style_context().add_class("vaanam-search")
        except Exception:
            pass

        self._pane = None
        self._open = False

        self._glyph = Gtk.Label(label="\u2315")
        try:
            self._glyph.get_style_context().add_class("vaanam-search-glyph")
        except Exception:
            pass
        self.pack_start(self._glyph, False, False, 0)

        self._entry = Gtk.Entry()
        try:
            self._entry.get_style_context().add_class("vaanam-search-entry")
        except Exception:
            pass
        self._entry.set_has_frame(False)
        self._entry.set_width_chars(30)
        self._entry.set_placeholder_text("Search scrollback")
        self._entry.connect("changed", self._on_changed)
        self._entry.connect("key-press-event", self._on_key)
        self.pack_start(self._entry, True, True, 0)

        self._status = Gtk.Label(label="")
        try:
            self._status.get_style_context().add_class("vaanam-search-status")
        except Exception:
            pass
        self.pack_start(self._status, False, False, 0)

        self._prev = self._make_button("\u2191", self._on_prev)
        self.pack_start(self._prev, False, False, 0)

        self._next = self._make_button("\u2193", self._on_next)
        self.pack_start(self._next, False, False, 0)

        self._close = self._make_button("\u00d7", self._on_close)
        self.pack_start(self._close, False, False, 0)

        for child in (self._glyph, self._entry, self._status,
                      self._prev, self._next, self._close):
            child.show_all()

    # -- construction helpers ------------------------------------------

    def _make_button(self, label, callback):
        b = Gtk.Button(label=label)
        try:
            b.get_style_context().add_class("vaanam-search-btn")
        except Exception:
            pass
        b.set_relief(Gtk.ReliefStyle.NONE)
        b.set_focus_on_click(False)
        b.set_can_focus(False)
        b.connect("clicked", lambda *a: callback())
        return b

    # -- public API ----------------------------------------------------

    def open(self, pane):
        self._pane = pane
        self._open = True
        self.show()
        try:
            self._entry.grab_focus()
        except Exception:
            pass
        text = self._entry.get_text()
        if text:
            self._apply_search(text)
            try:
                self._entry.select_region(0, -1)
            except Exception:
                pass
        else:
            self._clear_search()

    def close(self):
        self._open = False
        self._clear_search()
        self.hide()
        self.emit("closed")

    def is_open(self):
        return self._open

    # -- internals -----------------------------------------------------

    def _term(self):
        if self._pane is None:
            return None
        try:
            return self._pane.term
        except Exception:
            return None

    def _set_status(self, text):
        try:
            self._status.set_text(text)
        except Exception:
            pass

    def _clear_search(self):
        term = self._term()
        if term is not None:
            try:
                term.search_set_regex(None, 0)
            except Exception:
                pass
        self._set_status("")

    def _apply_search(self, text):
        term = self._term()
        if term is None:
            self._set_status("no match")
            return
        flags = PCRE2_MULTILINE
        if not any(c.isupper() for c in text):
            flags |= PCRE2_CASELESS
        try:
            regex = Vte.Regex.new_for_search(re.escape(text), -1, flags)
        except Exception as exc:
            print(f"vaanam: search regex: {exc}", file=sys.stderr)
            self._set_status("bad pattern")
            return
        try:
            term.search_set_regex(regex, 0)
            term.search_set_wrap_around(True)
            found = term.search_find_previous()
        except Exception as exc:
            print(f"vaanam: search: {exc}", file=sys.stderr)
            self._set_status("bad pattern")
            return
        self._set_status("" if found else "no match")

    # -- signal handlers -----------------------------------------------

    def _on_changed(self, entry):
        text = entry.get_text()
        if not text:
            self._clear_search()
            return
        self._apply_search(text)

    def _on_key(self, entry, event):
        try:
            keyval = event.keyval
            shift = bool(event.state & Gdk.ModifierType.SHIFT_MASK)
            if keyval in (Gdk.KEY_Return, Gdk.KEY_KP_Enter):
                if shift:
                    self._on_next()
                else:
                    self._on_prev()
                return True
            if keyval == Gdk.KEY_Up:
                self._on_prev()
                return True
            if keyval == Gdk.KEY_Down:
                self._on_next()
                return True
            if keyval == Gdk.KEY_Escape:
                self.close()
                return True
        except Exception as exc:
            print(f"vaanam: search key: {exc}", file=sys.stderr)
        return False

    def _on_prev(self):
        term = self._term()
        if term is None:
            return
        try:
            found = term.search_find_previous()
        except Exception as exc:
            print(f"vaanam: search prev: {exc}", file=sys.stderr)
            return
        self._set_status("" if found else "no match")

    def _on_next(self):
        term = self._term()
        if term is None:
            return
        try:
            found = term.search_find_next()
        except Exception as exc:
            print(f"vaanam: search next: {exc}", file=sys.stderr)
            return
        self._set_status("" if found else "no match")

    def _on_close(self):
        self.close()
