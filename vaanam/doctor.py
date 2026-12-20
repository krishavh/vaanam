"""Health report for optional Vaanam features (vaanam --doctor)."""

import ctypes
import json
import os
import shutil
import socket
import sys
import urllib.error
import urllib.request

from . import __version__
from . import ai as ai_mod
from . import clusters as clusters_mod
from . import config as config_mod
from . import hosts as hosts_mod
from . import platform
# No new helpers were needed in vaanam/platform.py: IS_MAC, brew_prefix,
# player_argv and recorder_argv already cover the macOS checks below.


def _color_enabled() -> bool:
    try:
        return bool(sys.stdout.isatty())
    except Exception:
        return False


class _Out:
    """Aligned plain-text output with optional ANSI colors."""

    def __init__(self):
        self.color = _color_enabled()

    def _c(self, code: str, text: str) -> str:
        if self.color:
            return f"\x1b[{code}m{text}\x1b[0m"
        return text

    def ok(self, name: str, msg: str) -> None:
        print(f"{self._c('32', 'ok')}  {name}: {msg}")

    def opt(self, name: str, msg: str) -> None:
        print(f"{self._c('2', '--')}  {name}: {msg}")

    def bad(self, name: str, msg: str) -> None:
        print(f"{self._c('31', '!!')}  {name}: {msg}")


def _reason(exc: BaseException) -> str:
    """Short human-readable reason for a network/IO error."""
    if isinstance(exc, urllib.error.HTTPError):
        return f"HTTP {exc.code}"
    if isinstance(exc, urllib.error.URLError):
        r = exc.reason
        t = str(r).lower()
        if isinstance(r, ConnectionRefusedError) or "refused" in t:
            return "connection refused"
        if isinstance(r, (socket.timeout, TimeoutError)) or "timed out" in t or "timeout" in t:
            return "timeout"
        if isinstance(r, socket.gaierror) or "name or service" in t or "nodename" in t:
            return "address could not be resolved"
        return str(r)
    if isinstance(exc, (socket.timeout, TimeoutError)):
        return "timeout"
    if isinstance(exc, ConnectionRefusedError):
        return "connection refused"
    if isinstance(exc, socket.gaierror):
        return "address could not be resolved"
    msg = str(exc).strip()
    if msg:
        return msg.splitlines()[0]
    return exc.__class__.__name__


def _parse_tcp(url: str):
    """Parse tcp://host:port (IPv6 in brackets allowed). Returns (host, port) or (None, None)."""
    rest = url[len("tcp://"):]
    if "/" in rest:
        rest = rest.split("/", 1)[0]
    if rest.startswith("["):
        end = rest.find("]")
        if end < 0:
            return None, None
        host = rest[1:end]
        tail = rest[end + 1:]
        if not tail.startswith(":"):
            return None, None
        port_s = tail[1:]
    else:
        if ":" not in rest:
            return None, None
        host, port_s = rest.rsplit(":", 1)
    try:
        port = int(port_s)
    except Exception:
        return None, None
    if not host or not (0 < port < 65536):
        return None, None
    return host, port


def _tcp_check(host: str, port: int, timeout: float):
    try:
        with socket.create_connection((host, port), timeout=timeout):
            return True, ""
    except Exception as exc:
        return False, _reason(exc)


def _check_python(out: _Out) -> None:
    v = sys.version_info
    ver = f"{v.major}.{v.minor}.{v.micro}"
    if (v.major, v.minor) >= (3, 10):
        out.ok("python", ver)
    else:
        out.bad("python", f"{ver} (need >= 3.10)")


def _check_gtk(out: _Out) -> None:
    import gi
    gi.require_version("Gtk", "3.0")
    gi.require_version("Vte", "2.91")
    from gi.repository import Gtk, Vte
    gtk_v = f"{Gtk.get_major_version()}.{Gtk.get_minor_version()}.{Gtk.get_micro_version()}"
    vte_v = f"{Vte.get_major_version()}.{Vte.get_minor_version()}.{Vte.get_micro_version()}"
    out.ok("gtk / vte", f"Gtk {gtk_v}, Vte {vte_v}")


