"""Map on-device router function calls to shell commands and app intents."""

import re
import shlex
import sys

from . import nl
from . import themes
from . import platform as _platform
from .recipes import PATTERNS, pattern_cmd

APP_FUNCTIONS = {
    "focus_start", "focus_break", "focus_skip", "focus_stop",
    "focus_where", "focus_jot", "focus_next",
    "theme", "ssh", "ping_clusters",
}

_PATTERN_BY_ID = {}
for _p in PATTERNS:
    _pid = _p.get("id")
    if _pid and _pid not in _PATTERN_BY_ID:
        _PATTERN_BY_ID[_pid] = _p

_PORT_RE = re.compile(r"^\d{1,5}$")
_N_RE = re.compile(r"^\d{1,4}$")
_UNIT_RE = re.compile(r"^[A-Za-z0-9@._:-]{1,80}$")
_HOST_RE = re.compile(r"^[A-Za-z0-9._-]{1,120}$")
_CTRL_RE = re.compile(r"[\x00-\x1f\x7f]")

_NOTE = "picked by the on-device model"


def _norm(s):
    return re.sub(r"\s+", " ", (s or "").strip().lower())


def _guard(args, line):
    """Every non-empty slot value must appear in the request line."""
    ln = _norm(line)
    for k, v in args.items():
        if not isinstance(v, str):
            return False
        if v == "":
            continue
        if k == "target" and v == "all":
            continue
        if _norm(v) not in ln:
            return False
    return True


def _check_port(v):
    if not isinstance(v, str) or not _PORT_RE.match(v):
        return None
    try:
        n = int(v)
    except ValueError:
        return None
    if n < 1 or n > 65535:
        return None
    return v


def _check_n(v):
    if not isinstance(v, str) or not _N_RE.match(v):
        return None
    try:
        n = int(v)
    except ValueError:
        return None
    if n < 1 or n > 500:
        return None
    return v


def _check_unit(v):
    if not isinstance(v, str) or not _UNIT_RE.match(v):
        return None
    return v


def _check_host(v):
    if not isinstance(v, str) or not _HOST_RE.match(v):
        return None
    return v


def _check_text(v):
    if not isinstance(v, str):
        return None
    if len(v) > 200:
        return None
    if _CTRL_RE.search(v):
        return None
    return v


def _quote(v):
    return shlex.quote(v)


def quote_path(p):
    """Quote a path, keeping a leading ~/ or ~ unquoted."""
    if not isinstance(p, str):
        return ""
    if p == "~":
        return "~"
    if p.startswith("~/"):
        return "~/" + shlex.quote(p[2:])
    return shlex.quote(p)


def _pattern(pid):
    p = _PATTERN_BY_ID.get(pid)
    if not p:
        return ""
    cmd = pattern_cmd(p)
    return cmd or ""


def _answer(cmd, title):
    return nl.Answer(cmd, title, _NOTE, "model", False, [])


def _unit_user(router, unit):
    try:
        rc, out = router._run(["systemctl", "--user", "cat", unit], router.timeout)
        return rc == 0 and bool(out)
    except Exception:
        return False


def _gpu_status(router):
    if _platform.is_mac():
        return _pattern("gpu-status")
    if router._has("nvidia-smi"):
        return _pattern("gpu-status")
    if router._has("intel_gpu_top"):
        return "sudo intel_gpu_top"
    return "lspci -k | grep -EA3 'VGA|3D|Display'"


def _temperature(router):
    if _platform.is_mac():
        return _pattern("temperature")
    if router._has("sensors"):
        return _pattern("temperature")
    return "cat /sys/class/thermal/thermal_zone*/temp"


def _extract_cmd(fname):
    if fname.lower().endswith(".zip"):
        return _pattern("extract-zip").replace("{file}", quote_path(fname))
    return _pattern("extract-file").replace("{file}", quote_path(fname))


def _find_cmd(name):
    tmpl = _pattern("find-files")
    if "'{name}'" in tmpl:
        return tmpl.replace("'{name}'", _quote("*" + name + "*"))
    return tmpl.replace("{name}", _quote(name))


def _grep_cmd(name):
    return _pattern("grep-files").replace("{name}", _quote(name))


