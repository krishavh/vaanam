"""Type-ahead suggestions for the shell line (pure logic, no GTK)."""

import os
import re
import stat
import sys
import threading
import time

try:
    from .cmdtable import COMMANDS
except Exception:
    COMMANDS = {}

BUILTINS = {
    "cd", "echo", "export", "source", "alias", "unalias", "history", "exit",
    "type", "which", "eval", "exec", "set", "unset", "pushd", "popd", "jobs",
    "fg", "bg", "kill", "wait", "read", "test", "time", "if", "for", "while",
    "do", "done", "then", "fi", "case", "function",
}

PREFIX_WORDS = ("sudo", "time", "watch", "nohup", "env")
PREFIX_RE = re.compile(r"^(?:sudo|time|watch|nohup|env)\s+")
HOST_COMMANDS = {"ssh", "scp", "sftp", "mosh", "ping", "ssh-copy-id"}
PATH_COMMANDS = {
    "cd", "ls", "cat", "less", "vim", "vi", "nano", "code", "rm", "cp", "mv",
    "mkdir", "rmdir", "touch", "source", "bash", "sh", "python", "python3",
    "tar", "unzip", "head", "tail", "grep", "chmod", "chown", "du", "file",
    "open", "xdg-open",
}
DIR_ONLY = {"cd", "pushd", "rmdir"}
ZSH_PREFIX_RE = re.compile(r"^: \d+:\d+;")
ALIAS_RE = re.compile(r"^\s*alias\s+([^\s=]+)=")
MAX_LINE = 400
MAX_PATH_ENTRIES = 2000
MAX_SESSION = 200


class Suggestion:
    __slots__ = ("text", "suffix", "source", "hint")

    def __init__(self, text, suffix, source, hint=""):
        self.text = text
        self.suffix = suffix
        self.source = source
        self.hint = hint

    def __repr__(self):
        return "Suggestion(%r, %r, %r, %r)" % (
            self.text, self.suffix, self.source, self.hint)


def _tail_lines(path, max_lines):
    """Return up to the last max_lines lines of a file, newest last."""
    try:
        size = os.path.getsize(path)
    except OSError:
        return []
    if size <= 0:
        return []
    limit = 2 * 1024 * 1024
    start = max(0, size - limit)
    try:
        with open(path, "rb") as f:
            f.seek(start)
            data = f.read(size - start)
    except OSError:
        return []
    if start > 0:
        nl = data.find(b"\n")
        if nl >= 0:
            data = data[nl + 1:]
    text = data.decode("utf-8", "replace")
    lines = text.splitlines()
    if len(lines) > max_lines:
        lines = lines[-max_lines:]
    return lines


def _has_control(s):
    for ch in s:
        o = ord(ch)
        if o < 32 or o == 127:
            return True
    return False


SAFE_NAME_RE = re.compile(r"^[A-Za-z0-9._+@%,:=\- ]+$")
HOST_NAME_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._@-]*$")


def _expand_home(path, home):
    if path == "~":
        return home
    if path.startswith("~/"):
        return os.path.join(home, path[2:])
    if path.startswith("~"):
        try:
            return os.path.expanduser(path)
        except Exception:
            return path
    return path


def _last_word(typed):
    """Split off the last shell word, respecting quotes and backslashes."""
    if not typed:
        return "", ""
    start = 0
    i = 0
    n = len(typed)
    quote = None
    while i < n:
        ch = typed[i]
        if quote:
            if ch == quote:
                quote = None
            i += 1
            continue
        if ch == "\\":
            i += 2
            continue
        if ch in ("'", '"'):
            quote = ch
            i += 1
            continue
        if ch.isspace():
            start = i + 1
            i += 1
            continue
        i += 1
    return typed[:start], typed[start:]


def _unescape_word(word):
    """Remove shell backslash escapes from a single word."""
    out = []
    i = 0
    n = len(word)
    while i < n:
        ch = word[i]
        if ch == "\\" and i + 1 < n:
            out.append(word[i + 1])
            i += 2
            continue
        out.append(ch)
        i += 1
    return "".join(out)


def _first_word(typed):
    try:
        return typed.split(None, 1)[0]
    except Exception:
        return ""


def _strip_prefixes(typed):
    prefix = ""
    rest = typed
    while True:
        m = PREFIX_RE.match(rest)
        if not m:
            break
        prefix += m.group(0)
        rest = rest[len(m.group(0)):]
    return prefix, rest


def _common_prefix(names):
    if not names:
        return ""
    p = names[0]
    for n in names[1:]:
        while p and not n.startswith(p):
            p = p[:-1]
        if not p:
            break
    return p


