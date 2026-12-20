"""Plain-English requests at the shell prompt: fast decision layer (no model, no GTK)."""

import json
import os
import re
import shlex
import shutil
import subprocess
import sys

from . import platform as _platform

try:
    from .recipes import RECIPES, PATTERNS, pattern_cmd
except Exception:
    RECIPES = {}
    PATTERNS = []

    def pattern_cmd(p, mac=None):
        return p.get("cmd", "")


class Answer:
    __slots__ = ("command", "title", "note", "source", "confident", "alternatives", "intent")

    def __init__(self, command="", title="", note="", source="none", confident=False, alternatives=None, intent=None):
        self.command = command
        self.title = title
        self.note = note
        self.source = source
        self.confident = confident
        self.alternatives = list(alternatives) if alternatives else []
        self.intent = intent

    def __repr__(self):
        return "Answer(%r, %r, %r, %r, %r, %r, %r)" % (
            self.command, self.title, self.note, self.source, self.confident, self.alternatives, self.intent)


_POLITE = ("please", "can you", "could you", "i want to", "i need to",
           "how do i", "how to", "let's", "hey", "ok")

_NAME_RE = re.compile(r"^[a-z0-9][a-z0-9._+-]{0,40}$")
_PKG_RE = re.compile(r"^[a-z0-9][a-z0-9.+-]{1,40}$")
_CHECK_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._+-]*$")
_PORT_RE = re.compile(r"^\d{1,5}$")

_INSTALL_RE = re.compile(
    r"^(install|setup|set up|get|add) (me )?(the )?(?P<name>.+?)"
    r"( cli| app| on this machine| for me| please)*$")
_UNINSTALL_RE = re.compile(
    r"^(uninstall|remove|delete|get rid of) (me )?(the )?(?P<name>.+?)"
    r"( cli| app| from this machine| for me| please)*$")
_UPDATE_RE = re.compile(
    r"^(update|upgrade) (me )?(the )?(?P<name>.+?)( cli| app| please)*$")

_IS_INSTALLED_RE = re.compile(r"^is (?P<name>.+?) installed$")
_DO_I_HAVE_RE = re.compile(r"^do i have (?P<name>.+)$")
_WHERE_IS_RE = re.compile(r"^where(?:'s| is) (?P<name>.+)$")

_SPLIT_RE = re.compile(r"\s+(?:and|or)\s+|,\s*")

_REQUEST_WORDS = frozenset((
    "how", "what", "why", "where", "which", "who", "show", "list", "find",
    "tell", "give", "make", "create", "check", "is", "are", "can", "do", "does"))

_SHELL_CHARS = frozenset("|&;<>$(){}`=")

_RAW_BAD = frozenset("|&;<>$(){}`\\!*\"\n")

_BUILTINS = frozenset((
    "cd", "export", "source", "alias", "unset", "set", "exit", "echo", "eval",
    "exec", "fg", "bg", "jobs", "history", "type", "time", "wait", "kill",
    "test", "read", "printf", "pwd", "pushd", "popd", "umask", "ulimit",
    "trap", "return", "break", "continue", "shift", "local", "declare", "let",
    "if", "for", "while", "do", "done", "then", "fi", "case", "function"))

_ENGLISH_WORDS = frozenset((
    "is", "are", "the", "on", "my", "me", "what", "whatever", "which", "who",
    "all", "to", "of", "for", "named", "called", "please", "that", "this",
    "in", "with", "from", "running", "using", "how", "much", "many", "any",
    "every", "it", "its", "i", "do", "does", "can", "you", "show", "give",
    "tell", "list", "check"))


def _raw_ok(line):
    for i, ch in enumerate(line):
        if ch == "'":
            if i == 0 or i + 1 >= len(line):
                return False
            if not (line[i - 1].isalpha() and line[i + 1].isalpha()):
                return False
            continue
        if ch in _RAW_BAD:
            return False
    for w in line.split():
        if w.startswith("-"):
            return False
    return True


def _norm_name(s):
    return re.sub(r"\s+", " ", s.strip().lower())


def _key(s):
    return re.sub(r"[\s\-]+", "", s.strip().lower())


