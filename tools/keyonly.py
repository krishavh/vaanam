#!/usr/bin/python3
"""Keyboard-only test for the Rust Vaanam window (no pointer events).

Every action is a real key press injected through org.gnome.Mutter.RemoteDesktop
(ts_keys.Keys). The test proves that the whole window can be driven with the
keyboard and that the accessibility tree reports what happens.

No pointer event is ever sent: only NotifyKeyboardKeysym is used.
"""

import argparse
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
if HERE not in sys.path:
    sys.path.insert(0, HERE)
TERMSCORE = os.path.join(HERE, "termscore")
if TERMSCORE not in sys.path:
    sys.path.insert(0, TERMSCORE)

import a11y  # noqa: E402
from ts_keys import Keys  # noqa: E402

# Keysyms used by the test.
KEYSYMS = {
    "tab": 0xFF09,
    "return": 0xFF0D,
    "enter": 0xFF0D,
    "escape": 0xFF1B,
    "esc": 0xFF1B,
    "space": 0x20,
    "left": 0xFF51,
    "up": 0xFF52,
    "right": 0xFF53,
    "down": 0xFF54,
    "prior": 0xFF55,
    "pageup": 0xFF55,
    "next": 0xFF56,
    "pagedown": 0xFF56,
    "home": 0xFF50,
    "end": 0xFF57,
    "delete": 0xFFFF,
    "comma": 0x2C,
    "period": 0x2E,
    "control_l": 0xFFE3,
    "ctrl": 0xFFE3,
    "shift_l": 0xFFE1,
    "shift": 0xFFE1,
    "alt_l": 0xFFE9,
    "alt": 0xFFE9,
    "super_l": 0xFFEB,
    "super": 0xFFEB,
}
for _i in range(1, 13):
    KEYSYMS["f%d" % _i] = 0xFFBE + (_i - 1)

MODIFIERS = {
    "ctrl": 0xFFE3,
    "control": 0xFFE3,
    "shift": 0xFFE1,
    "alt": 0xFFE9,
    "super": 0xFFEB,
}

CONFIG = {"hud": True, "coach": False, "update_check": False, "recap": False}


class KeyPresser(Keys):
    """Keys with named keys, chords and text typing (keyboard only)."""

    def __init__(self, *args, **kwargs):
        keys_bus = os.environ.get("VAANAM_KEYS_BUS")
        if keys_bus:
            old = os.environ.get("DBUS_SESSION_BUS_ADDRESS")
            os.environ["DBUS_SESSION_BUS_ADDRESS"] = keys_bus
            try:
                super().__init__(*args, **kwargs)
            finally:
                if old is None:
                    os.environ.pop("DBUS_SESSION_BUS_ADDRESS", None)
                else:
                    os.environ["DBUS_SESSION_BUS_ADDRESS"] = old
        else:
            super().__init__(*args, **kwargs)

    def _send(self, keysym, pressed):
        self._bus.call_sync(
            self._rd_name,
            self._session_path,
            self._session_iface,
            "NotifyKeyboardKeysym",
            self._GLib.Variant("(ub)", (int(keysym), bool(pressed))),
            None,
            self._Gio.DBusCallFlags.NONE,
            -1,
            None,
        )

    def _keysym(self, name):
        low = name.strip().lower()
        if low in KEYSYMS:
            return KEYSYMS[low]
        if len(name) == 1:
            return ord(name)
        raise ValueError("unknown key %r" % name)

    def key(self, name):
        """Press and release one named key."""
        ks = self._keysym(name)
        self._send(ks, True)
        time.sleep(0.05)
        self._send(ks, False)
        time.sleep(0.12)

    def chord(self, spec):
        """Press a chord like 'ctrl+alt+1'."""
        parts = [p.strip() for p in spec.split("+") if p.strip()]
        if not parts:
            return
        mods = []
        for p in parts[:-1]:
            low = p.lower()
            if low not in MODIFIERS:
                raise ValueError("unknown modifier %r" % p)
            mods.append(MODIFIERS[low])
        ks = self._keysym(parts[-1])
        for m in mods:
            self._send(m, True)
        time.sleep(0.05)
        self._send(ks, True)
        time.sleep(0.05)
        self._send(ks, False)
        for m in reversed(mods):
            self._send(m, False)
        time.sleep(0.12)

    def text(self, value):
        """Type a string; uppercase letters use Shift with the capital keysym."""
        for ch in value:
            if ch == " ":
                self._send(0x20, True)
                time.sleep(0.05)
                self._send(0x20, False)
                time.sleep(0.12)
            elif "A" <= ch <= "Z":
                self._send(0xFFE1, True)
                time.sleep(0.05)
                self._send(ord(ch), True)
                time.sleep(0.05)
                self._send(ord(ch), False)
                self._send(0xFFE1, False)
                time.sleep(0.12)
            else:
                ks = ord(ch)
                self._send(ks, True)
                time.sleep(0.05)
                self._send(ks, False)
                time.sleep(0.12)