def to_answer(router, name, args, line):
    """Turn a shell function call into an nl.Answer, or None."""
    try:
        if not isinstance(name, str) or not isinstance(args, dict):
            return None
        if name in APP_FUNCTIONS or name in ("shell", "ask"):
            return None
        if not _guard(args, line):
            return None

        if name == "install":
            tool = args.get("name", "")
            if not isinstance(tool, str) or not tool:
                return None
            a = router._install(tool, False)
            if a is not None:
                return a
            if nl._PKG_RE.match(tool):
                if _platform.is_mac():
                    brew = getattr(router, "_brew_lookup", None)
                    if brew is not None:
                        a = brew(tool)
                        if a is not None:
                            return a
                else:
                    apt = getattr(router, "_apt_lookup", None)
                    if apt is not None:
                        a = apt(tool)
                        if a is not None:
                            return a
                    snap = getattr(router, "_snap_lookup", None)
                    if snap is not None:
                        a = snap(tool)
                        if a is not None:
                            return a
            return None
        if name == "uninstall":
            tool = args.get("name", "")
            if not isinstance(tool, str) or not tool:
                return None
            a = router._uninstall(tool, False)
            if a is not None:
                return a
            ul = getattr(router, "_uninstall_lookup", None)
            if ul is not None:
                return ul(tool)
            return None
        if name == "update_tool":
            tool = args.get("name", "")
            if not isinstance(tool, str) or not tool:
                return None
            return router._update(tool, False)
        if name == "is_installed":
            tool = args.get("name", "")
            if not isinstance(tool, str) or not tool:
                return None
            return router._check_installed(tool)

        if name == "update_system":
            return _answer(_pattern("update-system"), "update the system")
        if name == "reboot":
            if _platform.is_mac():
                return _answer("sudo shutdown -r now", "reboot the system")
            return _answer("systemctl reboot", "reboot the system")

        if name == "port_user":
            port = _check_port(args.get("port", ""))
            if port is None:
                return None
            return _answer(_pattern("port-user").replace("{port}", port),
                           "what uses port %s" % port)
        if name == "kill_port":
            port = _check_port(args.get("port", ""))
            if port is None:
                return None
            return _answer(_pattern("kill-port").replace("{port}", port),
                           "stop what uses port %s" % port)
        if name == "open_ports":
            return _answer(_pattern("open-ports"), "list listening ports")

        if name == "my_ip":
            return _answer(_pattern("my-ip"), "show local IP addresses")
        if name == "public_ip":
            return _answer(_pattern("public-ip"), "show the public IP address")
        if name == "default_route":
            return _answer(_pattern("default-route"), "show the default route")
        if name == "wifi_networks":
            return _answer(_pattern("wifi-networks"), "list Wi-Fi networks")
        if name == "ping_host":
            host = _check_host(args.get("host", ""))
            if host is None:
                return None
            return _answer(_pattern("ping-host").replace("{host}", host),
                           "ping %s" % host)

        if name == "disk_space":
            return _answer(_pattern("disk-space"), "show free disk space")
        if name == "biggest_files":
            return _answer(_pattern("biggest-files"), "show the largest files here")
        if name == "folder_sizes":
            return _answer(_pattern("folder-sizes"), "show folder sizes here")

        if name == "memory_usage":
            return _answer(_pattern("memory-usage"), "show memory usage")
        if name == "cpu_info":
            return _answer(_pattern("cpu-info"), "show CPU information")
        if name == "gpu_status":
            return _answer(_gpu_status(router), "show GPU status")
        if name == "temperature":
            return _answer(_temperature(router), "show temperatures")
        if name == "uptime":
            return _answer(_pattern("uptime"), "show uptime")
        if name == "kernel_version":
            return _answer(_pattern("kernel-version"), "show the kernel version")
        if name == "os_version":
            return _answer(_pattern("os-version"), "show the OS version")

        if name == "top_mem":
            return _answer(_pattern("top-mem"), "show top processes by memory")
        if name == "top_cpu":
            return _answer(_pattern("top-cpu"), "show top processes by CPU")

        if name == "extract":
            fname = _check_text(args.get("file", ""))
            if fname is None or not fname:
                return None
            return _answer(_extract_cmd(fname), "extract an archive")

        if name == "unit_status":
            unit = _check_unit(args.get("unit", ""))
            if unit is None:
                return None
            if _platform.is_mac():
                cmd = _pattern("unit-status").replace("{unit}", unit)
            elif _unit_user(router, unit):
                cmd = "systemctl --user status %s" % unit
            else:
                cmd = "sudo systemctl status %s" % unit
            return _answer(cmd, "show %s status" % unit)
        if name == "unit_restart":
            unit = _check_unit(args.get("unit", ""))
            if unit is None:
                return None
            if _platform.is_mac():
                cmd = _pattern("unit-restart").replace("{unit}", unit)
            elif _unit_user(router, unit):
                cmd = "systemctl --user restart %s" % unit
            else:
                cmd = "sudo systemctl restart %s" % unit
            return _answer(cmd, "restart %s" % unit)
        if name == "unit_logs":
            unit = _check_unit(args.get("unit", ""))
            if unit is None:
                return None
            if _platform.is_mac():
                cmd = _pattern("unit-logs").replace("{unit}", unit)
            elif _unit_user(router, unit):
                cmd = "journalctl --user -u %s -n 100 --no-pager" % unit
            else:
                cmd = "journalctl -u %s -n 100 --no-pager" % unit
            return _answer(cmd, "show logs of %s" % unit)
        if name == "failed_services":
            return _answer(_pattern("failed-services"), "list failed systemd units")
        if name == "list_services":
            return _answer(_pattern("list-services"), "list running services")

        if name == "who":
            return _answer(_pattern("who-logged-in"), "show who is logged in")
        if name == "list_usb":
            return _answer(_pattern("list-usb"), "list USB devices")
        if name == "list_disks":
            return _answer(_pattern("list-disks"), "list disks and partitions")
        if name == "show_path":
            return _answer(_pattern("show-path"), "show PATH entries")

        if name == "git_undo_commit":
            return _answer(_pattern("git-undo-commit"), "undo the last git commit")
        if name == "git_changes":
            return _answer(_pattern("git-changes"), "show git status and changed files")
        if name == "git_log":
            n = _check_n(args.get("n", ""))
            if n is None:
                return None
            return _answer(_pattern("git-log").replace("{n}", n),
                           "show the last %s commits" % n)

        if name == "find_files":
            word = _check_text(args.get("name", ""))
            if word is None or not word:
                return None
            return _answer(_find_cmd(word), "find files by name")
        if name == "grep_files":
            word = _check_text(args.get("name", ""))
            if word is None or not word:
                return None
            return _answer(_grep_cmd(word), "search for text in files")

        if name == "docker_ps":
            return _answer(_pattern("docker-ps"), "list running containers")
        if name == "docker_ps_all":
            return _answer(_pattern("docker-ps-all"), "list all containers")
        if name == "docker_cleanup":
            return _answer(_pattern("docker-cleanup"), "remove unused docker data")

        if name == "python_venv":
            return _answer(_pattern("python-venv"), "create and activate a Python venv")

        return None
    except Exception as e:
        print("routermap.to_answer: %s" % e, file=sys.stderr)
        return None


