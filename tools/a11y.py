#!/usr/bin/python3
"""Accessibility audit tool for the Rust Vaanam window (AT-SPI)."""

import argparse
import json
import os
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import time

PROFILES_CONFIG = {
    "profiles": [{"name": "Work", "colours": "nord"},
                 {"name": "Logs", "command": "sleep 30"}],
    "colour_rules": [{"host": "prod*", "colours": "nord"}],
}

# (name, steps, config or None, env or None)
CARDS = [
    ("window", "", None, None),
    ("tabs", "newtab;wait:300;newtab;wait:300;keys:false;press:Enter;wait:400;tabs:rename:work", None, None),
    ("toprow", "newtab;wait:300;act:next-area;wait:200", None, None),
    ("panes", "act:split-right;wait:600", None, None),
    ("shortcuts", "shortcuts", None, None),
    ("settings-look", "act:settings;wait:400;settings:page:look", None, None),
    ("settings-text", "act:settings;wait:400;settings:page:text", None, None),
    ("settings-helpers", "act:settings;wait:400;settings:page:helpers", None, None),
    ("settings-keys", "act:settings;wait:400;settings:page:keys", None, None),
    ("settings-profiles", "act:settings;wait:400;settings:page:profiles", PROFILES_CONFIG, None),
    ("prof-form", "act:settings;wait:400;settings:page:profiles;wait:200;prof:add", PROFILES_CONFIG, None),
    ("rule-form", "act:settings;wait:400;settings:page:profiles;wait:200;rule:add", PROFILES_CONFIG, None),
    ("settings-window", "act:settings;wait:400;settings:page:window", None, None),
    ("settings-privacy", "act:settings;wait:400;settings:page:privacy", None, None),
    ("palette", "act:palette;wait:300;bar:split", None, None),
    ("find", "keys:echo needle;press:Enter;wait:300;find:needle", None, None),
    ("ask", "ask:list files", None, None),
    ("ssh", "ssh", None, None),
    ("colours", "act:colours", None, None),
    ("profiles", "act:profiles",
     {"profiles": [{"name": "Work", "colours": "nord"},
                   {"name": "Logs", "command": "sleep 30"}]}, None),
    ("complete", "keys:cd /usr/;wait:300;act:complete;wait:600", None, None),
    ("lens", "keys:df;press:Enter;wait:700;act:lens", None, None),
    ("stars", "keys:echo one;press:Enter;wait:400;act:starmap", None, {"VAANAM_TEST_STARS": "1"}),
    ("kolam", "act:kolam-day;wait:600", None, None),
    ("peek", "peek:/etc/hostname", None, None),
    ("grab", "keys:echo /etc/hosts;press:Enter;wait:400;act:grab", None, None),
    ("focus", "act:focus-start-15;wait:800", None, None),
    ("break", "act:focus-start-15;wait:800;act:focus-break;wait:800", None, None),
    ("jot", "act:focus-start-15;wait:800;act:focus-jot", None, None),
    ("toast", "act:zen;wait:200", None, None),
    ("copymode", "keys:echo one;press:Enter;wait:300;act:copy-mode", None, None),
    ("workspace-name", "act:save-workspace", None, None),
    ("session-log", "act:session-log", None, None),
]

INTERACTIVE_ROLES = {
    "button", "push button", "toggle button", "check box", "switch",
    "radio button", "menu item", "list item", "page tab", "tab",
    "combo box", "entry", "text entry", "search box", "slider",
    "spin button", "link", "table cell",
}

NAME_REQUIRED_ROLES = INTERACTIVE_ROLES | {
    "page tab list", "list", "list box", "dialog", "alert",
}

NO_ROLE_TREE = {
    "panel", "filler", "unknown", "grouping", "invalid",
    "image", "drawing area", "",
}

NO_ROLE_CLICK = {"generic", "none", "presentation", "group"}

FOCUSABLE_EXEMPT = {"scroll pane", "viewport"}

