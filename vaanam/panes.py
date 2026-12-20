"""PaneGroup: split tree of TerminalPane widgets, one per tab."""

import sys

import gi

gi.require_version("Gtk", "3.0")
gi.require_version("Gdk", "3.0")

from gi.repository import GObject, Gtk

from .terminal import TerminalPane


class PaneGroup(Gtk.Box):
    """A tab: a tree of terminals, leaves are TerminalPane, nodes are Gtk.Paned."""

    __gsignals__ = {
        "empty": (GObject.SignalFlags.RUN_FIRST, None, ()),
        "title-changed": (GObject.SignalFlags.RUN_FIRST, None, (str,)),
        "activity": (GObject.SignalFlags.RUN_FIRST, None, (float,)),
        "typed": (GObject.SignalFlags.RUN_FIRST, None, ()),
        "bell": (GObject.SignalFlags.RUN_FIRST, None, ()),
        "active-changed": (GObject.SignalFlags.RUN_FIRST, None, ()),
        "broadcast-changed": (GObject.SignalFlags.RUN_FIRST, None, (bool,)),
    }

    def __init__(self, config, theme, cwd=None, command=None):
        Gtk.Box.__init__(self, orientation=Gtk.Orientation.VERTICAL)
        self.set_hexpand(True)
        self.set_vexpand(True)
        self._config = config
        self._theme = theme
        self._font_scale = float(config.get("font_scale", 1.0) or 1.0)
        self.active = None
        self.broadcast = False

        first = self._make_pane(cwd=cwd, command=command)
        self.pack_start(first, True, True, 0)
        self.active = first
        self._update_fade()
        first.show_all()

    # -- tree helpers --------------------------------------------------

    def _root(self):
        ch = self.get_children()
        return ch[0] if ch else None

    def panes(self):
        out = []

        def walk(w):
            if w is None:
                return
            if isinstance(w, Gtk.Paned):
                walk(w.get_child1())
                walk(w.get_child2())
            elif isinstance(w, TerminalPane):
                out.append(w)

        walk(self._root())
        return out

    # -- pane creation / wiring ----------------------------------------

    def _make_pane(self, cwd=None, command=None):
        pane = TerminalPane(self._config, self._theme, cwd=cwd, command=command)
        try:
            pane.set_font_scale(self._font_scale)
        except Exception as exc:
            print(f"vaanam: pane font: {exc}", file=sys.stderr)
        pane.connect("focused", self._on_pane_focused)
        pane.connect("title-changed", self._on_pane_title)
        pane.connect("activity", self._on_pane_activity)
        pane.connect("typed", self._on_pane_typed)
        pane.connect("bell", self._on_pane_bell)
        pane.connect("exited", self._on_pane_exited)
        pane.connect("menu-action", self._on_pane_menu)
        pane.connect("input", self._on_pane_input)
        if self.broadcast:
            try:
                pane.set_flag("ALL")
            except Exception:
                pass
        return pane

    def _on_pane_focused(self, pane):
        self._set_active(pane)

    def _on_pane_title(self, pane, title):
        if pane is self.active:
            self.emit("title-changed", title)

    def _on_pane_activity(self, pane, amount):
        self.emit("activity", amount)

    def _on_pane_typed(self, pane):
        self.emit("typed")

    def _on_pane_bell(self, pane):
        self.emit("bell")

    def _on_pane_input(self, pane, text):
        if not self.broadcast:
            return
        for p in self.panes():
            if p is pane:
                continue
            try:
                p.feed_input(text)
            except Exception as exc:
                print(f"vaanam: broadcast input: {exc}", file=sys.stderr)

    def _on_pane_exited(self, pane, status):
        self._remove_pane(pane)

    def _on_pane_menu(self, pane, action):
        try:
            if action == "split-right":
                self._set_active(pane)
                self.split(Gtk.Orientation.HORIZONTAL)
            elif action == "split-down":
                self._set_active(pane)
                self.split(Gtk.Orientation.VERTICAL)
            elif action == "close":
                self._set_active(pane)
                self.close_active()
        except Exception as exc:
            print(f"vaanam: pane menu action: {exc}", file=sys.stderr)

    # -- active pane ---------------------------------------------------

    def _set_active(self, pane):
        if pane is None or pane is self.active:
            return
        self.active = pane
        self._update_fade()
        self.emit("active-changed")
        try:
            self.emit("title-changed", pane.get_title())
        except Exception:
            pass

    def _update_fade(self):
        ps = self.panes()
        multi = len(ps) > 1
        for p in ps:
            try:
                p.set_opacity(1.0 if (not multi or p is self.active) else 0.72)
            except Exception:
                pass

    def set_broadcast(self, on):
        on = bool(on)
        if on == self.broadcast:
            return
        self.broadcast = on
        for p in self.panes():
            try:
                p.set_flag("ALL" if on else None)
            except Exception:
                pass
        self.emit("broadcast-changed", on)

    # -- split / close -------------------------------------------------

    def split(self, orientation):
        pane = self.active
        if pane is None:
            return
        parent = pane.get_parent()
        if parent is None:
            return
        try:
            cwd = pane.get_cwd()
        except Exception:
            cwd = None
        new = self._make_pane(cwd=cwd)

        slot1 = True
        if isinstance(parent, Gtk.Paned):
            slot1 = parent.get_child1() is pane
            parent.remove(pane)
        else:
            parent.remove(pane)

        paned = Gtk.Paned(orientation=orientation)
        try:
            paned.set_wide_handle(False)
            paned.get_style_context().add_class("vaanam-paned")
        except Exception:
            pass
        paned.pack1(pane, True, False)
        paned.pack2(new, True, False)

        if isinstance(parent, Gtk.Paned):
            if slot1:
                parent.pack1(paned, True, False)
            else:
                parent.pack2(paned, True, False)
        else:
            parent.pack_start(paned, True, True, 0)

        paned.show_all()
        new.show_all()

        holder = [0]

        def on_alloc(p, alloc):
            total = alloc.width if p.get_orientation() == Gtk.Orientation.HORIZONTAL else alloc.height
            if total > 1:
                try:
                    p.set_position(total // 2)
                except Exception:
                    pass
                hid = holder[0]
                if hid:
                    try:
                        p.disconnect(hid)
                    except Exception:
                        pass
                    holder[0] = 0
            return False

        try:
            holder[0] = paned.connect("size-allocate", on_alloc)
        except Exception:
            pass

        self._set_active(new)
        self._update_fade()
        new.focus()

    def close_active(self):
        self._remove_pane(self.active)

    def _remove_pane(self, pane):
        if pane is None:
            return
        parent = pane.get_parent()
        if parent is None:
            return
        ps = self.panes()
        try:
            idx = ps.index(pane)
        except ValueError:
            idx = -1
        was_active = pane is self.active

        if isinstance(parent, Gtk.Paned):
            c1 = parent.get_child1()
            c2 = parent.get_child2()
            sibling = c2 if c1 is pane else c1
            grand = parent.get_parent()
            if sibling is not None:
                parent.remove(sibling)
            parent.remove(pane)
            if grand is not None:
                if isinstance(grand, Gtk.Paned):
                    if grand.get_child1() is parent:
                        grand.remove(parent)
                        if sibling is not None:
                            grand.pack1(sibling, True, False)
                    else:
                        grand.remove(parent)
                        if sibling is not None:
                            grand.pack2(sibling, True, False)
                else:
                    grand.remove(parent)
                    if sibling is not None:
                        grand.pack_start(sibling, True, True, 0)
            if sibling is not None:
                sibling.show_all()
            try:
                parent.destroy()
            except Exception:
                pass
        else:
            parent.remove(pane)

        try:
            pane.destroy()
        except Exception as exc:
            print(f"vaanam: pane destroy: {exc}", file=sys.stderr)

        remaining = self.panes()
        if not remaining:
            self.active = None
            self.emit("empty")
            return

        if was_active or self.active is None or self.active not in remaining:
            if idx < 0:
                idx = 0
            new_idx = min(idx, len(remaining) - 1)
            if new_idx < 0:
                new_idx = 0
            self.active = remaining[new_idx]
            self._update_fade()
            self.emit("active-changed")
            try:
                self.emit("title-changed", self.active.get_title())
            except Exception:
                pass
            try:
                self.active.focus()
            except Exception:
                pass
        else:
            self._update_fade()

    # -- focus cycling -------------------------------------------------

    def make_grid(self, n):
        try:
            n = int(n)
        except Exception:
            n = 1
        if n < 1:
            n = 1
        current = self.panes()
        target = max(n, len(current))
        if target <= 1:
            return self.panes()

        if target <= 2:
            rows, cols = 1, target
        elif target <= 4:
            rows, cols = 2, 2
        elif target <= 6:
            rows, cols = 2, 3
        elif target <= 9:
            rows, cols = 3, 3
        else:
            cols = 3
            rows = (target + cols - 1) // cols

        # Collect existing panes and detach them from the tree.
        panes = self.panes()
        for p in panes:
            parent = p.get_parent()
            if parent is not None:
                try:
                    parent.remove(p)
                except Exception:
                    pass
        root = self._root()
        if root is not None:
            self._destroy_tree(root)

        # Create additional panes as needed, inheriting the cwd of the pane
        # they are split from (the active pane, else the first pane).
        base_cwd = None
        source = None
        if self.active is not None and self.active in panes:
            source = self.active
        elif panes:
            source = panes[0]
        if source is not None:
            try:
                base_cwd = source.get_cwd()
            except Exception:
                base_cwd = None
        while len(panes) < target:
            try:
                panes.append(self._make_pane(cwd=base_cwd))
            except Exception as exc:
                print(f"vaanam: grid pane: {exc}", file=sys.stderr)
                break

        # Distribute panes into rows (first rows full, last row remainder).
        row_counts = []
        remaining = len(panes)
        for r in range(rows):
            if remaining <= 0:
                break
            take = min(cols, remaining)
            row_counts.append(take)
            remaining -= take
        if not row_counts:
            row_counts = [1]

        idx = 0
        row_widgets = []
        for count in row_counts:
            row_panes = panes[idx:idx + count]
            idx += count
            if count == 1:
                row_widgets.append(row_panes[0])
            else:
                row = Gtk.Paned(orientation=Gtk.Orientation.HORIZONTAL)
                try:
                    row.set_wide_handle(False)
                    row.get_style_context().add_class("vaanam-paned")
                except Exception:
                    pass
                row.pack1(row_panes[0], True, False)
                for extra in row_panes[1:]:
                    # Nest horizontally: split the rightmost slot.
                    new_row = Gtk.Paned(orientation=Gtk.Orientation.HORIZONTAL)
                    try:
                        new_row.set_wide_handle(False)
                        new_row.get_style_context().add_class("vaanam-paned")
                    except Exception:
                        pass
                    # Replace the last child of `row` with a nested paned.
                    c1 = row.get_child1()
                    c2 = row.get_child2()
                    if c2 is not None:
                        row.remove(c2)
                        new_row.pack1(c2, True, False)
                        new_row.pack2(extra, True, False)
                        row.pack2(new_row, True, False)
                    else:
                        row.pack2(extra, True, False)
                row_widgets.append(row)

        # Stack rows vertically.
        if len(row_widgets) == 1:
            root_widget = row_widgets[0]
        else:
            root_widget = Gtk.Paned(orientation=Gtk.Orientation.VERTICAL)
            try:
                root_widget.set_wide_handle(False)
                root_widget.get_style_context().add_class("vaanam-paned")
            except Exception:
                pass
            root_widget.pack1(row_widgets[0], True, False)
            for extra_row in row_widgets[1:]:
                new_root = Gtk.Paned(orientation=Gtk.Orientation.VERTICAL)
                try:
                    new_root.set_wide_handle(False)
                    new_root.get_style_context().add_class("vaanam-paned")
                except Exception:
                    pass
                c1 = root_widget.get_child1()
                c2 = root_widget.get_child2()
                if c2 is not None:
                    root_widget.remove(c2)
                    new_root.pack1(c2, True, False)
                    new_root.pack2(extra_row, True, False)
                    root_widget.pack2(new_root, True, False)
                else:
                    root_widget.pack2(extra_row, True, False)

        self.pack_start(root_widget, True, True, 0)
        root_widget.show_all()
        for p in panes:
            try:
                p.show_all()
            except Exception:
                pass

        result = self.panes()
        if result:
            self.active = result[0]
            self._update_fade()
            self.emit("active-changed")
            try:
                self.emit("title-changed", self.active.get_title())
            except Exception:
                pass
            try:
                self.active.focus()
            except Exception:
                pass
        return result

    def _destroy_tree(self, w):
        if w is None:
            return
        if isinstance(w, Gtk.Paned):
            c1 = w.get_child1()
            c2 = w.get_child2()
            self._destroy_tree(c1)
            self._destroy_tree(c2)
            try:
                w.destroy()
            except Exception:
                pass
        elif isinstance(w, TerminalPane):
            pass
        else:
            try:
                w.destroy()
            except Exception:
                pass

    def focus_next(self, delta=1):
        ps = self.panes()
        if not ps:
            return
        try:
            i = ps.index(self.active)
        except ValueError:
            i = 0
        nxt = ps[(i + int(delta)) % len(ps)]
        self._set_active(nxt)
        try:
            nxt.focus()
        except Exception:
            pass

    # -- theme / font --------------------------------------------------

    def apply_theme(self, theme):
        self._theme = theme
        for p in self.panes():
            try:
                p.apply_theme(theme)
            except Exception as exc:
                print(f"vaanam: pane theme: {exc}", file=sys.stderr)

    def set_font_scale(self, scale):
        self._font_scale = float(scale)
        for p in self.panes():
            try:
                p.set_font_scale(scale)
            except Exception as exc:
                print(f"vaanam: pane font scale: {exc}", file=sys.stderr)

    # -- info ----------------------------------------------------------

    def get_title(self):
        if self.active is not None:
            try:
                return self.active.get_title()
            except Exception:
                pass
        return "shell"

    def pane_rects_in(self, widget):
        rects = []
        for p in self.panes():
            try:
                if not p.get_realized() or not widget.get_realized():
                    continue
                res = p.translate_coordinates(widget, 0, 0)   # PyGObject: (x, y) or None
                if not res:
                    continue
                x, y = res[-2], res[-1]
                alloc = p.get_allocation()
                if alloc.width <= 0 or alloc.height <= 0:
                    continue
                rects.append((int(x), int(y), int(alloc.width), int(alloc.height)))
            except Exception:
                continue
        return rects