def to_intent(name, args, line):
    """Turn an app function call into the dict VaanamWindow.run_intent takes."""
    try:
        if not isinstance(name, str) or not isinstance(args, dict):
            return None
        if name not in APP_FUNCTIONS:
            return None
        if not _guard(args, line):
            return None

        if name == "theme":
            tname = args.get("name", "")
            if not isinstance(tname, str) or tname not in themes.ORDER:
                return None
            return {"intent": "theme", "target": tname}
        if name == "ssh":
            host = _check_host(args.get("host", ""))
            if host is None:
                return None
            return {"intent": "ssh", "target": host}
        if name == "ping_clusters":
            target = args.get("target", "")
            if not isinstance(target, str) or not target:
                return None
            if target != "all":
                target = _check_host(target)
                if target is None:
                    return None
            return {"intent": "ping", "target": target}

        if name == "focus_start":
            goal = args.get("goal", "")
            if not isinstance(goal, str):
                return None
            return {"intent": "focus", "op": "start", "text": goal}
        if name == "focus_break":
            return {"intent": "focus", "op": "break", "text": ""}
        if name == "focus_skip":
            return {"intent": "focus", "op": "skip", "text": ""}
        if name == "focus_stop":
            return {"intent": "focus", "op": "stop", "text": ""}
        if name == "focus_where":
            return {"intent": "focus", "op": "where", "text": ""}
        if name == "focus_jot":
            text = args.get("text", "")
            if not isinstance(text, str):
                return None
            return {"intent": "focus", "op": "jot", "text": text}
        if name == "focus_next":
            return {"intent": "focus", "op": "next", "text": ""}

        return None
    except Exception as e:
        print("routermap.to_intent: %s" % e, file=sys.stderr)
        return None