LOG_MARKERS = ("Gtk-CRITICAL", "Gtk-WARNING", "panicked")


def _lower(value):
    return (value or "").strip().lower()


def _has_alnum(text):
    return any(ch.isalnum() for ch in text)


def _attr_get(attrs, key):
    if not isinstance(attrs, dict):
        return None
    if key in attrs:
        return attrs.get(key)
    low = key.lower()
    for k, v in attrs.items():
        if isinstance(k, str) and k.lower() == low:
            return v
    return None


def _node_name(node):
    return (node.get("name") or "")


def _node_role(node):
    return _lower(node.get("role"))


def _node_states(node):
    states = node.get("states")
    if isinstance(states, set):
        return states
    if isinstance(states, (list, tuple)):
        return set(states)
    return set()


def _node_children(node):
    children = node.get("children")
    if isinstance(children, list):
        return children
    return []


def _needs_name(node, parent_role=None):
    role = _node_role(node)
    states = _node_states(node)
    if role == "list" and parent_role in ("tree table", "table"):
        return False
    if role in NAME_REQUIRED_ROLES:
        return True
    if "focusable" in states and role not in FOCUSABLE_EXEMPT:
        return True
    return False


def _name_is_missing(node, parent_role=None):
    if not _needs_name(node, parent_role):
        return False
    role = _node_role(node)
    name = _node_name(node).strip()
    if not name:
        return True
    if role not in ("label", "table cell") and not _has_alnum(name):
        return True
    return False


def _has_focusable_descendant(node):
    for child in _node_children(node):
        if not isinstance(child, dict):
            continue
        if "focusable" in _node_states(child):
            return True
        if _has_focusable_descendant(child):
            return True
    return False


def _has_named_focusable_interactive_ancestor(ancestors):
    for anc in ancestors:
        if (_node_role(anc) in INTERACTIVE_ROLES
                and "focusable" in _node_states(anc)
                and _node_name(anc).strip()):
            return True
    return False


def _has_focusable_interactive_ancestor(ancestors):
    for anc in ancestors:
        if _node_role(anc) in INTERACTIVE_ROLES and "focusable" in _node_states(anc):
            return True
    return False


def _has_named_interactive_ancestor(ancestors):
    for anc in ancestors:
        if _node_role(anc) in INTERACTIVE_ROLES and _node_name(anc).strip():
            return True
    return False


def _has_keyshortcuts(node):
    attrs = node.get("attrs")
    val = _attr_get(attrs, "keyshortcuts")
    return isinstance(val, str) and bool(val.strip())


def problems(tree):
    """Return sorted/deduped (kind, role, name, path) rows for a plain dict tree."""
    rows = []
    seen = set()

    def walk(node, ancestors):
        if not isinstance(node, dict):
            return
        role = _node_role(node)
        name = _node_name(node)
        states = _node_states(node)
        path = " > ".join(_node_role(a) for a in ancestors)

        if "showing" in states:
            inside_named_button = ("focusable" in states
                                   and _has_named_focusable_interactive_ancestor(ancestors))
            parent_role = _node_role(ancestors[-1]) if ancestors else None

            if not inside_named_button and _name_is_missing(node, parent_role):
                row = ("no name", role, name, path)
                if row not in seen:
                    seen.add(row)
                    rows.append(row)

            if (not inside_named_button
                    and "focusable" in states and role in NO_ROLE_TREE):
                row = ("no role", role, name, path)
                if row not in seen:
                    seen.add(row)
                    rows.append(row)

            if (role in INTERACTIVE_ROLES
                    and "focusable" not in states
                    and "selectable" not in states
                    and not _has_focusable_interactive_ancestor(ancestors)
                    and not _has_keyshortcuts(node)
                    and not _has_focusable_descendant(node)):
                row = ("no way", role, name, path)
                if row not in seen:
                    seen.add(row)
                    rows.append(row)

            if (role == "image"
                    and not name.strip()
                    and not _has_named_interactive_ancestor(ancestors)):
                row = ("silent picture", role, name, path)
                if row not in seen:
                    seen.add(row)
                    rows.append(row)

        ancestors.append(node)
        for child in _node_children(node):
            walk(child, ancestors)
        ancestors.pop()

    walk(tree, [])
    return rows