class SuggestEngine:
    def __init__(self, history_file=None, max_history=4000, env=None, home=None):
        self._lock = threading.Lock()
        self._env = dict(env) if env is not None else dict(os.environ)
        self._home = home if home is not None else os.path.expanduser("~")
        self._max_history = max(0, int(max_history))
        if history_file is None:
            history_file = self._env.get("HISTFILE") or os.path.join(
                self._home, ".bash_history")
        self._history_file = history_file
        self._history = []
        self._hist_counts = {}
        self._commands = set()
        self._aliases = set()
        self._hosts = []
        self._session = []          # list of (line, cwd)
        self._last_load = 0.0
        self._hist_sig = None
        self._loading = False

    # ---- loading -------------------------------------------------------

    def _history_paths(self):
        paths = []
        if self._history_file:
            paths.append(self._history_file)
        zsh = os.path.join(self._home, ".zsh_history")
        if os.path.isfile(zsh) and os.path.realpath(zsh) != os.path.realpath(
                self._history_file or ""):
            paths.append(zsh)
        return paths

    def _history_signature(self):
        sig = []
        for p in self._history_paths():
            try:
                st = os.stat(p)
                sig.append((p, st.st_mtime_ns, st.st_size))
            except OSError:
                sig.append((p, 0, 0))
        return tuple(sig)

    def _read_history(self):
        paths = self._history_paths()
        # Newest file first by mtime.
        def mtime(p):
            try:
                return os.stat(p).st_mtime_ns
            except OSError:
                return 0
        paths.sort(key=mtime, reverse=True)
        seen = set()
        out = []
        for p in paths:
            lines = _tail_lines(p, self._max_history)
            for raw in reversed(lines):
                line = raw.rstrip("\r\n")
                if ZSH_PREFIX_RE.match(line):
                    line = ZSH_PREFIX_RE.sub("", line, count=1)
                if not line.strip():
                    continue
                if len(line) > MAX_LINE:
                    continue
                if _has_control(line):
                    continue
                if line in seen:
                    continue
                seen.add(line)
                out.append(line)
                if len(out) >= self._max_history:
                    break
            if len(out) >= self._max_history:
                break
        return out

    def _read_aliases(self):
        names = set()
        for fn in (".bashrc", ".bash_aliases", ".zshrc"):
            path = os.path.join(self._home, fn)
            try:
                with open(path, "r", encoding="utf-8", errors="replace") as f:
                    for line in f:
                        m = ALIAS_RE.match(line)
                        if m:
                            names.add(m.group(1))
            except OSError:
                continue
        return names

    def _read_path_commands(self):
        names = set()
        path = self._env.get("PATH", "")
        for d in path.split(os.pathsep):
            if not d:
                continue
            try:
                with os.scandir(d) as it:
                    for entry in it:
                        try:
                            st = entry.stat(follow_symlinks=True)
                        except OSError:
                            continue
                        if stat.S_ISREG(st.st_mode) and (st.st_mode & 0o111):
                            names.add(entry.name)
            except OSError:
                continue
        return names

    def load(self):
        try:
            hist = self._read_history()
            counts = {}
            for line in hist:
                w = _first_word(line)
                if w:
                    counts[w] = counts.get(w, 0) + 1
            cmds = self._read_path_commands()
            aliases = self._read_aliases()
            with self._lock:
                self._history = hist
                self._hist_counts = counts
                self._commands = cmds
                self._aliases = aliases
                self._last_load = time.monotonic()
                self._hist_sig = self._history_signature()
        except Exception as e:
            print("suggest: load failed: %s" % e, file=sys.stderr)

    def load_async(self):
        try:
            now = time.monotonic()
            sig = self._history_signature()
            with self._lock:
                stale = (sig != self._hist_sig) or (now - self._last_load > 120.0)
                if self._loading or not stale:
                    return
                self._loading = True
        except Exception as e:
            print("suggest: load_async check failed: %s" % e, file=sys.stderr)
            return

        def worker():
            try:
                self.load()
            finally:
                with self._lock:
                    self._loading = False

        try:
            t = threading.Thread(target=worker, daemon=True)
            t.start()
        except Exception as e:
            with self._lock:
                self._loading = False
            print("suggest: thread failed: %s" % e, file=sys.stderr)

    # ---- public helpers ------------------------------------------------

    def remember(self, line, cwd=None):
        try:
            if not line or not line.strip() or len(line) > MAX_LINE:
                return
            if _has_control(line):
                return
            with self._lock:
                self._session = [(line, cwd)] + [
                    (l, c) for (l, c) in self._session if l != line
                ]
                if len(self._session) > MAX_SESSION:
                    self._session = self._session[:MAX_SESSION]
        except Exception as e:
            print("suggest: remember failed: %s" % e, file=sys.stderr)

    def set_hosts(self, names):
        try:
            clean = []
            for n in (names or []):
                if not n:
                    continue
                s = str(n)
                if HOST_NAME_RE.match(s):
                    clean.append(s)
            with self._lock:
                self._hosts = clean
        except Exception as e:
            print("suggest: set_hosts failed: %s" % e, file=sys.stderr)

    def is_command(self, word):
        try:
            if not word:
                return False
            with self._lock:
                return (word in self._commands or word in BUILTINS
                        or word in self._aliases)
        except Exception as e:
            print("suggest: is_command failed: %s" % e, file=sys.stderr)
            return False

    def describe(self, word):
        try:
            if not word:
                return ""
            entry = COMMANDS.get(word)
            if isinstance(entry, dict):
                return entry.get("desc", "") or ""
        except Exception:
            pass
        return ""

    def next_word(self, suffix):
        try:
            if not suffix:
                return ""
            m = re.match(r"^(\s*\S+\s?)", suffix)
            if m:
                return m.group(1)
            return suffix
        except Exception as e:
            print("suggest: next_word failed: %s" % e, file=sys.stderr)
            return ""

    # ---- suggestion rules ----------------------------------------------

    def _hint_for(self, line):
        try:
            _, rest = _strip_prefixes(line)
            w = _first_word(rest)
            return self.describe(w)
        except Exception:
            return ""

    def _rule_session(self, typed, cwd):
        with self._lock:
            session = list(self._session)
        if cwd is not None:
            ordered = [l for (l, c) in session if c == cwd]
            ordered += [l for (l, c) in session if c != cwd]
        else:
            ordered = [l for (l, c) in session]
        for line in ordered:
            if len(line) <= len(typed):
                continue
            if not line.startswith(typed):
                continue
            if len(line) == len(typed) + 1 and line.endswith(" "):
                continue
            if len(line) > 120 and len(typed) < 12:
                continue
            return Suggestion(line, line[len(typed):], "session",
                              self._hint_for(line))
        return None

    def _rule_history(self, typed):
        if len(typed) < 2:
            return None
        with self._lock:
            hist = list(self._history)
        for line in hist:
            if len(line) <= len(typed):
                continue
            if not line.startswith(typed):
                continue
            if len(line) == len(typed) + 1 and line.endswith(" "):
                continue
            if len(line) > 120 and len(typed) < 12:
                continue
            return Suggestion(line, line[len(typed):], "history",
                              self._hint_for(line))
        return None

    def _rule_command(self, typed, remote):
        if len(typed) < 2 or " " in typed:
            return None
        with self._lock:
            counts = dict(self._hist_counts)
            cmds = set(self._commands)
            aliases = set(self._aliases)
        if remote:
            cands = [k for k in COMMANDS if k.startswith(typed)
                     and len(k) > len(typed)]
        else:
            pool = set(cmds) | set(aliases) | BUILTINS | set(COMMANDS.keys())
            cands = [k for k in pool if k.startswith(typed)
                     and len(k) > len(typed)]
        if not cands:
            return None

        def rank(name):
            return (-counts.get(name, 0),
                    0 if name in COMMANDS else 1,
                    len(name), name)

        best = min(cands, key=rank)
        return Suggestion(best, best[len(typed):], "command",
                          self.describe(best))

    def _rule_host(self, typed):
        first = _first_word(typed)
        if first not in HOST_COMMANDS:
            return None
        prefix, last = _last_word(typed)
        if not last or last.startswith("-"):
            return None
        with self._lock:
            hosts = list(self._hosts)
        if not hosts:
            return None
        cands = [h for h in hosts if h.startswith(last) and len(h) > len(last)]
        if not cands:
            # exact host name: add a space for non-scp
            if last in hosts and first != "scp":
                text = typed + " "
                return Suggestion(text, " ", "host", self._hint_for(text))
            return None
        if len(cands) == 1:
            comp = cands[0]
            if first != "scp":
                comp += " "
        else:
            comp = _common_prefix(cands)
            if len(comp) <= len(last):
                return None
        text = prefix + comp
        if len(text) <= len(typed):
            return None
        return Suggestion(text, text[len(typed):], "host",
                          self._hint_for(text))

    def _rule_sub(self, typed):
        first = _first_word(typed)
        entry = COMMANDS.get(first)
        if not isinstance(entry, dict):
            return None
        if " " in typed:
            rest = typed[len(first) + 1:]
        else:
            rest = ""
        subs = entry.get("subs") or []
        flags = entry.get("flags") or []
        if rest == "":
            if not subs:
                return None
            sub = subs[0]
            text = first + " " + sub
            if len(text) <= len(typed):
                return None
            return Suggestion(text, text[len(typed):], "sub",
                              self.describe(first))
        if rest.startswith("-"):
            for f in flags:
                if f.startswith(rest) and len(f) > len(rest):
                    text = first + " " + f
                    return Suggestion(text, text[len(typed):], "sub",
                                      self.describe(first))
            return None
        for s in subs:
            if s.startswith(rest) and len(s) > len(rest):
                text = first + " " + s
                return Suggestion(text, text[len(typed):], "sub",
                                  self.describe(first))
        return None

    def _rule_path(self, typed, cwd):
        if not cwd or not os.path.isdir(cwd):
            return None
        first = _first_word(typed)
        prefix, last = _last_word(typed)
        if not last:
            return None
        if not (("/" in last) or last.startswith(".") or last.startswith("~")
                or first in PATH_COMMANDS):
            return None
        if "/" in last:
            dir_part, name_part = last.rsplit("/", 1)
            dir_part += "/"
        else:
            dir_part, name_part = "", last
        if not name_part:
            return None
        name_part = _unescape_word(name_part)
        lookup_dir = _unescape_word(dir_part)
        if lookup_dir.startswith("~"):
            expanded = _expand_home(lookup_dir, self._home)
        elif lookup_dir.startswith("/"):
            expanded = lookup_dir
        else:
            expanded = os.path.join(cwd, lookup_dir) if lookup_dir else cwd
        if not os.path.isdir(expanded):
            return None
        dirs_only = first in DIR_ONLY
        cands = []
        try:
            with os.scandir(expanded) as it:
                n = 0
                for entry in it:
                    n += 1
                    if n > MAX_PATH_ENTRIES:
                        break
                    name = entry.name
                    if not name or name.startswith("-"):
                        continue
                    if not SAFE_NAME_RE.match(name):
                        continue
                    if name.startswith(".") and not name_part.startswith("."):
                        continue
                    if not name.startswith(name_part):
                        continue
                    try:
                        is_dir = entry.is_dir(follow_symlinks=True)
                    except OSError:
                        is_dir = False
                    if dirs_only and not is_dir:
                        continue
                    cands.append((name, is_dir))
        except OSError:
            return None
        if not cands:
            return None
        if len(cands) == 1:
            name, is_dir = cands[0]
            if name == name_part and not is_dir:
                return None
            comp = name + ("/" if is_dir else "")
        else:
            names = [c[0] for c in cands]
            lcp = _common_prefix(names)
            if len(lcp) <= len(name_part):
                return None
            comp = lcp
        comp = comp.replace(" ", "\\ ")
        full = dir_part + comp
        text = prefix + full
        if len(text) <= len(typed):
            return None
        return Suggestion(text, text[len(typed):], "path",
                          self._hint_for(text))

    def suggest(self, typed, cwd=None, remote=False):
        try:
            res = self._suggest_inner(typed, cwd, remote)
        except Exception as e:
            print("suggest: suggest failed: %s" % e, file=sys.stderr)
            return None
        if res is not None and _has_control(res.text):
            return None
        return res

    def _suggest_inner(self, typed, cwd=None, remote=False):
        try:
            if not typed or not typed.strip():
                return None
            if typed.startswith(" "):
                return None
            if len(typed) > 300:
                return None
            if "\n" in typed or "\r" in typed:
                return None

            s = self._rule_session(typed, cwd)
            if s is not None:
                return s
            s = self._rule_history(typed)
            if s is not None:
                return s

            prefix, rest = _strip_prefixes(typed)
            if prefix:
                if not rest:
                    return None
                s = self._rule_command(rest, remote)
                if s is None:
                    s = self._rule_host(rest)
                if s is None:
                    s = self._rule_sub(rest)
                if s is None and not remote:
                    s = self._rule_path(rest, cwd)
                if s is None:
                    return None
                text = prefix + s.text
                return Suggestion(text, text[len(typed):], s.source, s.hint)

            s = self._rule_command(typed, remote)
            if s is not None:
                return s
            s = self._rule_host(typed)
            if s is not None:
                return s
            s = self._rule_sub(typed)
            if s is not None:
                return s
            if not remote:
                s = self._rule_path(typed, cwd)
                if s is not None:
                    return s
            return None
        except Exception as e:
            print("suggest: suggest failed: %s" % e, file=sys.stderr)
            return None


if __name__ == "__main__":
    import time as _time
    eng = SuggestEngine()
    eng.load()
    arg = sys.argv[1] if len(sys.argv) > 1 else ""
    t0 = _time.perf_counter()
    res = eng.suggest(arg, cwd=os.getcwd())
    dt = (_time.perf_counter() - t0) * 1000.0
    if res is None:
        print("no suggestion")
    else:
        print("text:   %r" % res.text)
        print("source: %s" % res.source)
        print("hint:   %r" % res.hint)
    print("%.3f ms" % dt)