def _walk(node, depth=0):
    """Yield (node, depth) for every dict node; never raises."""
    if not isinstance(node, dict):
        return
    yield node, depth
    for child in a11y._node_children(node):
        try:
            for item in _walk(child, depth + 1):
                yield item
        except Exception:
            continue


def _role(node):
    return a11y._node_role(node)


def _name(node):
    return a11y._node_name(node)


def _states(node):
    return a11y._node_states(node)


def _has_state(node, state):
    return state in _states(node)


def _find_nodes(tree, role=None, name=None, name_contains=None):
    out = []
    if not isinstance(tree, dict):
        return out
    for node, _depth in _walk(tree):
        try:
            if role is not None and _role(node) != role:
                continue
            nm = _name(node)
            if name is not None and nm != name:
                continue
            if name_contains is not None and name_contains.lower() not in nm.lower():
                continue
            out.append(node)
        except Exception:
            continue
    return out


def _focused(tree):
    """Deepest focused part as (role, name); (None, None) when none."""
    best = None
    best_depth = -1
    if not isinstance(tree, dict):
        return None, None
    for node, depth in _walk(tree):
        try:
            if _has_state(node, "focused") and depth > best_depth:
                best = node
                best_depth = depth
        except Exception:
            continue
    if best is None:
        return None, None
    return _role(best), _name(best)


def _focused_node(tree):
    best = None
    best_depth = -1
    if not isinstance(tree, dict):
        return None
    for node, depth in _walk(tree):
        try:
            if _has_state(node, "focused") and depth > best_depth:
                best = node
                best_depth = depth
        except Exception:
            continue
    return best


def _ancestors_of_focused(tree):
    """Return list of ancestor nodes of the deepest focused node."""
    path = []
    best = None
    best_depth = -1
    best_path = []

    def walk(node, depth, stack):
        nonlocal best, best_depth, best_path
        if not isinstance(node, dict):
            return
        try:
            if _has_state(node, "focused") and depth > best_depth:
                best = node
                best_depth = depth
                best_path = list(stack)
        except Exception:
            pass
        stack.append(node)
        for child in a11y._node_children(node):
            try:
                walk(child, depth + 1, stack)
            except Exception:
                continue
        stack.pop()

    walk(tree, 0, [])
    return best_path


def _tab_names(tree):
    names = []
    for node in _find_nodes(tree, role="page tab"):
        try:
            names.append(_name(node))
        except Exception:
            continue
    return names


def _tab_count(tree):
    return len(_find_nodes(tree, role="page tab"))


def _terminal_count(tree):
    return len(_find_nodes(tree, role="terminal"))


def _description(node):
    """Description of an AT-SPI node; empty when it has none."""
    try:
        fn = getattr(a11y, "_node_description", None)
        if fn is not None:
            val = fn(node)
            return val if isinstance(val, str) else ""
    except Exception:
        pass
    try:
        val = node.get("description")
        return val if isinstance(val, str) else ""
    except Exception:
        return ""


def _has_dialog(tree, name):
    for node in _find_nodes(tree, role="dialog"):
        try:
            if _name(node) == name:
                return True
        except Exception:
            continue
    return False


def _read_config(tmpdir):
    path = os.path.join(tmpdir, "config.json")
    try:
        with open(path, "r", encoding="utf-8") as f:
            return json.load(f)
    except Exception:
        return None


def _profiles(cfg):
    if not isinstance(cfg, dict):
        return []
    val = cfg.get("profiles")
    return val if isinstance(val, list) else []


def _profile_named(cfg, name):
    for p in _profiles(cfg):
        if isinstance(p, dict) and p.get("name") == name:
            return p
    return None


def _keys_has(cfg, key):
    if not isinstance(cfg, dict):
        return False
    keys = cfg.get("keys")
    if isinstance(keys, dict):
        return key in keys
    if isinstance(keys, list):
        for item in keys:
            if item == key:
                return True
            if isinstance(item, dict) and key in item:
                return True
    return False


