"""Command palette: fuzzy actions, AI command suggestion and output explanation."""

import collections
import sys

import gi

gi.require_version("Gtk", "3.0")
gi.require_version("Pango", "1.0")

from gi.repository import GObject, Gtk, Pango, GLib

from . import hosts as hosts_mod


Action = collections.namedtuple("Action", "id label hint callback")   # hint = shortcut text

PLACEHOLDERS = {
    "actions": "Type a command\u2026  (start with ? to ask the AI)",
    "ai": "Describe what you want to do\u2026",
    "explain": "Ask about the output\u2026",
    "ssh": "Connect to a host\u2026",
    "themes": "Choose a sky\u2026",
}

GLYPHS = {
    "actions": ">",
    "ai": "\u2726",
    "explain": "?",
    "ssh": "\u21c4",
    "themes": "\u25d0",
}

MAX_ROWS = 60


def _fuzzy_score(query: str, text: str):
    """Return a score for a fuzzy subsequence match, or None if no match."""
    if not query:
        return 0
    q = query.lower()
    t = text.lower()
    if t.startswith(q):
        return 1000 - len(t)
    idx = t.find(q)
    if idx >= 0:
        if idx == 0 or t[idx - 1] in " -_/.":
            return 700 - idx
        return 400 - idx
    pos = 0
    score = 0
    for ch in q:
        found = t.find(ch, pos)
        if found < 0:
            return None
        score += 10
        if found == 0 or t[found - 1] in " -_/.":
            score += 5
        pos = found + 1
    return score