def click_problems(lines):
    """Parse A11Y click lines into (kind, role, name, path) rows."""
    rows = []
    seen = set()
    for raw in lines:
        if not isinstance(raw, str):
            continue
        line = raw.strip()
        if not line.startswith("A11Y click "):
            continue
        tokens = line.split()
        what = None
        role = None
        reach = "yes"
        for tok in tokens:
            if tok.startswith("what="):
                what = tok[5:]
            elif tok.startswith("role="):
                role = tok[5:].lower()
            elif tok.startswith("reach="):
                reach = tok[6:].lower()
        if role is None or what is None:
            continue
        if what == "background" or role in ("window", "application", "gtkwindowhandle"):
            continue
        if role in NO_ROLE_CLICK:
            row = ("no role", role, what, "click")
            if row not in seen:
                seen.add(row)
                rows.append(row)
        if reach == "no":
            row = ("no way", role, what, "click")
            if row not in seen:
                seen.add(row)
                rows.append(row)
    return rows


def log_problems(lines):
    """Return ("log", text) rows for critical/warning/panic lines."""
    rows = []
    seen = set()
    for raw in lines:
        if not isinstance(raw, str):
            continue
        line = raw.strip()
        if not line:
            continue
        if not any(marker in line for marker in LOG_MARKERS):
            continue
        row = ("log", line[:160])
        if row not in seen:
            seen.add(row)
            rows.append(row)
    return rows


def node_of(acc, depth=0):
    """Convert an Atspi accessible into a plain dict tree."""
    if depth > 60:
        return {
            "role": "", "name": "", "description": "",
            "states": set(), "attrs": {}, "value": None, "children": [],
        }
    role = ""
    name = ""
    description = ""
    states = set()
    attrs = {}
    value = None
    children = []

    try:
        role = _lower(acc.get_role_name())
    except Exception:
        pass
    try:
        name = acc.get_name() or ""
    except Exception:
        pass
    try:
        description = acc.get_description() or ""
    except Exception:
        pass
    try:
        state_set = acc.get_state_set()
        if state_set is not None:
            for st in state_set.get_states():
                nick = getattr(st, "value_nick", None)
                if nick:
                    states.add(str(nick).lower())
    except Exception:
        pass
    try:
        raw_attrs = acc.get_attributes()
        if isinstance(raw_attrs, dict):
            attrs = dict(raw_attrs)
    except Exception:
        pass
    try:
        iface = acc.get_value_iface()
        if iface is not None:
            value = iface.get_current_value()
    except Exception:
        pass
    try:
        count = acc.get_child_count()
        for i in range(count):
            try:
                child = acc.get_child_at_index(i)
                if child is not None:
                    children.append(node_of(child, depth + 1))
            except Exception:
                continue
    except Exception:
        pass

    return {
        "role": role,
        "name": name,
        "description": description,
        "states": states,
        "attrs": attrs,
        "value": value,
        "children": children,
    }