def _rules(cfg):
    if not isinstance(cfg, dict):
        return []
    val = cfg.get("colour_rules")
    return val if isinstance(val, list) else []


def _has_rule(cfg, host, colours):
    for r in _rules(cfg):
        if isinstance(r, dict) and r.get("host") == host and r.get("colours") == colours:
            return True
    return False


class Window:
    """One Vaanam window driven only by keys and the AT-SPI tree."""

    def __init__(self, bin_path, tmpdir, proc, app, Atspi):
        self.bin_path = bin_path
        self.tmpdir = tmpdir
        self.proc = proc
        self.app = app
        self.Atspi = Atspi

    def tree(self):
        try:
            if self.app is None:
                return None
            return a11y.node_of(self.app)
        except Exception:
            return None

    def focused(self):
        tree = self.tree()
        if tree is None:
            return None, None
        return _focused(tree)

    def wait_for(self, fn, seconds):
        deadline = time.monotonic() + float(seconds)
        while time.monotonic() < deadline:
            try:
                res = fn()
                if res:
                    return res
            except Exception:
                pass
            time.sleep(0.15)
        try:
            return fn()
        except Exception:
            return None

    def go_to(self, name_part, key="Tab", most=80):
        """Press key until the focused name holds name_part; return (ok, seen)."""
        seen = []
        role, name = self.focused()
        if name and name_part.lower() in name.lower():
            return True, seen
        if name:
            seen.append(name)
        for _ in range(int(most)):
            try:
                if "+" in key:
                    self.keys.chord(key)
                else:
                    self.keys.key(key)
            except Exception:
                pass
            role, name = self.focused()
            if name and name_part.lower() in name.lower():
                return True, seen
            if name:
                seen.append(name)
        return False, seen