def _check_cairo(out: _Out) -> None:
    import cairo  # noqa: F401
    import gi
    try:
        gi.require_foreign("cairo")
        out.ok("cairo bridge", "python3-gi-cairo present")
    except Exception:
        out.ok("cairo bridge", "built-in (python3-gi-cairo not needed)")


def _check_opengl(out: _Out) -> None:
    platform.load_lib("epoxy")
    out.ok("opengl", "libepoxy loaded")


def _check_os(out: _Out) -> None:
    out.ok("os", platform.os_label())


def _check_brew(out: _Out) -> None:
    if not platform.IS_MAC:
        return
    prefix = platform.brew_prefix()
    if prefix:
        out.ok("homebrew", prefix)
    else:
        out.bad("homebrew", "not found (install from brew.sh)")


def _check_config(out: _Out, cfg) -> None:
    if cfg is None:
        out.bad("config", "could not be loaded")
        return
    path = cfg.path
    if os.path.exists(path):
        out.ok("config", f"{path} (exists)")
    else:
        out.opt("config", f"{path} (not created yet, using defaults)")


def _check_local(out: _Out, cfg) -> None:
    if cfg is None:
        return
    if not getattr(cfg, "has_local", False):
        return
    n = getattr(cfg, "local_keys", 0)
    out.ok("local overrides", f"{cfg.local_path} ({n} keys)")


def _check_ai(out: _Out, cfg) -> None:
    if cfg is None:
        out.bad("ai", "no config")
        return
    base = ai_mod.resolve_base_url(cfg)
    if not base:
        out.opt("ai", "off (set ai.base_url or VAANAM_AI_URL)")
        return
    try:
        headers = {"Accept": "application/json", "User-Agent": "vaanam/0.1"}
        key = ai_mod.resolve_api_key(cfg)
        if key:
            headers["Authorization"] = "Bearer " + key
        req = urllib.request.Request(base + "/models", headers=headers, method="GET")
        resp = urllib.request.urlopen(req, timeout=3)
        try:
            raw = resp.read(1024 * 1024)
        finally:
            try:
                resp.close()
            except Exception:
                pass
        obj = json.loads(raw.decode("utf-8", "replace"))
        items = obj.get("data") if isinstance(obj, dict) else obj
        model = ""
        if isinstance(items, list):
            for item in items:
                if isinstance(item, dict):
                    mid = item.get("id")
                    if isinstance(mid, str) and mid.strip():
                        model = mid.strip()
                        break
                elif isinstance(item, str) and item.strip():
                    model = item.strip()
                    break
        if model:
            out.ok("ai", f"{base} (model: {model})")
        else:
            out.ok("ai", f"{base} (no model listed)")
    except Exception as exc:
        out.bad("ai", f"not reachable: {_reason(exc)}")


def _check_ai_monitor(out: _Out, cfg) -> None:
    if cfg is None:
        out.bad("ai monitor", "no config")
        return
    url = str(cfg.get("ai.health_url", "") or "").strip()
    if not url:
        out.opt("ai monitor", "off (set ai.health_url)")
        return
    try:
        req = urllib.request.Request(
            url,
            headers={"Accept": "application/json", "User-Agent": "vaanam/0.1"},
            method="GET",
        )
        resp = urllib.request.urlopen(req, timeout=3)
        try:
            resp.read(65536)
        finally:
            try:
                resp.close()
            except Exception:
                pass
        out.ok("ai monitor", url)
    except Exception as exc:
        out.bad("ai monitor", f"{url} not reachable: {_reason(exc)}")