def _selftest():
    class _FakeRouter:
        timeout = 2.5

        def _has(self, exe):
            return exe in ("nvidia-smi", "sensors")

        def _run(self, argv, timeout):
            return 1, ""

        def _install(self, name, confident):
            return nl.Answer("sudo apt install %s" % name, "install %s" % name,
                             "", "recipe", confident, [])

        def _uninstall(self, name, confident):
            return nl.Answer("sudo apt remove %s" % name, "uninstall %s" % name,
                             "", "recipe", confident, [])

        def _update(self, name, confident):
            return nl.Answer("sudo apt install --only-upgrade %s" % name,
                             "update %s" % name, "", "recipe", confident, [])

        def _check_installed(self, name):
            return nl.Answer("command -v %s" % name, "check %s" % name,
                             "", "recipe", True, [])

    r = _FakeRouter()
    samples = [
        ("install", {"name": "codex"}, "install codex"),
        ("uninstall", {"name": "codex"}, "uninstall codex"),
        ("update_tool", {"name": "codex"}, "update codex"),
        ("is_installed", {"name": "codex"}, "is codex installed"),
        ("update_system", {}, "update the system"),
        ("reboot", {}, "reboot"),
        ("port_user", {"port": "8080"}, "what uses port 8080"),
        ("kill_port", {"port": "8080"}, "kill port 8080"),
        ("open_ports", {}, "open ports"),
        ("my_ip", {}, "my ip"),
        ("public_ip", {}, "public ip"),
        ("default_route", {}, "default route"),
        ("wifi_networks", {}, "wifi networks"),
        ("ping_host", {"host": "example.com"}, "ping example.com"),
        ("disk_space", {}, "disk space"),
        ("biggest_files", {}, "biggest files"),
        ("folder_sizes", {}, "folder sizes"),
        ("memory_usage", {}, "memory usage"),
        ("cpu_info", {}, "cpu info"),
        ("gpu_status", {}, "gpu status"),
        ("temperature", {}, "temperature"),
        ("uptime", {}, "uptime"),
        ("kernel_version", {}, "kernel version"),
        ("os_version", {}, "os version"),
        ("top_mem", {}, "top mem"),
        ("top_cpu", {}, "top cpu"),
        ("extract", {"file": "a.zip"}, "extract a.zip"),
        ("unit_status", {"unit": "nginx"}, "status of nginx"),
        ("unit_restart", {"unit": "nginx"}, "restart nginx"),
        ("unit_logs", {"unit": "nginx"}, "logs nginx"),
        ("failed_services", {}, "failed services"),
        ("list_services", {}, "list services"),
        ("who", {}, "who"),
        ("list_usb", {}, "list usb"),
        ("list_disks", {}, "list disks"),
        ("show_path", {}, "show path"),
        ("git_undo_commit", {}, "git undo last commit"),
        ("git_changes", {}, "git changes"),
        ("git_log", {"n": "5"}, "git last 5 commits"),
        ("find_files", {"name": "foo"}, "find files named foo"),
        ("grep_files", {"name": "foo"}, "grep for foo in files"),
        ("docker_ps", {}, "docker ps"),
        ("docker_ps_all", {}, "docker ps all"),
        ("docker_cleanup", {}, "docker cleanup"),
        ("python_venv", {}, "python venv"),
    ]
    for name, args, line in samples:
        a = to_answer(r, name, args, line)
        print("%-18s %s" % (name, a.command if a else None))
    intents = [
        ("theme", {"name": "aurora"}, "switch to aurora theme"),
        ("ssh", {"host": "nas"}, "ssh nas"),
        ("ping_clusters", {"target": "all"}, "ping all clusters"),
        ("focus_start", {"goal": "write code"}, "focus on write code"),
        ("focus_break", {}, "take a break"),
        ("focus_skip", {}, "skip break"),
        ("focus_stop", {}, "stop focus"),
        ("focus_where", {}, "where was i"),
        ("focus_jot", {"text": "buy milk"}, "note to self buy milk"),
        ("focus_next", {}, "next step"),
    ]
    for name, args, line in intents:
        print("%-18s %s" % (name, to_intent(name, args, line)))


if __name__ == "__main__":
    _selftest()
