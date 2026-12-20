"""VaanamWindow: assembles the shader backdrop, terminals, top bar, HUD and palette."""

import ctypes
import gc
import json
import math
import os
import shlex
import shutil
import sys
import threading
import time

import cairo
import gi

gi.require_version("Gtk", "3.0")
gi.require_version("Gdk", "3.0")
gi.require_version("Pango", "1.0")

from gi.repository import Gdk, Gio, GLib, Gtk, Pango

from . import cairoshim
from . import ghost
from . import hosts
from .hosts import close_guard_text
from . import intents
from . import keymap
from . import platform
from . import themes
from .ai import AIClient
from .clusters import ClusterMon
from .hud import Hud
from .palette import Action, CommandPalette
from .panes import PaneGroup
from .plainbg import PlainBackground
from .searchbar import SearchBar
from .shaderbg import ShaderBackground
from .shortcuts import ShortcutsOverlay
from .topbar import TopBar
from .voiceorb import VoiceOrb


def _mod_mask():
    try:
        return Gtk.accelerator_get_default_mod_mask()
    except Exception:
        return 0


_INTERACTIVE = {
    "ssh", "mosh", "sftp", "vim", "nvim", "vi", "nano", "emacs", "less", "more", "man",
    "top", "htop", "btop", "watch", "tmux", "screen", "python", "python3", "ipython",
    "node", "bash", "zsh", "fish", "sh",
}


def _fmt_duration(sec):
    """Format a duration in seconds as '42 S', '3 M 05 S' or '1 H 02 M'."""
    try:
        s = int(round(float(sec)))
    except (TypeError, ValueError):
        return "0 S"
    if s < 0:
        s = 0
    if s < 60:
        return "%d S" % s
    m = s // 60
    r = s % 60
    if m < 60:
        return "%d M %02d S" % (m, r)
    h = m // 60
    m = m % 60
    return "%d H %02d M" % (h, m)