def _normalize(line):
    s = line.strip().lower()
    s = re.sub(r"\s+", " ", s)
    s = s.rstrip("?.!")
    changed = True
    while changed and s:
        changed = False
        for p in _POLITE:
            if s == p:
                s = ""
                changed = True
                break
            if s.startswith(p + " "):
                s = s[len(p) + 1:].strip()
                changed = True
                break
    return s


def _build_index():
    idx = {}
    idx_key = {}
    for rk, rec in RECIPES.items():
        names = list(rec.get("names", ())) + [rk]
        for nm in names:
            n = _norm_name(nm)
            if n:
                idx.setdefault(n, rk)
            k = _key(nm)
            if k:
                idx_key.setdefault(k, rk)
    return idx, idx_key


_INDEX, _INDEX_KEY = _build_index()


def _recipe_lookup(name):
    n = _norm_name(name)
    if n in _INDEX:
        return _INDEX[n]
    k = _key(name)
    if k in _INDEX_KEY:
        return _INDEX_KEY[k]
    return None


def _tool_of(method):
    need = method.get("need", "") or ""
    if need:
        return need
    cmd = method.get("cmd", "") or ""
    parts = cmd.split()
    return parts[0] if parts else "shell"


def _check_group(k, v):
    if k == "port":
        if not _PORT_RE.match(v):
            return None
        try:
            n = int(v)
        except ValueError:
            return None
        if n < 1 or n > 65535:
            return None
        return v
    if k in ("file", "path", "dir", "filename"):
        return v
    if _NAME_RE.match(v):
        return v
    return None


def _orig_slot(line, value):
    """Map a lower-cased captured slot back to its spelling in the original line."""
    if not isinstance(value, str) or not value:
        return value
    if not isinstance(line, str) or not line:
        return value
    try:
        val_tokens = value.split()
        if not val_tokens:
            return value
        orig = list(re.finditer(r"\S+", line))
        if not orig:
            return value
        n = len(val_tokens)
        for i in range(0, len(orig) - n + 1):
            ok = True
            end = orig[i + n - 1].end()
            for j in range(n):
                ot = orig[i + j].group(0)
                vt = val_tokens[j]
                ol = ot.lower()
                vl = vt.lower()
                if ol == vl:
                    continue
                if j == n - 1 and i + n == len(orig):
                    stripped = ot.rstrip("?.!")
                    if stripped.lower() == vl:
                        end = orig[i + j].start() + len(stripped)
                        continue
                ok = False
                break
            if ok:
                return line[orig[i].start():end]
    except Exception:
        pass
    return value


def _quote_path(p):
    try:
        from .routermap import quote_path
        return quote_path(p)
    except Exception:
        return shlex.quote(p)


_SHORTCUT_ALL = frozenset((
    "shortcuts", "shortcut", "keyboard shortcuts",
    "show shortcuts", "show keyboard shortcuts", "show me the shortcuts",
    "show the shortcuts", "list shortcuts", "what are the shortcuts",
    "what are the keyboard shortcuts", "hotkeys", "show hotkeys",
    "keybindings", "key bindings", "show keys", "show the keys",
    "what are the keys", "what can i press", "help keys",
    "vaanam help", "vaanam keys",
))

_SHORTCUT_TOPIC_RES = (
    re.compile(r"^(?:shortcut|shortcuts|key|keys) for (?P<x>.+)$"),
    re.compile(r"^what(?:'s| is) the (?:shortcut|key) for (?P<x>.+)$"),
    re.compile(r"^whats the (?:shortcut|key) for (?P<x>.+)$"),
    re.compile(r"^how (?:do i|to|can i) (?P<x>.+)$"),
)

_SHORTCUT_DROP = frozenset(("a", "an", "the", "my", "this"))


def shortcut_request(line):
    """Return the overlay filter text ('' = show all) when the line asks for shortcuts, else None."""
    try:
        if not isinstance(line, str):
            return None
        if len(line) > 80:
            return None
        for ch in line:
            if ch in _SHELL_CHARS:
                return None
        s = line.strip().lower()
        s = re.sub(r"\s+", " ", s)
        s = s.rstrip("?.!").strip()
        if not s:
            return None
        if s in _SHORTCUT_ALL:
            return ""
        for rx in _SHORTCUT_TOPIC_RES:
            m = rx.match(s)
            if not m:
                continue
            x = m.group("x").strip()
            words = [w for w in x.split() if w not in _SHORTCUT_DROP]
            x = " ".join(words)
            if not x:
                continue
            try:
                from . import keymap
                rows = keymap.search(x)
            except Exception:
                return None
            if rows:
                return x
        return None
    except Exception:
        return None


