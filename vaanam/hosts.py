"""SSH host discovery, recent hosts, and process helpers (pure Python, no GTK)."""

import collections
import colorsys
import glob
import hashlib
import json
import os
import re
import shlex

from . import platform as _platform

Host = collections.namedtuple("Host", "alias hostname user port source")

_LINE_RE = re.compile(r"^([^\s=]+)(?:\s*=\s*|\s+|$)(.*)$")
_MAX_INCLUDE_DEPTH = 5
_MAX_RECENT = 20

_SSH_VALUE_OPTS = set(
    "-B -b -c -D -E -e -F -I -i -J -L -l -m -O -o -p -Q -R -S -W -w".split()
)
_SSH_NAMES = {"ssh", "mosh", "sftp", "autossh", "et"}


def _ssh_dir():
    return os.path.join(os.path.expanduser("~"), ".ssh")


def _parse_file(path, depth, seen, out, explicit=False):
    """Parse one ssh config file, appending [alias, hostname, user, port, assigned] entries."""
    try:
        rp = os.path.realpath(path)
    except Exception:
        return
    if rp in seen:
        return
    seen.add(rp)
    try:
        with open(path, "r", encoding="utf-8", errors="replace") as f:
            lines = f.read().splitlines()
    except Exception:
        return

    current = []      # entries created by the current Host block
    in_match = False

    for raw in lines:
        line = raw.strip()
        if not line or line.startswith("#"):
            continue
        m = _LINE_RE.match(line)
        if not m:
            continue
        key = m.group(1).lower()
        args = m.group(2).strip()

        if key == "host":
            in_match = False
            current = []
            for alias in args.split():
                if not alias or alias.startswith("!") or "*" in alias or "?" in alias:
                    continue
                if any(e[0] == alias for e in out):
                    continue
                entry = [alias, alias, "", 22, set()]
                out.append(entry)
                current.append(entry)
        elif key == "match":
            in_match = True
            current = []
        elif key == "include":
            if depth >= _MAX_INCLUDE_DEPTH:
                continue
            if explicit:
                base = os.path.dirname(os.path.abspath(path))
            else:
                base = _ssh_dir()
            for pat in args.split():
                p = os.path.expanduser(pat)
                if not os.path.isabs(p):
                    p = os.path.join(base, p)
                try:
                    matches = sorted(glob.glob(p))
                except Exception:
                    matches = []
                for fp in matches:
                    _parse_file(fp, depth + 1, seen, out, explicit)
        elif in_match or not current:
            continue
        elif key == "hostname":
            if args:
                for e in current:
                    if "hostname" not in e[4]:
                        e[1] = args
                        e[4].add("hostname")
        elif key == "user":
            if args:
                for e in current:
                    if "user" not in e[4]:
                        e[2] = args
                        e[4].add("user")
        elif key == "port":
            try:
                port = int(args)
            except Exception:
                continue
            if 0 < port < 65536:
                for e in current:
                    if "port" not in e[4]:
                        e[3] = port
                        e[4].add("port")


def load_hosts(path=None):
    """Parse ~/.ssh/config (or `path`) and return Host entries in file order."""
    try:
        explicit = path is not None
        if path is None:
            path = os.path.join(_ssh_dir(), "config")
        out = []
        _parse_file(path, 0, set(), out, explicit)
        return [Host(e[0], e[1], e[2], e[3], "config") for e in out]
    except Exception:
        return []


def _recent_path():
    base = os.environ.get("XDG_CONFIG_HOME") or os.path.expanduser("~/.config")
    return os.path.join(base, "vaanam", "recent_hosts.json")


def recent_aliases():
    """Return recent host aliases, newest first."""
    try:
        with open(_recent_path(), "r", encoding="utf-8") as f:
            data = json.load(f)
        if isinstance(data, list):
            return [a for a in data if isinstance(a, str)][:_MAX_RECENT]
    except Exception:
        pass
    return []


def remember(alias):
    """Move `alias` to the front of the recent hosts file. Never raises."""
    if not alias:
        return
    try:
        path = _recent_path()
        items = [a for a in recent_aliases() if a != alias]
        items.insert(0, alias)
        items = items[:_MAX_RECENT]
        d = os.path.dirname(path)
        if d:
            os.makedirs(d, exist_ok=True)
        tmp = "%s.tmp.%d" % (path, os.getpid())
        with open(tmp, "w", encoding="utf-8") as f:
            json.dump(items, f)
        os.replace(tmp, path)
    except Exception:
        pass