def _check_voice_in(out: _Out, cfg) -> None:
    argv = platform.recorder_argv(16000, 1)
    rec = os.path.basename(argv[0]) if argv else None
    if rec:
        out.ok("voice in", f"recorder: {rec}")
    elif platform.IS_MAC:
        out.bad("voice in", "no recorder found (install sox or ffmpeg)")
    else:
        out.bad("voice in", "no recorder found (install pipewire-utils / pulseaudio-utils / alsa-utils)")
    if cfg is None:
        return
    stt = str(cfg.get("voice.stt_url", "") or "").strip()
    if not stt:
        out.opt("voice in", "stt off (set voice.stt_url)")
        return
    if stt == "local://whisper":
        if shutil.which("whisper-cli") and os.path.isfile(config_mod.WHISPER_MODEL):
            out.ok("voice in", "local Whisper base.en")
        else:
            out.bad("voice in", "missing whisper-cli or " + config_mod.WHISPER_MODEL)
    elif stt.startswith("tcp://"):
        host, port = _parse_tcp(stt)
        if host is None:
            out.bad("voice in", f"bad stt_url: {stt}")
            return
        ok, reason = _tcp_check(host, port, 2.0)
        if ok:
            out.ok("voice in", f"stt {host}:{port}")
        else:
            out.bad("voice in", f"stt {host}:{port} not reachable: {reason}")
    elif stt.startswith("http://") or stt.startswith("https://"):
        out.ok("voice in", f"stt {stt}")
    else:
        out.bad("voice in", f"unknown stt_url: {stt}")


def _check_voice_out(out: _Out, cfg) -> None:
    if cfg is None:
        out.bad("voice out", "no config")
        return
    if not bool(cfg.get("voice.speak", True)):
        out.opt("voice out", "off (voice.speak is false)")
        return
    tts = str(cfg.get("voice.tts_url", "") or "").strip()
    if not tts:
        out.opt("voice out", "off (set voice.tts_url)")
        return
    if tts == "local://say":
        if os.access("/usr/bin/say", os.X_OK):
            out.ok("voice out", "macOS say")
        else:
            out.bad("voice out", "macOS say missing")
    elif tts.startswith("tcp://"):
        host, port = _parse_tcp(tts)
        if host is None:
            out.bad("voice out", f"bad tts_url: {tts}")
            return
        ok, reason = _tcp_check(host, port, 2.0)
        if ok:
            out.ok("voice out", f"tts {host}:{port}")
        else:
            out.bad("voice out", f"tts {host}:{port} not reachable: {reason}")
    elif tts.startswith("http://") or tts.startswith("https://"):
        out.ok("voice out", f"tts {tts}")
    else:
        out.bad("voice out", f"unknown tts_url: {tts}")


def _check_hosts(out: _Out) -> None:
    hs = hosts_mod.load_hosts()
    if hs:
        out.ok("ssh hosts", f"{len(hs)} in ~/.ssh/config")
    else:
        out.opt("ssh hosts", "none in ~/.ssh/config")


def _check_clusters(out: _Out, cfg) -> None:
    if cfg is None:
        out.bad("clusters", "no config")
        return
    entries = cfg.get("clusters", []) or []
    if not isinstance(entries, list) or not entries:
        out.opt("clusters", "none configured")
        return
    out.ok("clusters", f"{len(entries)} configured")
    for entry in entries:
        if not isinstance(entry, dict):
            continue
        name = str(entry.get("name", "?"))
        host = str(entry.get("host", "?"))
        port = entry.get("port", 22)
        try:
            res = clusters_mod.check(entry)
            if res.get("ok"):
                ms = res.get("ms")
                if ms is not None:
                    out.ok("clusters", f"{name} {host}:{port} ({ms:.0f} ms)")
                else:
                    out.ok("clusters", f"{name} {host}:{port} (ok)")
            else:
                detail = res.get("detail") or "down"
                out.bad("clusters", f"{name} {host}:{port} down: {detail}")
        except Exception as exc:
            out.bad("clusters", f"{name} {host}:{port} error: {exc}")


def _check_suggest(out: _Out) -> None:
    try:
        from . import suggest as suggest_mod
        eng = suggest_mod.SuggestEngine()
        eng.load()
        n_hist = len(getattr(eng, "_history", []) or [])
        n_cmds = len(getattr(suggest_mod, "COMMANDS", {}) or {})
        out.ok("suggestions", f"{n_hist} history lines, {n_cmds} commands in table")
    except Exception as exc:
        out.bad("suggestions", str(exc))