def private_bus(argv_tail, script):
    """Re-run script under a private D-Bus session bus; exit with its code."""
    if os.environ.get("VAANAM_A11Y_BUS") or not shutil.which("dbus-run-session"):
        return
    wd = os.environ.get("WAYLAND_DISPLAY", "")
    if not os.path.basename(wd).startswith("vaanam-test"):
        print("a11y: WAYLAND_DISPLAY must start with 'vaanam-test'", file=sys.stderr)
        sys.exit(2)
    try:
        terms_dir = os.path.join(os.path.dirname(os.path.abspath(__file__)), "termscore")
        if terms_dir not in sys.path:
            sys.path.insert(0, terms_dir)
        import ts_pipe
        ts_pipe.need()
    except Exception:
        pass
    run_dir = tempfile.mkdtemp(prefix="vaanam-a11y-run-")
    try:
        os.chmod(run_dir, 0o700)
    except Exception:
        pass
    old_runtime = os.environ.get("XDG_RUNTIME_DIR", "")
    if not os.path.isabs(wd):
        wd = os.path.join(old_runtime, wd)
    env = os.environ.copy()
    env["VAANAM_A11Y_BUS"] = "1"
    env["VAANAM_A11Y_RUN"] = run_dir
    env["VAANAM_KEYS_BUS"] = env.get("DBUS_SESSION_BUS_ADDRESS", "")
    env["WAYLAND_DISPLAY"] = wd
    env["XDG_RUNTIME_DIR"] = run_dir
    env.pop("AT_SPI_BUS_ADDRESS", None)
    cmd = ["dbus-run-session", "--", sys.executable, "-B", script] + list(argv_tail)
    code = 2
    try:
        res = subprocess.run(cmd, env=env)
        code = res.returncode
    except Exception as exc:
        print(f"a11y: cannot start dbus-run-session: {exc}", file=sys.stderr)
    finally:
        shutil.rmtree(run_dir, ignore_errors=True)
    sys.exit(code)


def _import_atspi():
    import gi
    gi.require_version("Atspi", "2.0")
    from gi.repository import Atspi
    return Atspi


def _find_app(Atspi, pid, timeout=8.0):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        try:
            desktop = Atspi.get_desktop(0)
            if desktop is not None:
                count = desktop.get_child_count()
                for i in range(count):
                    try:
                        child = desktop.get_child_at_index(i)
                        if child is not None and child.get_process_id() == pid:
                            return child
                    except Exception:
                        continue
        except Exception:
            pass
        time.sleep(0.2)
    return None


def _print_tree(node, indent=0):
    if not isinstance(node, dict):
        return
    role = _node_role(node)
    name = _node_name(node)
    desc = node.get("description") or ""
    states = _node_states(node)
    wanted = ("focusable", "focused", "selected", "checked",
              "pressed", "expanded", "showing")
    st = ",".join(s for s in wanted if s in states)
    line = "  " * indent + f"{role} name={name!r} desc={desc!r} states=[{st}]"
    val = node.get("value")
    if val is not None:
        line += f" value={val!r}"
    print(line, flush=True)
    for child in _node_children(node):
        _print_tree(child, indent + 1)


def _write_ssh_config(path):
    with open(path, "w", encoding="utf-8") as f:
        f.write("Host alpha\n")
        f.write("    HostName 192.0.2.1\n")
        f.write("Host beta\n")
        f.write("    HostName beta.example.org\n")


def _make_env(tmpdir, extra_env=None):
    env = os.environ.copy()
    env["HOME"] = tmpdir
    env["VAANAM_CONFIG_DIR"] = tmpdir
    env["XDG_DATA_HOME"] = os.path.join(tmpdir, "data")
    env["VAANAM_ANCHOR_DIR"] = os.path.join(tmpdir, "anchor")
    env["SHELL"] = "/bin/bash"
    env["VAANAM_SSH_CONFIG"] = os.path.join(tmpdir, "sshcfg")
    env["GDK_DEBUG"] = "no-portals"
    if extra_env:
        for k, v in extra_env.items():
            env[str(k)] = str(v)
    return env


def _stop_process(proc):
    if proc is None:
        return
    try:
        if proc.poll() is None:
            proc.terminate()
            try:
                proc.wait(timeout=5)
            except subprocess.TimeoutExpired:
                proc.kill()
                try:
                    proc.wait(timeout=2)
                except Exception:
                    pass
    except Exception:
        pass


