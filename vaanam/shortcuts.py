"""Shortcuts overlay: every keyboard shortcut, grouped and searchable.

The data comes only from vaanam/keymap.py. To add a shortcut, add a row
to keymap.SHORTCUTS; nothing here needs to change.
"""

import sys

import gi

gi.require_version("Gtk", "3.0")
gi.require_version("Pango", "1.0")

from gi.repository import GObject, Gtk, Pango, Gdk

from . import keymap
from . import platform


NON_RUNNABLE = frozenset({
    "ghost-accept", "ghost-word", "ghost-hide",
    "plain-english", "goto-tab", "shortcuts",
    "resolve", "open-link",
})

_CSS = """
.vaanam-keys-group { font: 600 10px "Ubuntu Sans"; letter-spacing: 2px; color: alpha(@vaanam_accent, 0.95); margin: 2px 6px 6px 6px; }
.vaanam-keys-row { padding: 3px 6px; border-radius: 8px; background: transparent; border: none; box-shadow: none; }
button.vaanam-keys-row:hover { background-color: alpha(white, 0.07); }
.vaanam-keys-label { font: 13px "Ubuntu Sans"; color: alpha(@vaanam_fg, 0.92); margin-right: 14px; }
.vaanam-keycap { font: 600 11px "Ubuntu Sans"; color: @vaanam_fg; background-color: alpha(white, 0.10);
                 border: 1px solid alpha(white, 0.18); border-bottom-width: 2px; border-radius: 6px;
                 padding: 1px 7px; margin-left: 4px; min-width: 12px; }
.vaanam-keys-or { font: 10px "Ubuntu Sans"; color: alpha(@vaanam_fg, 0.45); margin-left: 6px; margin-right: 2px; }
"""

_css_loaded = False


def _ensure_css():
    global _css_loaded
    if _css_loaded:
        return
    _css_loaded = True
    try:
        css = _CSS
        fix = getattr(platform, "css_fix", None)
        if callable(fix):
            try:
                css = fix(css)
            except Exception:
                pass
        provider = Gtk.CssProvider()
        provider.load_from_data(css.encode("utf-8"), -1)
        screen = Gdk.Screen.get_default()
        if screen is not None:
            Gtk.StyleContext.add_provider_for_screen(
                screen, provider,
                Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION + 1)
    except Exception as exc:
        print(f"vaanam: shortcuts: css failed: {exc}", file=sys.stderr)


def layout_columns(group_sizes, n):
    """Split group indexes into n columns, greedily by fewest rows.

    Each group counts as its rows + 2 (title and spacing). Ties go to the
    leftmost column. Pure function: no GTK, no state.

    layout_columns([4, 10, 5, 8, 4, 3, 4], 3) == [[0, 3], [1, 5], [2, 4, 6]]
    Walk with +2 loads (6, 12, 7, 10, 6, 5, 6):
      g0 -> col0 [6, 0, 0]
      g1 -> col1 [6, 12, 0]
      g2 -> col2 [6, 12, 7]
      g3 -> col0 [16, 12, 7]
      g4 -> col2 [16, 12, 13]
      g5 -> col1 [16, 17, 13]
      g6 -> col2 [16, 17, 19]
    """
    n = max(1, int(n))
    cols = [[] for _ in range(n)]
    loads = [0] * n
    for idx, size in enumerate(group_sizes):
        best = 0
        for c in range(1, n):
            if loads[c] < loads[best]:
                best = c
        cols[best].append(idx)
        loads[best] += int(size) + 2
    return cols