class CommandPalette(Gtk.Box):
    """Floating command palette drawn over the terminal."""

    __gsignals__ = {
        "closed": (GObject.SignalFlags.RUN_FIRST, None, ()),
    }

    def __init__(self, ai, theme):
        super().__init__(orientation=Gtk.Orientation.VERTICAL)
        self.ai = ai
        self._theme = theme

        self._actions = []
        self._filtered = []
        self._rows = []
        self._mode = "actions"
        self._context = {}
        self._request = None
        self._result = ""
        self._result_ready = False
        self._last_query = None
        self._explain_text = ""
        self._explain_answer = ""
        self._busy = False
        self._open = False
        self._thinking_timer = 0
        self._thinking_phase = 0
        self._theme_applied = False

        self.set_size_request(680, -1)
        self.get_style_context().add_class("vaanam-palette")
        self.set_no_show_all(True)

        # ---------------------------------------------------------- header
        header = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=10)
        header.set_margin_start(16)
        header.set_margin_end(16)
        header.set_margin_top(14)
        header.set_margin_bottom(10)

        self._glyph = Gtk.Label(label=">")
        self._glyph.get_style_context().add_class("vaanam-palette-glyph")
        self._glyph.set_valign(Gtk.Align.CENTER)
        self._glyph.set_width_chars(1)

        self._entry_overlay = Gtk.Overlay()
        self._entry_overlay.set_hexpand(True)

        self.entry = Gtk.Entry()
        self.entry.get_style_context().add_class("vaanam-palette-entry")
        self.entry.set_has_frame(False)
        self.entry.set_hexpand(True)
        self.entry.connect("changed", self._on_entry_changed)
        self.entry.connect("key-press-event", self._on_key_press)
        self.entry.connect("activate", self._on_entry_activate)

        self._placeholder = Gtk.Label()
        self._placeholder.get_style_context().add_class("vaanam-palette-placeholder")
        self._placeholder.set_xalign(0)
        self._placeholder.set_halign(Gtk.Align.START)
        self._placeholder.set_valign(Gtk.Align.CENTER)
        self._placeholder.set_margin_start(2)
        self._placeholder.set_ellipsize(Pango.EllipsizeMode.END)

        self._entry_overlay.add(self.entry)
        self._entry_overlay.add_overlay(self._placeholder)
        self._entry_overlay.set_overlay_pass_through(self._placeholder, True)

        self._keys_box = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=6)
        self._keys_box.set_valign(Gtk.Align.CENTER)

        header.pack_start(self._glyph, False, False, 0)
        header.pack_start(self._entry_overlay, True, True, 0)
        header.pack_end(self._keys_box, False, False, 0)
        self.pack_start(header, False, False, 0)

        sep = Gtk.Separator(orientation=Gtk.Orientation.HORIZONTAL)
        sep.get_style_context().add_class("vaanam-palette-sep")
        self.pack_start(sep, False, False, 0)

        # ------------------------------------------------------ list block
        self._list_block = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)

        self._scroll = Gtk.ScrolledWindow()
        self._scroll.set_policy(Gtk.PolicyType.NEVER, Gtk.PolicyType.AUTOMATIC)
        self._scroll.set_propagate_natural_height(True)
        self._scroll.set_max_content_height(340)
        self._scroll.set_shadow_type(Gtk.ShadowType.NONE)
        self._scroll.set_margin_bottom(8)

        self._list = Gtk.ListBox()
        self._list.get_style_context().add_class("vaanam-palette-list")
        self._list.set_selection_mode(Gtk.SelectionMode.SINGLE)
        self._list.set_activate_on_single_click(True)
        self._list.connect("row-activated", self._on_row_activated)
        self._list.connect("row-selected", self._on_row_selected)
        self._scroll.add(self._list)
        self._list_block.pack_start(self._scroll, False, False, 0)

        self._footer = Gtk.Label()
        self._footer.get_style_context().add_class("vaanam-palette-hint")
        self._footer.set_xalign(0)
        self._footer.set_margin_start(16)
        self._footer.set_margin_end(16)
        self._footer.set_margin_top(8)
        self._footer.set_margin_bottom(8)
        self._footer.set_ellipsize(Pango.EllipsizeMode.END)
        self._list_block.pack_start(self._footer, False, False, 0)

        self.pack_start(self._list_block, False, False, 0)

        self._input_hint = Gtk.Label()
        self._input_hint.get_style_context().add_class("vaanam-palette-hint")
        self._input_hint.set_xalign(0)
        self._input_hint.set_margin_start(16)
        self._input_hint.set_margin_end(16)
        self._input_hint.set_margin_top(8)
        self._input_hint.set_margin_bottom(8)
        self._input_hint.set_ellipsize(Pango.EllipsizeMode.END)
        self.pack_start(self._input_hint, False, False, 0)

        # ---------------------------------------------------- result block
        self._result_box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=8)
        self._result_box.set_margin_start(14)
        self._result_box.set_margin_end(14)
        self._result_box.set_margin_top(4)
        self._result_box.set_margin_bottom(12)

        self._result_scroll = Gtk.ScrolledWindow()
        self._result_scroll.set_policy(Gtk.PolicyType.NEVER, Gtk.PolicyType.AUTOMATIC)
        self._result_scroll.set_propagate_natural_height(True)
        self._result_scroll.set_max_content_height(360)
        self._result_scroll.set_shadow_type(Gtk.ShadowType.NONE)

        self._result_label = Gtk.Label()
        self._result_label.set_selectable(True)
        self._result_label.set_line_wrap(True)
        self._result_label.set_line_wrap_mode(Pango.WrapMode.WORD_CHAR)
        self._result_label.set_xalign(0)
        self._result_label.set_halign(Gtk.Align.FILL)
        self._result_label.set_hexpand(True)
        self._result_label.set_max_width_chars(70)
        self._result_label.get_style_context().add_class("vaanam-palette-result")

        self._result_scroll.add(self._result_label)

        self._status_label = Gtk.Label()
        self._status_label.set_xalign(0)
        self._status_label.set_line_wrap(True)
        self._status_label.set_line_wrap_mode(Pango.WrapMode.WORD_CHAR)
        self._status_label.get_style_context().add_class("vaanam-palette-hint")

        self._result_box.pack_start(self._result_scroll, False, False, 0)
        self._result_box.pack_start(self._status_label, False, False, 0)
        self.pack_start(self._result_box, False, False, 0)

        # Initial visibility: outer box hidden until open().
        header.show_all()      # the outer box has no_show_all: every child block must be shown by hand
        sep.show()
        self._list_block.show_all()
        self._result_box.show_all()
        self._result_label.hide()
        self._status_label.hide()
        self._result_box.hide()

    # ------------------------------------------------------------------ API

    def set_theme(self, theme):
        self._theme = theme

    def set_actions(self, actions):
        self._actions = list(actions or [])
        if self._mode == "actions" and self._open:
            self._filter_actions(self.entry.get_text())

    def is_open(self) -> bool:
        return self._open

    def open(self, mode: str = "actions", context: dict | None = None):
        self._cancel_request()
        self._stop_thinking()
        self._context = dict(context or {})
        self._mode = mode if mode in ("actions", "ai", "explain", "ssh", "themes", "input") else "actions"
        self._result = ""
        self._result_ready = False
        self._last_query = None
        self._explain_text = ""
        self._explain_answer = ""
        self._busy = False
        self._theme_applied = False
        self._open = True

        self._set_result("")
        self._set_status("")
        self._apply_mode()
        if self._mode == "input":
            text = self._context.get("text", "")
            if not isinstance(text, str):
                text = str(text or "")
            self.entry.set_text(text)
        else:
            self.entry.set_text("")
        self.entry.set_position(-1)
        self.show()
        self._sync_visibility()
        self._update_placeholder()
        self.entry.grab_focus()
        if self._mode == "input":
            self.entry.select_region(0, -1)

        if self._mode == "explain":
            text = self._context.get("selection") or self._context.get("recent") or ""
            text = str(text).strip()
            if text:
                self._explain_text = text
                self._start_explain(text)
            else:
                self._set_result("")
                self._set_status("Nothing to explain")
        elif self._mode == "ai":
            q = self._context.get("query")
            if isinstance(q, str) and q.strip():
                self.entry.set_text(q)
                self.entry.set_position(-1)
                self._start_ai(q.strip())

    def close(self):
        if not self._open:
            return
        self._cancel_request()
        self._stop_thinking()
        was_theme = self._mode == "themes"
        applied = self._theme_applied
        self._open = False
        self.hide()
        if was_theme and not applied:
            cancel = self._context.get("cancel")
            if callable(cancel):
                try:
                    cancel()
                except Exception as exc:
                    print(f"vaanam: palette cancel failed: {exc}", file=sys.stderr)
        self.emit("closed")

    # ------------------------------------------------------------ internals

    def _placeholder_text(self):
        if self._mode == "input":
            text = self._context.get("placeholder", "")
            if not isinstance(text, str):
                text = str(text or "")
            return text
        return PLACEHOLDERS.get(self._mode, PLACEHOLDERS["actions"])

    def _apply_mode(self):
        if self._mode == "input":
            icon = self._context.get("icon", "\u270e")
            if not isinstance(icon, str) or not icon:
                icon = "\u270e"
            self._glyph.set_text(icon)
            self._placeholder.set_text(self._placeholder_text())
            self._set_keys(["Enter", "Esc"])
            self._set_result("")
            self._set_status("")
            hint = self._context.get("hint", "Enter to confirm   Esc to cancel")
            if not isinstance(hint, str):
                hint = str(hint or "")
            self._input_hint.set_text(hint)
            self._sync_visibility()
            self._update_placeholder()
            return
        self._glyph.set_text(GLYPHS.get(self._mode, ">"))
        self._placeholder.set_text(PLACEHOLDERS.get(self._mode, PLACEHOLDERS["actions"]))
        if self._mode == "actions":
            self._set_keys(["Tab AI", "Esc"])
            self._filter_actions("")
        elif self._mode == "ai":
            self._set_keys(["Enter", "Tab actions", "Esc"])
            self._set_result("")
            self._set_status("Enter: ask the AI")
        elif self._mode == "ssh":
            self._set_keys(["Enter", "Esc"])
            self._filter_hosts("")
        elif self._mode == "themes":
            self._set_keys(["Enter", "Esc"])
            self._filter_themes("")
        else:
            self._set_keys(["Enter", "Esc"])
            self._set_result("")
            self._set_status("")
        self._sync_visibility()
        self._update_placeholder()

    def _set_keys(self, keys):
        for child in self._keys_box.get_children():
            self._keys_box.remove(child)
        for k in keys:
            lbl = Gtk.Label(label=k)
            lbl.get_style_context().add_class("vaanam-palette-key")
            lbl.set_valign(Gtk.Align.CENTER)
            self._keys_box.pack_start(lbl, False, False, 0)
            lbl.show()

    def _sync_visibility(self):
        if self._mode == "input":
            self._list_block.hide()
            self._result_box.hide()
            self._input_hint.show()
            return
        self._input_hint.hide()
        if self._mode in ("actions", "ssh", "themes"):
            self._list_block.show_all()
            self._result_box.hide()
        else:
            self._list_block.hide()
            self._result_box.show_all()
            if self._result:
                self._result_label.show()
            else:
                self._result_label.hide()

    def _update_placeholder(self):
        text = self.entry.get_text()
        if text:
            self._placeholder.hide()
        else:
            self._placeholder.set_text(self._placeholder_text())
            self._placeholder.show()

    def _cancel_request(self):
        req = self._request
        self._request = None
        if req is not None:
            try:
                req.cancel()
            except Exception:
                pass

    def _stop_thinking(self):
        if self._thinking_timer:
            try:
                GLib.source_remove(self._thinking_timer)
            except Exception:
                pass
            self._thinking_timer = 0

    def _start_thinking(self):
        self._stop_thinking()
        self._thinking_phase = 0
        self._set_status("thinking")
        self._thinking_timer = GLib.timeout_add(300, self._tick_thinking)

    def _tick_thinking(self):
        if not self._open or not self._busy:
            self._thinking_timer = 0
            return False
        self._thinking_phase = (self._thinking_phase + 1) % 4
        self._set_status("thinking" + "." * self._thinking_phase)
        return True

    def _set_result(self, text: str):
        self._result = text or ""
        if self._result:
            self._result_label.set_text(self._result)
            self._result_label.show()
        else:
            self._result_label.set_text("")
            self._result_label.hide()

    def _set_result_markup(self, text: str, markup: str):
        self._result = text or ""
        if self._result:
            self._result_label.set_markup(markup)
            self._result_label.show()
        else:
            self._result_label.set_text("")
            self._result_label.hide()

    def _set_status(self, text: str):
        if text:
            self._status_label.set_text(text)
            self._status_label.show()
        else:
            self._status_label.set_text("")
            self._status_label.hide()

    def _ai_ready(self) -> bool:
        try:
            return bool(self.ai is not None and self.ai.enabled())
        except Exception:
            return False

    def _accent(self) -> str:
        try:
            return str(self._theme.accent)
        except Exception:
            return "#7fe0c0"

    def _ai_markup(self, text: str) -> str:
        accent = self._accent()
        esc = GLib.markup_escape_text(text or "")
        return (
            f'<span foreground="{accent}" font_family="monospace">$ </span>'
            f'<span font_family="monospace">{esc}</span>'
        )

    def _explain_markup(self, text: str) -> str:
        accent = self._accent()
        out = []
        for line in (text or "").split("\n"):
            if line.startswith("  "):
                cmd = line[2:]
                out.append(
                    f'<span foreground="{accent}" font_family="monospace">'
                    f'{GLib.markup_escape_text(cmd)}</span>'
                )
            else:
                out.append(GLib.markup_escape_text(line))
        return "\n".join(out)

    # ------------------------------------------------------------- actions

    def _filter_actions(self, query: str):
        query = (query or "").strip()
        scored = []
        for act in self._actions:
            label = str(getattr(act, "label", "") or "")
            hint = str(getattr(act, "hint", "") or "")
            score = _fuzzy_score(query, label)
            if score is None:
                score = _fuzzy_score(query, hint)
            if score is None:
                continue
            scored.append((score, act))
        scored.sort(key=lambda item: -item[0])
        self._filtered = [act for _, act in scored[:MAX_ROWS]]
        self._rebuild_rows()
        self._footer.set_text(
            f"{len(self._actions)} actions   \u00b7   type to filter   \u00b7   ? to ask the AI"
        )

    def _filter_hosts(self, query: str):
        query = (query or "").strip()
        hosts_list = self._context.get("hosts", []) or []
        scored = []
        for h in hosts_list:
            alias = str(getattr(h, "alias", "") or "")
            hostname = str(getattr(h, "hostname", "") or "")
            user = str(getattr(h, "user", "") or "")
            score = _fuzzy_score(query, alias)
            if score is None:
                score = _fuzzy_score(query, hostname)
            if score is None:
                score = _fuzzy_score(query, user)
            if score is None:
                continue
            scored.append((score, h))
        scored.sort(key=lambda item: -item[0])
        self._filtered = [h for _, h in scored[:200]]
        self._rebuild_rows()
        self._footer.set_text(
            "\u21b5 new tab   Ctrl+\u21b5 split   Shift+\u21b5 here   esc close"
        )

    def _filter_themes(self, query: str):
        query = (query or "").strip()
        themes_list = self._context.get("themes", []) or []
        scored = []
        for item in themes_list:
            try:
                name, label = item
            except Exception:
                continue
            score = _fuzzy_score(query, str(label))
            if score is None:
                score = _fuzzy_score(query, str(name))
            if score is None:
                continue
            scored.append((score, (name, label)))
        scored.sort(key=lambda item: -item[0])
        self._filtered = [item for _, item in scored[:MAX_ROWS]]
        self._rebuild_rows()
        self._footer.set_text("Enter: apply   Esc: cancel")

    def _clear_rows(self):
        for child in self._list.get_children():
            self._list.remove(child)
        self._rows = []

    def _add_row(self, left_text, left_is_markup, right_text, right_key, data, kind):
        row = Gtk.ListBoxRow()
        row.set_activatable(True)
        row.set_selectable(True)
        box = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=10)
        box.set_margin_start(12)
        box.set_margin_end(12)
        box.set_margin_top(2)
        box.set_margin_bottom(2)
        label = Gtk.Label()
        if left_is_markup:
            label.set_markup(left_text)
        else:
            label.set_text(left_text)
        label.set_xalign(0)
        label.set_hexpand(True)
        label.set_ellipsize(Pango.EllipsizeMode.END)
        key = Gtk.Label(label=right_text or "")
        if right_key:
            key.get_style_context().add_class("vaanam-palette-key")
        else:
            key.get_style_context().add_class("vaanam-palette-hint")
        key.set_valign(Gtk.Align.CENTER)
        box.pack_start(label, True, True, 0)
        box.pack_end(key, False, False, 0)
        row.add(box)
        row.show_all()
        if not key.get_text():
            key.hide()
        row._vaanam_data = data
        row._vaanam_kind = kind
        self._list.add(row)
        self._rows.append(row)

    def _host_right_text(self, h, recent):
        parts = []
        if getattr(h, "source", "") == "recent" or getattr(h, "alias", "") in recent:
            parts.append("recent")
        user = str(getattr(h, "user", "") or "")
        hostname = str(getattr(h, "hostname", "") or "")
        if user:
            target = f"{user}@{hostname}"
        else:
            target = hostname
        try:
            port = int(getattr(h, "port", 22) or 22)
        except Exception:
            port = 22
        if port != 22:
            target += f":{port}"
        if target:
            parts.append(target)
        return "  ".join(parts)

    def _rebuild_rows(self):
        self._clear_rows()
        if self._mode == "actions":
            for act in self._filtered:
                self._add_row(
                    str(getattr(act, "label", "") or ""),
                    False,
                    str(getattr(act, "hint", "") or ""),
                    True,
                    act,
                    "action",
                )
        elif self._mode == "ssh":
            recent = set()
            try:
                recent = set(hosts_mod.recent_aliases())
            except Exception:
                pass
            for h in self._filtered:
                alias = str(getattr(h, "alias", "") or "")
                color = hosts_mod.host_color(alias)
                dot = f'<span foreground="{color}">\u25cf</span>'
                left = f"{dot}  {GLib.markup_escape_text(alias)}"
                right = self._host_right_text(h, recent)
                self._add_row(left, True, right, False, alias, "host")
            query = self.entry.get_text().strip()
            if query and not query.startswith("-"):
                all_hosts = self._context.get("hosts", []) or []
                exact = any(str(getattr(h, "alias", "") or "") == query for h in all_hosts)
                if not exact:
                    accent = self._accent()
                    left = (
                        f'<span foreground="{accent}">ssh</span>  '
                        f"{GLib.markup_escape_text(query)}"
                    )
                    self._add_row(left, True, "", False, query, "free")
        elif self._mode == "themes":
            for item in self._filtered:
                try:
                    name, label = item
                except Exception:
                    continue
                self._add_row(str(label), False, "", False, name, "theme")
        if self._rows:
            self._select_first_row()
        else:
            if self._mode == "actions":
                self._set_status("No matching command")
            elif self._mode == "ssh":
                self._set_status("No hosts in ~/.ssh/config. Type a host name.")
            elif self._mode == "themes":
                self._set_status("No themes")

    def _select_first_row(self):
        if not self._rows:
            return
        row = self._rows[0]
        self._list.select_row(row)
        self._ensure_row_visible(row)
        # Re-assert the selected state once the row is realized/mapped: GTK3
        # drops the :selected state flag when a row is selected before it is
        # attached to a realized listbox, so the visual highlight would be lost.
        GLib.idle_add(self._reassert_selection, row)

    def _reassert_selection(self, row):
        try:
            if not self._open or row is None:
                return False
            if row.get_parent() is not self._list:
                return False
            if self._list.get_selected_row() is not row:
                self._list.select_row(row)
            row.set_state_flags(Gtk.StateFlags.SELECTED, False)
            row.queue_draw()
        except Exception as exc:
            print(f"vaanam: palette selection failed: {exc}", file=sys.stderr)
        return False

    def _on_row_selected(self, listbox, row):
        if row is None:
            return
        self._ensure_row_visible(row)
        if self._mode == "themes":
            data = getattr(row, "_vaanam_data", None)
            if data:
                preview = self._context.get("preview")
                if callable(preview):
                    try:
                        preview(data)
                    except Exception as exc:
                        print(f"vaanam: palette preview failed: {exc}", file=sys.stderr)

    def _ensure_row_visible(self, row):
        try:
            alloc = row.get_allocation()
            adj = self._scroll.get_vadjustment()
            if adj is None:
                return
            top = alloc.y
            bottom = alloc.y + alloc.height
            if top < adj.get_value():
                adj.set_value(top)
            elif bottom > adj.get_value() + adj.get_page_size():
                adj.set_value(bottom - adj.get_page_size())
        except Exception:
            pass

    def _on_row_activated(self, listbox, row):
        data = getattr(row, "_vaanam_data", None)
        kind = getattr(row, "_vaanam_kind", None)
        if kind == "action":
            self._run_action(data)
        elif kind in ("host", "free"):
            self._connect_host(data, "tab")
        elif kind == "theme":
            self._apply_theme(data)

    def _run_action(self, act):
        callback = getattr(act, "callback", None)
        self.close()
        if callback is not None:
            try:
                callback()
            except Exception as exc:
                print(f"vaanam: palette action failed: {exc}", file=sys.stderr)

    def _connect_host(self, alias, where):
        connect = self._context.get("connect")
        self.close()
        if callable(connect):
            try:
                connect(alias, where)
            except Exception as exc:
                print(f"vaanam: palette connect failed: {exc}", file=sys.stderr)

    def _apply_theme(self, name):
        apply = self._context.get("apply")
        self._theme_applied = True
        self.close()
        if callable(apply):
            try:
                apply(name)
            except Exception as exc:
                print(f"vaanam: palette apply failed: {exc}", file=sys.stderr)

    def _move_selection(self, delta: int):
        if not self._rows:
            return
        cur = self._list.get_selected_row()
        idx = 0
        if cur is not None:
            try:
                idx = self._rows.index(cur)
            except ValueError:
                idx = 0
        idx = (idx + delta) % len(self._rows)
        row = self._rows[idx]
        self._list.select_row(row)
        self._ensure_row_visible(row)

    # ---------------------------------------------------------------- AI

    def _start_ai(self, query: str):
        if not self._ai_ready():
            self._set_result("")
            self._set_status("AI is turned off in the config")
            return
        self._cancel_request()
        self._last_query = query
        self._result_ready = False
        self._busy = True
        self._set_result("")
        self._start_thinking()
        ctx = dict(self._context)
        ctx.setdefault("shell", "/bin/bash")
        ctx.setdefault("cwd", None)
        ctx.setdefault("recent", "")

        def on_delta(text):
            if not self._open or self._mode != "ai":
                return
            self._stop_thinking()
            self._set_status("")
            self._set_result_markup(self._result + text, self._ai_markup(self._result + text))

        def on_done(full):
            self._busy = False
            self._stop_thinking()
            if not self._open or self._mode != "ai":
                return
            cmd = (full or "").strip()
            self._set_result_markup(cmd, self._ai_markup(cmd))
            self._result_ready = True
            if cmd.startswith("#"):
                self._set_status("Esc: close")
            else:
                self._set_status("Enter: insert into terminal   Ctrl+Enter: insert and run   Esc: close")

        def on_error(message):
            self._busy = False
            self._stop_thinking()
            if not self._open or self._mode != "ai":
                return
            self._set_result("")
            self._set_status(str(message or "AI request failed"))

        try:
            self._request = self.ai.suggest_command(query, ctx, on_delta, on_done, on_error)
        except Exception as exc:
            self._busy = False
            self._stop_thinking()
            self._set_status(f"AI request failed: {exc}")

    def _start_explain(self, text: str):
        if not self._ai_ready():
            self._set_result("")
            self._set_status("AI is turned off in the config")
            return
        self._cancel_request()
        self._busy = True
        self._set_result("")
        self._start_thinking()
        ctx = dict(self._context)
        ctx.setdefault("shell", "/bin/bash")
        ctx.setdefault("cwd", None)
        ctx.setdefault("recent", "")

        def on_delta(chunk):
            if not self._open or self._mode != "explain":
                return
            self._stop_thinking()
            self._set_status("")
            self._set_result_markup(self._result + chunk, self._explain_markup(self._result + chunk))

        def on_done(full):
            self._busy = False
            self._stop_thinking()
            if not self._open or self._mode != "explain":
                return
            self._explain_answer = full or ""
            self._set_result_markup(self._explain_answer, self._explain_markup(self._explain_answer))
            self._set_status("Enter: ask a follow-up   Esc: close")

        def on_error(message):
            self._busy = False
            self._stop_thinking()
            if not self._open or self._mode != "explain":
                return
            self._set_result("")
            self._set_status(str(message or "AI request failed"))

        try:
            self._request = self.ai.explain(text, ctx, on_delta, on_done, on_error)
        except Exception as exc:
            self._busy = False
            self._stop_thinking()
            self._set_status(f"AI request failed: {exc}")

    def _ask_followup(self, question: str):
        if not self._ai_ready():
            self._set_result("")
            self._set_status("AI is turned off in the config")
            return
        self._cancel_request()
        self._busy = True
        self._set_result("")
        self._start_thinking()
        ctx = dict(self._context)
        ctx.setdefault("shell", "/bin/bash")
        ctx.setdefault("cwd", None)
        ctx.setdefault("recent", "")
        messages = [
            {
                "role": "system",
                "content": (
                    "You explain terminal output or an error to a developer. "
                    "Answer the follow-up question briefly and plainly."
                ),
            },
            {"role": "user", "content": "Terminal output:\n" + self._explain_text},
            {"role": "assistant", "content": self._explain_answer or "(no answer yet)"},
            {"role": "user", "content": question},
        ]

        def on_delta(chunk):
            if not self._open or self._mode != "explain":
                return
            self._stop_thinking()
            self._set_status("")
            self._set_result_markup(self._result + chunk, self._explain_markup(self._result + chunk))

        def on_done(full):
            self._busy = False
            self._stop_thinking()
            if not self._open or self._mode != "explain":
                return
            self._explain_answer = full or ""
            self._set_result_markup(self._explain_answer, self._explain_markup(self._explain_answer))
            self._set_status("Enter: ask a follow-up   Esc: close")

        def on_error(message):
            self._busy = False
            self._stop_thinking()
            if not self._open or self._mode != "explain":
                return
            self._set_result("")
            self._set_status(str(message or "AI request failed"))

        try:
            self._request = self.ai.stream(messages, on_delta, on_done, on_error, max_tokens=500, temperature=0.3)
        except Exception as exc:
            self._busy = False
            self._stop_thinking()
            self._set_status(f"AI request failed: {exc}")

    # ------------------------------------------------------------- events

    def _on_entry_changed(self, entry):
        text = entry.get_text()
        self._update_placeholder()
        if self._mode == "input":
            return
        if self._mode == "actions":
            if text.startswith("?"):
                self._mode = "ai"
                self._apply_mode()
                rest = text[1:].lstrip()
                self.entry.set_text(rest)
                self.entry.set_position(-1)
                return
            self._filter_actions(text)
        elif self._mode == "ssh":
            self._filter_hosts(text)
        elif self._mode == "themes":
            self._filter_themes(text)
        elif self._mode == "ai":
            if self._last_query is not None and text.strip() != self._last_query:
                self._result_ready = False
                self._set_status("Enter: ask the AI")

    def _on_entry_activate(self, entry):
        self._handle_enter(False, False)

    def _on_key_press(self, widget, event):
        keyval = event.keyval
        state = event.state
        ctrl = bool(state & Gdk_modifier_mask_ctrl())
        shift = bool(state & Gdk_modifier_mask_shift())

        if keyval == Gdk_KEY_Escape:
            self.close()
            return True

        if keyval == Gdk_KEY_Tab:
            if self._mode == "input":
                return True
            if self._mode == "actions":
                self._mode = "ai"
            else:
                self._mode = "actions"
            self._apply_mode()
            self.entry.set_text("")
            self.entry.set_position(-1)
            return True

        if keyval in (Gdk_KEY_Up(), Gdk_KEY_KP_Up()):
            if self._mode == "actions":
                self._move_selection(-1)
                return True
            return False

        if keyval in (Gdk_KEY_Down(), Gdk_KEY_KP_Down()):
            if self._mode == "actions":
                self._move_selection(1)
                return True
            return False

        if keyval in (Gdk_KEY_Return(), Gdk_KEY_KP_Enter()):
            self._handle_enter(ctrl, shift)
            return True

        return False

    def _handle_enter(self, ctrl: bool, shift: bool = False):
        if self._mode == "input":
            self._handle_input_enter()
            return
        if self._mode == "actions":
            row = self._list.get_selected_row()
            if row is not None:
                kind = getattr(row, "_vaanam_kind", None)
                act = getattr(row, "_vaanam_data", None)
                if kind == "action" and act is not None:
                    self._run_action(act)
            return
        if self._mode == "ssh":
            self._handle_ssh_enter(ctrl, shift)
            return
        if self._mode == "themes":
            self._handle_theme_enter()
            return
        if self._mode == "ai":
            self._handle_ai_enter(ctrl)
            return
        if self._mode == "explain":
            self._handle_explain_enter()
            return

    def _handle_input_enter(self):
        text = self.entry.get_text().strip()
        callback = self._context.get("on_submit")
        self.close()
        if callable(callback):
            try:
                callback(text)
            except Exception as exc:
                print(f"vaanam: palette submit failed: {exc}", file=sys.stderr)

    def _handle_ssh_enter(self, ctrl: bool, shift: bool):
        row = self._list.get_selected_row()
        if row is None:
            return
        data = getattr(row, "_vaanam_data", None)
        kind = getattr(row, "_vaanam_kind", None)
        if kind not in ("host", "free") or not data:
            return
        if shift:
            where = "here"
        elif ctrl:
            where = "split"
        else:
            where = "tab"
        self._connect_host(data, where)

    def _handle_theme_enter(self):
        row = self._list.get_selected_row()
        if row is None:
            return
        data = getattr(row, "_vaanam_data", None)
        if not data:
            return
        self._apply_theme(data)

    def _handle_ai_enter(self, ctrl: bool):
        query = self.entry.get_text().strip()
        if not query:
            return
        if self._result_ready and self._last_query == query:
            cmd = self._result.strip()
            if not cmd:
                return
            if cmd.startswith("#"):
                return
            insert = self._context.get("insert")
            self.close()
            if callable(insert):
                try:
                    insert(cmd + ("\n" if ctrl else ""))
                except Exception as exc:
                    print(f"vaanam: palette insert failed: {exc}", file=sys.stderr)
            return
        if self._busy:
            return
        self._start_ai(query)

    def _handle_explain_enter(self):
        question = self.entry.get_text().strip()
        if not question:
            return
        if self._busy:
            return
        self.entry.set_text("")
        self.entry.set_position(-1)
        self._ask_followup(question)


# Key constants (avoid importing Gdk at module import time for gi version safety).
def Gdk_KEY_Escape():
    return 0xFF1B


def Gdk_KEY_Tab():
    return 0xFF09


def Gdk_KEY_Up():
    return 0xFF52


def Gdk_KEY_KP_Up():
    return 0xFF97


def Gdk_KEY_Down():
    return 0xFF54


def Gdk_KEY_KP_Down():
    return 0xFF99


def Gdk_KEY_Return():
    return 0xFF0D


def Gdk_KEY_KP_Enter():
    return 0xFF8D


def Gdk_modifier_mask_ctrl():
    return 1 << 2


def Gdk_modifier_mask_shift():
    return 1 << 0