def _run_card(bin_path, card, tmpdir, mac=False, tree_mode=False):
    name, steps, config, extra_env = card
    if config is not None:
        cfg_path = os.path.join(tmpdir, "config.json")
        with open(cfg_path, "w", encoding="utf-8") as f:
            json.dump(config, f)

    env = _make_env(tmpdir, extra_env)
    if mac:
        env["VAANAM_TEST_OS"] = "macos"

    parts = ["wait:1500", steps, "wait:900", "a11y?", "wait:12000", "quit"]
    script = ";".join(p for p in parts if p)
    cmd = [bin_path, "--theme", "aurora", "--script", script]

    lines = []
    end_event = threading.Event()
    saw_end = [False]
    proc = None
    try:
        proc = subprocess.Popen(
            cmd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
            text=True, bufsize=1, env=env, cwd=tmpdir,
        )
    except Exception as exc:
        print(f"PROBLEM {name}: cannot start window: {exc}", flush=True)
        return None, [], True

    def reader():
        try:
            for line in proc.stdout:
                s = line.rstrip("\n")
                lines.append(s)
                stripped = s.strip()
                if stripped == "A11Y END":
                    saw_end[0] = True
                    end_event.set()
                elif stripped == "SCRIPT bad step a11y?":
                    end_event.set()
        except Exception:
            pass

    th = threading.Thread(target=reader, daemon=True)
    th.start()

    end_event.wait(timeout=15.0)
    no_end = not saw_end[0]

    tree = None
    app = None
    try:
        Atspi = _import_atspi()
        Atspi.init()
        app = _find_app(Atspi, proc.pid, timeout=8.0)
        if app is not None:
            tree = node_of(app)
    except Exception as exc:
        print(f"note {name}: AT-SPI read failed: {exc}", file=sys.stderr)

    _stop_process(proc)
    try:
        th.join(timeout=2.0)
    except Exception:
        pass

    if no_end:
        print(f"note {name}: no A11Y END line", file=sys.stderr)

    if tree is None:
        last = lines[-1] if lines else ""
        print(f"PROBLEM {name}: the window ended (rc={proc.returncode if proc else '?'}) {last}",
              flush=True)
        return None, lines, True

    return tree, lines, False


def _count_parts(node):
    if not isinstance(node, dict):
        return 0
    total = 1
    for child in _node_children(node):
        total += _count_parts(child)
    return total


def _dedupe_rows(rows):
    out = []
    seen = set()
    for row in rows:
        if row not in seen:
            seen.add(row)
            out.append(row)
    return out


def _print_problem(card, row):
    if len(row) == 2:
        kind, text = row
        print(f"PROBLEM {card}: {kind}: {text}")
        return
    kind, role, name, path = row
    label = role
    if name:
        shown = name[:40].replace("\\", "\\\\").replace('"', '\\"')
        label = f'{role} "{shown}"'
    if path:
        print(f"PROBLEM {card}: {kind}: {label} in {path}", flush=True)
    else:
        print(f"PROBLEM {card}: {kind}: {label}", flush=True)