class ShortcutsOverlay(Gtk.Box):
    """Floating panel that lists every shortcut, grouped and filterable."""

    __gsignals__ = {
        "closed": (GObject.SignalFlags.RUN_FIRST, None, ()),
    }

    def __init__(self, theme, mac=None):
        super().__init__(orientation=Gtk.Orientation.VERTICAL)
        self._theme = theme
        self._mac = mac
        self._runner = None
        self._open = False
        self._rows = []
        self._visible_ids = []
        self._n = 3

        self.set_size_request(860, -1)
        self.get_style_context().add_class("vaanam-palette")
        self.get_style_context().add_class("vaanam-keys")
        self.set_no_show_all(True)

        _ensure_css()

        # header
        header = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=10)
        header.set_margin_start(16)
        header.set_margin_end(16)
        header.set_margin_top(14)
        header.set_margin_bottom(10)

        glyph = Gtk.Label(label="\u2328")
        glyph.get_style_context().add_class("vaanam-palette-glyph")
        glyph.set_valign(Gtk.Align.CENTER)
        glyph.set_width_chars(1)

        self.entry = Gtk.Entry()
        self.entry.get_style_context().add_class("vaanam-palette-entry")
        self.entry.set_has_frame(False)
        self.entry.set_hexpand(True)
        self.entry.connect("changed", self._on_entry_changed)
        self.entry.connect("key-press-event", self._on_key_press)

        self._placeholder = Gtk.Label(
            label="Keyboard shortcuts  \u00b7  type to filter: split, tab, copy\u2026")
        self._placeholder.get_style_context().add_class("vaanam-palette-placeholder")
        self._placeholder.set_halign(Gtk.Align.START)
        self._placeholder.set_valign(Gtk.Align.CENTER)
        self._placeholder.set_margin_start(2)
        self._placeholder.set_can_focus(False)
        self._placeholder.set_no_show_all(False)

        entry_overlay = Gtk.Overlay()
        entry_overlay.set_hexpand(True)
        entry_overlay.add(self.entry)
        entry_overlay.add_overlay(self._placeholder)
        try:
            entry_overlay.set_overlay_pass_through(self._placeholder, True)
        except Exception as exc:
            print(f"vaanam: shortcuts: overlay pass-through failed: {exc}", file=sys.stderr)

        hint = Gtk.Label(label="Esc closes")
        hint.get_style_context().add_class("vaanam-palette-hint")
        hint.set_valign(Gtk.Align.CENTER)

        header.pack_start(glyph, False, False, 0)
        header.pack_start(entry_overlay, True, True, 0)
        header.pack_end(hint, False, False, 0)
        self.pack_start(header, False, False, 0)

        sep = Gtk.Separator(orientation=Gtk.Orientation.HORIZONTAL)
        sep.get_style_context().add_class("vaanam-palette-sep")
        self.pack_start(sep, False, False, 0)

        # scroll + flowbox
        self._scroll = Gtk.ScrolledWindow()
        self._scroll.get_style_context().add_class("vaanam-scroll")
        self._scroll.set_policy(Gtk.PolicyType.NEVER, Gtk.PolicyType.AUTOMATIC)
        self._scroll.set_propagate_natural_height(True)
        self._scroll.set_max_content_height(520)
        self._scroll.set_shadow_type(Gtk.ShadowType.NONE)

        self._cols = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=30)
        self._cols.set_homogeneous(True)
        self._cols.set_valign(Gtk.Align.START)
        self._cols.set_halign(Gtk.Align.FILL)
        self._scroll.add(self._cols)
        self.pack_start(self._scroll, True, True, 0)

        # footer
        self._footer = Gtk.Label()
        self._footer.get_style_context().add_class("vaanam-palette-hint")
        self._footer.set_xalign(0)
        self._footer.set_margin_start(16)
        self._footer.set_margin_end(16)
        self._footer.set_margin_top(8)
        self._footer.set_margin_bottom(8)
        self._footer.set_ellipsize(Pango.EllipsizeMode.END)
        self.pack_start(self._footer, False, False, 0)

        self._update_footer()
        self._rebuild("", self._n)
        for child in (header, sep, self._scroll, self._footer):
            try:
                child.show_all()
            except Exception as exc:
                print(f"vaanam: shortcuts: show child failed: {exc}", file=sys.stderr)
        self.hide()

    # ------------------------------------------------------------------ API

    def set_theme(self, theme):
        self._theme = theme

    def is_open(self) -> bool:
        return self._open

    def open(self, query: str = ""):
        self._open = True
        n = self._apply_geometry()
        try:
            self.entry.set_text(query or "")
            self.entry.set_position(-1)
        except Exception as exc:
            print(f"vaanam: shortcuts: entry set failed: {exc}", file=sys.stderr)
        self._sync_placeholder()
        self._rebuild(query or "", n)
        try:
            self.show()
            self.entry.grab_focus()
            if query:
                self.entry.select_region(0, -1)
        except Exception as exc:
            print(f"vaanam: shortcuts: show failed: {exc}", file=sys.stderr)

    def close(self):
        if not self._open:
            return
        self._open = False
        try:
            self.hide()
        except Exception as exc:
            print(f"vaanam: shortcuts: hide failed: {exc}", file=sys.stderr)
        self.emit("closed")

    def toggle(self):
        if self._open:
            self.close()
        else:
            self.open()

    def set_runner(self, fn):
        self._runner = fn

    def visible_ids(self) -> list:
        return list(self._visible_ids)

    # ------------------------------------------------------------ internals

    def _sync_placeholder(self):
        try:
            empty = not self.entry.get_text()
            self._placeholder.set_visible(empty)
        except Exception as exc:
            print(f"vaanam: shortcuts: placeholder failed: {exc}", file=sys.stderr)

    def _apply_geometry(self):
        try:
            top = self.get_toplevel()
            tw = int(top.get_allocated_width()) if top is not None else 0
            th = int(top.get_allocated_height()) if top is not None else 0
        except Exception:
            tw = 0
            th = 0
        if tw <= 0:
            tw = 1100
        if th <= 0:
            th = 820
        if tw >= 1000:
            n = 3
            width = min(1120, tw - 100)
        elif tw >= 660:
            n = 2
            width = min(800, tw - 60)
        else:
            n = 1
            width = min(520, tw - 30)
        if width < 320:
            width = 320
        try:
            self.set_size_request(width, -1)
        except Exception as exc:
            print(f"vaanam: shortcuts: width failed: {exc}", file=sys.stderr)
        try:
            self._scroll.set_max_content_height(max(300, th - 220))
        except Exception as exc:
            print(f"vaanam: shortcuts: scroll height failed: {exc}", file=sys.stderr)
        self._n = n
        return n

    def _update_footer(self):
        try:
            key = keymap.pretty(keymap.first_key("palette", self._mac), self._mac)
        except Exception:
            key = ""
        if key:
            text = f"Click a row to run it  \u00b7  the palette ({key}) has every action"
        else:
            text = "Click a row to run it  \u00b7  the palette has every action"
        try:
            self._footer.set_text(text)
        except Exception as exc:
            print(f"vaanam: shortcuts: footer failed: {exc}", file=sys.stderr)

    def _rebuild(self, query, n=None):
        if n is None:
            n = self._n
        try:
            rows = keymap.search(query, self._mac)
        except Exception as exc:
            print(f"vaanam: shortcuts: search failed: {exc}", file=sys.stderr)
            rows = []

        for child in self._cols.get_children():
            try:
                child.destroy()
            except Exception:
                pass
        self._rows = []
        self._visible_ids = []

        if not rows:
            lbl = Gtk.Label()
            lbl.get_style_context().add_class("vaanam-palette-hint")
            lbl.set_halign(Gtk.Align.CENTER)
            lbl.set_valign(Gtk.Align.CENTER)
            lbl.set_margin_top(24)
            lbl.set_margin_bottom(24)
            try:
                key = keymap.pretty(keymap.first_key("palette", self._mac), self._mac)
            except Exception:
                key = ""
            if key:
                lbl.set_text(f"No shortcut matches. Try the palette: {key}")
            else:
                lbl.set_text("No shortcut matches.")
            self._cols.pack_start(lbl, True, True, 0)
            lbl.show_all()
            self._cols.show_all()
            return

        order = []
        by_group = {}
        for sc in rows:
            g = sc.group
            if g not in by_group:
                by_group[g] = []
                order.append(g)
            by_group[g].append(sc)

        # Build rows in group order so visible_ids() stays group-then-row.
        group_rows = {}
        for g in order:
            widgets = []
            for sc in by_group[g]:
                widgets.append(self._make_row(sc))
            group_rows[g] = widgets

        sizes = [len(by_group[g]) for g in order]
        try:
            plan = layout_columns(sizes, n)
        except Exception as exc:
            print(f"vaanam: shortcuts: layout failed: {exc}", file=sys.stderr)
            plan = [list(range(len(order)))]

        for col_indexes in plan:
            col = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=14)
            col.set_hexpand(True)
            col.set_valign(Gtk.Align.START)
            for gi in col_indexes:
                if gi < 0 or gi >= len(order):
                    continue
                g = order[gi]
                box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=2)
                box.set_hexpand(True)
                title = Gtk.Label(label=g.upper())
                title.get_style_context().add_class("vaanam-keys-group")
                title.set_xalign(0)
                box.pack_start(title, False, False, 0)
                for row in group_rows[g]:
                    box.pack_start(row, False, False, 0)
                col.pack_start(box, False, False, 0)
            self._cols.pack_start(col, True, True, 0)
            col.show_all()
        self._cols.show_all()

    def _make_row(self, sc):
        runnable = sc.id not in NON_RUNNABLE
        if runnable:
            row = Gtk.Button()
            row.set_relief(Gtk.ReliefStyle.NONE)
            row.set_can_focus(False)
            row.get_style_context().add_class("vaanam-keys-row")
            row.set_hexpand(True)
            row.set_valign(Gtk.Align.CENTER)
            row.connect("clicked", self._on_row_clicked, sc.id)
        else:
            row = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL)
            row.get_style_context().add_class("vaanam-keys-row")
            row.set_hexpand(True)
            row.set_valign(Gtk.Align.CENTER)

        content = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=0)
        content.set_hexpand(True)

        label = Gtk.Label(label=sc.label)
        label.get_style_context().add_class("vaanam-keys-label")
        label.set_xalign(0)
        label.set_hexpand(True)
        label.set_ellipsize(Pango.EllipsizeMode.END)
        content.pack_start(label, True, True, 0)

        try:
            keys_text = keymap.keys_for(sc.id, self._mac)
            caps = keymap.caps(keys_text, self._mac)
        except Exception:
            caps = []

        if not caps:
            orlbl = Gtk.Label(label="just type")
            orlbl.get_style_context().add_class("vaanam-keys-or")
            orlbl.set_valign(Gtk.Align.CENTER)
            content.pack_end(orlbl, False, False, 0)
        else:
            keys_box = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=0)
            keys_box.set_halign(Gtk.Align.END)
            keys_box.set_valign(Gtk.Align.CENTER)
            for i, alt in enumerate(caps[:2]):
                if i > 0:
                    orlbl = Gtk.Label(label="or")
                    orlbl.get_style_context().add_class("vaanam-keys-or")
                    orlbl.set_valign(Gtk.Align.CENTER)
                    keys_box.pack_start(orlbl, False, False, 0)
                for token in alt:
                    cap = Gtk.Label(label=token)
                    cap.get_style_context().add_class("vaanam-keycap")
                    cap.set_valign(Gtk.Align.CENTER)
                    keys_box.pack_start(cap, False, False, 0)
            content.pack_end(keys_box, False, False, 0)

        if sc.note:
            try:
                row.set_tooltip_text(sc.note)
            except Exception:
                pass

        if runnable:
            row.add(content)
        else:
            row.pack_start(content, True, True, 0)

        self._rows.append((sc.id, runnable, row))
        self._visible_ids.append(sc.id)
        return row

    def _on_row_clicked(self, button, action_id):
        self._run(action_id)

    def _run(self, action_id):
        runner = self._runner
        if runner is None:
            return
        try:
            result = runner(action_id)
        except Exception as exc:
            print(f"vaanam: shortcuts: runner failed: {exc}", file=sys.stderr)
            return
        if result:
            self.close()

    def _on_entry_changed(self, entry):
        try:
            self._sync_placeholder()
            self._rebuild(entry.get_text(), self._n)
        except Exception as exc:
            print(f"vaanam: shortcuts: filter failed: {exc}", file=sys.stderr)

    def _on_key_press(self, widget, event):
        try:
            keyval = event.keyval
            state = event.state
            ctrl = bool(state & Gdk.ModifierType.CONTROL_MASK)
            shift = bool(state & Gdk.ModifierType.SHIFT_MASK)

            if keyval in (Gdk.KEY_Escape, Gdk.KEY_F1):
                self.close()
                return True
            if ctrl and shift and keyval in (Gdk.KEY_question, Gdk.KEY_slash):
                self.close()
                return True
            if keyval in (Gdk.KEY_Return, Gdk.KEY_KP_Enter):
                runnable = [i for i, r, w in self._rows if r]
                if len(runnable) == 1:
                    self._run(runnable[0])
                    self.close()
                return True
        except Exception as exc:
            print(f"vaanam: shortcuts: key failed: {exc}", file=sys.stderr)
        return False


if __name__ == "__main__":
    if "--dump" in sys.argv:
        win = Gtk.Window()
        ov = ShortcutsOverlay(None)
        win.add(ov)
        for q in ("", "split", "tab", "zzzz"):
            ov.open(q)
            print(q, ov.visible_ids())
        sys.exit(0)

    win = Gtk.Window()
    win.set_default_size(900, 700)
    win.set_title("Vaanam shortcuts")
    css = Gtk.CssProvider()
    css.load_from_data(b"""
        @define-color vaanam_fg #e8eef5;
        @define-color vaanam_accent #7fe0c0;
        window { background-color: #0a0e14; }
    """, -1)
    Gtk.StyleContext.add_provider_for_screen(
        Gdk.Screen.get_default(), css,
        Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION)
    ov = ShortcutsOverlay(None)
    ov.connect("closed", lambda *a: Gtk.main_quit())
    win.add(ov)
    win.show_all()
    ov.open()
    Gtk.main()