def sorted_hosts(hosts):
    """Recent hosts first (in recent order), then the rest in their given order."""
    rec = recent_aliases()
    idx = {}
    for i, a in enumerate(rec):
        if a not in idx:
            idx[a] = i
    first = [h for h in hosts if h.alias in idx]
    first.sort(key=lambda h: idx[h.alias])
    rest = [h for h in hosts if h.alias not in idx]
    return first + rest


def ssh_argv(alias, config=None):
    """Build the argv to connect to `alias`."""
    if not alias or alias.startswith("-"):
        return []
    cmd = None
    if config is not None:
        try:
            cmd = config.get("ssh.command")
        except Exception:
            cmd = None
    if not cmd:
        cmd = "ssh"
    try:
        parts = shlex.split(cmd)
    except Exception:
        parts = ["ssh"]
    if not parts:
        parts = ["ssh"]
    return parts + [alias]


def host_color(alias):
    """Stable bright saturated color for a host name."""
    try:
        h = hashlib.md5((alias or "").encode("utf-8", "replace")).hexdigest()
        hue = int(h[:8], 16) / 0xFFFFFFFF
        r, g, b = colorsys.hls_to_rgb(hue, 0.66, 0.85)
        return "#%02x%02x%02x" % (
            int(r * 255 + 0.5),
            int(g * 255 + 0.5),
            int(b * 255 + 0.5),
        )
    except Exception:
        return "#7aa2f7"


def foreground(shell_pid):
    """Return (tpgid, argv) of the tty's foreground process group leader, or None."""
    if _platform.IS_MAC:
        try:
            return _platform.foreground(shell_pid)
        except Exception:
            return None
    try:
        with open("/proc/%d/stat" % int(shell_pid), "r", encoding="utf-8", errors="replace") as f:
            data = f.read()
        i = data.rfind(")")
        if i < 0:
            return None
        fields = data[i + 1:].split()
        if len(fields) <= 5:
            return None
        tpgid = int(fields[5])
        if tpgid <= 0:
            return None
        with open("/proc/%d/cmdline" % tpgid, "rb") as f:
            raw = f.read()
        if not raw:
            return None
        parts = [p.decode("utf-8", "replace") for p in raw.split(b"\0") if p]
        if not parts:
            return None
        return (tpgid, parts)
    except Exception:
        return None


def foreground_argv(shell_pid):
    """argv of the tty's foreground process group leader, or None."""
    res = foreground(shell_pid)
    if res is None:
        return None
    return res[1]


def _clean_target(s):
    if not s:
        return None
    if s.startswith("ssh://"):
        s = s[6:]
    return s or None


def ssh_target(argv):
    """Return the destination of an ssh/mosh/sftp argv, or None."""
    if not argv:
        return None
    try:
        name = os.path.basename(argv[0])
    except Exception:
        return None
    if name not in _SSH_NAMES:
        return None
    i = 1
    n = len(argv)
    while i < n:
        a = argv[i]
        if a == "--":
            i += 1
            if i < n:
                return _clean_target(argv[i])
            return None
        if a.startswith("-") and len(a) > 1:
            if a in _SSH_VALUE_OPTS:
                i += 2
                continue
            if len(a) > 2 and a[:2] in _SSH_VALUE_OPTS:
                i += 1
                continue
            i += 1
            continue
        return _clean_target(a)
    return None


def close_guard_text(names):
    """Toast text for the running program names, or '' when the list is empty."""
    try:
        if isinstance(names, str):
            names = [names]
        items = [str(n) for n in (names or []) if str(n)]
    except Exception:
        return ""
    if not items:
        return ""
    if len(items) == 1:
        return "%s IS RUNNING  \u00b7  PRESS AGAIN TO CLOSE" % items[0].upper()
    return "%d PROGRAMS ARE RUNNING  \u00b7  PRESS AGAIN TO CLOSE" % len(items)


if __name__ == "__main__":
    for h in load_hosts():
        print("%s\t%s\t%s\t%d" % (h.alias, h.hostname, h.user, h.port))