def _self_test():
    checks = []

    def check(cond):
        ok = bool(cond)
        checks.append(ok)
        if not ok:
            print(f"FAIL check {len(checks)}")

    # 1. empty button name
    t = {"role": "push button", "name": "", "states": {"showing", "focusable"}, "children": []}
    check(problems(t) == [("no name", "push button", "", "")])

    # 2. named button ok
    t = {"role": "push button", "name": "Save", "states": {"showing", "focusable"}, "children": []}
    check(problems(t) == [])

    # 3. sign-only button name
    t = {"role": "button", "name": "+", "states": {"showing", "focusable"}, "children": []}
    check(problems(t) == [("no name", "button", "+", "")])

    # 4. label sign-only is allowed
    t = {"role": "label", "name": "...", "states": {"showing"}, "children": []}
    check(problems(t) == [])

    # 5. focusable panel has no role
    t = {"role": "panel", "name": "x", "states": {"showing", "focusable"}, "children": []}
    check(("no role", "panel", "x", "") in problems(t))

    # 6. non-showing ignored
    t = {"role": "button", "name": "", "states": set(), "children": []}
    check(problems(t) == [])

    # 7. no way for unfocusable button without shortcut
    t = {"role": "button", "name": "Go", "states": {"showing"}, "children": []}
    check(problems(t) == [("no way", "button", "Go", "")])

    # 8. keyshortcuts prevents no way
    t = {"role": "button", "name": "Go", "states": {"showing"},
         "attrs": {"keyshortcuts": "Ctrl+G"}, "children": []}
    check(problems(t) == [])

    # 9. selectable prevents no way
    t = {"role": "list item", "name": "One", "states": {"showing", "selectable"}, "children": []}
    check(problems(t) == [])

    # 10. focusable interactive ancestor prevents no way
    t = {"role": "combo box", "name": "L", "states": {"showing", "focusable"}, "children": [
        {"role": "list item", "name": "One", "states": {"showing"}, "children": []}
    ]}
    check(problems(t) == [])

    # 11. silent picture
    t = {"role": "image", "name": "", "states": {"showing"}, "children": []}
    check(problems(t) == [("silent picture", "image", "", "")])

    # 12. named interactive ancestor silences picture
    t = {"role": "button", "name": "Pic", "states": {"showing", "focusable"}, "children": [
        {"role": "image", "name": "", "states": {"showing"}, "children": []}
    ]}
    check(problems(t) == [])

    # 13. click no role
    rows = click_problems(["A11Y click what=div role=generic reach=yes x=0 y=0 w=1 h=1"])
    check(rows == [("no role", "generic", "div", "click")])

    # 14. click no way
    rows = click_problems(["A11Y click what=span role=button reach=no x=0 y=0 w=1 h=1"])
    check(rows == [("no way", "button", "span", "click")])

    # 15. dedupe
    rows = click_problems([
        "A11Y click what=div role=generic reach=yes x=0 y=0 w=1 h=1",
        "A11Y click what=div role=generic reach=yes x=0 y=0 w=1 h=1",
    ])
    check(len(rows) == 1)

    # 15b. background and window chrome are not parts to press
    rows = click_problems([
        "A11Y click what=background role=window reach=no x=0 y=0 w=1 h=1",
        "A11Y click what=titlebar role=GtkWindowHandle reach=no x=0 y=0 w=1 h=1",
        "A11Y click what=app role=application reach=no x=0 y=0 w=1 h=1",
    ])
    check(rows == [])

    # 16. path is ancestor roles
    t = {"role": "frame", "name": "F", "states": {"showing"}, "children": [
        {"role": "panel", "name": "P", "states": {"showing"}, "children": [
            {"role": "button", "name": "", "states": {"showing", "focusable"}, "children": []}
        ]}
    ]}
    check(("no name", "button", "", "frame > panel") in problems(t))

    # 17. log lines are problems, deduped
    rows = log_problems([
        "Gtk-CRITICAL: foo",
        "Gtk-CRITICAL: foo",
        "Gtk-WARNING: bar",
        "panicked at 'x'",
        "plain line",
    ])
    check(rows == [("log", "Gtk-CRITICAL: foo"),
                   ("log", "Gtk-WARNING: bar"),
                   ("log", "panicked at 'x'")])

    # 18. log line cut at 160 characters
    rows = log_problems(["Gtk-CRITICAL: " + "x" * 300])
    check(len(rows) == 1 and len(rows[0][1]) == 160)

    # 19. focusable descendant makes an interactive part reachable
    t = {"role": "combo box", "name": "L", "states": {"showing"}, "children": [
        {"role": "toggle button", "name": "L", "states": {"showing", "focusable"}, "children": []}
    ]}
    check(problems(t) == [])

    # 20. focusable part inside a named focusable interactive part is content
    t = {"role": "push button", "name": "L", "states": {"showing", "focusable"}, "children": [
        {"role": "panel", "name": "", "states": {"showing", "focusable"}, "children": []}
    ]}
    check(problems(t) == [])

    # 21. table cell name is data, signs are allowed
    t = {"role": "table cell", "name": "/", "states": {"showing", "focusable"}, "children": []}
    check(problems(t) == [])

    # 22. list directly inside a tree table needs no name
    t = {"role": "tree table", "name": "Files", "states": {"showing"}, "children": [
        {"role": "list", "name": "", "states": {"showing"}, "children": []}
    ]}
    check(problems(t) == [])

    passed = sum(1 for c in checks if c)
    print(f"SELFTEST a11y {passed}/{len(checks)}")
    return 0 if passed == len(checks) else 1