def _check_plain(out: _Out) -> None:
    try:
        from . import nl as nl_mod
        n_rec = len(getattr(nl_mod, "RECIPES", {}) or {})
        n_pat = len(getattr(nl_mod, "PATTERNS", []) or [])
        out.ok("plain english", f"{n_rec} recipes, {n_pat} patterns")
    except Exception as exc:
        out.bad("plain english", str(exc))


def _check_session(out: _Out) -> None:
    if platform.IS_MAC:
        out.ok("session", "macOS (Quartz)")
        return
    stype = os.environ.get("XDG_SESSION_TYPE", "") or "unknown"
    present = []
    for var in ("WAYLAND_DISPLAY", "DISPLAY", "XDG_RUNTIME_DIR"):
        if os.environ.get(var):
            present.append(var)
    if present:
        out.ok("session", f"{stype} ({', '.join(present)})")
    else:
        out.bad("session", f"{stype} (no display env vars)")


def _check_app_name(out: _Out) -> None:
    if not platform.IS_MAC:
        return
    try:
        ok = bool(platform.mac_app_identity("Vaanam", platform.mac_icon_path()))
    except Exception:
        ok = False
    if ok:
        out.ok("app name", "Vaanam")
    else:
        out.opt("app name", "shows as Python (could not set the bundle name)")


def _check_focus(out: _Out, cfg) -> None:
    try:
        from . import focus as focus_mod
        sess = focus_mod.FocusSession(cfg)
        snap = sess.snapshot()
        parked = len(sess.parking(1000))
        out.ok("focus", f"{snap.get('sprints_today', 0)} sprints today, "
                        f"streak {snap.get('streak_days', 0)} days, "
                        f"{parked} parked thoughts")
    except Exception as exc:
        out.bad("focus", str(exc))


def _check_focus_sound(out: _Out) -> None:
    argv = platform.player_argv("/tmp/vaanam-check.wav", 0.25)
    player = os.path.basename(argv[0]) if argv else "none"
    out.ok("focus sound player", player)


def _check_router_model(out: _Out) -> None:
    try:
        from . import routermodel
        found = routermodel.find()
        if found:
            binary, model_dir = found
            out.ok("router model", f"{model_dir} via {binary}")
        else:
            out.opt("router model", "not installed (rules and the AI model are used)")
    except Exception as exc:
        out.bad("router model", str(exc))


def main() -> int:
    out = _Out()
    cfg = None
    try:
        cfg = config_mod.load()
    except Exception as exc:
        out.bad("config", f"load failed: {exc}")

    checks = [
        ("os", lambda: _check_os(out)),
        ("homebrew", lambda: _check_brew(out)),
        ("python", lambda: _check_python(out)),
        ("gtk / vte", lambda: _check_gtk(out)),
        ("cairo bridge", lambda: _check_cairo(out)),
        ("opengl", lambda: _check_opengl(out)),
        ("config", lambda: _check_config(out, cfg)),
        ("local overrides", lambda: _check_local(out, cfg)),
        ("ai", lambda: _check_ai(out, cfg)),
        ("ai monitor", lambda: _check_ai_monitor(out, cfg)),
        ("voice in", lambda: _check_voice_in(out, cfg)),
        ("voice out", lambda: _check_voice_out(out, cfg)),
        ("ssh hosts", lambda: _check_hosts(out)),
        ("clusters", lambda: _check_clusters(out, cfg)),
        ("suggestions", lambda: _check_suggest(out)),
        ("plain english", lambda: _check_plain(out)),
        ("session", lambda: _check_session(out)),
        ("app name", lambda: _check_app_name(out)),
        ("focus", lambda: _check_focus(out, cfg)),
        ("focus sound player", lambda: _check_focus_sound(out)),
        ("router model", lambda: _check_router_model(out)),
    ]
    for name, fn in checks:
        try:
            fn()
        except Exception as exc:
            out.bad(name, str(exc))

    path = cfg.path if cfg is not None else "?"
    print(f"vaanam {__version__}  \u00b7  config: {path}")
    return 0