class Runner:
    def __init__(self, args):
        self.args = args
        self.passed = 0
        self.failed = 0
        self.failures = []
        self.keys = None
        self.window = None
        self.tmpdir = None
        self.stderr_path = None
        self.stderr_file = None

    def ok(self, name):
        self.passed += 1
        print("ok %s" % name)

    def fail(self, name, what):
        self.failed += 1
        self.failures.append((name, what))
        print("FAIL %s: %s" % (name, what))

    def _stderr_tail(self):
        if not self.stderr_path:
            return []
        try:
            with open(self.stderr_path, "r", encoding="utf-8", errors="replace") as f:
                lines = [ln.rstrip("\n") for ln in f]
            return lines[-5:]
        except Exception:
            return []

    def _dump_tree(self):
        if not self.args.tree or self.window is None:
            return
        tree = self.window.tree()
        if tree is None:
            print("TREE unavailable")
            return
        a11y._print_tree(tree)

    def _print_failure_tail(self):
        tail = self._stderr_tail()
        if tail:
            print("--- window stderr (last 5) ---")
            for ln in tail:
                print(ln)

    def _start_window(self):
        self.tmpdir = tempfile.mkdtemp(prefix="vaanam-keyonly-")
        os.makedirs(os.path.join(self.tmpdir, "anchor"), exist_ok=True)
        os.makedirs(os.path.join(self.tmpdir, "data"), exist_ok=True)
        a11y._write_ssh_config(os.path.join(self.tmpdir, "sshcfg"))
        with open(os.path.join(self.tmpdir, "config.json"), "w", encoding="utf-8") as f:
            json.dump(CONFIG, f)

        env = a11y._make_env(self.tmpdir)
        env["GDK_DEBUG"] = "no-portals"
        self.stderr_path = os.path.join(self.tmpdir, "stderr.log")
        self.stderr_file = open(self.stderr_path, "w", encoding="utf-8")
        cmd = [self.args.bin_path, "--theme", "aurora"]
        proc = subprocess.Popen(
            cmd,
            stdout=subprocess.DEVNULL,
            stderr=self.stderr_file,
            env=env,
            cwd=self.tmpdir,
        )

        Atspi = a11y._import_atspi()
        Atspi.init()
        app = a11y._find_app(Atspi, proc.pid, timeout=6.0)
        if app is None:
            return proc, None, Atspi

        win = Window(self.args.bin_path, self.tmpdir, proc, app, Atspi)
        win.keys = self.keys
        return proc, win, Atspi

    def _wait_terminal_focus(self, seconds=6.0):
        if self.window is None:
            return False
        deadline = time.monotonic() + seconds
        while time.monotonic() < deadline:
            try:
                tree = self.window.tree()
                if tree is not None:
                    role, _name = _focused(tree)
                    if role == "terminal":
                        return True
            except Exception:
                pass
            time.sleep(0.15)
        return False

    def _check_terminal_focus(self):
        role, name = self.window.focused()
        return role == "terminal", role, name

    def _wait_config(self, fn, seconds=3.0):
        deadline = time.monotonic() + seconds
        while time.monotonic() < deadline:
            cfg = _read_config(self.tmpdir)
            try:
                if fn(cfg):
                    return True
            except Exception:
                pass
            time.sleep(0.15)
        cfg = _read_config(self.tmpdir)
        try:
            return bool(fn(cfg))
        except Exception:
            return False

    def _go(self, name_part, key="Tab", most=80):
        ok, seen = self.window.go_to(name_part, key=key, most=most)
        return ok, seen

    def _press(self, spec):
        if "+" in spec:
            self.keys.chord(spec)
        else:
            self.keys.key(spec)

    def _escape_until(self, cond, most=3, pause=0.3):
        for _ in range(most):
            self.keys.key("Escape")
            time.sleep(pause)
            try:
                if cond():
                    return True
            except Exception:
                pass
        return False

    def step_start_focus(self):
        ok = self._wait_terminal_focus(6.0)
        if ok:
            self.ok("start-focus")
        else:
            role, name = self.window.focused() if self.window else (None, None)
            self.fail("start-focus", "focused=%r name=%r" % (role, name))

    def step_settings_open(self):
        self.keys.chord("ctrl+comma")
        def cond():
            tree = self.window.tree()
            if tree is None:
                return False
            if not _has_dialog(tree, "Settings"):
                return False
            role, name = _focused(tree)
            return bool(name and "Search settings" in name)
        if self.window.wait_for(cond, 3.0):
            self.ok("settings-open")
        else:
            tree = self.window.tree()
            role, name = _focused(tree) if tree else (None, None)
            dlg = _has_dialog(tree, "Settings") if tree else False
            self.fail("settings-open", "dialog=%r focused=%r name=%r" % (dlg, role, name))

    def step_page_profiles(self):
        ok, seen = self._go("Profiles")
        if not ok:
            self.fail("page-profiles", "go_to Profiles failed, saw %r" % (seen[-8:],))
            return
        self.keys.key("Return")
        def cond():
            tree = self.window.tree()
            if tree is None:
                return False
            for node in _find_nodes(tree, role="heading"):
                if "profiles" in _name(node).lower():
                    return True
            for node in _find_nodes(tree, role="push button"):
                if _name(node) == "Add a profile":
                    return True
            for node in _find_nodes(tree, role="button"):
                if _name(node) == "Add a profile":
                    return True
            return False
        if self.window.wait_for(cond, 2.5):
            self.ok("page-profiles")
        else:
            tree = self.window.tree()
            role, name = _focused(tree) if tree else (None, None)
            self.fail("page-profiles", "focused=%r name=%r" % (role, name))

    def step_profile_made(self):
        ok, seen = self._go("Add a profile")
        if not ok:
            self.fail("profile-made", "go_to Add a profile failed, saw %r" % (seen[-8:],))
            return
        self.keys.key("Return")
        def name_focus():
            role, name = self.window.focused()
            return bool(name and "Name" in name)
        if not self.window.wait_for(name_focus, 2.0):
            role, name = self.window.focused()
            self.fail("profile-made", "Name field not focused: %r %r" % (role, name))
            return
        self.keys.chord("ctrl+a")
        self.keys.text("Work")
        ok, seen = self._go("Program")
        if not ok:
            self.fail("profile-made", "go_to Program failed, saw %r" % (seen[-8:],))
            return
        self.keys.text("sh -c 'echo yes >started; exec bash --norc'")
        ok, seen = self._go("Colours")
        if not ok:
            self.fail("profile-made", "go_to Colours failed, saw %r" % (seen[-8:],))
            return
        ok, seen = self._go("Program", key="shift+Tab")
        if not ok:
            self.fail("profile-made", "back to Program failed, saw %r" % (seen[-8:],))
            return
        self.keys.key("Return")
        cmd = "sh -c 'echo yes >started; exec bash --norc'"
        def cond(cfg):
            p = _profile_named(cfg, "Work")
            return bool(p and p.get("command") == cmd)
        if self._wait_config(cond, 3.0):
            self.ok("profile-made")
        else:
            cfg = _read_config(self.tmpdir)
            self.fail("profile-made", "config profiles=%r" % (_profiles(cfg),))

    def step_wrong_named(self):
        ok, seen = self._go("Add a profile")
        if not ok:
            self.fail("wrong-named", "go_to Add a profile failed, saw %r" % (seen[-8:],))
            return
        self.keys.key("Return")
        def name_focus():
            role, name = self.window.focused()
            return bool(name and "Name" in name)
        if not self.window.wait_for(name_focus, 2.0):
            role, name = self.window.focused()
            self.fail("wrong-named", "Name field not focused: %r %r" % (role, name))
            return
        self.keys.chord("ctrl+a")
        self.keys.text("Work")
        self.keys.key("Return")
        def err_focus():
            role, name = self.window.focused()
            return bool(name and "There is a profile with this name" in name)
        if not self.window.wait_for(err_focus, 2.5):
            role, name = self.window.focused()
            self.fail("wrong-named", "error not shown: %r %r" % (role, name))
            return
        cfg = _read_config(self.tmpdir)
        if len(_profiles(cfg)) != 1:
            self.fail("wrong-named", "profiles=%r" % (_profiles(cfg),))
            return
        self.keys.key("Escape")
        time.sleep(0.3)
        if self.window.proc.poll() is not None:
            self.fail("wrong-named", "window closed after Escape")
            return
        tree = self.window.tree()
        if tree is None:
            self.fail("wrong-named", "tree gone after Escape")
            return
        self.ok("wrong-named")

    def step_second_enter(self):
        made = []
        for name in ("Second", "Third"):
            ok, seen = self._go("Add a profile")
            if not ok:
                self.fail("second-enter", "go_to Add a profile failed, saw %r" % (seen[-8:],))
                return
            self.keys.key("Return")
            def name_focus():
                role, fname = self.window.focused()
                return bool(fname and "Name" in fname)
            if not self.window.wait_for(name_focus, 2.0):
                role, fname = self.window.focused()
                self.fail("second-enter", "Name field not focused: %r %r" % (role, fname))
                return
            self.keys.chord("ctrl+a")
            self.keys.text(name)
            self.keys.key("Return")
            if not self._wait_config(lambda cfg: _profile_named(cfg, name) is not None, 3.0):
                cfg = _read_config(self.tmpdir)
                self.fail("second-enter", "profile %r not saved: %r" % (name, _profiles(cfg)))
                return
            made.append(name)
            time.sleep(0.8)
            focus = self.window.focused()
            self.keys.key("Return")
            time.sleep(1.0)
            cfg = _read_config(self.tmpdir)
            expected = ["Work"] + made
            missing = [n for n in expected if _profile_named(cfg, n) is None]
            if missing:
                self.fail("second-enter", "after second Enter missing=%r focus=%r" % (missing, focus))
                return
        for name in ("Third", "Second"):
            self._close_form_if_open()
            ok, seen = self._go("Delete profile %s" % name)
            if not ok:
                self.fail("second-enter", "go_to Delete profile %s failed, saw %r" % (name, seen[-8:]))
                return
            self.keys.key("Return")
            if not self._wait_config(lambda cfg: _profile_named(cfg, name) is None, 3.0):
                cfg = _read_config(self.tmpdir)
                self.fail("second-enter", "profile %r not deleted: %r" % (name, _profiles(cfg)))
                return
        self.ok("second-enter")

    def step_profile_key(self):
        ok, seen = self._go("Key for profile Work")
        if not ok:
            self.fail("profile-key", "go_to Key for profile Work failed, saw %r" % (seen[-8:],))
            return
        self.keys.key("Return")
        time.sleep(0.2)
        self.keys.chord("ctrl+alt+1")
        if self._wait_config(lambda cfg: _keys_has(cfg, "profile:Work"), 3.0):
            self.ok("profile-key")
        else:
            cfg = _read_config(self.tmpdir)
            self.fail("profile-key", "keys=%r" % (cfg.get("keys") if isinstance(cfg, dict) else None,))

    def _focus_now(self):
        try:
            role, name = self.window.focused()
            return role, name
        except Exception:
            return None, None

    def step_rule_made(self):
        ok, seen = self._go("Add a rule")
        if not ok:
            role, name = self._focus_now()
            self.fail("rule-made", "go_to Add a rule failed, saw %r focused=%r %r" % (
                seen[-8:], role, name))
            return
        self.keys.key("Return")
        ok, seen = self._go("Pattern")
        if not ok:
            role, name = self._focus_now()
            self.fail("rule-made", "go_to Pattern failed, saw %r focused=%r %r" % (
                seen[-8:], role, name))
            return
        self.keys.text("prod*")
        ok, seen = self._go("Colours")
        if not ok:
            role, name = self._focus_now()
            self.fail("rule-made", "go_to Colours failed, saw %r focused=%r %r" % (
                seen[-8:], role, name))
            return
        self.keys.key("Return")
        time.sleep(0.4)
        self.keys.text("nord")
        time.sleep(0.6)
        self.keys.key("Down")
        time.sleep(0.2)
        self.keys.key("Return")
        time.sleep(0.5)
        role, name = self._focus_now()
        chosen = False
        tree = self.window.tree()
        if tree is not None:
            node = _focused_node(tree)
            if node is not None:
                if _name(node) == "Nord" or _description(node) == "Nord":
                    chosen = True
                else:
                    for child, _depth in _walk(node):
                        try:
                            if _role(child) == "label" and _name(child) == "Nord":
                                chosen = True
                                break
                        except Exception:
                            continue
        if not chosen:
            self.fail("rule-made", "Colours not chosen: focused=%r %r" % (role, name))
            return
        ok, seen = self._go("Save")
        if not ok:
            role, name = self._focus_now()
            self.fail("rule-made", "go_to Save failed, saw %r focused=%r %r" % (
                seen[-8:], role, name))
            return
        self.keys.key("Return")
        if self._wait_config(lambda cfg: _has_rule(cfg, "prod*", "nord"), 3.0):
            self.ok("rule-made")
        else:
            cfg = _read_config(self.tmpdir)
            self.fail("rule-made", "colour_rules=%r" % (_rules(cfg),))

    def step_settings_esc(self):
        def gone():
            tree = self.window.tree()
            if tree is None:
                return False
            if _has_dialog(tree, "Settings"):
                return False
            role, _name = _focused(tree)
            return role == "terminal"
        if self._escape_until(gone, most=3, pause=0.35):
            self.ok("settings-esc")
        else:
            tree = self.window.tree()
            role, name = _focused(tree) if tree else (None, None)
            dlg = _has_dialog(tree, "Settings") if tree else False
            self.fail("settings-esc", "dialog=%r focused=%r name=%r" % (dlg, role, name))

    def step_profile_started(self):
        self.keys.chord("ctrl+alt+1")
        started = os.path.join(self.tmpdir, "started")
        def cond():
            if not os.path.exists(started):
                return False
            tree = self.window.tree()
            if tree is None:
                return False
            if _tab_count(tree) != 2:
                return False
            role, _name = _focused(tree)
            return role == "terminal"
        if self.window.wait_for(cond, 6.0):
            self.ok("profile-started")
        else:
            tree = self.window.tree()
            role, name = _focused(tree) if tree else (None, None)
            self.fail("profile-started", "started=%r tabs=%r focused=%r name=%r" % (
                os.path.exists(started), _tab_count(tree) if tree else None, role, name))

    def step_tabs_sorted(self):
        tree = self.window.tree()
        before = _tab_names(tree) if tree else []
        self.keys.chord("ctrl+shift+Prior")
        time.sleep(0.4)
        tree = self.window.tree()
        after = _tab_names(tree) if tree else []
        role, name = _focused(tree) if tree else (None, None)
        changed = before != after
        if not changed and after:
            # chosen tab at position 1 (first) also counts as changed
            for node in _find_nodes(tree, role="page tab"):
                try:
                    if _has_state(node, "selected") and _name(node) == after[0]:
                        changed = True
                        break
                except Exception:
                    continue
        if changed and role == "terminal":
            self.ok("tabs-sorted")
        else:
            self.fail("tabs-sorted", "before=%r after=%r focused=%r name=%r" % (before, after, role, name))

    def step_pane_resized(self):
        self.keys.chord("ctrl+shift+d")
        def two_terms():
            tree = self.window.tree()
            return bool(tree and _terminal_count(tree) >= 2)
        if not self.window.wait_for(two_terms, 3.0):
            tree = self.window.tree()
            self.fail("pane-resized", "terminals=%r" % (_terminal_count(tree) if tree else None,))
            return
        def widths():
            tree = self.window.tree()
            if tree is None:
                return []
            out = []
            for node in _find_nodes(tree, role="terminal"):
                try:
                    acc = self.window.app
                    # find the accessible by walking is not available; use extents
                    # from the node if present, else query via Atspi on the node
                    ext = node.get("extents")
                    if ext:
                        out.append(ext[2])
                except Exception:
                    continue
            return out
        # Query extents through Atspi on the live accessible tree.
        def live_widths():
            try:
                Atspi = self.window.Atspi
                app = self.window.app
                out = []
                def walk(acc, depth=0):
                    if depth > 60:
                        return
                    try:
                        role = a11y._lower(acc.get_role_name())
                    except Exception:
                        role = ""
                    if role == "terminal":
                        try:
                            comp = acc.get_component_iface()
                            if comp is not None:
                                ext = comp.get_extents(Atspi.CoordType.WINDOW)
                                out.append(int(ext.width))
                        except Exception:
                            pass
                    try:
                        count = acc.get_child_count()
                    except Exception:
                        count = 0
                    for i in range(count):
                        try:
                            child = acc.get_child_at_index(i)
                            if child is not None:
                                walk(child, depth + 1)
                        except Exception:
                            continue
                walk(app)
                return out
            except Exception:
                return []
        before = live_widths()
        if len(before) < 2:
            self.fail("pane-resized", "widths before=%r" % (before,))
            return
        left_before = before[0]
        for _ in range(3):
            self.keys.chord("alt+shift+Right")
            time.sleep(0.15)
        time.sleep(0.3)
        after = live_widths()
        if len(after) >= 2 and after[0] > left_before:
            self.ok("pane-resized")
        else:
            self.fail("pane-resized", "before=%r after=%r" % (before, after))

    def step_area_top(self):
        self.keys.key("F6")
        def tab_focus():
            tree = self.window.tree()
            if tree is None:
                return False
            role, _name = _focused(tree)
            return role == "page tab"
        if not self.window.wait_for(tab_focus, 2.0):
            role, name = self.window.focused()
            self.fail("area-top", "F6 focused=%r name=%r" % (role, name))
            return
        role1, name1 = self.window.focused()
        self.keys.key("Right")
        time.sleep(0.2)
        role2, name2 = self.window.focused()
        if (role2, name2) == (role1, name1):
            self.keys.key("Tab")
            time.sleep(0.2)
            role2, name2 = self.window.focused()
        if (role2, name2) == (role1, name1):
            self.fail("area-top", "focus did not move: %r %r" % (role2, name2))
            return
        self.keys.key("Escape")
        if self.window.wait_for(lambda: self.window.focused()[0] == "terminal", 2.0):
            self.ok("area-top")
        else:
            role, name = self.window.focused()
            self.fail("area-top", "Escape focused=%r name=%r" % (role, name))

    def step_area_panel(self):
        self.keys.key("F6")
        time.sleep(0.2)
        self.keys.key("F6")
        def panel_focus():
            role, name = self.window.focused()
            return bool(name and "Side panel" in name)
        if not self.window.wait_for(panel_focus, 2.0):
            role, name = self.window.focused()
            self.fail("area-panel", "focused=%r name=%r" % (role, name))
            return
        self.keys.key("F6")
        if self.window.wait_for(lambda: self.window.focused()[0] == "terminal", 2.0):
            self.ok("area-panel")
        else:
            role, name = self.window.focused()
            self.fail("area-panel", "F6 focused=%r name=%r" % (role, name))

    def step_typing_back(self):
        self.keys.key("F6")
        time.sleep(0.2)
        self.keys.text("x")
        if not self.window.wait_for(lambda: self.window.focused()[0] == "terminal", 2.0):
            role, name = self.window.focused()
            self.fail("typing-back", "focused=%r name=%r" % (role, name))
            return
        self.keys.chord("ctrl+u")
        self.ok("typing-back")

    def step_cards(self):
        cards = [
            ("ctrl+shift+p", "Search everything"),
            ("F1", "Keyboard shortcuts"),
            ("ctrl+shift+s", "Connect with SSH"),
            ("ctrl+alt+comma", "Text colours"),
            ("ctrl+alt+period", "Start a profile"),
            ("ctrl+shift+f", "Find in the text"),
            ("ctrl+shift+l", "Star map"),
            ("ctrl+alt+o", "Kolam of the day"),
        ]
        card_roles = {"button", "push button", "toggle button", "label", "heading"}
        for chord, title in cards:
            label = "card-" + title.lower().replace(" ", "-")
            self.keys.chord(chord)
            def shown():
                tree = self.window.tree()
                if tree is None:
                    return False
                for node, _depth in _walk(tree):
                    try:
                        if _name(node) == title and _role(node) not in card_roles:
                            return True
                    except Exception as exc:
                        print("card %r walk error: %s" % (title, exc))
                        continue
                return False
            if not self.window.wait_for(shown, 2.5):
                self.fail(label, "card %r not shown" % title)
                self._escape_card()
                continue
            inside = True
            for _ in range(2):
                self.keys.key("Tab")
                time.sleep(0.15)
                tree = self.window.tree()
                if tree is None:
                    inside = False
                    break
                anc = _ancestors_of_focused(tree)
                if not any(_name(a) == title for a in anc):
                    inside = False
                    break
            if not inside:
                role, name = self.window.focused()
                self.fail(label, "focus left card: %r %r" % (role, name))
                self._escape_card()
                continue
            closed = False
            for _ in range(2):
                self.keys.key("Escape")
                time.sleep(0.25)
                tree = self.window.tree()
                if tree is None:
                    continue
                still = any(_name(n) == title and _role(n) not in card_roles
                            for n, _d in _walk(tree))
                role, fname = _focused(tree)
                if not still and role == "terminal":
                    closed = True
                    break
            if closed:
                self.ok(label)
            else:
                role, name = self.window.focused()
                self.fail(label, "not closed/focus: %r %r" % (role, name))
                self._escape_card()

    def _escape_card(self):
        for _ in range(2):
            try:
                self.keys.key("Escape")
            except Exception:
                pass
            time.sleep(0.25)

    def _close_form_if_open(self):
        try:
            tree = self.window.tree()
        except Exception:
            return
        if tree is None:
            return
        for node, _depth in _walk(tree):
            try:
                if _name(node) in ("Save the profile", "Save the rule"):
                    self.keys.key("Escape")
                    time.sleep(0.3)
                    return
            except Exception:
                continue

    def run(self):
        wd = os.environ.get("WAYLAND_DISPLAY", "")
        if not os.path.basename(wd).startswith("vaanam-test"):
            print("keyonly: WAYLAND_DISPLAY must start with 'vaanam-test'", file=sys.stderr)
            return 2

        if self.args.bin_path:
            bin_path = self.args.bin_path
        else:
            repo = os.path.dirname(HERE)
            bin_path = os.path.join(repo, "rust", "app", "target", "release", "vaanam-rs")
        self.args.bin_path = bin_path
        if not os.path.isfile(bin_path) or not os.access(bin_path, os.X_OK):
            print("keyonly: cannot run %s" % bin_path, file=sys.stderr)
            return 2

        try:
            self.keys = KeyPresser()
        except Exception as exc:
            print("keyonly: cannot open RemoteDesktop: %s" % exc, file=sys.stderr)
            return 2

        try:
            # GNOME starts in its overview; two Escape presses leave it.
            self.keys.key("Escape")
            time.sleep(0.3)
            self.keys.key("Escape")
            time.sleep(0.5)

            proc, win, _Atspi = self._start_window()
            self.window = win
            if win is None:
                self.fail("start-focus", "window did not appear")
                self._print_failure_tail()
                self._dump_tree()
                return 1

            steps = [
                self.step_start_focus,
                self.step_settings_open,
                self.step_page_profiles,
                self.step_profile_made,
                self.step_wrong_named,
                self.step_second_enter,
                self.step_profile_key,
                self.step_rule_made,
                self.step_settings_esc,
                self.step_profile_started,
                self.step_tabs_sorted,
                self.step_pane_resized,
                self.step_area_top,
                self.step_area_panel,
                self.step_typing_back,
                self.step_cards,
            ]
            for step in steps:
                before_failed = self.failed
                try:
                    step()
                except Exception as exc:
                    self.fail(step.__name__, "exception: %s" % exc)
                if self.failed > before_failed:
                    self._close_form_if_open()
                if self.failed and self.args.tree:
                    self._dump_tree()
        finally:
            if self.window is not None:
                a11y._stop_process(self.window.proc)
            if self.stderr_file is not None:
                try:
                    self.stderr_file.close()
                except Exception:
                    pass
            if self.failed:
                self._print_failure_tail()
            if self.tmpdir:
                shutil.rmtree(self.tmpdir, ignore_errors=True)
            if self.keys is not None:
                try:
                    self.keys.close()
                except Exception:
                    pass

        print("RESULT keyonly: %d passed, %d failed" % (self.passed, self.failed))
        return 1 if self.failed else 0


def main(argv=None):
    parser = argparse.ArgumentParser(add_help=True)
    parser.add_argument("--bin", dest="bin_path", default=None)
    parser.add_argument("--tree", action="store_true")
    args = parser.parse_args(argv)
    old_args = list(sys.argv[1:]) if argv is None else list(argv)
    a11y.private_bus(old_args, os.path.abspath(__file__))
    return Runner(args).run()


if __name__ == "__main__":
    sys.exit(main())