class VaanamWindow(Gtk.ApplicationWindow):
    """The single Vaanam window: sky, glass, terminals, HUD and palette."""

    def __init__(self, app, config, opts):
        super().__init__(application=app)
        self.config = config
        self.opts = opts
        self._trace = "sky" in (os.environ.get("VAANAM_TRACE") or "").lower().split()
        self._trace_draws = 0
        self._trace_state_events = 0
        self._trace_t0 = time.monotonic()
        self._trace_id = 0
        self._theme = themes.get(str(config.get("theme", "aurora") or "aurora"))
        try:
            self._font_scale = float(config.get("font_scale", 1.0) or 1.0)
        except (TypeError, ValueError):
            self._font_scale = 1.0
        self._font_scale = max(0.5, min(3.0, self._font_scale))

        self.groups = []
        self._active_tab = -1
        self._tab_seq = 0
        self._hud_visible = bool(config.get("hud", True))
        self._hud_auto_hidden = False
        self._css_provider = None
        self._glass_idle = 0
        self._hud_anim_id = 0
        self._hud_anim_until = 0.0
        self._cursor_id = 0
        self._hud_ctx_id = 0
        self._intro_id = 0
        self._toast_id = 0
        self._last_ripple = 0.0
        self._last_cursor = None
        self._closing = False
        self._close_guard_key = None
        self._close_guard_time = 0.0
        self._mapped_once = False
        self._demo_id = 0
        self._focused = True
        self.voice = None
        self._actions = []
        self._tips_shown = set()
        self.shortcuts = None
        self._clusters_id = 0
        self._remote_id = 0
        self._trim_id = 0
        self._pane_state = {}
        self._hud_activity = None
        self._theme_fade_until = 0.0
        self._first_run_id = 0
        self._tab_titles = {}
        self._status_mon = None
        self._focus_tick_id = 0
        self._focus_hud_hidden = False
        self._focus_calm = False
        self._voice_seq = 0
        self._warm_id = 0
        self.focus = None
        self.focusbar = None
        self.focus_sound = None
        try:
            from .focus import FocusSession
            self.focus = FocusSession(self.config)
        except Exception as exc:
            print("vaanam: focus engine: %s" % exc, file=sys.stderr)
        try:
            from .focusbar import FocusBar
            self.focusbar = FocusBar(self._theme)
        except Exception as exc:
            print("vaanam: focus bar: %s" % exc, file=sys.stderr)
        try:
            from .focussound import FocusSound
            self.focus_sound = FocusSound(self.config)
        except Exception as exc:
            print("vaanam: focus sound: %s" % exc, file=sys.stderr)
        try:
            self._first_run = not os.path.exists(self.config.path)
        except Exception:
            self._first_run = False

        self.set_title("Vaanam")
        try:
            self.set_icon_name("vaanam")
        except Exception:
            pass
        self.get_style_context().add_class("vaanam-window")
        self.set_app_paintable(True)
        screen = self.get_screen()
        if screen is not None:
            try:
                visual = screen.get_rgba_visual()
                if visual is not None:
                    self.set_visual(visual)
            except Exception as exc:
                print("vaanam: rgba visual: %s" % exc, file=sys.stderr)

        # Hidden titlebar: keeps CSD shadows and resize edges, all pixels are ours.
        try:
            self.set_titlebar(Gtk.Box())
        except Exception as exc:
            print("vaanam: titlebar: %s" % exc, file=sys.stderr)

        try:
            w = int(config.get("window.width", 1320) or 1320)
            h = int(config.get("window.height", 820) or 820)
        except (TypeError, ValueError):
            w, h = 1320, 820
        self.set_default_size(max(480, w), max(320, h))

        self._build_ui()
        self._load_css()
        self._apply_config_to_bg()
        self._build_actions()
        self._connect_signals()
        if self._trace:
            try:
                cairoshim.connect_draw(self, self._on_trace_draw)
            except Exception as exc:
                print("vaanam: trace draw: %s" % exc, file=sys.stderr)
            try:
                self._trace_id = GLib.timeout_add(2000, self._trace_tick)
            except Exception as exc:
                print("vaanam: trace timer: %s" % exc, file=sys.stderr)

        self._cursor_id = GLib.timeout_add(50, self._cursor_tick)
        self._last_activity = time.monotonic()
        self._fps_now = 0
        self._last_pointer = None
        self._zen = False
        self._fps_id = GLib.timeout_add(400, self._fps_tick)
        self._hud_ctx_id = GLib.timeout_add(2000, self._hud_ctx_tick)
        self.clusters = ClusterMon(self.config)
        try:
            self.clusters.start()
        except Exception as exc:
            print("vaanam: clusters start: %s" % exc, file=sys.stderr)
        self._clusters_id = GLib.timeout_add(2000, self._clusters_tick)
        self._remote_id = GLib.timeout_add(1000, self._remote_tick)

        self.connect("map-event", self._on_map_event)
        self.connect("window-state-event", self._on_state)
        self.connect("delete-event", self._on_delete)
        self.connect("destroy", self._on_destroy)
        self.connect("key-press-event", self._on_key)

        self.bg.play_intro()
        self.content.set_opacity(0.0)

        first_cmd = list(getattr(opts, "execute", None) or [])   # `-e CMD ...` runs in the first tab
        self._open_initial_tabs(first_cmd)

        if (getattr(opts, "ssh", None)
                or getattr(opts, "clusters", False)
                or getattr(opts, "ssh_picker", False)):
            GLib.timeout_add(350, self._apply_startup_options)

        if getattr(opts, "demo", False):
            self._demo_id = GLib.timeout_add(800, self._run_demo)

        if self._first_run:
            self._first_run_id = GLib.timeout_add(2500, self._first_run_hint)

        try:
            self._trim_id = GLib.timeout_add_seconds(6, self._trim_memory)
        except Exception:
            self._trim_id = 0

        try:
            self._warm_id = GLib.timeout_add(3000, self._warm_router)
        except Exception:
            self._warm_id = 0

    # ------------------------------------------------------------------ build

    def _build_ui(self):
        shader_dir = os.path.join(os.path.dirname(os.path.abspath(__file__)), "shaders")
        mode = os.environ.get("VAANAM_SKY")
        if mode is None:
            try:
                mode = self.config.get("sky_mode", "auto")
            except Exception:
                mode = "auto"
        mode = str(mode or "auto").strip().lower()
        if mode in ("off", "plain"):
            try:
                self.bg = PlainBackground()
            except Exception as exc:
                print("vaanam: backdrop: %s" % exc, file=sys.stderr)
                self.bg = PlainBackground()
        elif mode == "gl":
            try:
                self.bg = ShaderBackground(shader_dir)
            except Exception as exc:
                print("vaanam: backdrop: %s" % exc, file=sys.stderr)
                self.bg = PlainBackground()
        else:
            try:
                self.bg = ShaderBackground(shader_dir)
            except Exception as exc:
                print("vaanam: backdrop: %s" % exc, file=sys.stderr)
                self.bg = PlainBackground()
        if self._trace:
            try:
                print("vaanam: trace backdrop=%s mode=%s" % (type(self.bg).__name__, mode),
                      file=sys.stderr)
            except Exception:
                pass
        self.bg.set_hexpand(True)
        self.bg.set_vexpand(True)

        self.overlay = Gtk.Overlay()
        self.overlay.set_hexpand(True)
        self.overlay.set_vexpand(True)
        self.overlay.add(self.bg)

        self.content = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=10)
        self.content.set_margin_start(10)
        self.content.set_margin_end(10)
        self.content.set_margin_top(10)
        self.content.set_margin_bottom(10)
        self.content.set_hexpand(True)
        self.content.set_vexpand(True)

        self.topbar = TopBar(self._theme)
        self.content.pack_start(self.topbar, False, False, 0)
        try:
            self.topbar.set_tooltips({
                "keys": "Keyboard shortcuts  (%s)" % keymap.pretty(keymap.first_key("shortcuts")),
                "ssh": "Connect with SSH  (%s)" % keymap.pretty(keymap.first_key("ssh")),
                "voice": "Voice command  (%s)" % keymap.pretty(keymap.first_key("voice")),
                "palette": "Command palette  (%s)" % keymap.pretty(keymap.first_key("palette")),
                "theme": "Next sky  (%s)" % keymap.pretty(keymap.first_key("next-sky")),
                "hud": "Side panel  (%s)" % keymap.pretty(keymap.first_key("toggle-hud")),
            })
        except Exception as exc:
            print("vaanam: topbar tooltips: %s" % exc, file=sys.stderr)

        row = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=10)
        row.set_hexpand(True)
        row.set_vexpand(True)

        self.stack = Gtk.Stack()
        self.stack.set_hexpand(True)
        self.stack.set_vexpand(True)
        self.stack.set_transition_type(Gtk.StackTransitionType.CROSSFADE)
        self.stack.set_transition_duration(160)
        row.pack_start(self.stack, True, True, 0)

        self.hud = Hud(self.config, self._theme)
        self.hud_revealer = Gtk.Revealer()
        self.hud_revealer.set_transition_type(Gtk.RevealerTransitionType.SLIDE_LEFT)
        self.hud_revealer.set_transition_duration(260)
        self.hud_revealer.set_reveal_child(self._hud_visible)
        self.hud_revealer.add(self.hud)
        row.pack_start(self.hud_revealer, False, False, 0)

        self.content.pack_start(row, True, True, 0)
        self.overlay.add_overlay(self.content)

        self.scrim = Gtk.EventBox()
        self.scrim.get_style_context().add_class("vaanam-scrim")
        self.scrim.set_hexpand(True)
        self.scrim.set_vexpand(True)
        self.scrim.set_halign(Gtk.Align.FILL)
        self.scrim.set_valign(Gtk.Align.FILL)
        self.scrim.set_no_show_all(True)
        self.scrim.hide()
        # Windowless so it draws in child order (below the palette), not after it.
        try:
            self.scrim.set_visible_window(False)
            self.scrim.set_above_child(True)
        except Exception as exc:
            print("vaanam: scrim window: %s" % exc, file=sys.stderr)
        self.scrim.connect("button-press-event", self._on_scrim_click)
        cairoshim.connect_draw(self.scrim, self._on_scrim_draw)
        self.overlay.add_overlay(self.scrim)

        self.ai = AIClient(self.config)
        try:
            ghost.set_ai_handler(self._ghost_ask_ai)
        except Exception as exc:
            print("vaanam: ghost ai handler: %s" % exc, file=sys.stderr)
        try:
            ghost.set_command_listener(self._focus_command)
        except Exception as exc:
            print("vaanam: ghost command listener: %s" % exc, file=sys.stderr)
        try:
            ghost.set_intent_handler(self.run_intent)
        except Exception as exc:
            print("vaanam: ghost intent handler: %s" % exc, file=sys.stderr)
        self.palette = CommandPalette(self.ai, self._theme)
        self.palette.set_halign(Gtk.Align.CENTER)
        self.palette.set_valign(Gtk.Align.START)
        self.palette.set_margin_top(90)
        self.palette.set_size_request(680, -1)
        self.palette.set_no_show_all(True)
        self.palette.hide()
        self.overlay.add_overlay(self.palette)

        try:
            self.shortcuts = ShortcutsOverlay(self._theme)
            self.shortcuts.set_halign(Gtk.Align.CENTER)
            self.shortcuts.set_valign(Gtk.Align.CENTER)
            self.shortcuts.set_no_show_all(True)
            self.shortcuts.hide()
            self.shortcuts.set_runner(self._run_shortcut)
            self.shortcuts.connect("closed", self._on_shortcuts_closed)
            self.overlay.add_overlay(self.shortcuts)
        except Exception as exc:
            print("vaanam: shortcuts overlay: %s" % exc, file=sys.stderr)
            self.shortcuts = None

        # scrollback search bar (Ctrl+Shift+F), top right of the terminal area
        self.search = SearchBar()
        self.search.set_halign(Gtk.Align.END)
        self.search.set_valign(Gtk.Align.START)
        self.search.set_margin_top(70)
        self.search.set_margin_end(26)
        self.search.connect("closed", lambda *_a: self._focus_active())
        self.overlay.add_overlay(self.search)

        self.toast_label = Gtk.Label()
        self.toast_label.get_style_context().add_class("vaanam-toast")
        self.toast_label.set_halign(Gtk.Align.CENTER)
        self.toast_label.set_valign(Gtk.Align.END)
        self.toast_revealer = Gtk.Revealer()
        self.toast_revealer.set_transition_type(Gtk.RevealerTransitionType.CROSSFADE)
        self.toast_revealer.set_transition_duration(180)
        self.toast_revealer.set_halign(Gtk.Align.CENTER)
        self.toast_revealer.set_valign(Gtk.Align.END)
        self.toast_revealer.set_margin_bottom(26)
        self.toast_revealer.add(self.toast_label)
        self.toast_revealer.set_reveal_child(False)
        self.overlay.add_overlay(self.toast_revealer)
        try:
            self.overlay.set_overlay_pass_through(self.toast_revealer, True)
        except Exception:
            pass

        self.orb = VoiceOrb(self._theme)
        self.overlay.add_overlay(self.orb)
        try:
            self.overlay.set_overlay_pass_through(self.orb, True)
        except Exception:
            pass

        if self.focusbar is not None:
            try:
                self.overlay.add_overlay(self.focusbar)
                self.overlay.set_overlay_pass_through(self.focusbar, True)
            except Exception as exc:
                print("vaanam: focusbar overlay: %s" % exc, file=sys.stderr)

        self.add(self.overlay)
        self.show_all()
        self.palette.hide()
        self._restack_overlays()

    def _restack_overlays(self):
        """Fix the overlay stacking: content, scrim, search, palette, toast, orb (bottom to top)."""
        order = [
            self.content,
            self.scrim,
            self.search,
            self.palette,
            self.toast_revealer,
            self.orb,
        ]
        if self.shortcuts is not None:
            order.insert(4, self.shortcuts)
        if self.focusbar is not None:
            order.insert(1, self.focusbar)
        for idx, child in enumerate(order):
            try:
                self.overlay.reorder_overlay(child, idx)
            except Exception as exc:
                print("vaanam: restack overlays: %s" % exc, file=sys.stderr)

    def _apply_config_to_bg(self):
        try:
            self.bg.set_theme(self._theme, animate=False)
        except Exception as exc:
            print("vaanam: bg theme: %s" % exc, file=sys.stderr)
        try:
            self.bg.set_fps(int(self.config.get("fps", 30) or 30))
        except Exception:
            pass
        try:
            self.bg.set_render_scale(float(self.config.get("render_scale", 0.5) or 0.5))
        except Exception:
            pass
        try:
            self.bg.set_dim(self.config.get("dim", None))
        except Exception:
            pass
        try:
            self.bg.set_opacity(float(self.config.get("opacity", 1.0) or 1.0))
        except Exception:
            pass
        try:
            self.bg.set_corner_radius(16.0)
        except Exception:
            pass
        try:
            st = self.config.get("sky_time", None)
            if st is None:
                self.bg.set_daytime(None)
            else:
                try:
                    v = float(st)
                except (TypeError, ValueError):
                    self.bg.set_daytime(None)
                else:
                    self.bg.set_daytime((v % 24.0) / 24.0)
        except Exception as exc:
            print("vaanam: sky_time: %s" % exc, file=sys.stderr)

    def _load_css(self):
        css_path = os.path.join(os.path.dirname(os.path.abspath(__file__)), "style.css")
        try:
            with open(css_path, "r", encoding="utf-8") as fh:
                base = fh.read()
        except OSError as exc:
            print("vaanam: cannot read style.css: %s" % exc, file=sys.stderr)
            base = ""
        theme = self._theme
        data = (
            "@define-color vaanam_accent %s;\n"
            "@define-color vaanam_fg %s;\n%s"
        ) % (theme.accent, theme.fg, base)
        data = platform.css_fix(data)
        provider = self._css_provider
        if provider is None:
            provider = Gtk.CssProvider()
            self._css_provider = provider
            screen = Gdk.Screen.get_default()
            if screen is not None:
                try:
                    Gtk.StyleContext.add_provider_for_screen(
                        screen, provider, Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION
                    )
                except Exception as exc:
                    print("vaanam: css provider: %s" % exc, file=sys.stderr)
        try:
            provider.load_from_data(data.encode("utf-8"))
        except Exception as exc:
            print("vaanam: css load failed: %s" % exc, file=sys.stderr)

    # ------------------------------------------------------------------ signals

    def _connect_signals(self):
        self.topbar.connect("tab-selected", self._on_tab_selected)
        self.topbar.connect("tab-closed", self._on_tab_closed)
        self.topbar.connect("new-tab", self._on_new_tab)
        self.topbar.connect("action", self._on_topbar_action)
        self.palette.connect("closed", self._on_palette_closed)
        try:
            self.hud.connect("cluster-activated", self._on_cluster_activated)
        except Exception as exc:
            print("vaanam: hud signal: %s" % exc, file=sys.stderr)
        try:
            self.overlay.connect("size-allocate", self._on_overlay_alloc)
        except Exception:
            pass

    def _on_overlay_alloc(self, widget, alloc):
        self._update_hud_auto()
        self._schedule_glass()

    def _update_hud_auto(self):
        try:
            width = self.content.get_allocated_width()
        except Exception:
            return
        narrow = width > 0 and width < 880
        if narrow == self._hud_auto_hidden:
            return
        self._hud_auto_hidden = narrow
        try:
            if narrow:
                self.hud_revealer.set_reveal_child(False)
            elif self._hud_visible and not getattr(self, "_zen", False):
                self.hud_revealer.set_reveal_child(True)
        except Exception as exc:
            print("vaanam: hud auto: %s" % exc, file=sys.stderr)
        self._schedule_glass()

    def _on_tab_selected(self, topbar, index):
        self._select_tab(index)

    def _on_tab_closed(self, topbar, index):
        if index < 0 or index >= len(self.groups):
            return
        group = self.groups[index]
        try:
            panes = group.panes()
        except Exception:
            panes = []
        if not self._close_guard(("tab", id(group)), panes):
            return
        self.close_tab(index)

    def _on_new_tab(self, topbar):
        self.new_tab()

    def _on_topbar_action(self, topbar, action):
        try:
            if action == "palette":
                self.open_palette("actions")
            elif action == "keys":
                self.toggle_shortcuts()
            elif action == "hud":
                self.toggle_hud()
            elif action == "theme":
                self.set_theme(themes.next_name(self._theme.name, 1))
            elif action == "minimize":
                self.iconify()
            elif action == "maximize":
                if self.is_maximized():
                    self.unmaximize()
                else:
                    self.maximize()
            elif action == "close":
                self.close()
            elif action == "ssh":
                self.open_ssh()
            elif action == "voice":
                self.toggle_voice()
        except Exception as exc:
            print("vaanam: topbar action %s: %s" % (action, exc), file=sys.stderr)

    def _on_palette_closed(self, palette):
        self._palette_closed()
        self._focus_active()

    def _on_shortcuts_closed(self, overlay):
        self._palette_closed()
        self._focus_active()

    def open_shortcuts(self, query=""):
        try:
            if self.palette.is_open():
                self.palette.close()
        except Exception as exc:
            print("vaanam: shortcuts close palette: %s" % exc, file=sys.stderr)
        try:
            if self.search.is_open():
                self.search.close()
        except Exception as exc:
            print("vaanam: shortcuts close search: %s" % exc, file=sys.stderr)
        if self.shortcuts is None:
            return
        try:
            self.shortcuts.open(query or "")
        except Exception as exc:
            print("vaanam: shortcuts open: %s" % exc, file=sys.stderr)
            return
        self._palette_opened()

    def close_shortcuts(self):
        if self.shortcuts is None:
            return
        try:
            self.shortcuts.close()
        except Exception as exc:
            print("vaanam: shortcuts close: %s" % exc, file=sys.stderr)

    def toggle_shortcuts(self):
        if self.shortcuts is None:
            return
        try:
            if self.shortcuts.is_open():
                self.close_shortcuts()
            else:
                self.open_shortcuts()
        except Exception as exc:
            print("vaanam: shortcuts toggle: %s" % exc, file=sys.stderr)

    def _run_shortcut(self, action_id):
        try:
            for act in self._actions:
                if act.id == action_id:
                    cb = act.callback
                    if cb is not None:
                        cb()
                    return True
        except Exception as exc:
            print("vaanam: run shortcut: %s" % exc, file=sys.stderr)
        return False

    def _on_scrim_click(self, widget, event):
        try:
            if self.palette.is_open():
                self.palette.close()
        except Exception as exc:
            print("vaanam: scrim click: %s" % exc, file=sys.stderr)
        try:
            if self.shortcuts is not None and self.shortcuts.is_open():
                self.close_shortcuts()
        except Exception as exc:
            print("vaanam: scrim click shortcuts: %s" % exc, file=sys.stderr)
        return True

    def _on_scrim_draw(self, widget, cr):
        """Paint the dim layer ourselves: the scrim has no GdkWindow of its own."""
        try:
            alloc = widget.get_allocation()
            cr.set_source_rgba(4.0 / 255.0, 6.0 / 255.0, 12.0 / 255.0, 0.55)
            cr.rectangle(0.0, 0.0, float(alloc.width), float(alloc.height))
            cr.fill()
        except Exception as exc:
            print("vaanam: scrim draw: %s" % exc, file=sys.stderr)
        return False

    def _palette_opened(self):
        try:
            self.scrim.show()
        except Exception as exc:
            print("vaanam: scrim show: %s" % exc, file=sys.stderr)
        self._fps_tick()
        self._schedule_glass()

    def _palette_closed(self):
        try:
            self.scrim.hide()
        except Exception as exc:
            print("vaanam: scrim hide: %s" % exc, file=sys.stderr)
        self._touch()
        self._fps_tick()
        self._schedule_glass()

    # ------------------------------------------------------------------ tabs

    def _active_group(self):
        if 0 <= self._active_tab < len(self.groups):
            return self.groups[self._active_tab]
        return None

    def _index_of_group(self, group):
        try:
            return self.groups.index(group)
        except ValueError:
            return -1

    def _open_initial_tabs(self, first_cmd):
        """Restore the saved session when allowed, otherwise open a single tab."""
        try:
            restore = bool(self.config.get("restore_session", True))
        except Exception:
            restore = True
        blocked = (
            bool(getattr(self.opts, "working_directory", None))
            or bool(first_cmd)
            or bool(getattr(self.opts, "demo", False))
            or bool(getattr(self.opts, "screenshot", None))
            or bool(getattr(self.opts, "ssh", None))
            or bool(getattr(self.opts, "clusters", False))
            or bool(getattr(self.opts, "ssh_picker", False))
        )
        if restore and not blocked:
            sess = self._load_session()
            if sess is not None:
                tabs, active = sess
                if len(tabs) >= 2:
                    home = os.path.expanduser("~")
                    n = min(len(tabs), 12)
                    for i in range(n):
                        cwd = tabs[i]
                        if not isinstance(cwd, str) or not os.path.isdir(cwd):
                            cwd = home
                        self.new_tab(cwd=cwd)
                    if 0 <= active < len(self.groups):
                        self._select_tab(active)
                    return
                if len(tabs) == 1:
                    cwd = tabs[0]
                    if isinstance(cwd, str) and os.path.isdir(cwd):
                        self.new_tab(cwd=cwd)
                        return
        self.new_tab(command=first_cmd or None)

    def new_tab(self, cwd=None, command=None):
        if cwd is None:
            group = self._active_group()
            if group is not None and group.active is not None:
                try:
                    cwd = group.active.get_cwd()
                except Exception:
                    cwd = None
            if cwd is None:
                cwd = getattr(self.opts, "working_directory", None)
            if cwd is None:
                cwd = os.path.expanduser("~")
        try:
            group = PaneGroup(self.config, self._theme, cwd=cwd, command=command)
        except Exception as exc:
            print("vaanam: new tab failed: %s" % exc, file=sys.stderr)
            return -1
        self.groups.append(group)
        self._connect_group(group)
        idx = self.topbar.add_tab(self._tab_title(group))
        name = "tab-%d" % self._tab_seq
        self._tab_seq += 1
        try:
            self.stack.add_named(group, name)
        except Exception as exc:
            print("vaanam: stack add: %s" % exc, file=sys.stderr)
        group.show_all()
        self._select_tab(len(self.groups) - 1)
        return idx

    def close_tab(self, index):
        if index < 0 or index >= len(self.groups):
            return
        group = self.groups.pop(index)
        self._tab_titles.pop(group, None)
        try:
            self.topbar.remove_tab(index)
        except Exception:
            pass
        try:
            self.stack.remove(group)
        except Exception:
            pass
        try:
            group.destroy()
        except Exception:
            pass
        if not self.groups:
            self.close()
            return
        if self._active_tab > index:
            self._active_tab -= 1
        elif self._active_tab >= len(self.groups):
            self._active_tab = len(self.groups) - 1
        if self._active_tab < 0:
            self._active_tab = 0
        self._select_tab(self._active_tab)

    def _select_tab(self, index):
        if index < 0 or index >= len(self.groups):
            return
        self._active_tab = index
        group = self.groups[index]
        try:
            self.stack.set_visible_child(group)
        except Exception:
            pass
        try:
            self.topbar.set_active(index)
        except Exception:
            pass
        try:
            self.set_title("Vaanam \u2014 %s" % self._tab_title(group))
        except Exception:
            pass
        self._schedule_glass()
        self._update_hud_context()
        self._focus_active()

    def _connect_group(self, group):
        group.connect("empty", self._on_group_empty)
        group.connect("title-changed", self._on_group_title)
        group.connect("activity", self._on_group_activity)
        group.connect("typed", self._on_group_typed)
        group.connect("bell", self._on_group_bell)
        group.connect("active-changed", self._on_group_active_changed)

    def _on_group_empty(self, group):
        idx = self._index_of_group(group)
        if idx >= 0:
            self.close_tab(idx)

    def _on_group_title(self, group, title):
        idx = self._index_of_group(group)
        if idx < 0:
            return
        t = self._tab_title(group)
        try:
            if self._tab_titles.get(group) != t:
                self._tab_titles[group] = t
                self.topbar.set_title(idx, t)
        except Exception:
            pass
        if idx == self._active_tab:
            try:
                self.set_title("Vaanam \u2014 %s" % t)
            except Exception:
                pass

    def _tab_title(self, group):
        """One smart tab title: ssh target, busy program, or folder, with pane/broadcast marks."""
        try:
            pane = group.active if group is not None else None
            if pane is None:
                return "shell"
            fg = None
            try:
                fg = hosts.foreground(pane.pid)
            except Exception:
                fg = None
            target = hosts.ssh_target(fg[1]) if fg is not None else None
            if target:
                t = "\u21c4 " + str(target).split("@", 1)[-1]
            else:
                busy = False
                name = ""
                if fg is not None and fg[0] is not None and fg[0] != pane.pid:
                    busy = True
                    try:
                        name = os.path.basename(str(fg[1][0]))
                    except Exception:
                        name = ""
                if busy and name:
                    t = name
                else:
                    cwd = None
                    try:
                        cwd = pane.get_cwd()
                    except Exception:
                        cwd = None
                    if not cwd:
                        t = "shell"
                    else:
                        home = os.path.expanduser("~")
                        if cwd == home:
                            t = "~"
                        elif cwd == "/":
                            t = "/"
                        else:
                            t = os.path.basename(cwd.rstrip("/")) or "/"
            try:
                n = len(group.panes())
            except Exception:
                n = 1
            if n > 1:
                t += " \u00b7%d" % n
            try:
                if group.broadcast:
                    t += " \u25c9"
            except Exception:
                pass
            if len(t) > 22:
                t = t[:21] + "\u2026"
            return t
        except Exception:
            return "shell"

    def _touch(self):
        """Note user or terminal activity (keeps the backdrop at full frame rate for a few seconds)."""
        self._last_activity = time.monotonic()
        if self.focus is not None:
            try:
                self.focus.note_input()
            except Exception as exc:
                print("vaanam: focus note_input: %s" % exc, file=sys.stderr)

    def _fps_tick(self):
        """Adaptive frame rate tiers: active, idle, deep idle, unfocused."""
        try:
            fps = int(self.config.get("fps", 30) or 30)
            idle = int(self.config.get("idle_fps", 15) or 15)
        except (TypeError, ValueError):
            fps, idle = 30, 15
        now = time.monotonic()
        try:
            palette_open = self.palette.is_open()
        except Exception:
            palette_open = False
        try:
            search_open = self.search.is_open()
        except Exception:
            search_open = False
        voice_busy = False
        if self.voice is not None:
            try:
                voice_busy = getattr(self.voice, "state", None) in ("listening", "thinking", "speaking")
            except Exception:
                voice_busy = False
        theme_fade = now < getattr(self, "_theme_fade_until", 0.0)
        forced_active = palette_open or search_open or voice_busy or theme_fade
        quiet = now - self._last_activity
        if forced_active or self._focused:
            want = fps
        else:
            want = idle
        if want != self._fps_now:
            self._fps_now = want
            try:
                self.bg.set_fps(want)
            except Exception:
                pass
        active = forced_active or quiet < 4.0
        if getattr(self, "_hud_activity", None) != active:
            self._hud_activity = active
            if hasattr(self.hud, "set_activity"):
                try:
                    self.hud.set_activity(active)
                except Exception:
                    pass
        return True

    def _on_group_activity(self, group, amount):
        self._touch()
        if self._reactive():
            try:
                self.bg.add_energy(float(amount))
            except Exception:
                pass
        idx = self._index_of_group(group)
        if idx >= 0 and idx != self._active_tab:
            if not self._focus_calm:
                try:
                    self.topbar.pulse(idx)
                except Exception:
                    pass

    def _on_group_typed(self, group):
        self._touch()
        if not self._reactive():
            return
        try:
            self.bg.add_energy(0.10)
        except Exception:
            pass
        now = time.monotonic()
        if now - self._last_ripple < 0.35:
            return
        self._last_ripple = now
        cur = self._cursor_norm(group)
        if cur is not None:
            try:
                self.bg.ripple(cur[0], cur[1], 0.12)
            except Exception:
                pass

    def _on_group_bell(self, group):
        self._touch()
        try:
            self.bg.add_energy(0.5)
        except Exception:
            pass
        cur = self._cursor_norm(group)
        if cur is not None:
            try:
                self.bg.ripple(cur[0], cur[1], 1.0)
            except Exception:
                pass

    def _on_group_active_changed(self, group):
        idx = self._index_of_group(group)
        if idx == self._active_tab:
            self._schedule_glass()
            self._update_hud_context()

    def _cursor_norm(self, group):
        try:
            pane = group.active if group is not None else None
            if pane is None:
                return None
            pos = pane.cursor_pos_in(self.bg)
            if pos is None:
                return None
            w = max(1, self.bg.get_allocated_width())
            h = max(1, self.bg.get_allocated_height())
            return (pos[0] / float(w), pos[1] / float(h))
        except Exception:
            return None

    def _focus_active(self):
        group = self._active_group()
        if group is not None and group.active is not None:
            try:
                group.active.focus()
            except Exception:
                pass

    # ------------------------------------------------------------------ glass

    def _rect_in_bg(self, widget):
        try:
            if widget is None or not widget.get_realized() or not self.bg.get_realized():
                return None
            res = widget.translate_coordinates(self.bg, 0, 0)
            if not res:
                return None
            x, y = res[-2], res[-1]
            alloc = widget.get_allocation()
            if alloc.width <= 0 or alloc.height <= 0:
                return None
            return (float(x), float(y), float(alloc.width), float(alloc.height))
        except Exception:
            return None

    def _schedule_glass(self):
        if self._glass_idle:
            return
        self._glass_idle = GLib.idle_add(self._do_glass)

    def _do_glass(self):
        self._glass_idle = 0
        self._update_glass()
        return False

    def _update_glass(self):
        rects = []
        r = self._rect_in_bg(self.topbar) if not self._zen else None
        if r is not None:
            rects.append((r[0], r[1], r[2], r[3], 14.0, 1.0))
        group = self._active_group()
        if group is not None:
            try:
                prects = group.pane_rects_in(self.bg)
            except Exception:
                prects = []
            if len(prects) > 4:
                r = self._rect_in_bg(self.stack)
                if r is not None:
                    rects.append((r[0], r[1], r[2], r[3], 14.0, 1.0))
            else:
                try:
                    blur = float(self.config.get("glass_blur", 5.0) or 5.0)
                except (TypeError, ValueError):
                    blur = 5.0
                for (x, y, w, h) in prects:
                    # terminals get a light blur so the scene stays visible behind the text
                    rects.append((float(x), float(y), float(w), float(h), 14.0, 1.0, blur))
        if self._hud_visible and not self._zen and not self._hud_auto_hidden:
            r = self._rect_in_bg(self.hud)
            if r is not None:
                rects.append((r[0], r[1], r[2], r[3], 14.0, 1.0))
        # (the palette has its own CSS panel: it floats above the terminal text)
        try:
            self.bg.set_glass_rects(rects[:6])
        except Exception as exc:
            print("vaanam: glass rects: %s" % exc, file=sys.stderr)

    def _animate_glass(self):
        if self._hud_anim_id:
            try:
                GLib.source_remove(self._hud_anim_id)
            except Exception:
                pass
            self._hud_anim_id = 0
        self._hud_anim_until = time.monotonic() + 0.32
        self._hud_anim_id = GLib.timeout_add(16, self._hud_anim_tick)

    def _hud_anim_tick(self):
        self._update_glass()
        if time.monotonic() >= self._hud_anim_until:
            self._hud_anim_id = 0
            return False
        return True

    # ------------------------------------------------------------------ timers

    def _pointer_tick(self):
        """Feed the mouse position to the backdrop (parallax). Polled: VTE keeps motion events to itself."""
        try:
            gw = self.bg.get_window()
            if gw is None or not self._focused:
                return
            pointer = gw.get_display().get_default_seat().get_pointer()
            _win, px, py, _mask = gw.get_device_position(pointer)
            res = self.bg.translate_coordinates(self.bg.get_toplevel(), 0, 0) or (0, 0)
            w = max(1, self.bg.get_allocated_width())
            h = max(1, self.bg.get_allocated_height())
            x = (px - res[-2]) / float(w)
            y = (py - res[-1]) / float(h)
            if -0.2 <= x <= 1.2 and -0.2 <= y <= 1.2:
                if self._last_pointer is not None and (abs(x - self._last_pointer[0]) + abs(y - self._last_pointer[1])) > 0.004:
                    self._touch()
                self._last_pointer = (x, y)
                self.bg.set_pointer(x, y)
        except Exception:
            pass

    def _cursor_tick(self):
        self._pointer_tick()
        try:
            group = self._active_group()
            pane = group.active if group is not None else None
            if pane is None or self.palette.is_open():
                self.bg.set_cursor(0.5, 0.5, False)
                self._last_cursor = None
                return True
            pos = pane.cursor_pos_in(self.bg)
            if pos is None:
                self.bg.set_cursor(0.5, 0.5, False)
                self._last_cursor = None
                return True
            w = max(1, self.bg.get_allocated_width())
            h = max(1, self.bg.get_allocated_height())
            x = pos[0] / float(w)
            y = pos[1] / float(h)
            self._last_cursor = (x, y)
            self.bg.set_cursor(x, y, True)
        except Exception as exc:
            print("vaanam: cursor tick: %s" % exc, file=sys.stderr)
        return True

    def _hud_ctx_tick(self):
        self._update_hud_context()
        return True

    def _update_hud_context(self):
        group = self._active_group()
        cwd = None
        if group is not None and group.active is not None:
            try:
                cwd = group.active.get_cwd()
            except Exception:
                cwd = None
        branch = self._git_branch(cwd) if cwd else None
        try:
            self.hud.set_context(cwd, branch)
        except Exception:
            pass

    # ------------------------------------------------------------------ clusters

    def _clusters_tick(self):
        try:
            if self._hud_visible and not self._zen:
                self.hud.set_clusters(self.clusters.snapshot())
        except Exception as exc:
            print("vaanam: clusters tick: %s" % exc, file=sys.stderr)
        return True

    def _ping_sentence(self, results):
        if len(results) > 3:
            up = sum(1 for r in results if r.get("ok"))
            down = [str(r.get("name", "")) for r in results if not r.get("ok")]
            s = "%d of %d clusters are up." % (up, len(results))
            if down:
                s += " " + ", ".join(down) + " is down."
            return s
        parts = []
        for r in results:
            nm = str(r.get("name", ""))
            if r.get("ok"):
                ms = r.get("ms")
                if ms is None:
                    parts.append("%s is up." % nm)
                else:
                    parts.append("%s is up, %d milliseconds." % (nm, int(round(ms))))
            else:
                parts.append("%s is down." % nm)
        return " ".join(parts)

    def ping_clusters(self, name=None, speak=False):
        try:
            names = self.clusters.names()
        except Exception:
            names = []
        if not names:
            self.toast("NO CLUSTERS  \u00b7  ADD THEM IN CONFIG.JSON")
            return
        self.toast("PINGING\u2026")

        def cb(results):
            try:
                self.hud.set_clusters(self.clusters.snapshot())
            except Exception:
                pass
            parts = []
            all_up = True
            for r in results or []:
                nm = str(r.get("name", "")).upper()
                if r.get("ok"):
                    ms = r.get("ms")
                    if ms is None:
                        parts.append("%s UP" % nm)
                    elif ms < 1.0:
                        parts.append("%s <1 MS" % nm)
                    else:
                        parts.append("%s %d MS" % (nm, int(round(ms))))
                else:
                    all_up = False
                    parts.append("%s DOWN" % nm)
            self.toast("  \u00b7  ".join(parts) if parts else "PING DONE")
            try:
                self.bg.ripple(0.5, 0.5, 1.0 if all_up else 0.5)
                self.bg.add_energy(0.4)
            except Exception:
                pass
            if speak:
                self._voice_say(self._ping_sentence(results or []))

        try:
            self.clusters.ping_now(name, cb)
        except Exception as exc:
            print("vaanam: ping clusters: %s" % exc, file=sys.stderr)

    # ------------------------------------------------------------------ ssh

    def open_ssh(self):
        try:
            hs = hosts.sorted_hosts(hosts.load_hosts())
        except Exception:
            hs = []
        ctx = self._palette_context()
        ctx["hosts"] = hs
        ctx["connect"] = self._ssh_connect
        try:
            self.palette.open("ssh", ctx)
        except Exception as exc:
            print("vaanam: palette ssh: %s" % exc, file=sys.stderr)
            return
        self._palette_opened()

    def _feed_active(self, line):
        try:
            group = self._active_group()
            pane = group.active if group is not None else None
            if pane is not None:
                pane.feed_text(line)
        except Exception as exc:
            print("vaanam: feed active: %s" % exc, file=sys.stderr)
        return False

    def _active_pane(self):
        group = self._active_group()
        if group is None:
            return None
        try:
            return group.active
        except Exception:
            return None

    def _feed_pane(self, pane, text):
        """Feed one specific pane, even if the user switched tabs or panes meanwhile."""
        if self._closing:
            return False
        try:
            if pane is None or pane.get_parent() is None:
                return False
            pane.feed_text(text)
        except Exception as exc:
            print("vaanam: feed pane: %s" % exc, file=sys.stderr)
        return False

    def _ssh_connect(self, alias, where):
        try:
            argv = hosts.ssh_argv(alias, self.config)
        except Exception:
            argv = []
        if not argv:
            self.toast("BAD HOST NAME")
            return
        try:
            hosts.remember(alias)
        except Exception:
            pass
        try:
            line = shlex.join(argv) + "\n"
        except Exception:
            line = " ".join(argv) + "\n"
        if where == "here":
            self._insert_text(line)
        elif where == "tab":
            self.new_tab()
            pane = self._active_pane()
            if pane is not None:
                GLib.timeout_add(350, self._feed_pane, pane, line)
        elif where == "split":
            group = self._active_group()
            if group is not None:
                try:
                    group.split(Gtk.Orientation.HORIZONTAL)
                except Exception as exc:
                    print("vaanam: ssh split: %s" % exc, file=sys.stderr)
            pane = self._active_pane()
            if pane is not None:
                GLib.timeout_add(350, self._feed_pane, pane, line)
        self.toast("\u21c4 " + str(alias).upper())

    # ------------------------------------------------------------------ remote

    def _remote_tick(self):
        try:
            group = self._active_group()
            active = group.active if group is not None else None
            active_tab = self._active_tab
            seen = set()
            for ti, grp in enumerate(self.groups):
                try:
                    t = self._tab_title(grp)
                    if self._tab_titles.get(grp) != t:
                        self._tab_titles[grp] = t
                        self.topbar.set_title(ti, t)
                except Exception:
                    pass
                try:
                    panes = grp.panes()
                except Exception:
                    panes = []
                for pane in panes:
                    seen.add(pane)
                    try:
                        fg = hosts.foreground(pane.pid)
                    except Exception:
                        fg = None
                    target = hosts.ssh_target(fg[1]) if fg is not None else None
                    try:
                        pane.set_badge(target, hosts.host_color(target) if target else None)
                    except Exception:
                        pass
                    self._track_command(pane, fg, ti, pane is active and ti == active_tab)
            for key in list(self._pane_state.keys()):
                if key not in seen:
                    self._pane_state.pop(key, None)
            if active is not None:
                try:
                    fg = hosts.foreground(active.pid)
                except Exception:
                    fg = None
                target = hosts.ssh_target(fg[1]) if fg is not None else None
                broadcast = False
                try:
                    broadcast = bool(group.broadcast)
                except Exception:
                    broadcast = False
                if broadcast:
                    try:
                        self.bg.set_accent_override((1.0, 0.42, 0.42))
                    except Exception:
                        pass
                elif target:
                    try:
                        self.bg.set_accent_override(themes.hex_to_rgb(hosts.host_color(target)))
                    except Exception:
                        pass
                else:
                    try:
                        self.bg.set_accent_override(None)
                    except Exception:
                        pass
                if target:
                    try:
                        self.hud.set_remote(target)
                    except Exception:
                        pass
                else:
                    try:
                        self.hud.set_remote(None)
                    except Exception:
                        pass
        except Exception as exc:
            print("vaanam: remote tick: %s" % exc, file=sys.stderr)
        return True

    def _track_command(self, pane, fg, tab_index, is_active_pane):
        """Watch one pane's foreground process and alert when a long command finishes."""
        try:
            pid = fg[0] if fg is not None else None
            name = ""
            if fg is not None and fg[1]:
                try:
                    name = os.path.basename(str(fg[1][0]))
                except Exception:
                    name = ""
            now = time.monotonic()
            busy = pid is not None and pid != pane.pid
            rec = self._pane_state.get(pane)
            if busy:
                if rec is None or rec.get("pid") != pid:
                    self._pane_state[pane] = {"pid": pid, "name": name, "since": now}
                return
            if rec is None:
                return
            self._pane_state.pop(pane, None)
            cname = str(rec.get("name") or "")
            if not cname:
                return
            try:
                threshold = float(self.config.get("notify_after", 10))
            except (TypeError, ValueError):
                threshold = 10.0
            if threshold <= 0:
                return
            dur = now - float(rec.get("since", now))
            if dur < threshold:
                return
            if cname in _INTERACTIVE:
                return
            if tab_index != self._active_tab:
                try:
                    self.topbar.pulse(tab_index)
                except Exception:
                    pass
            if not (is_active_pane and self._focused):
                label = cname.upper()
                dtext = _fmt_duration(dur)
                if self._focused:
                    self.toast("\u2713 %s  \u00b7  %s" % (label, dtext))
                else:
                    try:
                        cwd = pane.get_cwd() or "?"
                    except Exception:
                        cwd = "?"
                    try:
                        n = Gio.Notification.new("Command finished")
                        n.set_body("%s  \u00b7  %s  \u00b7  %s" % (label, dtext, cwd))
                        app = self.get_application()
                        if app is not None:
                            app.send_notification("vaanam-done", n)
                    except Exception as exc:
                        print("vaanam: notify: %s" % exc, file=sys.stderr)
            try:
                self.bg.add_energy(0.3)
            except Exception:
                pass
        except Exception as exc:
            print("vaanam: track command: %s" % exc, file=sys.stderr)

    def _on_cluster_activated(self, hud, name):
        try:
            alias = None
            entries = self.config.get("clusters") or []
            for entry in entries:
                if isinstance(entry, dict) and str(entry.get("name", "")) == str(name):
                    alias = entry.get("ssh") or name
                    break
            if not alias:
                alias = name
            self._ssh_connect(alias, "tab")
        except Exception as exc:
            print("vaanam: cluster activated: %s" % exc, file=sys.stderr)

    # ------------------------------------------------------------------ voice

    def toggle_voice(self):
        try:
            if self.voice is None:
                from .voice import Voice
                self.voice = Voice(self.config)
                self.voice.connect("state", self._on_voice_state)
                self.voice.connect("level", self._on_voice_level)
                self.voice.connect("transcript", self._on_voice_transcript)
                self.voice.connect("failed", self._on_voice_failed)
            ok, why = self.voice.available()
            if not ok:
                self.orb.set_state("error")
                self.orb.set_text(str(why or "Voice is not available"))
                self.orb.show_for(2.5)
                return
            self.voice.toggle()
        except Exception as exc:
            print("vaanam: toggle voice: %s" % exc, file=sys.stderr)

    def _on_voice_state(self, voice, state):
        try:
            self.orb.set_state(state)
            if state == "listening":
                self.orb.set_text("")
        except Exception as exc:
            print("vaanam: voice state: %s" % exc, file=sys.stderr)
        try:
            self.topbar.set_voice_active(state in ("listening", "thinking"))
        except Exception:
            pass

    def _on_voice_level(self, voice, level):
        try:
            self.orb.push_level(level)
            self.bg.add_energy(float(level) * 0.06)
        except Exception:
            pass

    def _on_voice_transcript(self, voice, text):
        try:
            self.orb.set_text("\u201c" + str(text) + "\u201d")
            self.orb.show_for(3.0)
        except Exception:
            pass
        try:
            intent = intents.parse(
                str(text),
                self.clusters.names(),
                [h.alias for h in hosts.load_hosts()],
                list(themes.ORDER),
            )
        except Exception as exc:
            print("vaanam: voice transcript: %s" % exc, file=sys.stderr)
            intent = None
        if intent is not None and intent.get("intent") != "none":
            self.run_intent(intent)
            return
        self._voice_seq += 1
        seq = self._voice_seq
        line = str(text)

        def worker():
            ans = None
            try:
                ans = ghost.shared_router().resolve(line)
            except Exception as exc:
                print("vaanam: voice router: %s" % exc, file=sys.stderr)
                ans = None
            GLib.idle_add(self._voice_resolved, seq, line, ans,
                          priority=GLib.PRIORITY_DEFAULT)

        try:
            t = threading.Thread(target=worker, daemon=True)
            t.start()
        except Exception as exc:
            print("vaanam: voice thread: %s" % exc, file=sys.stderr)
            self._voice_fallback(line)

    def _voice_resolved(self, seq, line, ans):
        if self._closing or seq != self._voice_seq:
            return False
        try:
            if ans is not None and getattr(ans, "source", "") == "model-intent":
                intent = getattr(ans, "intent", None)
                if intent:
                    self.run_intent(intent)
                    self.toast("done: " + str(getattr(ans, "title", "") or "done"))
                    return False
            cmd = ""
            if ans is not None:
                cmd = str(getattr(ans, "command", "") or "")
            if cmd:
                pane = self._active_pane()
                if pane is not None:
                    try:
                        pane.feed_text("\x15" + cmd)
                    except Exception as exc:
                        print("vaanam: voice insert: %s" % exc, file=sys.stderr)
                self.toast("ready: press Enter to run")
                self._voice_say("ready: press Enter to run")
                return False
            self._voice_fallback(line)
        except Exception as exc:
            print("vaanam: voice resolved: %s" % exc, file=sys.stderr)
        return False

    def _voice_fallback(self, line):
        try:
            intent = intents.parse(
                str(line),
                self.clusters.names(),
                [h.alias for h in hosts.load_hosts()],
                list(themes.ORDER),
            )
            self.run_intent(intent)
        except Exception as exc:
            print("vaanam: voice fallback: %s" % exc, file=sys.stderr)

    def _warm_router(self):
        self._warm_id = 0
        try:
            if not bool(self.config.get("suggest.plain_english", True)):
                return False
        except Exception:
            pass
        try:
            from . import routermodel
            model = routermodel.shared()
            if model is not None:
                model.warm()
        except Exception as exc:
            print("vaanam: router warm: %s" % exc, file=sys.stderr)
        return False

    def _on_voice_failed(self, voice, message):
        try:
            self.orb.set_state("error")
            self.orb.set_text(str(message or "Voice failed"))
            self.orb.show_for(2.5)
        except Exception:
            pass

    def _voice_say(self, text):
        try:
            if self.voice is not None:
                self.voice.speak(str(text))
        except Exception as exc:
            print("vaanam: voice say: %s" % exc, file=sys.stderr)
        try:
            if self.orb.get_visible():
                self.orb.set_text(str(text))
                self.orb.show_for(3.5)
        except Exception:
            pass

    # ------------------------------------------------------------------ intents

    def run_intent(self, intent):
        try:
            if not isinstance(intent, dict):
                return
            kind = intent.get("intent")
            if kind == "ping":
                target = intent.get("target")
                self.ping_clusters(None if target == "all" else target, speak=True)
            elif kind == "ssh":
                target = intent.get("target")
                if target:
                    self._ssh_connect(target, "tab")
                    self._voice_say("Connecting to " + str(target))
            elif kind == "theme":
                target = intent.get("target")
                if target == "next":
                    self._next_theme()
                elif target:
                    self.set_theme(target)
            elif kind == "action":
                aid = intent.get("id")
                if aid == "status":
                    self._handle_status()
                    return
                for act in self._actions:
                    if act.id == aid:
                        cb = act.callback
                        if cb is not None:
                            cb()
                        return
                self.toast("?")
            elif kind == "ask":
                ctx = self._palette_context()
                ctx["query"] = intent.get("text", "")
                try:
                    self.palette.open("ai", ctx)
                except Exception as exc:
                    print("vaanam: palette ask: %s" % exc, file=sys.stderr)
                    return
                self._palette_opened()
            elif kind == "shortcuts":
                self.open_shortcuts(str(intent.get("query") or ""))
            elif kind == "focus":
                self._run_focus_intent(intent)
        except Exception as exc:
            print("vaanam: run intent: %s" % exc, file=sys.stderr)

    def _run_focus_intent(self, intent):
        try:
            op = intent.get("op")
            text = intent.get("text")
            if op == "start":
                self.focus_start(text or None)
            elif op == "stop":
                self.focus_stop()
            elif op == "break":
                if self.focus is not None:
                    self.focus.take_break()
            elif op == "skip":
                if self.focus is not None:
                    self.focus.skip_break()
            elif op == "where":
                self.focus_where()
            elif op == "jot":
                if text:
                    self.focus_jot(text)
            elif op == "next":
                self.focus_next_step()
        except Exception as exc:
            print("vaanam: focus intent: %s" % exc, file=sys.stderr)

    def _handle_status(self):
        """Speak and toast a one-line system status."""
        try:
            mon = None
            try:
                mon = getattr(self.hud, "mon", None)
            except Exception:
                mon = None
            if mon is None:
                if self._status_mon is None:
                    from .sysmon import SysMon
                    self._status_mon = SysMon()
                mon = self._status_mon
            s = mon.sample()
        except Exception as exc:
            print("vaanam: status: %s" % exc, file=sys.stderr)
            return
        try:
            cpu = int(round(float(s.get("cpu", 0.0)) * 100.0))
            mem_used = float(s.get("mem_used", 0.0)) / (1024.0 ** 3)
            mem_total = float(s.get("mem_total", 0.0)) / (1024.0 ** 3)
            disk_used = float(s.get("disk_used", 0.0))
            disk_total = float(s.get("disk_total", 0.0))
            disk_pct = int(round((disk_used / disk_total) * 100.0)) if disk_total > 0 else 0
            parts = [
                "CPU %d percent." % cpu,
                "Memory %d of %d gigabytes." % (int(round(mem_used)), int(round(mem_total))),
                "Disk %d percent used." % disk_pct,
            ]
            try:
                snap = self.clusters.snapshot()
            except Exception:
                snap = []
            if snap:
                up = sum(1 for r in snap if r.get("ok"))
                parts.append("%d of %d clusters are up." % (up, len(snap)))
            text = " ".join(parts)
        except Exception as exc:
            print("vaanam: status format: %s" % exc, file=sys.stderr)
            return
        self.toast(text)
        self._voice_say(text)

    # ------------------------------------------------------------------ themes mode

    def _preview_theme(self, name):
        theme = themes.get(str(name or "aurora"))
        self._theme = theme
        self._theme_fade_until = time.monotonic() + 1.2
        try:
            self.bg.set_theme(theme, animate=True)
        except Exception as exc:
            print("vaanam: bg theme: %s" % exc, file=sys.stderr)
        self._load_css()
        for group in self.groups:
            try:
                group.apply_theme(theme)
            except Exception:
                pass
        try:
            self.topbar.set_theme(theme)
        except Exception:
            pass
        try:
            self.hud.set_theme(theme)
        except Exception:
            pass
        try:
            self.palette.set_theme(theme)
        except Exception:
            pass
        if self.shortcuts is not None:
            try:
                self.shortcuts.set_theme(theme)
            except Exception:
                pass
        try:
            self.orb.set_theme(theme)
        except Exception:
            pass
        if self.focusbar is not None:
            try:
                self.focusbar.set_theme(theme)
            except Exception:
                pass
        self._schedule_trim()

    def _open_themes(self):
        ctx = self._palette_context()
        ctx["themes"] = [(n, themes.get(n).label) for n in themes.ORDER]
        original = self._theme.name
        ctx["preview"] = self._preview_theme
        ctx["apply"] = lambda name: self.set_theme(name)
        ctx["cancel"] = lambda: self._preview_theme(original)
        try:
            self.palette.open("themes", ctx)
        except Exception as exc:
            print("vaanam: palette themes: %s" % exc, file=sys.stderr)
            return
        self._palette_opened()

    def _clear_terminal(self):
        self._insert_text("clear\n")

    def toggle_broadcast(self):
        """Toggle broadcast typing on the active tab's group."""
        group = self._active_group()
        if group is None:
            return
        try:
            panes = group.panes()
        except Exception:
            panes = []
        if len(panes) < 2:
            self.toast("BROADCAST NEEDS 2 PANES  \u00b7  CTRL+SHIFT+D")
            return
        try:
            new_state = not bool(group.broadcast)
            group.set_broadcast(new_state)
        except Exception as exc:
            print("vaanam: broadcast: %s" % exc, file=sys.stderr)
            return
        if new_state:
            self.toast("\u25c9 BROADCAST ON  \u00b7  %d PANES" % len(panes))
        else:
            self.toast("BROADCAST OFF")
        try:
            self._remote_tick()
        except Exception:
            pass

    def open_all_clusters(self):
        """Open one tab with a grid of ssh sessions to every configured cluster."""
        try:
            entries = self.config.get("clusters") or []
        except Exception:
            entries = []
        if not isinstance(entries, list):
            entries = []
        entries = [e for e in entries if isinstance(e, dict)][:9]
        if not entries:
            self.toast("NO CLUSTERS  \u00b7  ADD THEM IN CONFIG.JSON")
            return
        self.new_tab()
        group = self._active_group()
        if group is None:
            return
        try:
            panes = group.make_grid(len(entries))
        except Exception as exc:
            print("vaanam: cluster grid: %s" % exc, file=sys.stderr)
            return
        if not panes:
            return
        lines = []
        for i, entry in enumerate(entries):
            if i >= len(panes):
                break
            try:
                alias = entry.get("ssh") or entry.get("name")
                argv = hosts.ssh_argv(alias, self.config) if alias else []
            except Exception:
                argv = []
            if not argv:
                continue
            try:
                line = shlex.join(argv) + "\n"
            except Exception:
                line = " ".join(argv) + "\n"
            lines.append((panes[i], line))

        def feed_all():
            if self._closing:
                return False
            for pane, line in lines:
                try:
                    pane.feed_text(line)
                except Exception as exc:
                    print("vaanam: cluster grid feed: %s" % exc, file=sys.stderr)
            return False

        GLib.timeout_add(400, feed_all)
        self.toast("\u21c4 %d CLUSTERS  \u00b7  CTRL+SHIFT+B TO TYPE IN ALL" % len(entries))

    def _open_config(self):
        """Open the config file in a new tab with $EDITOR (or nano)."""
        try:
            self.config.save()
        except Exception as exc:
            print("vaanam: config save: %s" % exc, file=sys.stderr)
        try:
            path = self.config.path
        except Exception:
            path = ""
        if not path:
            self.toast("NO CONFIG PATH")
            return
        editor = os.environ.get("EDITOR") or "nano"
        try:
            line = "%s %s\n" % (editor, shlex.quote(path))
        except Exception:
            line = "%s %s\n" % (editor, path)
        self.new_tab()
        pane = self._active_pane()
        if pane is not None:
            GLib.timeout_add(350, self._feed_pane, pane, line)

    def _run_doctor(self):
        try:
            if shutil.which("vaanam"):
                self._insert_text("vaanam --doctor\n")
            else:
                self._insert_text("/usr/bin/python3 -m vaanam --doctor\n")
        except Exception as exc:
            print("vaanam: doctor: %s" % exc, file=sys.stderr)

    def _git_branch(self, cwd):
        try:
            path = os.path.abspath(cwd)
            for _ in range(64):
                head = os.path.join(path, ".git", "HEAD")
                if os.path.isfile(head):
                    try:
                        with open(head, "r", encoding="utf-8", errors="replace") as fh:
                            line = fh.readline().strip()
                    except OSError:
                        return None
                    if line.startswith("ref:"):
                        ref = line[4:].strip()
                        if ref.startswith("refs/heads/"):
                            return ref[len("refs/heads/"):]
                        if ref:
                            return ref.rsplit("/", 1)[-1]
                        return None
                    if len(line) >= 7:
                        return line[:7]
                    return None
                parent = os.path.dirname(path)
                if parent == path:
                    break
                path = parent
        except Exception:
            return None
        return None

    # ------------------------------------------------------------------ theme

    def set_theme(self, name, announce=True):
        theme = themes.get(str(name or "aurora"))
        self._theme = theme
        self._theme_fade_until = time.monotonic() + 1.2
        try:
            self.bg.set_theme(theme, animate=True)
        except Exception as exc:
            print("vaanam: bg theme: %s" % exc, file=sys.stderr)
        self._load_css()
        for group in self.groups:
            try:
                group.apply_theme(theme)
            except Exception as exc:
                print("vaanam: group theme: %s" % exc, file=sys.stderr)
        try:
            self.topbar.set_theme(theme)
        except Exception:
            pass
        try:
            self.hud.set_theme(theme)
        except Exception:
            pass
        try:
            self.palette.set_theme(theme)
        except Exception:
            pass
        if self.shortcuts is not None:
            try:
                self.shortcuts.set_theme(theme)
            except Exception:
                pass
        try:
            self.orb.set_theme(theme)
        except Exception:
            pass
        if self.focusbar is not None:
            try:
                self.focusbar.set_theme(theme)
            except Exception:
                pass
        forced = bool(getattr(self.opts, "theme", None))
        if not forced:
            try:
                self.config.set("theme", theme.name)
                self.config.save()
            except Exception as exc:
                print("vaanam: save theme: %s" % exc, file=sys.stderr)
        self._schedule_trim()
        if announce:
            self.toast("THEME \u00b7 " + theme.label.upper())

    def _next_theme(self):
        self.set_theme(themes.next_name(self._theme.name, 1))

    # ------------------------------------------------------------------ toast

    def toast(self, text, ms=1600):
        try:
            self.toast_label.set_text(str(text))
            self.toast_revealer.set_reveal_child(True)
            if self._toast_id:
                try:
                    GLib.source_remove(self._toast_id)
                except Exception:
                    pass
            try:
                delay = int(ms)
            except (TypeError, ValueError):
                delay = 1600
            if delay < 100:
                delay = 100
            self._toast_id = GLib.timeout_add(delay, self._hide_toast)
        except Exception as exc:
            print("vaanam: toast: %s" % exc, file=sys.stderr)

    def _hide_toast(self):
        self._toast_id = 0
        try:
            self.toast_revealer.set_reveal_child(False)
        except Exception:
            pass
        return False

    def _first_run_hint(self):
        self._first_run_id = 0
        try:
            self.toast(keymap.hint_line())
        except Exception as exc:
            print("vaanam: first run hint: %s" % exc, file=sys.stderr)
        GLib.timeout_add(2000, self._first_run_hint_again)
        return False

    def _first_run_hint_again(self):
        if self._closing:
            return False
        try:
            self.toast(keymap.hint_line())
        except Exception as exc:
            print("vaanam: first run hint: %s" % exc, file=sys.stderr)
        return False

    # ------------------------------------------------------------------ hud

    def open_search(self):
        """Show the scrollback search bar for the active pane."""
        group = self._active_group()
        pane = group.active if group is not None else None
        if pane is None:
            return
        try:
            self.search.set_margin_end(26 + (274 if (self._hud_visible and not self._zen) else 0))
            self.search.open(pane)
        except Exception as exc:
            print("vaanam: search: %s" % exc, file=sys.stderr)

    def toggle_zen(self):
        """Zen mode: hide the top bar and the HUD; only the terminal and the sky stay."""
        self._zen = not self._zen
        try:
            if self._zen:
                self.topbar.hide()
                self.hud_revealer.set_reveal_child(False)
                self.toast("ZEN  ·  CTRL+SHIFT+Z TO LEAVE")
            else:
                self.topbar.show()
                self.hud_revealer.set_reveal_child(self._hud_visible and not self._hud_auto_hidden)
                self.toast("ZEN OFF")
        except Exception as exc:
            print("vaanam: zen: %s" % exc, file=sys.stderr)
        self._animate_glass()
        self._schedule_glass()

    def toggle_hud(self):
        if self._zen:
            self.toggle_zen()
            return
        if self._hud_auto_hidden:
            self.toast("WINDOW TOO NARROW FOR THE HUD")
            return
        self._hud_visible = not self._hud_visible
        try:
            self.hud_revealer.set_reveal_child(self._hud_visible)
        except Exception:
            pass
        try:
            self.config.set("hud", self._hud_visible)
            self.config.save()
        except Exception:
            pass
        self._animate_glass()
        self._schedule_glass()

    # ------------------------------------------------------------------ zoom

    def _set_font_scale(self, scale, announce=True):
        try:
            s = float(scale)
        except (TypeError, ValueError):
            return
        s = max(0.5, min(3.0, s))
        self._font_scale = s
        for group in self.groups:
            try:
                group.set_font_scale(s)
            except Exception as exc:
                print("vaanam: font scale: %s" % exc, file=sys.stderr)
        try:
            self.config.set("font_scale", s)
            self.config.save()
        except Exception:
            pass
        if announce:
            self.toast("ZOOM %d%%" % int(round(s * 100.0)))

    def _zoom(self, delta):
        self._set_font_scale(self._font_scale + delta)

    # ------------------------------------------------------------------ palette

    def _palette_context(self):
        group = self._active_group()
        pane = group.active if group is not None else None
        cwd = None
        recent = ""
        selection = None
        shell = str(self.config.get("shell") or os.environ.get("SHELL") or "/bin/bash")
        if pane is not None:
            try:
                cwd = pane.get_cwd()
            except Exception:
                cwd = None
            try:
                recent = pane.get_recent_text(60)
            except Exception:
                recent = ""
            try:
                selection = pane.get_selection()
            except Exception:
                selection = None
        return {
            "cwd": cwd,
            "shell": shell,
            "recent": recent,
            "selection": selection,
            "insert": self._insert_text,
        }

    def _insert_text(self, text):
        group = self._active_group()
        pane = group.active if group is not None else None
        if pane is None:
            return
        try:
            pane.feed_text(str(text))
        except Exception as exc:
            print("vaanam: insert text: %s" % exc, file=sys.stderr)

    def open_palette(self, mode="actions"):
        try:
            self.palette.open(mode, self._palette_context())
        except Exception as exc:
            print("vaanam: palette open: %s" % exc, file=sys.stderr)
            return
        self._palette_opened()

    def _build_actions(self):
        actions = [
            Action("shortcuts", "Keyboard Shortcuts", self._hint("shortcuts"), self.toggle_shortcuts),
            Action("new-tab", "New Tab", self._hint("new-tab"), lambda: self.new_tab()),
            Action("close-pane", "Close Pane", self._hint("close-pane"), self._close_pane),
            Action("split-right", "Split Right", self._hint("split-right"), lambda: self._split(Gtk.Orientation.HORIZONTAL)),
            Action("split-down", "Split Down", self._hint("split-down"), lambda: self._split(Gtk.Orientation.VERTICAL)),
            Action("next-pane", "Next Pane", self._hint("next-pane"), lambda: self._focus_pane(1)),
            Action("prev-pane", "Previous Pane", self._hint("prev-pane"), lambda: self._focus_pane(-1)),
            Action("next-tab", "Next Tab", self._hint("next-tab"), lambda: self._cycle_tab(1)),
            Action("prev-tab", "Previous Tab", self._hint("prev-tab"), lambda: self._cycle_tab(-1)),
            Action("toggle-hud", "Toggle HUD", self._hint("toggle-hud"), self.toggle_hud),
            Action("zen", "Zen Mode (only the terminal and the sky)", self._hint("zen"), self.toggle_zen),
            Action("find", "Find in Scrollback", self._hint("find"), self.open_search),
            Action("fullscreen", "Toggle Fullscreen", self._hint("fullscreen"), self._toggle_fullscreen),
            Action("ask-ai", "Ask AI for a Command", self._hint("ask-ai"), lambda: self.open_palette("ai")),
            Action("explain", "Explain Output", self._hint("explain"), self._explain),
            Action("zoom-in", "Zoom In", self._hint("zoom-in"), lambda: self._zoom(0.1)),
            Action("zoom-out", "Zoom Out", self._hint("zoom-out"), lambda: self._zoom(-0.1)),
            Action("zoom-reset", "Reset Zoom", self._hint("zoom-reset"), lambda: self._set_font_scale(1.0)),
            Action("reactive", "Toggle Reactive Backdrop", self._hint("reactive"), self._toggle_reactive),
            Action("copy", "Copy", self._hint("copy"), self._copy),
            Action("paste", "Paste", self._hint("paste"), self._paste),
            Action("select-all", "Select All", self._hint("select-all"), self._select_all),
            Action("quit", "Quit", self._hint("quit"), lambda: self.close()),
        ]
        for name in themes.ORDER:
            t = themes.get(name)
            actions.append(
                Action("theme-" + name, "Theme: " + t.label, "", lambda n=name: self.set_theme(n))
            )
        actions.append(Action("palette", "Command Palette", self._hint("palette"), lambda: self.open_palette("actions")))
        actions.append(Action("clear", "Clear Terminal", self._hint("clear"), self._clear_terminal))
        actions.append(Action("ssh", "SSH: Connect to Host\u2026", self._hint("ssh"), self.open_ssh))
        actions.append(Action("broadcast", "Broadcast Typing to All Panes", self._hint("broadcast"), self.toggle_broadcast))
        actions.append(Action("cluster-grid", "Open All Clusters in a Grid", self._hint("cluster-grid"), self.open_all_clusters))
        actions.append(Action("config", "Open the Config File", self._hint("config"), self._open_config))
        actions.append(Action("ping", "Ping Clusters", self._hint("ping"), lambda: self.ping_clusters(None, speak=False)))
        actions.append(Action("voice", "Voice Command", self._hint("voice"), self.toggle_voice))
        actions.append(Action("themes", "Choose Sky\u2026", self._hint("themes"), self._open_themes))
        actions.append(Action("next-sky", "Next Sky", self._hint("next-sky"), self._next_theme))
        actions.append(Action("doctor", "Check Setup (vaanam --doctor)", self._hint("doctor"), self._run_doctor))
        actions.append(Action("suggest", "Toggle Type-Ahead Suggestions", self._hint("suggest"), self._toggle_suggest))
        actions.append(Action("focus-start-15", "Focus: Start a 15 Minute Sprint", self._hint("focus-start-15"),
                              lambda: self.focus_start(None, None)))
        actions.append(Action("focus-start-25", "Focus: Start a 25 Minute Sprint", self._hint("focus-start-25"),
                              lambda: self.focus_start(None, 25)))
        actions.append(Action("focus-start-45", "Focus: Start a 45 Minute Sprint", self._hint("focus-start-45"),
                              lambda: self.focus_start(None, 45)))
        actions.append(Action("focus-break", "Focus: Break Now / Back to Work", self._hint("focus-break"),
                              self.focus_break))
        actions.append(Action("focus-extend", "Focus: Add 5 Minutes", self._hint("focus-extend"),
                              lambda: self._focus_extend(5)))
        actions.append(Action("focus-pause", "Focus: Pause / Resume", self._hint("focus-pause"), self._focus_pause_resume))
        actions.append(Action("focus-goal", "Focus: Set the Goal\u2026", self._hint("focus-goal"), self.focus_goal_prompt))
        actions.append(Action("focus-breakdown", "Focus: Break the Goal into Small Steps (AI)", self._hint("focus-breakdown"),
                              self.focus_breakdown))
        actions.append(Action("focus-step", "Focus: Step Done", self._hint("focus-step"), self.focus_next_step))
        actions.append(Action("focus-jot", "Focus: Park a Thought\u2026", self._hint("focus-jot"), self.focus_jot))
        actions.append(Action("focus-parking", "Focus: Show Parked Thoughts", self._hint("focus-parking"),
                              self._focus_show_parking))
        actions.append(Action("focus-where", "Focus: Where Was I?", self._hint("focus-where"), self.focus_where))
        actions.append(Action("focus-sound", "Focus: Background Noise (off / brown / pink / rain)", self._hint("focus-sound"),
                              self.focus_sound_cycle))
        actions.append(Action("focus-stop", "Focus: End Focus Mode", self._hint("focus-stop"), self.focus_stop))
        if platform.IS_MAC:
            actions.append(Action("new-window", "New Window", self._hint("new-window"), self._mac_new_window))
        wrapped = []
        for act in actions:
            cb = act.callback
            if cb is not None:
                aid = act.id
                def runner(_cb=cb, _aid=aid):
                    _cb()
                    self._tip(_aid)
                cb = runner
            wrapped.append(Action(act.id, act.label, act.hint, cb))
        self._actions = wrapped
        try:
            self.palette.set_actions(wrapped)
        except Exception as exc:
            print("vaanam: palette actions: %s" % exc, file=sys.stderr)

    def _hint(self, action_id, fallback=""):
        try:
            k = keymap.first_key(action_id)
            return keymap.pretty(k) if k else fallback
        except Exception:
            return fallback

    def _tip(self, action_id):
        try:
            if action_id in ("shortcuts", "palette", "quit"):
                return
            if not bool(self.config.get("hints.tips", True)):
                return
            if action_id in self._tips_shown:
                return
            text = keymap.tip_for(action_id)
            if not text:
                return
            self._tips_shown.add(action_id)
            GLib.timeout_add(600, self._show_tip, text)
        except Exception as exc:
            print("vaanam: tip: %s" % exc, file=sys.stderr)

    def _show_tip(self, text):
        if self._closing:
            return False
        try:
            self.toast(text)
        except Exception as exc:
            print("vaanam: tip toast: %s" % exc, file=sys.stderr)
        return False

    def _reactive(self):
        if self._focus_calm:
            return False
        try:
            return bool(self.config.get("reactive", True))
        except Exception:
            return True

    def _toggle_suggest(self):
        """Flip type-ahead suggestions for every pane, now and in the config."""
        val = not bool(self.config.get("suggest.enabled", True))
        try:
            self.config.set("suggest.enabled", val)
            self.config.save()
        except Exception as exc:
            print("vaanam: save suggest: %s" % exc, file=sys.stderr)
        for group in self.groups:
            try:
                panes = group.panes()
            except Exception:
                panes = []
            for pane in panes:
                g = getattr(pane, "ghost", None)
                if g is None:
                    continue
                try:
                    g._enabled = val
                    if val:
                        if not getattr(g, "_handlers", None):
                            g._connect()
                        g._schedule()
                    else:
                        g._hide()
                except Exception as exc:
                    print("vaanam: ghost toggle: %s" % exc, file=sys.stderr)
        self.toast("TYPE-AHEAD " + ("ON" if val else "OFF"))

    def _toggle_reactive(self):
        val = not self._reactive()
        try:
            self.config.set("reactive", val)
            self.config.save()
        except Exception:
            pass
        self.toast("REACTIVE " + ("ON" if val else "OFF"))

    def _running_in(self, panes):
        """Names of foreground programs (not the shell itself) in these panes."""
        names = []
        for pane in panes or []:
            try:
                fg = hosts.foreground(pane.pid)
                if fg is None:
                    continue
                tpgid, argv = fg
                if not argv:
                    continue
                base = os.path.basename(str(argv[0])).lstrip("-")
                if not base:
                    continue
                if platform.IS_MAC:
                    if base in ("zsh", "bash", "sh", "fish", "login"):
                        continue
                else:
                    if tpgid == pane.pid:
                        continue
                names.append(base)
            except Exception:
                continue
        return names

    def _close_guard(self, key, panes):
        """True = go on and close. False = a toast was shown; the caller must do nothing."""
        try:
            if not bool(self.config.get("confirm_close", True)):
                return True
            if getattr(self.opts, "screenshot", None):
                return True
            names = self._running_in(panes)
            if not names:
                return True
            now = time.monotonic()
            if (getattr(self, "_close_guard_key", None) == key
                    and (now - float(getattr(self, "_close_guard_time", 0.0))) <= 3.0):
                self._close_guard_key = None
                self._close_guard_time = 0.0
                return True
            self._close_guard_key = key
            self._close_guard_time = now
            text = ""
            if len(names) == 1 and names[0] == "ssh":
                host = None
                for pane in panes or []:
                    try:
                        argv = hosts.foreground_argv(pane.pid)
                        target = hosts.ssh_target(argv) if argv else None
                        if target:
                            host = str(target).split("@", 1)[-1]
                            break
                    except Exception:
                        continue
                if host:
                    text = "SSH TO %s IS OPEN  \u00b7  PRESS AGAIN TO CLOSE" % host.upper()
            if not text:
                text = close_guard_text(names)
            self.toast(text, 3000)
            return False
        except Exception as exc:
            print("vaanam: close guard: %s" % exc, file=sys.stderr)
            return True

    def _close_pane(self):
        group = self._active_group()
        if group is None:
            return
        pane = group.active
        if pane is None:
            return
        if not self._close_guard(("pane", id(pane)), [pane]):
            return
        try:
            group.close_active()
        except Exception as exc:
            print("vaanam: close pane: %s" % exc, file=sys.stderr)

    def _split(self, orientation):
        group = self._active_group()
        if group is not None:
            try:
                group.split(orientation)
            except Exception as exc:
                print("vaanam: split: %s" % exc, file=sys.stderr)
            self._schedule_glass()

    def _focus_pane(self, delta):
        group = self._active_group()
        if group is not None:
            try:
                group.focus_next(delta)
            except Exception:
                pass

    def _select_all(self):
        group = self._active_group()
        if group is not None and group.active is not None:
            try:
                group.active.select_all()
            except Exception:
                pass

    def _cycle_tab(self, delta):
        if not self.groups:
            return
        n = len(self.groups)
        idx = (self._active_tab + int(delta)) % n
        self._select_tab(idx)

    def _toggle_fullscreen(self):
        try:
            if self.get_window() is not None and (self.get_window().get_state() & Gdk.WindowState.FULLSCREEN):
                self.unfullscreen()
            else:
                self.fullscreen()
        except Exception as exc:
            print("vaanam: fullscreen: %s" % exc, file=sys.stderr)

    def _explain(self):
        ctx = self._palette_context()
        if not ctx.get("selection"):
            ctx["selection"] = ctx.get("recent") or ""
        try:
            self.palette.open("explain", ctx)
        except Exception as exc:
            print("vaanam: explain: %s" % exc, file=sys.stderr)
            return
        self._palette_opened()
        self._schedule_glass()

    def _ghost_ask_ai(self, line, context, on_done):
        """Ask the local model for a command; on_done(command, error) on the main loop."""
        try:
            if not self.ai.enabled():
                on_done(None, "AI is off")
                return
        except Exception as exc:
            print("vaanam: ghost ai enabled: %s" % exc, file=sys.stderr)
            on_done(None, "AI is off")
            return

        def ok(text):
            try:
                t = str(text or "").strip()
                if not t or t.startswith("#"):
                    on_done(None, t or "no answer")
                else:
                    on_done(t, None)
            except Exception as exc:
                print("vaanam: ghost ai done: %s" % exc, file=sys.stderr)

        def err(message):
            try:
                on_done(None, str(message or "no answer"))
            except Exception as exc:
                print("vaanam: ghost ai error: %s" % exc, file=sys.stderr)

        try:
            self.ai.suggest_command(line, context or {}, None, ok, err)
        except Exception as exc:
            print("vaanam: ghost ai request: %s" % exc, file=sys.stderr)
            on_done(None, "no answer")

    def _copy(self):
        group = self._active_group()
        if group is not None and group.active is not None:
            try:
                group.active.copy()
            except Exception:
                pass

    def _paste(self):
        group = self._active_group()
        if group is not None and group.active is not None:
            try:
                group.active.paste()
            except Exception:
                pass

    # ------------------------------------------------------------------ keys

    def _mac_action(self, keyval):
        """Map a Command-key shortcut to the same internal action as the Ctrl+Shift shortcuts."""
        if keyval == Gdk.KEY_t:
            return self.new_tab
        if keyval == Gdk.KEY_w:
            return self._close_pane
        if keyval == Gdk.KEY_n:
            return self._mac_new_window
        if keyval == Gdk.KEY_c:
            return self._copy
        if keyval == Gdk.KEY_v:
            return self._paste
        if keyval == Gdk.KEY_k:
            return lambda: self.open_palette("actions")
        if keyval in (Gdk.KEY_plus, Gdk.KEY_equal, Gdk.KEY_KP_Add):
            return lambda: self._zoom(0.1)
        if keyval in (Gdk.KEY_minus, Gdk.KEY_underscore, Gdk.KEY_KP_Subtract):
            return lambda: self._zoom(-0.1)
        if keyval in (Gdk.KEY_0, Gdk.KEY_KP_0):
            return lambda: self._set_font_scale(1.0)
        if Gdk.KEY_1 <= keyval <= Gdk.KEY_9:
            idx = keyval - Gdk.KEY_1
            return lambda: self._select_tab(idx)
        if keyval == Gdk.KEY_q:
            return self.close
        if keyval in (Gdk.KEY_slash, Gdk.KEY_question):
            return self.toggle_shortcuts
        return None

    def _mac_new_window(self):
        """Activate the app's new-window action when it exists."""
        try:
            app = self.get_application()
            if app is None:
                return
            act = app.lookup_action("new-window")
            if act is not None:
                act.activate()
        except Exception as exc:
            print("vaanam: new window: %s" % exc, file=sys.stderr)

    def _on_key(self, widget, event):
        self._touch()
        try:
            if self.shortcuts is not None and self.shortcuts.is_open():
                if event.keyval == Gdk.KEY_Escape:
                    self.close_shortcuts()
                    return True
                return False
            if self.voice is not None and getattr(self.voice, "state", None) in ("listening", "thinking"):
                if event.keyval == Gdk.KEY_Escape:
                    try:
                        self.voice.cancel()
                    except Exception:
                        pass
                    try:
                        self.orb.set_state("idle")
                    except Exception:
                        pass
                    return True
            if self.palette.is_open():
                if event.keyval == Gdk.KEY_Escape:
                    self.palette.close()
                    return True
                return False
            if self.search.is_open() and isinstance(self.get_focus(), Gtk.Entry):
                return False        # the search entry handles its own keys (Enter, arrows, Esc)
            keyval = Gdk.keyval_to_lower(event.keyval)
            mods = event.state & _mod_mask()
            ctrl = bool(mods & Gdk.ModifierType.CONTROL_MASK)
            shift = bool(mods & Gdk.ModifierType.SHIFT_MASK)
            alt = bool(mods & Gdk.ModifierType.MOD1_MASK)

            if platform.IS_MAC and not ctrl:
                cmd_mask = Gdk.ModifierType.META_MASK | Gdk.ModifierType.MOD2_MASK
                if event.state & cmd_mask:
                    fn = self._mac_action(keyval)
                    if fn is not None:
                        fn()
                        return True

            if keyval == Gdk.KEY_F1 and not ctrl and not alt and not shift:
                if platform.IS_MAC:
                    self.toggle_shortcuts()
                    return True
                pane = self._active_pane()
                if pane is not None and self._pane_state.get(pane) is None:
                    self.toggle_shortcuts()
                    return True
                return False

            if keyval == Gdk.KEY_F11 and not ctrl and not alt:
                self._toggle_fullscreen()
                return True

            if ctrl and shift:
                if keyval == Gdk.KEY_t:
                    self.new_tab()
                    return True
                if keyval == Gdk.KEY_w:
                    self._close_pane()
                    return True
                if keyval == Gdk.KEY_d:
                    self._split(Gtk.Orientation.HORIZONTAL)
                    return True
                if keyval == Gdk.KEY_e:
                    self._split(Gtk.Orientation.VERTICAL)
                    return True
                if keyval == Gdk.KEY_c:
                    self._copy()
                    return True
                if keyval == Gdk.KEY_v:
                    self._paste()
                    return True
                if keyval == Gdk.KEY_a:
                    self._select_all()
                    return True
                if keyval == Gdk.KEY_p:
                    self.open_palette("actions")
                    return True
                if keyval == Gdk.KEY_f:
                    self.open_search()
                    return True
                if keyval == Gdk.KEY_z:
                    self.toggle_zen()
                    return True
                if keyval == Gdk.KEY_space:
                    self.open_palette("ai")
                    return True
                if keyval == Gdk.KEY_x:
                    self._explain()
                    return True
                if keyval == Gdk.KEY_y:
                    self._next_theme()
                    return True
                if keyval == Gdk.KEY_h:
                    self.toggle_hud()
                    return True
                if keyval == Gdk.KEY_s:
                    self.open_ssh()
                    return True
                if keyval == Gdk.KEY_m:
                    self.toggle_voice()
                    return True
                if keyval == Gdk.KEY_b:
                    self.toggle_broadcast()
                    return True
                if keyval == Gdk.KEY_g:
                    self._focus_key_g()
                    return True
                if keyval == Gdk.KEY_j:
                    self.focus_jot()
                    return True
                if keyval == Gdk.KEY_k:
                    if self.focus is None or self.focus.state == "off":
                        return False
                    self.focus_break()
                    return True
                if keyval in (Gdk.KEY_question, Gdk.KEY_slash):
                    self.toggle_shortcuts()
                    return True
                if keyval == Gdk.KEY_ISO_Left_Tab:
                    self._cycle_tab(-1)
                    return True

            if ctrl and not shift and not alt:
                if keyval == Gdk.KEY_Page_Down:
                    self._cycle_tab(1)
                    return True
                if keyval == Gdk.KEY_Page_Up:
                    self._cycle_tab(-1)
                    return True
                if keyval == Gdk.KEY_Tab:
                    self._cycle_tab(1)
                    return True
                if keyval in (Gdk.KEY_plus, Gdk.KEY_equal, Gdk.KEY_KP_Add):
                    self._zoom(0.1)
                    return True
                if keyval in (Gdk.KEY_minus, Gdk.KEY_underscore, Gdk.KEY_KP_Subtract):
                    self._zoom(-0.1)
                    return True
                if keyval in (Gdk.KEY_0, Gdk.KEY_KP_0):
                    self._set_font_scale(1.0)
                    return True

            if alt and not ctrl:
                if keyval in (Gdk.KEY_Right, Gdk.KEY_Down):
                    self._focus_pane(1)
                    return True
                if keyval in (Gdk.KEY_Left, Gdk.KEY_Up):
                    self._focus_pane(-1)
                    return True
                if Gdk.KEY_1 <= keyval <= Gdk.KEY_9:
                    idx = keyval - Gdk.KEY_1
                    if idx < len(self.groups):
                        self._select_tab(idx)
                    return True
        except Exception as exc:
            print("vaanam: key handler: %s" % exc, file=sys.stderr)
        return False

    # ------------------------------------------------------------------ state

    def _on_map_event(self, widget, event):
        if not self._mapped_once:
            self._mapped_once = True
            self._intro_start = time.monotonic()
            if self._intro_id:
                try:
                    GLib.source_remove(self._intro_id)
                except Exception:
                    pass
            self._intro_id = GLib.timeout_add(16, self._intro_tick)
        return False

    def _intro_tick(self):
        t = time.monotonic() - self._intro_start
        if t < 0.35:
            self.content.set_opacity(0.0)
            return True
        if t >= 1.1:
            self.content.set_opacity(1.0)
            self._intro_id = 0
            return False
        u = (t - 0.35) / 0.75
        e = 1.0 - (1.0 - u) ** 3
        self.content.set_opacity(max(0.0, min(1.0, e)))
        return True

    def _on_trace_draw(self, widget, cr):
        if self._trace:
            self._trace_draws += 1
        return False

    def _trace_tick(self):
        try:
            t = time.monotonic() - self._trace_t0
            names = []
            try:
                gw = self.get_window()
                st = gw.get_state() if gw is not None else 0
                for nm in ("WITHDRAWN", "ICONIFIED", "MAXIMIZED", "FULLSCREEN", "FOCUSED", "TILED"):
                    flag = getattr(Gdk.WindowState, nm, None)
                    if flag is not None and (st & flag):
                        names.append(nm)
            except Exception:
                pass
            state = "|".join(names) if names else "-"
            try:
                active = int(self.is_active())
            except Exception:
                active = 0
            try:
                mapped = int(self.get_mapped())
            except Exception:
                mapped = 0
            bg = type(self.bg).__name__ if hasattr(self, "bg") else "?"
            print(
                "vaanam: trace win t=%.1f draws=%d state_events=%d state=%s active=%d mapped=%d bg=%s"
                % (t, self._trace_draws, self._trace_state_events, state, active, mapped, bg),
                file=sys.stderr)
        except Exception:
            pass
        return True

    def _on_state(self, widget, event):
        if self._trace:
            self._trace_state_events += 1
        try:
            mask = event.new_window_state
            maximized = bool(mask & Gdk.WindowState.MAXIMIZED)
            fullscreen = bool(mask & Gdk.WindowState.FULLSCREEN)
            iconified = bool(mask & Gdk.WindowState.ICONIFIED)
            withdrawn = bool(mask & Gdk.WindowState.WITHDRAWN)
            focused = bool(mask & Gdk.WindowState.FOCUSED)
            self._focused = focused
            try:
                self.bg.set_visible_hint(not (iconified or withdrawn))
            except Exception:
                pass
            corner = 0.0 if (maximized or fullscreen) else 16.0
            try:
                self.bg.set_corner_radius(corner)
            except Exception:
                pass
            try:
                self.bg.set_paused(iconified)
            except Exception:
                pass
            if focused:
                self._touch()
            if self.focus is not None:
                try:
                    self.focus.note_window(focused)
                except Exception as exc:
                    print("vaanam: focus note_window: %s" % exc, file=sys.stderr)
            self._fps_tick()
        except Exception as exc:
            print("vaanam: window state: %s" % exc, file=sys.stderr)
        return False

    def _on_delete(self, widget, event):
        panes = []
        for grp in self.groups:
            try:
                panes.extend(grp.panes())
            except Exception:
                pass
        if not self._close_guard(("window",), panes):
            return True
        self._save_size()
        self._save_session()
        return False

    def _on_destroy(self, widget):
        if self._closing:
            return
        self._closing = True
        self._save_size()
        self._save_session()
        for attr in ("_cursor_id", "_hud_ctx_id", "_intro_id", "_toast_id",
                     "_glass_idle", "_hud_anim_id", "_demo_id", "_fps_id",
                     "_clusters_id", "_remote_id", "_trim_id", "_first_run_id",
                     "_warm_id", "_trace_id"):
            sid = getattr(self, attr, 0)
            if sid:
                try:
                    GLib.source_remove(sid)
                except Exception:
                    pass
                setattr(self, attr, 0)
        try:
            self.hud.stop()
        except Exception as exc:
            print("vaanam: hud stop: %s" % exc, file=sys.stderr)
        try:
            self.clusters.stop()
        except Exception as exc:
            print("vaanam: clusters stop: %s" % exc, file=sys.stderr)
        if self.voice is not None:
            try:
                self.voice.cancel()
            except Exception:
                pass
        if self.focus is not None:
            try:
                self.focus.save()
            except Exception as exc:
                print("vaanam: focus save: %s" % exc, file=sys.stderr)
        if self.focus_sound is not None:
            try:
                self.focus_sound.stop()
            except Exception as exc:
                print("vaanam: focus sound stop: %s" % exc, file=sys.stderr)
        if self._focus_tick_id:
            try:
                GLib.source_remove(self._focus_tick_id)
            except Exception:
                pass
            self._focus_tick_id = 0
        try:
            app = self.get_application()
            if app is not None and len(app.get_windows()) <= 1:
                from . import routermodel
                model = routermodel.shared()
                if model is not None:
                    model.close()
        except Exception as exc:
            print("vaanam: router close: %s" % exc, file=sys.stderr)

    def _session_path(self):
        try:
            d = os.path.dirname(self.config.path)
            if not d:
                return None
            return os.path.join(d, "session.json")
        except Exception:
            return None

    def _save_session(self):
        """Write the tab folders and the active tab index. Never raises."""
        try:
            path = self._session_path()
            if not path:
                return
            tabs = []
            for grp in self.groups:
                cwd = None
                try:
                    pane = grp.active
                    if pane is not None:
                        cwd = pane.get_cwd()
                except Exception:
                    cwd = None
                tabs.append(cwd)
            data = {"tabs": tabs, "active": int(self._active_tab)}
            d = os.path.dirname(path)
            if d:
                os.makedirs(d, exist_ok=True)
            tmp = "%s.tmp.%d" % (path, os.getpid())
            with open(tmp, "w", encoding="utf-8") as fh:
                json.dump(data, fh)
            os.replace(tmp, path)
        except Exception as exc:
            print("vaanam: save session: %s" % exc, file=sys.stderr)

    def _load_session(self):
        """Return (tabs, active) from session.json, or None."""
        try:
            path = self._session_path()
            if not path:
                return None
            with open(path, "r", encoding="utf-8") as fh:
                data = json.load(fh)
            if not isinstance(data, dict):
                return None
            tabs = data.get("tabs")
            if not isinstance(tabs, list):
                return None
            try:
                active = int(data.get("active", 0))
            except Exception:
                active = 0
            return (tabs, active)
        except Exception:
            return None

    def _trim_memory(self):
        """Give freed memory back to the system. One-shot timer callback."""
        self._trim_id = 0
        try:
            gc.collect()
        except Exception:
            pass
        try:
            platform.malloc_trim()
        except Exception:
            pass
        return False

    def _schedule_trim(self):
        if self._trim_id:
            return
        try:
            self._trim_id = GLib.timeout_add_seconds(3, self._trim_memory)
        except Exception:
            self._trim_id = 0

    def _save_size(self):
        try:
            gw = self.get_window()
            if self.is_maximized() or (gw is not None and (gw.get_state() & Gdk.WindowState.FULLSCREEN)):
                return
            child = self.get_child()
            alloc = (child or self).get_allocation()   # the child: the window itself includes the shadow margin
            w = int(alloc.width)
            h = int(alloc.height)
            if w > 200 and h > 200:
                self.config.set("window.width", w)
                self.config.set("window.height", h)
                self.config.save()
        except Exception as exc:
            print("vaanam: save size: %s" % exc, file=sys.stderr)

    # ------------------------------------------------------------------ focus

    def _focus_command(self, line, cwd):
        if self.focus is None:
            return
        try:
            self.focus.note_command(line, cwd)
        except Exception as exc:
            print("vaanam: focus command: %s" % exc, file=sys.stderr)

    def _focus_say(self, text):
        """Speak through the TTS path without opening the microphone or the orb."""
        try:
            if not text:
                return
            if self.voice is None:
                from .voice import Voice
                self.voice = Voice(self.config)
                self.voice.connect("state", self._on_voice_state)
                self.voice.connect("level", self._on_voice_level)
                self.voice.connect("transcript", self._on_voice_transcript)
                self.voice.connect("failed", self._on_voice_failed)
            self.voice.speak(str(text))
        except Exception as exc:
            print("vaanam: focus say: %s" % exc, file=sys.stderr)

    def _focus_calm_on(self):
        self._focus_calm = True
        try:
            hide = bool(self.config.get("focus.hide_hud", True))
        except Exception:
            hide = True
        if hide and self._hud_visible and not self._zen and not self._hud_auto_hidden:
            try:
                self.hud_revealer.set_reveal_child(False)
                self._focus_hud_hidden = True
            except Exception as exc:
                print("vaanam: focus hide hud: %s" % exc, file=sys.stderr)
        self._schedule_glass()

    def _focus_calm_off(self):
        self._focus_calm = False
        if self._focus_hud_hidden:
            self._focus_hud_hidden = False
            try:
                if self._hud_visible and not self._zen and not self._hud_auto_hidden:
                    self.hud_revealer.set_reveal_child(True)
            except Exception as exc:
                print("vaanam: focus show hud: %s" % exc, file=sys.stderr)
        self._schedule_glass()

    def _hud_shown(self):
        """True when the HUD is actually revealed (the same state toggle_hud drives)."""
        try:
            return bool(self.hud_revealer.get_reveal_child())
        except Exception:
            return bool(self._hud_visible)

    def _focus_ensure_tick(self):
        if self._focus_tick_id:
            return
        try:
            scale = float(self.config.get("focus.time_scale", 1.0) or 1.0)
        except (TypeError, ValueError):
            scale = 1.0
        interval = 100 if scale >= 10.0 else 1000
        try:
            self._focus_tick_id = GLib.timeout_add(interval, self._focus_tick)
        except Exception as exc:
            print("vaanam: focus tick start: %s" % exc, file=sys.stderr)
            self._focus_tick_id = 0

    def _focus_stop_tick(self):
        if self._focus_tick_id:
            try:
                GLib.source_remove(self._focus_tick_id)
            except Exception:
                pass
            self._focus_tick_id = 0

    def _focus_tick(self):
        if self.focus is None:
            self._focus_tick_id = 0
            return False
        try:
            events = self.focus.tick()
        except Exception as exc:
            print("vaanam: focus tick: %s" % exc, file=sys.stderr)
            events = []
        for name, data in events or []:
            try:
                self._focus_event(name, data)
            except Exception as exc:
                print("vaanam: focus event %s: %s" % (name, exc), file=sys.stderr)
        try:
            snap = self.focus.snapshot()
        except Exception:
            snap = None
        if snap is not None and self.focusbar is not None:
            try:
                self.focusbar.update(snap)
            except Exception as exc:
                print("vaanam: focusbar update: %s" % exc, file=sys.stderr)
        if self.focus.state == "off":
            self._focus_tick_id = 0
            return False
        return True

    def _focus_event(self, name, data):
        if name == "sprint-start":
            n = int(data.get("number", 0) or 0)
            goal = str(data.get("goal", "") or "")
            if goal:
                self.toast("Sprint %d. %s" % (n, goal))
            else:
                self.toast("Sprint %d." % n)
            self._focus_sound_start()
            try:
                self.bg.set_dim(self.config.get("dim", None))
            except Exception:
                pass
        elif name == "sprint-done":
            if self.focusbar is not None:
                try:
                    self.focusbar.celebrate()
                except Exception:
                    pass
            try:
                self.bg.ripple(0.5, 0.5, 0.5)
            except Exception:
                pass
        elif name == "break-start":
            self._focus_sound_stop()
            try:
                theme_dim = float(self._theme.dim)
            except Exception:
                theme_dim = 0.0
            try:
                self.bg.set_dim(max(0.0, theme_dim - 0.12))
            except Exception:
                pass
            msg = str(data.get("message", "") or "")
            if msg and bool(self.config.get("focus.speak", True)):
                self._focus_say(msg)
            if msg and not self._focused and bool(self.config.get("focus.notify", True)):
                self._focus_notify("Break", msg)
        elif name == "break-done":
            try:
                self.bg.set_dim(self.config.get("dim", None))
            except Exception:
                pass
            if bool(self.config.get("focus.speak", True)):
                self._focus_say("Back to work.")
            if not self._focused and bool(self.config.get("focus.notify", True)):
                self._focus_notify("Back to work", "Break is over.")
            try:
                snap = self.focus.snapshot()
                step = str(snap.get("step", "") or "")
                goal = str(snap.get("goal", "") or "")
                nxt = step or goal
            except Exception:
                nxt = ""
            if nxt:
                self.toast("Back to it: %s" % nxt)
            else:
                self.toast("Back to it.")
        elif name == "hyperfocus":
            mins = int(data.get("minutes", 0) or 0)
            text = "%d minutes without a real break. Stand up now. The code will wait." % mins
            self.toast(text)
            if self.focusbar is not None:
                try:
                    self.focusbar.flash_text(text, 8.0)
                except Exception:
                    pass
            if bool(self.config.get("focus.speak", True)):
                self._focus_say(text)
        elif name == "welcome-back":
            self.focus_where()

    def _focus_notify(self, title, body):
        try:
            n = Gio.Notification.new(str(title))
            n.set_body(str(body))
            app = self.get_application()
            if app is not None:
                app.send_notification("vaanam-focus", n)
        except Exception as exc:
            print("vaanam: focus notify: %s" % exc, file=sys.stderr)

    def _focus_sound_start(self):
        if self.focus_sound is None:
            return
        try:
            kind = str(self.config.get("focus.sound", "off") or "off")
            if kind and kind != "off":
                self.focus_sound.start(kind)
        except Exception as exc:
            print("vaanam: focus sound start: %s" % exc, file=sys.stderr)

    def _focus_sound_stop(self):
        if self.focus_sound is None:
            return
        try:
            self.focus_sound.stop()
        except Exception as exc:
            print("vaanam: focus sound stop: %s" % exc, file=sys.stderr)

    def focus_start(self, goal=None, minutes=None):
        if self.focus is None:
            return
        try:
            self.focus.start(goal, minutes)
        except Exception as exc:
            print("vaanam: focus start: %s" % exc, file=sys.stderr)
            return
        self._focus_calm_on()
        self._focus_ensure_tick()
        self._focus_sound_start()
        try:
            snap = self.focus.snapshot()
            n = int(snap.get("sprint_no", 0) or 0)
            g = str(snap.get("goal", "") or "")
        except Exception:
            n, g = 0, ""
        if g:
            self.toast("Sprint %d. %s" % (n, g))
        else:
            self.toast("Sprint %d." % n)

    def focus_stop(self):
        if self.focus is None:
            return
        try:
            snap = self.focus.snapshot()
            sprints = int(snap.get("sprints_today", 0) or 0)
            minutes = int(snap.get("minutes_today", 0) or 0)
        except Exception:
            sprints, minutes = 0, 0
        try:
            self.focus.stop()
        except Exception as exc:
            print("vaanam: focus stop: %s" % exc, file=sys.stderr)
        self._focus_calm_off()
        self._focus_sound_stop()
        self._focus_stop_tick()
        if self.focusbar is not None:
            try:
                self.focusbar.update({"state": "off"})
            except Exception:
                pass
        self.toast("%d sprints, %d minutes today." % (sprints, minutes))

    def focus_break(self):
        if self.focus is None:
            return
        try:
            state = self.focus.state
            if state == "sprint":
                self.focus.take_break()
            elif state == "break":
                self.focus.skip_break()
            elif state == "paused":
                self.focus.resume()
        except Exception as exc:
            print("vaanam: focus break: %s" % exc, file=sys.stderr)

    def focus_jot(self, text=None):
        if self.focus is None:
            return
        if text:
            try:
                path = self.focus.jot(text)
            except Exception as exc:
                print("vaanam: focus jot: %s" % exc, file=sys.stderr)
                return
            if path:
                self.toast("Parked.")
            return
        ctx = self._palette_context()
        ctx["placeholder"] = "Park the thought and get back to work\u2026"
        ctx["icon"] = "\u270e"
        ctx["text"] = ""
        ctx["hint"] = "Enter to park   Esc to cancel"
        ctx["on_submit"] = lambda t: self.focus_jot(t) if t else None
        try:
            self.palette.open("input", ctx)
        except Exception as exc:
            print("vaanam: focus jot palette: %s" % exc, file=sys.stderr)
            return
        self._palette_opened()

    def focus_goal_prompt(self):
        if self.focus is None:
            return
        ctx = self._palette_context()
        ctx["placeholder"] = "What is the ONE thing? (Enter starts a 15 minute sprint)"
        ctx["icon"] = "\u270e"
        try:
            ctx["text"] = str(self.focus.goal or "")
        except Exception:
            ctx["text"] = ""
        ctx["hint"] = "Enter to start   Esc to cancel"
        ctx["on_submit"] = lambda t: self.focus_start(t or None)
        try:
            self.palette.open("input", ctx)
        except Exception as exc:
            print("vaanam: focus goal palette: %s" % exc, file=sys.stderr)
            return
        self._palette_opened()

    def focus_where(self):
        if self.focus is None:
            return
        try:
            info = self.focus.where_was_i()
        except Exception as exc:
            print("vaanam: focus where: %s" % exc, file=sys.stderr)
            return
        parts = []
        step = str(info.get("step", "") or "")
        goal = str(info.get("goal", "") or "")
        if step:
            parts.append("You were on: %s." % step)
        elif goal:
            parts.append("You were on: %s." % goal)
        cmd = str(info.get("last_command", "") or "")
        if cmd:
            ago = int(info.get("ago_s", 0) or 0)
            mins = ago // 60
            if mins < 1:
                parts.append("Last command: %s (just now)." % cmd)
            else:
                parts.append("Last command: %s (%d min ago)." % (cmd, mins))
        line = " ".join(parts) if parts else "Nothing to go back to yet."
        if self.focusbar is not None:
            try:
                self.focusbar.flash_text(line, 8.0)
            except Exception:
                pass
        self.toast(line)

    def focus_next_step(self):
        if self.focus is None:
            return
        try:
            self.focus.check_next()
        except Exception as exc:
            print("vaanam: focus next step: %s" % exc, file=sys.stderr)
        try:
            step = self.focus.current_step()
        except Exception:
            step = None
        if step is not None:
            self.toast("Next: %s" % step[2])
        else:
            self.toast("All steps done.")
        if self.focusbar is not None:
            try:
                self.focusbar.celebrate()
            except Exception:
                pass

    def focus_breakdown(self):
        if self.focus is None:
            return
        try:
            goal = str(self.focus.goal or "").strip()
        except Exception:
            goal = ""
        if not goal:
            self.toast("SET A GOAL FIRST  \u00b7  CTRL+SHIFT+G")
            return
        try:
            ready = bool(self.ai is not None and self.ai.enabled())
        except Exception:
            ready = False
        if not ready:
            self.toast("AI IS OFF  \u00b7  SET ai.base_url IN CONFIG.JSON")
            return
        messages = [
            {
                "role": "system",
                "content": (
                    "Split the task into 3 to 5 small concrete steps for a person with ADHD. "
                    "The first step must take under two minutes. One step per line, at most "
                    "8 words per step, imperative, no numbering, no other text."
                ),
            },
            {"role": "user", "content": goal},
        ]

        def on_done(full):
            try:
                lines = []
                for raw in str(full or "").splitlines():
                    s = raw.strip()
                    if not s:
                        continue
                    while s and s[0] in "-*\u2022":
                        s = s[1:].strip()
                    if len(s) > 2 and s[0].isdigit() and s[1] in ".)":
                        s = s[2:].strip()
                    if s:
                        lines.append(s)
                if not lines:
                    self.toast("NO STEPS FROM THE MODEL")
                    return
                self.focus.set_steps(lines)
                first = lines[0]
                self.toast("%d steps. First: %s" % (len(lines), first))
            except Exception as exc:
                print("vaanam: focus breakdown done: %s" % exc, file=sys.stderr)

        def on_error(message):
            try:
                self.toast(str(message or "AI request failed"))
            except Exception:
                pass

        try:
            self.ai.stream(messages, None, on_done, on_error, max_tokens=300, temperature=0.2)
        except Exception as exc:
            print("vaanam: focus breakdown: %s" % exc, file=sys.stderr)

    def focus_sound_cycle(self):
        kinds = ("off", "brown", "pink", "rain")
        try:
            cur = str(self.config.get("focus.sound", "off") or "off")
        except Exception:
            cur = "off"
        try:
            idx = kinds.index(cur)
        except ValueError:
            idx = 0
        nxt = kinds[(idx + 1) % len(kinds)]
        try:
            self.config.set("focus.sound", nxt)
            self.config.save()
        except Exception as exc:
            print("vaanam: focus sound save: %s" % exc, file=sys.stderr)
        if nxt == "off":
            self._focus_sound_stop()
        else:
            if self.focus_sound is not None:
                try:
                    self.focus_sound.start(nxt)
                except Exception as exc:
                    print("vaanam: focus sound start: %s" % exc, file=sys.stderr)
        self.toast("NOISE \u00b7 " + nxt.upper())

    def _focus_extend(self, minutes):
        if self.focus is None:
            return
        try:
            self.focus.extend(minutes)
        except Exception as exc:
            print("vaanam: focus extend: %s" % exc, file=sys.stderr)

    def _focus_pause_resume(self):
        if self.focus is None:
            return
        try:
            if self.focus.state == "paused":
                self.focus.resume()
            elif self.focus.state == "sprint":
                self.focus.pause("user")
        except Exception as exc:
            print("vaanam: focus pause: %s" % exc, file=sys.stderr)

    def _focus_show_parking(self):
        if self.focus is None:
            return
        try:
            path = self.focus._parking_path
        except Exception:
            path = ""
        if not path or not os.path.isfile(path):
            self.toast("Nothing parked yet.")
            return
        editor = os.environ.get("EDITOR") or "nano"
        try:
            line = "%s %s\n" % (editor, shlex.quote(path))
        except Exception:
            line = "%s %s\n" % (editor, path)
        self.new_tab()
        pane = self._active_pane()
        if pane is not None:
            GLib.timeout_add(350, self._feed_pane, pane, line)

    def _focus_key_g(self):
        if self.focus is None:
            return
        try:
            state = self.focus.state
        except Exception:
            state = "off"
        if state == "off":
            self.focus_goal_prompt()
        else:
            self.open_palette("actions")

    # ------------------------------------------------------------------ demo

    def _apply_startup_options(self):
        """Apply --ssh, --clusters and --ssh-picker once the first shell is ready."""
        if self._closing:
            return False
        try:
            target = getattr(self.opts, "ssh", None)
            if target:
                self._ssh_connect(target, "here")
            if getattr(self.opts, "clusters", False):
                self.open_all_clusters()
            if getattr(self.opts, "ssh_picker", False):
                self.open_ssh()
            if getattr(self.opts, "focus", False) or getattr(self.opts, "goal", None):
                self.focus_start(getattr(self.opts, "goal", None) or None)
        except Exception as exc:
            print("vaanam: startup options: %s" % exc, file=sys.stderr)
        return False

    def _run_demo(self):
        self._demo_id = 0
        try:
            if not self._hud_visible:
                self.toggle_hud()
            group = self._active_group()
            pane = group.active if group is not None else None
            if pane is None:
                return False
            pane.feed_text("clear\n")
            pane.feed_text(
                "printf '\\n  \\033[1;38;5;121mVaanam\\033[0m  a terminal under a living sky\\n\\n'\n"
            )
            pane.feed_text("ls --color=always -la ~ | head -n 14\n")
        except Exception as exc:
            print("vaanam: demo: %s" % exc, file=sys.stderr)
        return False

    # ------------------------------------------------------------------ shot

    def screenshot(self, path):
        try:
            self.check_resize()
            child = self.get_child()
            alloc = (child or self).get_allocation()   # the child: the window itself includes the shadow margin
            w = int(alloc.width)
            h = int(alloc.height)
            if w <= 0 or h <= 0:
                print("vaanam: screenshot: empty allocation", file=sys.stderr)
                return False
            surface = cairo.ImageSurface(cairo.FORMAT_ARGB32, w, h)
            cr = cairo.Context(surface)
            child = self.get_child()
            if child is not None:
                cairoshim.draw_widget(child, cr)
            surface.write_to_png(path)
            return True
        except Exception as exc:
            print("vaanam: screenshot failed: %s" % exc, file=sys.stderr)
            return False