def main(argv=None):
    parser = argparse.ArgumentParser(add_help=True)
    parser.add_argument("--only", default=None)
    parser.add_argument("--tree", default=None)
    parser.add_argument("--bin", dest="bin_path", default=None)
    parser.add_argument("--list", action="store_true")
    parser.add_argument("--mac", action="store_true")
    parser.add_argument("--self-test", action="store_true")
    args = parser.parse_args(argv)

    if args.self_test:
        return _self_test()

    if args.list:
        for name, _steps, _cfg, _env in CARDS:
            print(name, flush=True)
        return 0

    wd = os.environ.get("WAYLAND_DISPLAY", "")
    if not os.path.basename(wd).startswith("vaanam-test"):
        print("a11y: WAYLAND_DISPLAY must start with 'vaanam-test'", file=sys.stderr)
        return 2

    old_args = list(sys.argv[1:]) if argv is None else list(argv)
    private_bus(old_args, os.path.abspath(__file__))

    if args.bin_path:
        bin_path = args.bin_path
    else:
        here = os.path.dirname(os.path.abspath(__file__))
        repo = os.path.dirname(here)
        bin_path = os.path.join(repo, "rust", "app", "target", "release", "vaanam-rs")

    if not os.path.isfile(bin_path) or not os.access(bin_path, os.X_OK):
        print(f"a11y: cannot run {bin_path}", file=sys.stderr)
        return 2

    card_map = {c[0]: c for c in CARDS}
    if args.tree:
        if args.tree not in card_map:
            print(f"a11y: unknown card {args.tree}", file=sys.stderr)
            return 2
        selected = [card_map[args.tree]]
        tree_mode = True
    elif args.only:
        names = [n.strip() for n in args.only.split(",") if n.strip()]
        selected = []
        for n in names:
            if n not in card_map:
                print(f"a11y: unknown card {n}", file=sys.stderr)
                return 2
            selected.append(card_map[n])
        tree_mode = False
    else:
        selected = list(CARDS)
        tree_mode = False

    total_problems = 0
    cards_run = 0

    for card in selected:
        name = card[0]
        tmpdir = tempfile.mkdtemp(prefix="vaanam-a11y-")
        try:
            os.makedirs(os.path.join(tmpdir, "anchor"), exist_ok=True)
            os.makedirs(os.path.join(tmpdir, "data"), exist_ok=True)
            _write_ssh_config(os.path.join(tmpdir, "sshcfg"))

            tree, lines, failed = _run_card(
                bin_path, card, tmpdir, mac=args.mac, tree_mode=tree_mode
            )
            cards_run += 1
            if failed:
                total_problems += 1
                continue

            if tree_mode:
                _print_tree(tree)
                continue

            rows = problems(tree)
            rows.extend(click_problems(lines))
            rows.extend(log_problems(lines))
            rows = _dedupe_rows(rows)

            parts = _count_parts(tree)
            print(f"A11Y {name}: {parts} parts, {len(rows)} problems", flush=True)
            for row in rows:
                _print_problem(name, row)
            total_problems += len(rows)
        finally:
            shutil.rmtree(tmpdir, ignore_errors=True)

    if not tree_mode:
        print(f"RESULT a11y: {cards_run} cards, {total_problems} problems", flush=True)
    return 1 if total_problems else 0


if __name__ == "__main__":
    sys.exit(main())