class Router:
    def __init__(self, which=shutil.which, run=None, timeout=2.5, model=None):
        self.which = which
        self.timeout = timeout
        self._run = run if run is not None else self._default_run
        self._model = model
        self._model_checked = model is not None

    def _default_run(self, argv, timeout):
        try:
            env = os.environ.copy()
            env["LC_ALL"] = "C"
            p = subprocess.run(argv, capture_output=True, text=True, timeout=timeout,
                               stdin=subprocess.DEVNULL, env=env)
            return p.returncode, p.stdout or ""
        except Exception:
            return -1, ""

    def _has(self, exe):
        if not exe:
            return True
        try:
            return bool(self.which(exe))
        except Exception:
            return False

    def _path(self, exe):
        if not exe:
            return None
        try:
            return self.which(exe)
        except Exception:
            return None

    def _usable(self, methods):
        mac = False
        try:
            mac = _platform.is_mac()
        except Exception:
            mac = False
        out = []
        for m in methods or ():
            need = m.get("need", "") or ""
            cmd = m.get("cmd", "") or ""
            if mac:
                if need in ("apt", "snap", "dpkg", "apt-get"):
                    continue
                if cmd.startswith("sudo apt") or cmd.startswith("sudo snap"):
                    continue
            if self._has(need):
                out.append(m)
        if not mac:
            non_brew = [m for m in out if (m.get("need", "") or "") != "brew"]
            if non_brew:
                out = non_brew
        return out

    def _recipe_answer(self, rk, kind, confident):
        rec = RECIPES.get(rk)
        if not rec:
            return None
        desc = rec.get("desc", rk)
        check = rec.get("check", "") or ""
        rnote = rec.get("note", "") or ""
        if kind == "install":
            methods = rec.get("methods", []) or []
            usable = self._usable(methods)
            path = self._path(check) if check else None
            if path:
                ups = self._usable(rec.get("update", []) or [])
                if ups:
                    m = ups[0]
                    alts = [x.get("cmd", "") for x in ups[1:] if x.get("cmd")]
                    return Answer(m.get("cmd", ""), "%s: already installed, update" % desc,
                                  "already installed: %s" % path, "recipe", confident, alts)
                return Answer("", "%s: already installed" % desc,
                              "already installed: %s" % path, "recipe", confident, [])
            if usable:
                m = usable[0]
                alts = [x.get("cmd", "") for x in usable[1:] if x.get("cmd")]
                note = rnote
                return Answer(m.get("cmd", ""), "%s: install with %s" % (desc, _tool_of(m)),
                              note, "recipe", confident, alts)
            if methods:
                m = methods[0]
                need = m.get("need", "") or ""
                note = ("needs %s first" % need) if need else rnote
                return Answer(m.get("cmd", ""), "%s: install with %s" % (desc, _tool_of(m)),
                              note, "recipe", confident, [])
            return Answer("", "%s: no install method" % desc, rnote, "recipe", confident, [])
        if kind == "uninstall":
            methods = rec.get("uninstall", []) or []
            usable = self._usable(methods)
            if usable:
                m = usable[0]
                alts = [x.get("cmd", "") for x in usable[1:] if x.get("cmd")]
                return Answer(m.get("cmd", ""), "%s: uninstall with %s" % (desc, _tool_of(m)),
                              "", "recipe", confident, alts)
            if methods:
                m = methods[0]
                need = m.get("need", "") or ""
                note = ("needs %s first" % need) if need else ""
                return Answer(m.get("cmd", ""), "%s: uninstall with %s" % (desc, _tool_of(m)),
                              note, "recipe", confident, [])
            return Answer("", "%s: no uninstall method" % desc, "", "recipe", confident, [])
        if kind == "update":
            methods = rec.get("update", []) or []
            usable = self._usable(methods)
            if usable:
                m = usable[0]
                alts = [x.get("cmd", "") for x in usable[1:] if x.get("cmd")]
                return Answer(m.get("cmd", ""), "%s: update with %s" % (desc, _tool_of(m)),
                              rnote, "recipe", confident, alts)
            if methods:
                m = methods[0]
                need = m.get("need", "") or ""
                note = ("needs %s first" % need) if need else rnote
                return Answer(m.get("cmd", ""), "%s: update with %s" % (desc, _tool_of(m)),
                              note, "recipe", confident, [])
            return Answer("", "%s: no update method" % desc, rnote, "recipe", confident, [])
        return None

    def _multi_recipe(self, name, kind, confident):
        parts = [p.strip() for p in _SPLIT_RE.split(name) if p.strip()]
        if len(parts) < 2:
            return None
        rks = []
        for p in parts:
            rk = _recipe_lookup(p)
            if not rk:
                return None
            rks.append(rk)
        answers = []
        for rk in rks:
            a = self._recipe_answer(rk, kind, confident)
            if a is None:
                return None
            answers.append(a)
        cmds = [a.command for a in answers if a.command]
        titles = [a.title for a in answers if a.title]
        notes = [a.note for a in answers if a.note]
        return Answer(" && ".join(cmds), " + ".join(titles), "; ".join(notes),
                      "recipe", all(a.confident for a in answers), [])

    def _install(self, name, confident):
        rk = _recipe_lookup(name)
        if rk:
            return self._recipe_answer(rk, "install", confident)
        return self._multi_recipe(name, "install", confident)

    def _uninstall(self, name, confident):
        rk = _recipe_lookup(name)
        if rk:
            return self._recipe_answer(rk, "uninstall", confident)
        return self._multi_recipe(name, "uninstall", confident)

    def _update(self, name, confident):
        rk = _recipe_lookup(name)
        if rk:
            return self._recipe_answer(rk, "update", confident)
        return self._multi_recipe(name, "update", confident)

    def _check_installed(self, name):
        rk = _recipe_lookup(name)
        if rk:
            rec = RECIPES.get(rk, {})
            check = rec.get("check", "") or ""
            desc = rec.get("desc", rk)
            if check and _CHECK_RE.match(check):
                path = self._path(check)
                note = ("already installed: %s" % path) if path else ""
                return Answer("command -v %s && %s --version" % (check, check),
                              "%s: check installation" % desc, note, "recipe", True, [])
            if _NAME_RE.match(name):
                return Answer("command -v %s" % name, "%s: check installation" % desc,
                              "", "recipe", True, [])
            return None
        if _NAME_RE.match(name):
            return Answer("command -v %s" % name, "%s: check installation" % name,
                          "", "pattern", True, [])
        return None

    def _patterns(self, norm, line=None):
        for pat in PATTERNS:
            try:
                m = re.fullmatch(pat["re"], norm)
            except Exception:
                continue
            if not m:
                continue
            groups = {}
            ok = True
            for k, v in m.groupdict().items():
                if v is None:
                    ok = False
                    break
                cv = _check_group(k, v)
                if cv is None:
                    ok = False
                    break
                cv = _orig_slot(line, cv)
                if k in ("file", "path", "dir", "filename"):
                    cv = _quote_path(cv)
                groups[k] = cv
            if not ok:
                continue
            tmpl = pattern_cmd(pat)
            if tmpl is None:
                continue
            try:
                cmd = tmpl.format(**groups)
            except Exception:
                continue
            if cmd == norm:
                return None
            title = pat.get("desc") or pat.get("id") or "command"
            confident = len(norm.split()) > 1
            return Answer(cmd, title, "", "pattern", confident, [])
        return None

    def quick(self, line):
        try:
            if not line:
                return None
            if not _raw_ok(line):
                return None
            norm = _normalize(line)
            if not norm:
                return None
            m = _INSTALL_RE.match(norm)
            if m:
                verb = m.group(1)
                confident = verb in ("install", "setup", "set up")
                a = self._install(m.group("name"), confident)
                if a is not None:
                    return a
            m = _UNINSTALL_RE.match(norm)
            if m:
                verb = m.group(1)
                confident = verb == "uninstall"
                a = self._uninstall(m.group("name"), confident)
                if a is not None:
                    return a
            m = _UPDATE_RE.match(norm)
            if m:
                a = self._update(m.group("name"), True)
                if a is not None:
                    return a
            m = _IS_INSTALLED_RE.match(norm)
            if m:
                a = self._check_installed(m.group("name"))
                if a is not None:
                    return a
            m = _DO_I_HAVE_RE.match(norm)
            if m:
                a = self._check_installed(m.group("name"))
                if a is not None:
                    return a
            m = _WHERE_IS_RE.match(norm)
            if m:
                a = self._check_installed(m.group("name"))
                if a is not None:
                    return a
            a = self._patterns(norm, line)
            if a is not None:
                return a
            return None
        except Exception as e:
            print("nl.quick: %s" % e, file=sys.stderr)
            return None

    def _uninstall_lookup(self, name):
        try:
            if not _PKG_RE.match(name):
                return None
            if _platform.is_mac():
                rc, out = self._run(["brew", "list", "--versions", name], 6.0)
                if rc == 0 and (out or "").strip():
                    return Answer("brew uninstall %s" % name,
                                  "%s: remove the Homebrew package" % name,
                                  "", "brew", False, [])
                return None
            rc, out = self._run(["dpkg-query", "-W", "-f=${Status}", name], 2.0)
            if rc == 0 and "install ok installed" in (out or ""):
                label = "package" if _platform.is_mac() else "Ubuntu package"
                return Answer("sudo apt remove %s" % name,
                              "%s: remove the %s" % (name, label),
                              "", "apt", False, [])
            rc, out = self._run(["snap", "list", name], 3.0)
            if rc == 0 and (out or "").strip():
                return Answer("sudo snap remove %s" % name,
                              "%s: remove the snap package" % name,
                              "", "snap", False, [])
            return None
        except Exception as e:
            print("nl._uninstall_lookup: %s" % e, file=sys.stderr)
            return None

    def _brew_lookup(self, name):
        try:
            if not _PKG_RE.match(name):
                return None
            if _platform.pkg_manager() != "brew":
                return None
            rc, out = self._run(["brew", "info", "--json=v2", name], 6.0)
            if rc != 0 or not out:
                return None
            obj = json.loads(out)
            if not isinstance(obj, dict):
                return None
            formulae = obj.get("formulae")
            if isinstance(formulae, list) and formulae:
                ver = ""
                f0 = formulae[0]
                if isinstance(f0, dict):
                    vers = f0.get("versions")
                    if isinstance(vers, dict):
                        ver = str(vers.get("stable") or "")
                    if not ver:
                        ver = str(f0.get("version") or "")
                title = ("%s: Homebrew formula %s" % (name, ver)) if ver else ("%s: Homebrew formula" % name)
                return Answer("brew install %s" % name, title, "", "brew", True, [])
            casks = obj.get("casks")
            if isinstance(casks, list) and casks:
                ver = ""
                c0 = casks[0]
                if isinstance(c0, dict):
                    ver = str(c0.get("version") or "")
                title = ("%s: Homebrew cask %s" % (name, ver)) if ver else ("%s: Homebrew cask" % name)
                return Answer("brew install --cask %s" % name, title, "", "brew", True, [])
            return None
        except Exception as e:
            print("nl._brew_lookup: %s" % e, file=sys.stderr)
            return None

    def _apt_lookup(self, name):
        if not _PKG_RE.match(name):
            return None
        rc, out = self._run(["apt-cache", "policy", name], self.timeout)
        if rc != 0 and not out:
            return None
        cand = None
        inst = None
        for ln in out.splitlines():
            s = ln.strip()
            if s.startswith("Candidate:"):
                cand = s.split(":", 1)[1].strip()
            elif s.startswith("Installed:"):
                inst = s.split(":", 1)[1].strip()
        if not cand or cand == "(none)":
            return None
        note = ""
        if inst and inst != "(none)":
            note = "already installed: %s" % inst
        label = "package" if _platform.is_mac() else "Ubuntu package"
        return Answer("sudo apt install %s" % name,
                      "%s: %s %s" % (name, label, cand), note, "apt", True, [])

    def _snap_lookup(self, name):
        if not _PKG_RE.match(name):
            return None
        if not self._has("snap"):
            return None
        rc, out = self._run(["snap", "info", name], self.timeout)
        if rc != 0 or not out:
            return None
        pub = ""
        classic = False
        for ln in out.splitlines():
            s = ln.strip()
            if s.startswith("publisher:"):
                pub = s.split(":", 1)[1]
            if s.startswith("latest/stable:"):
                if re.search(r"\bclassic\s*$", s):
                    classic = True
        if not pub:
            return None
        if ("\u2713" not in pub) and ("**" not in pub):
            return None
        cmd = "sudo snap install %s" % name
        if classic:
            cmd += " --classic"
        return Answer(cmd, "%s: snap package" % name, "", "snap", True, [])

    def _get_model(self):
        if self._model is not None:
            return self._model
        if self._model_checked:
            return None
        self._model_checked = True
        try:
            from . import routermodel
            self._model = routermodel.shared()
        except Exception:
            self._model = None
        return self._model

    def resolve(self, line):
        try:
            if not line:
                return None
            if not _raw_ok(line):
                return None
            q = shortcut_request(line)
            if q is not None:
                return Answer("", "shortcuts", "Show the keyboard shortcuts",
                              "rule-intent", True, [],
                              intent={"intent": "shortcuts", "query": q})
            a = self.quick(line)
            fallback = None
            if a is not None:
                if a.confident:
                    return a
                fallback = a
            else:
                norm = _normalize(line)
                if norm:
                    m = _INSTALL_RE.match(norm)
                    if m:
                        name = m.group("name")
                        if _PKG_RE.match(name):
                            if _platform.is_mac():
                                a2 = self._brew_lookup(name)
                                if a2 is not None:
                                    return a2
                            else:
                                a2 = self._apt_lookup(name)
                                if a2 is not None:
                                    return a2
                                a2 = self._snap_lookup(name)
                                if a2 is not None:
                                    return a2
            if self.looks_like_request(line):
                model = self._get_model()
                if model is not None:
                    try:
                        res = model.ask(line)
                    except Exception:
                        res = None
                    if res is not None:
                        name, args = res
                        try:
                            from . import routermap
                        except Exception:
                            routermap = None
                        if routermap is not None:
                            ans = routermap.to_answer(self, name, args, line)
                            if ans is not None:
                                return ans
                            intent = routermap.to_intent(name, args, line)
                            if intent is not None:
                                return Answer("", name, "picked by the on-device model",
                                              "model-intent", False, [], intent=intent)
            if fallback is not None:
                return fallback
            return None
        except Exception as e:
            print("nl.resolve: %s" % e, file=sys.stderr)
            return None

    def looks_like_request(self, line, is_command=None):
        try:
            if not line:
                return False
            s = line.strip()
            if not s:
                return False
            words = s.split()
            if not words:
                return False
            for ch in s:
                if ch in _SHELL_CHARS:
                    return False
            first = words[0].lower()
            is_cmd = is_command if is_command is not None else self.which
            try:
                first_is_cmd = bool(is_cmd(first))
            except Exception:
                first_is_cmd = False
            if first in _BUILTINS:
                first_is_cmd = True
            if shortcut_request(line) is not None and not first_is_cmd:
                return True
            for w in words:
                if w.startswith("-"):
                    return False
            for i, w in enumerate(words):
                if w.startswith(("/", "./", "~")):
                    if i == len(words) - 1 and not first_is_cmd:
                        continue
                    return False
            if s.endswith("?"):
                return True
            if first in _REQUEST_WORDS:
                return True
            if len(words) == 1:
                return False
            if len(words) == 2:
                if first_is_cmd:
                    return False
                return True
            if not first_is_cmd:
                return True
            if len(words) >= 4:
                eng = sum(1 for w in words if w.lower() in _ENGLISH_WORDS)
                if eng >= 2:
                    return True
            return False
        except Exception as e:
            print("nl.looks_like_request: %s" % e, file=sys.stderr)
            return False


def _main(argv):
    if not argv:
        print("usage: python3 -m vaanam.nl \"install codex\"")
        return 2
    r = Router()
    a = r.resolve(" ".join(argv))
    if a is None:
        print("no answer")
        return 1
    print("command:    %s" % a.command)
    print("title:      %s" % a.title)
    print("note:       %s" % a.note)
    print("source:     %s" % a.source)
    print("confident:  %s" % a.confident)
    if a.alternatives:
        print("alternatives:")
        for alt in a.alternatives:
            print("  %s" % alt)
    return 0


if __name__ == "__main__":
    raise SystemExit(_main(sys.argv[1:]))
