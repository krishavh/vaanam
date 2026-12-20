"""Platform differences (Linux and macOS) behind one small module: libraries, fonts, processes, stats."""

import ctypes
import ctypes.util
import glob
import os
import platform
import re
import shlex
import shutil
import struct
import subprocess
import sys
import threading
import time

IS_MAC = sys.platform == "darwin"
IS_LINUX = sys.platform.startswith("linux")
if IS_MAC:
    NAME = "macos"
elif IS_LINUX:
    NAME = "linux"
else:
    NAME = "other"


_fork_lock = threading.Lock()
_fork_main = 0
_fork_worker = 0


def fork_count():
    """Return (main_thread_forks, worker_thread_forks) counted in _run."""
    with _fork_lock:
        return (_fork_main, _fork_worker)


def _run(argv, timeout=1.5):
    """Run argv without a shell; return stdout text or None."""
    global _fork_main, _fork_worker
    try:
        if threading.current_thread() is threading.main_thread():
            with _fork_lock:
                _fork_main += 1
        else:
            with _fork_lock:
                _fork_worker += 1
    except Exception:
        pass
    try:
        r = subprocess.run(argv, capture_output=True, text=True, timeout=timeout)
        if r.returncode != 0:
            return None
        return r.stdout
    except Exception:
        return None


def _read_text(path):
    try:
        with open(path, "r", encoding="utf-8", errors="replace") as f:
            return f.read()
    except (OSError, ValueError):
        return None


def _read_int(path):
    txt = _read_text(path)
    if txt is None:
        return None
    try:
        return int(txt.strip())
    except ValueError:
        return None


def is_mac():
    """True on macOS, or when VAANAM_TEST_OS=macos is set."""
    v = os.environ.get("VAANAM_TEST_OS", "").strip().lower()
    if v == "macos":
        return True
    if v == "linux":
        return False
    return IS_MAC


def pkg_manager():
    """Return 'brew', 'apt', or None for the current platform."""
    try:
        if is_mac():
            if shutil.which("brew") or brew_prefix():
                return "brew"
            return None
        if shutil.which("apt") or shutil.which("apt-get"):
            return "apt"
        return None
    except Exception:
        return None


def os_label():
    """Human readable OS name; never raises."""
    try:
        if IS_MAC:
            ver, _, machine = platform.mac_ver()
            ver = ver or platform.release() or "?"
            if machine:
                return "macOS %s (%s)" % (ver, machine)
            return "macOS %s" % ver
        if IS_LINUX:
            txt = _read_text("/etc/os-release")
            if txt:
                for line in txt.splitlines():
                    if line.startswith("PRETTY_NAME="):
                        val = line.split("=", 1)[1].strip()
                        if len(val) >= 2 and val[0] == '"' and val[-1] == '"':
                            val = val[1:-1]
                        if val:
                            return val
            return platform.system() or "Linux"
        return platform.system() or NAME
    except Exception:
        return NAME


_brew_cache = None
_brew_done = False


def brew_prefix():
    """Homebrew prefix, or None."""
    global _brew_cache, _brew_done
    if _brew_done:
        return _brew_cache
    _brew_done = True
    try:
        env = os.environ.get("HOMEBREW_PREFIX")
        if env and os.path.isdir(env):
            _brew_cache = env
            return _brew_cache
        for cand in ("/opt/homebrew", "/usr/local"):
            if os.path.isfile(os.path.join(cand, "bin", "brew")):
                _brew_cache = cand
                return _brew_cache
    except Exception:
        pass
    _brew_cache = None
    return None


_LIB_NAMES = {
    "epoxy": ("libepoxy.so.0", "libepoxy.0.dylib", "epoxy"),
    "cairo": ("libcairo.so.2", "libcairo.2.dylib", "cairo"),
    "gobject": ("libgobject-2.0.so.0", "libgobject-2.0.0.dylib", "gobject-2.0"),
    "pangocairo": ("libpangocairo-1.0.so.0", "libpangocairo-1.0.0.dylib", "pangocairo-1.0"),
    "gtk3": ("libgtk-3.so.0", "libgtk-3.0.dylib", "gtk-3"),
    "c": ("libc.so.6", "libSystem.B.dylib", "c"),
}
_lib_cache = {}


def load_lib(key):
    """Load a shared library by logical key; results are cached per key."""
    if key in _lib_cache:
        return _lib_cache[key]
    if key not in _LIB_NAMES:
        raise OSError("unknown library key: %s" % key)
    linux_name, mac_name, short = _LIB_NAMES[key]
    if not IS_MAC:
        try:
            lib = ctypes.CDLL(linux_name)
        except OSError as exc:
            raise OSError("cannot load %s (%s): %s" % (key, linux_name, exc))
        _lib_cache[key] = lib
        return lib
    tried = []
    cands = [mac_name]
    prefix = brew_prefix()
    if prefix:
        cands.append(os.path.join(prefix, "lib", mac_name))
    cands.append(os.path.join("/opt/homebrew/lib", mac_name))
    cands.append(os.path.join("/usr/local/lib", mac_name))
    seen = set()
    for c in cands:
        if c in seen:
            continue
        seen.add(c)
        tried.append(c)
        try:
            lib = ctypes.CDLL(c)
            _lib_cache[key] = lib
            return lib
        except OSError:
            pass
    found = None
    try:
        found = ctypes.util.find_library(short)
    except Exception:
        found = None
    if found:
        tried.append(found)
        try:
            lib = ctypes.CDLL(found)
            _lib_cache[key] = lib
            return lib
        except OSError:
            pass
    raise OSError("cannot load %s; tried: %s" % (key, ", ".join(tried)))


def malloc_trim():
    """Return freed heap pages to the OS on Linux; no-op elsewhere. Never raises."""
    if not IS_LINUX:
        return
    try:
        lib = load_lib("c")
        fn = getattr(lib, "malloc_trim", None)
        if fn is None:
            return
        fn.argtypes = [ctypes.c_size_t]
        fn.restype = ctypes.c_int
        fn(0)
    except Exception:
        pass


def ui_font(spec):
    """Map a Pango font string to a font that exists on this platform."""
    if not IS_MAC or not spec:
        return spec
    if spec.startswith("Ubuntu Sans"):
        return "Helvetica Neue" + spec[len("Ubuntu Sans"):]
    if spec.startswith("Ubuntu Mono"):
        return "Menlo" + spec[len("Ubuntu Mono"):]
    return spec


def default_term_font():
    """Default terminal font description."""
    return "Menlo 13" if IS_MAC else "Ubuntu Mono 13"


def css_fix(css):
    """Rewrite font families in CSS text for the current platform."""
    if not IS_MAC or not css:
        return css
    return css.replace("Ubuntu Sans", "Helvetica Neue").replace("Ubuntu Mono", "Menlo")


_MAC_IDENTITY = None


def mac_identity_state():
    """Copy of the last mac_app_identity result, or None when never called."""
    if _MAC_IDENTITY is None:
        return None
    return dict(_MAC_IDENTITY)


def mac_icon_path():
    """Path to an icon file for the macOS app bundle, or None."""
    if not is_mac():
        return None
    try:
        cands = []
        bundle = os.environ.get("VAANAM_APP_BUNDLE", "").strip()
        if bundle:
            cands.append(os.path.join(bundle, "Contents", "Resources", "vaanam.icns"))
        pkg_dir = os.path.dirname(os.path.abspath(__file__))
        cands.append(os.path.join(pkg_dir, "..", "assets", "vaanam.icns"))
        cands.append(os.path.expanduser(
            "~/Applications/Vaanam.app/Contents/Resources/vaanam.icns"))
        cands.append(os.path.join(pkg_dir, "..", "data", "vaanam.png"))
        for c in cands:
            try:
                if os.path.isfile(c):
                    return os.path.abspath(c)
            except Exception:
                continue
    except Exception:
        pass
    return None


def mac_app_identity(name="Vaanam", icon_path=None):
    """Set the macOS bundle name, process name and Dock icon. Returns True when the name was set."""
    global _MAC_IDENTITY
    if not is_mac():
        return False
    state = {"name": False, "icon": False}
    _MAC_IDENTITY = state
    try:
        objc_path = ctypes.util.find_library("objc")
        if not objc_path:
            return False
        objc = ctypes.CDLL(objc_path)
        try:
            ctypes.cdll.LoadLibrary("/System/Library/Frameworks/AppKit.framework/AppKit")
        except Exception:
            return False
        objc_getClass = objc.objc_getClass
        objc_getClass.restype = ctypes.c_void_p
        objc_getClass.argtypes = [ctypes.c_char_p]
        sel_registerName = objc.sel_registerName
        sel_registerName.restype = ctypes.c_void_p
        sel_registerName.argtypes = [ctypes.c_char_p]
        msg_send = objc.objc_msgSend

        def _msg(restype, *argtypes):
            return ctypes.cast(msg_send, ctypes.CFUNCTYPE(restype, *argtypes))

        def _cls(nm):
            return objc_getClass(nm)

        def _sel(nm):
            return sel_registerName(nm)

        def _responds(obj, sel):
            if not obj or not sel:
                return False
            try:
                fn = _msg(ctypes.c_bool, ctypes.c_void_p, ctypes.c_void_p, ctypes.c_void_p)
                return bool(fn(obj, _sel(b"respondsToSelector:"), sel))
            except Exception:
                return False

        def _nsstring(text):
            cls = _cls(b"NSString")
            if not cls:
                return None
            sel = _sel(b"stringWithUTF8String:")
            if not _responds(cls, sel):
                return None
            fn = _msg(ctypes.c_void_p, ctypes.c_void_p, ctypes.c_void_p, ctypes.c_char_p)
            return fn(cls, sel, text.encode("utf-8"))

        name_str = _nsstring(name)
        if not name_str:
            return False

        nsbundle = _cls(b"NSBundle")
        if nsbundle:
            sel_main = _sel(b"mainBundle")
            main_bundle = None
            if _responds(nsbundle, sel_main):
                main_bundle = _msg(ctypes.c_void_p, ctypes.c_void_p, ctypes.c_void_p)(
                    nsbundle, sel_main)
            if main_bundle:
                key = _nsstring("CFBundleName")
                if key:
                    setter = _msg(None, ctypes.c_void_p, ctypes.c_void_p,
                                  ctypes.c_void_p, ctypes.c_void_p)
                    set_sel = _sel(b"setObject:forKey:")
                    for dict_sel in (b"localizedInfoDictionary", b"infoDictionary"):
                        dsel = _sel(dict_sel)
                        if not _responds(main_bundle, dsel):
                            continue
                        d = _msg(ctypes.c_void_p, ctypes.c_void_p, ctypes.c_void_p)(
                            main_bundle, dsel)
                        if not d:
                            continue
                        if not _responds(d, set_sel):
                            continue
                        setter(d, set_sel, name_str, key)
                        state["name"] = True

        nsproc = _cls(b"NSProcessInfo")
        if nsproc:
            sel_pi = _sel(b"processInfo")
            pi = None
            if _responds(nsproc, sel_pi):
                pi = _msg(ctypes.c_void_p, ctypes.c_void_p, ctypes.c_void_p)(
                    nsproc, sel_pi)
            if pi:
                sel_setname = _sel(b"setProcessName:")
                if _responds(pi, sel_setname):
                    _msg(None, ctypes.c_void_p, ctypes.c_void_p, ctypes.c_void_p)(
                        pi, sel_setname, name_str)

        if icon_path:
            try:
                exists = os.path.isfile(icon_path)
            except Exception:
                exists = False
            if exists:
                nsimage = _cls(b"NSImage")
                if nsimage:
                    sel_alloc = _sel(b"alloc")
                    alloc = None
                    if _responds(nsimage, sel_alloc):
                        alloc = _msg(ctypes.c_void_p, ctypes.c_void_p, ctypes.c_void_p)(
                            nsimage, sel_alloc)
                    if alloc:
                        path_str = _nsstring(icon_path)
                        if path_str:
                            sel_init = _sel(b"initWithContentsOfFile:")
                            img = None
                            if _responds(alloc, sel_init):
                                img = _msg(ctypes.c_void_p, ctypes.c_void_p,
                                           ctypes.c_void_p, ctypes.c_void_p)(
                                    alloc, sel_init, path_str)
                            if img:
                                nsapp = _cls(b"NSApplication")
                                if nsapp:
                                    sel_shared = _sel(b"sharedApplication")
                                    app = None
                                    if _responds(nsapp, sel_shared):
                                        app = _msg(ctypes.c_void_p, ctypes.c_void_p,
                                                   ctypes.c_void_p)(
                                            nsapp, sel_shared)
                                    if app:
                                        sel_icon = _sel(b"setApplicationIconImage:")
                                        if _responds(app, sel_icon):
                                            _msg(None, ctypes.c_void_p, ctypes.c_void_p,
                                                 ctypes.c_void_p)(
                                                app, sel_icon, img)
                                            state["icon"] = True
    except Exception:
        pass
    return bool(state["name"])


def _mac_pid_cwd(pid):
    try:
        lib = ctypes.CDLL("/usr/lib/libproc.dylib", use_errno=True)
        fn = lib.proc_pidinfo
        fn.argtypes = [ctypes.c_int, ctypes.c_int, ctypes.c_uint64,
                       ctypes.c_void_p, ctypes.c_int]
        fn.restype = ctypes.c_int
        buf = ctypes.create_string_buffer(2352)
        n = fn(pid, 9, 0, buf, 2352)
        if n <= 0:
            return None
        raw = buf.raw[152:]
        end = raw.find(b"\0")
        if end >= 0:
            raw = raw[:end]
        path = raw.decode("utf-8", "replace")
        if path.startswith("/"):
            return path
    except Exception:
        pass
    return None


def _parse_ps_rows(text):
    """Parse `ps -axo pid=,time=,comm=` output into [(pid, cpu_seconds, name)]."""
    rows = []
    try:
        for line in (text or "").splitlines():
            s = line.strip()
            if not s:
                continue
            parts = s.split(None, 2)
            if len(parts) < 3:
                continue
            try:
                pid = int(parts[0])
            except ValueError:
                continue
            secs = _parse_ps_time(parts[1])
            if secs is None:
                continue
            comm = parts[2].strip()
            if not comm:
                continue
            name = comm.rsplit("/", 1)[-1]
            if not name:
                continue
            rows.append((pid, secs, name))
    except Exception:
        return []
    return rows


def _parse_procargs2(raw):
    """Parse KERN_PROCARGS2 buffer into argv list, or None."""
    try:
        if not raw or len(raw) < 4:
            return None
        argc = struct.unpack("i", raw[:4])[0]
        if argc <= 0 or argc > 4096:
            return None
        rest = raw[4:]
        i = rest.find(b"\0")
        if i < 0:
            return None
        rest = rest[i + 1:]
        while rest.startswith(b"\0"):
            rest = rest[1:]
        args = []
        for _ in range(argc):
            j = rest.find(b"\0")
            if j < 0:
                break
            arg = rest[:j]
            rest = rest[j + 1:]
            args.append(arg.decode("utf-8", "replace"))
        if not args:
            return None
        return args
    except Exception:
        return None


def _lsof_cwd(pid):
    out = _run(["lsof", "-a", "-p", str(pid), "-d", "cwd", "-Fn"], timeout=1.0)
    if not out:
        return None
    for line in out.splitlines():
        if line.startswith("n"):
            path = line[1:].strip()
            if path.startswith("/"):
                return path
    return None


def pid_cwd(pid):
    """Current working directory of a process, or None."""
    try:
        pid = int(pid)
    except (TypeError, ValueError):
        return None
    if pid <= 0:
        return None
    if IS_MAC:
        path = _mac_pid_cwd(pid)
        if path:
            return path
        return _lsof_cwd(pid)
    try:
        return os.readlink("/proc/%d/cwd" % pid)
    except OSError:
        return None


_fg_cache = {}
_fg_cache_order = []
_fg_cache_lock = threading.Lock()
_FG_CACHE_MAX = 64
_fg_source = "libproc"

_fg_fallback = {}
_fg_fallback_order = []
_fg_fallback_lock = threading.Lock()
_FG_FALLBACK_MAX = 64
_FG_FALLBACK_TTL = 2.0
_FG_MISS = object()


def _fg_fallback_get(shell_pid):
    with _fg_fallback_lock:
        item = _fg_fallback.get(shell_pid)
        if item is None:
            return _FG_MISS
        ts, result = item
        if time.monotonic() - ts > _FG_FALLBACK_TTL:
            return _FG_MISS
        if result is None:
            return None
        tpgid, argv = result
        return (tpgid, list(argv))


def _fg_fallback_put(shell_pid, result):
    with _fg_fallback_lock:
        now = time.monotonic()
        if result is not None:
            tpgid, argv = result
            stored = (tpgid, list(argv))
        else:
            stored = None
        if shell_pid in _fg_fallback:
            _fg_fallback[shell_pid] = (now, stored)
            return
        _fg_fallback[shell_pid] = (now, stored)
        _fg_fallback_order.append(shell_pid)
        while len(_fg_fallback_order) > _FG_FALLBACK_MAX:
            old = _fg_fallback_order.pop(0)
            _fg_fallback.pop(old, None)


def _fg_cache_get(tpgid):
    with _fg_cache_lock:
        return _fg_cache.get(tpgid)


def _fg_cache_put(tpgid, argv):
    with _fg_cache_lock:
        if tpgid in _fg_cache:
            return
        _fg_cache[tpgid] = argv
        _fg_cache_order.append(tpgid)
        while len(_fg_cache_order) > _FG_CACHE_MAX:
            old = _fg_cache_order.pop(0)
            _fg_cache.pop(old, None)


def _mac_tpgid_libproc(pid):
    try:
        lib = ctypes.CDLL("/usr/lib/libproc.dylib", use_errno=True)
        fn = lib.proc_pidinfo
        fn.argtypes = [ctypes.c_int, ctypes.c_int, ctypes.c_uint64,
                       ctypes.c_void_p, ctypes.c_int]
        fn.restype = ctypes.c_int
        buf = ctypes.create_string_buffer(136)
        n = fn(pid, 3, 0, buf, 136)
        if n != 136:
            return None
        raw = buf.raw
        tpgid = struct.unpack_from("<I", raw, 112)[0]
        if tpgid <= 0:
            return None
        return int(tpgid)
    except Exception:
        return None


def _mac_argv_sysctl(pid):
    try:
        lib = load_lib("c")
        sysctl = lib.sysctl
        sysctl.restype = ctypes.c_int
        sysctl.argtypes = [ctypes.POINTER(ctypes.c_int), ctypes.c_uint,
                           ctypes.c_void_p, ctypes.POINTER(ctypes.c_size_t),
                           ctypes.c_void_p, ctypes.c_size_t]
        mib = (ctypes.c_int * 3)(1, 49, pid)
        size = ctypes.c_size_t(0)
        kr = sysctl(mib, 3, None, ctypes.byref(size), None, 0)
        if kr != 0 or size.value <= 0:
            return None
        buf = ctypes.create_string_buffer(size.value)
        kr = sysctl(mib, 3, buf, ctypes.byref(size), None, 0)
        if kr != 0:
            return None
        raw = buf.raw[:size.value]
        return _parse_procargs2(raw)
    except Exception:
        return None


def foreground(shell_pid):
    """(tpgid, argv) of the foreground process group leader on macOS, or None."""
    global _fg_source
    if not is_mac():
        return None
    try:
        shell_pid = int(shell_pid)
    except (TypeError, ValueError):
        return None
    if shell_pid <= 0:
        return None
    tpgid = _mac_tpgid_libproc(shell_pid)
    used_fallback = False
    if tpgid is None:
        used_fallback = True
        cached = _fg_fallback_get(shell_pid)
        if cached is not _FG_MISS:
            return cached
        _fg_source = "ps"
        out = _run(["ps", "-o", "tpgid=", "-p", str(shell_pid)], timeout=1.0)
        if not out:
            _fg_fallback_put(shell_pid, None)
            return None
        try:
            tpgid = int(out.strip().split()[0])
        except (ValueError, IndexError):
            _fg_fallback_put(shell_pid, None)
            return None
        if tpgid <= 0:
            _fg_fallback_put(shell_pid, None)
            return None
    cached = _fg_cache_get(tpgid)
    if cached is not None:
        argv = list(cached)
    else:
        argv = _mac_argv_sysctl(tpgid)
        if argv is None:
            used_fallback = True
            cached_fb = _fg_fallback_get(shell_pid)
            if cached_fb is not _FG_MISS:
                return cached_fb
            _fg_source = "ps"
            out = _run(["ps", "-o", "command=", "-p", str(tpgid)], timeout=1.0)
            if not out:
                _fg_fallback_put(shell_pid, None)
                return None
            line = out.strip()
            if not line:
                _fg_fallback_put(shell_pid, None)
                return None
            try:
                parts = shlex.split(line)
            except ValueError:
                parts = line.split()
            argv = parts or None
        if argv is None:
            _fg_fallback_put(shell_pid, None)
            return None
        _fg_cache_put(tpgid, list(argv))
    result = (tpgid, list(argv))
    if used_fallback:
        _fg_fallback_put(shell_pid, result)
    return result


def foreground_cmd(shell_pid):
    """argv of the foreground process group leader of the terminal owned by shell_pid."""
    try:
        shell_pid = int(shell_pid)
    except (TypeError, ValueError):
        return None
    if shell_pid <= 0:
        return None
    if is_mac():
        res = foreground(shell_pid)
        if res is None:
            return None
        return res[1]
    try:
        with open("/proc/%d/stat" % shell_pid, "r", encoding="utf-8", errors="replace") as f:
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
        return parts or None
    except Exception:
        return None


def _parse_ps_time(text):
    try:
        s = (text or "").strip()
        if not s:
            return None
        parts = s.split(":")
        if len(parts) == 2:
            return float(parts[0]) * 60.0 + float(parts[1])
        if len(parts) == 3:
            return float(parts[0]) * 3600.0 + float(parts[1]) * 60.0 + float(parts[2])
        return float(s)
    except (TypeError, ValueError):
        return None


def proc_cpu_ticks(pid):
    """User+system CPU seconds of a process, or None."""
    try:
        pid = int(pid)
    except (TypeError, ValueError):
        return None
    if pid <= 0:
        return None
    if is_mac():
        try:
            return _get_sampler().proc_cpu(pid)
        except Exception:
            return None
    try:
        with open("/proc/%d/stat" % pid, "r", encoding="utf-8", errors="replace") as f:
            raw = f.read()
        i = raw.rfind(")")
        if i < 0:
            return None
        rest = raw[i + 1:].split()
        if len(rest) < 13:
            return None
        utime = int(rest[11])
        stime = int(rest[12])
        try:
            clk = float(os.sysconf("SC_CLK_TCK"))
        except (ValueError, OSError, AttributeError):
            clk = 100.0
        if clk <= 0.0:
            clk = 100.0
        return (utime + stime) / clk
    except Exception:
        return None


def player_argv(path, volume):
    """Command that plays a WAV file at volume 0..1, or None."""
    try:
        volume = float(volume)
    except (TypeError, ValueError):
        volume = 0.25
    volume = max(0.0, min(1.0, volume))
    if IS_MAC:
        if shutil.which("afplay"):
            return ["afplay", "-v", "%.2f" % volume, path]
        return None
    if shutil.which("pw-play"):
        return ["pw-play", "--volume", "%.3f" % volume, path]
    if shutil.which("paplay"):
        n = int(volume * 65536)
        return ["paplay", "--volume=%d" % n, path]
    if shutil.which("aplay"):
        return ["aplay", "-q", path]
    return None


def recorder_argv(rate, channels):
    """Command that records raw s16le PCM on stdout, or None."""
    try:
        rate = int(rate)
        channels = int(channels)
    except (TypeError, ValueError):
        return None
    if IS_MAC:
        if shutil.which("sox"):
            return ["sox", "-q", "-d", "-t", "raw", "-r", str(rate), "-c", str(channels),
                    "-e", "signed", "-b", "16", "-"]
        if shutil.which("ffmpeg"):
            return ["ffmpeg", "-loglevel", "quiet", "-f", "avfoundation", "-i", ":0",
                    "-ar", str(rate), "-ac", str(channels), "-f", "s16le", "-"]
        return None
    if shutil.which("pw-record"):
        return ["pw-record", "--rate", str(rate), "--channels", str(channels),
                "--format", "s16", "-"]
    if shutil.which("parecord"):
        return ["parecord", "--rate=%d" % rate, "--channels=%d" % channels,
                "--format=s16le", "--raw"]
    if shutil.which("arecord"):
        return ["arecord", "-q", "-f", "S16_LE", "-r", str(rate), "-c", str(channels),
                "-t", "raw"]
    return None


def stream_player_argv(rate, channels):
    """Command that plays raw s16le PCM from stdin, or None."""
    try:
        rate = int(rate)
        channels = int(channels)
    except (TypeError, ValueError):
        return None
    if IS_MAC:
        if shutil.which("sox"):
            return ["sox", "-q", "-t", "raw", "-r", str(rate), "-c", str(channels),
                    "-e", "signed", "-b", "16", "-", "-d"]
        if shutil.which("ffplay"):
            return ["ffplay", "-loglevel", "quiet", "-nodisp", "-autoexit",
                    "-f", "s16le", "-ar", str(rate), "-ac", str(channels), "-i", "-"]
        return None
    if shutil.which("pw-play"):
        return ["pw-play", "--rate", str(rate), "--channels", str(channels),
                "--format", "s16", "-"]
    if shutil.which("paplay"):
        return ["paplay", "--raw", "--rate=%d" % rate, "--channels=%d" % channels,
                "--format=s16le"]
    if shutil.which("aplay"):
        return ["aplay", "-q", "-f", "S16_LE", "-r", str(rate), "-c", str(channels),
                "-t", "raw"]
    return None


def open_url_argv(url):
    """Command that opens a URL in the default browser."""
    if IS_MAC:
        return ["open", url]
    return ["xdg-open", url]


def _parse_vm_stat(text):
    try:
        m = re.search(r"page size of (\d+) bytes", text or "")
        if not m:
            return None
        page = int(m.group(1))
        if page <= 0:
            return None
        vals = {}
        for line in (text or "").splitlines():
            if ":" not in line:
                continue
            key, rest = line.split(":", 1)
            key = key.strip().lower()
            rest = rest.strip().rstrip(".")
            try:
                vals[key] = int(rest)
            except ValueError:
                continue
        active = vals.get("pages active", 0)
        wired = vals.get("pages wired down", 0)
        comp = vals.get("pages occupied by compressor", 0)
        return (active + wired + comp) * page
    except Exception:
        return None


def _parse_netstat(text):
    try:
        seen = set()
        rx = 0
        tx = 0
        for line in (text or "").splitlines():
            parts = line.split()
            if len(parts) < 10:
                continue
            name = parts[0]
            network = parts[2]
            if not network.startswith("<Link#"):
                continue
            if name.startswith("lo"):
                continue
            if name in seen:
                continue
            seen.add(name)
            try:
                rx += int(parts[6])
                tx += int(parts[9])
            except ValueError:
                continue
        return (rx, tx)
    except Exception:
        return None


def _parse_pmset(text):
    try:
        m = re.search(r"(\d+)%", text or "")
        if not m:
            return None
        pct = int(m.group(1))
        return max(0.0, min(1.0, pct / 100.0))
    except Exception:
        return None


def _parse_boottime(text):
    try:
        m = re.search(r"sec\s*=\s*(\d+)", text or "")
        if not m:
            return None
        return int(m.group(1))
    except Exception:
        return None


class _VmStatistics64(ctypes.Structure):
    _fields_ = [
        ("free_count", ctypes.c_uint32),
        ("active_count", ctypes.c_uint32),
        ("inactive_count", ctypes.c_uint32),
        ("wire_count", ctypes.c_uint32),
        ("zero_fill_count", ctypes.c_uint64),
        ("reactivations", ctypes.c_uint64),
        ("pageins", ctypes.c_uint64),
        ("pageouts", ctypes.c_uint64),
        ("faults", ctypes.c_uint64),
        ("cow_faults", ctypes.c_uint64),
        ("lookups", ctypes.c_uint64),
        ("hits", ctypes.c_uint64),
        ("purges", ctypes.c_uint64),
        ("purgeable_count", ctypes.c_uint32),
        ("speculative_count", ctypes.c_uint32),
        ("decompressions", ctypes.c_uint64),
        ("compressions", ctypes.c_uint64),
        ("swapins", ctypes.c_uint64),
        ("swapouts", ctypes.c_uint64),
        ("compressor_page_count", ctypes.c_uint32),
        ("throttled_count", ctypes.c_uint32),
        ("external_page_count", ctypes.c_uint32),
        ("internal_page_count", ctypes.c_uint32),
        ("total_uncompressed_pages_in_compressor", ctypes.c_uint64),
    ]


class MacSampler:
    """Background sampler for macOS: one daemon thread, lock-guarded values."""

    def __init__(self):
        self._lock = threading.Lock()
        self._mem = None
        self._net = None
        self._batt = None
        self._boot = None
        self._procs = []
        self._mem_source = "ctypes"
        self._net_source = "netstat"
        self._procs_source = "ps"
        self._use_vm_stat = False
        self._page_size = None
        self._total_mem = None
        self._loop_count = 0
        self._started = False
        self._thread = None

    def start(self):
        if self._started:
            return
        self._started = True
        t = threading.Thread(target=self._loop, name="vaanam-mac-sampler", daemon=True)
        self._thread = t
        t.start()

    def _loop(self):
        while True:
            try:
                self._step()
            except Exception:
                pass
            time.sleep(1.0)

    def _step(self):
        n = self._loop_count
        self._loop_count += 1
        mem = self._sample_mem()
        if mem is not None:
            with self._lock:
                self._mem = mem
        if n % 2 == 0:
            net = self._sample_net()
            if net is not None:
                with self._lock:
                    self._net = net
        if n % 30 == 0:
            batt = self._sample_batt()
            if batt is not None:
                with self._lock:
                    self._batt = batt
        if self._boot is None:
            boot = self._sample_boot()
            if boot is not None:
                self._boot = boot
        if n % 3 == 0:
            procs = self._sample_procs()
            if procs is not None:
                with self._lock:
                    self._procs = procs

    def _sysctl_uint64(self, name):
        try:
            lib = load_lib("c")
            sysctlbyname = lib.sysctlbyname
            sysctlbyname.restype = ctypes.c_int
            sysctlbyname.argtypes = [ctypes.c_char_p, ctypes.c_void_p,
                                     ctypes.POINTER(ctypes.c_size_t),
                                     ctypes.c_void_p, ctypes.c_size_t]
            val = ctypes.c_uint64(0)
            size = ctypes.c_size_t(ctypes.sizeof(val))
            kr = sysctlbyname(name.encode("utf-8"), ctypes.byref(val),
                              ctypes.byref(size), None, 0)
            if kr != 0:
                return None
            return int(val.value)
        except Exception:
            return None

    def _mem_ctypes(self):
        lib = load_lib("c")
        mach_host_self = lib.mach_host_self
        mach_host_self.restype = ctypes.c_uint
        mach_host_self.argtypes = []
        host_statistics64 = lib.host_statistics64
        host_statistics64.restype = ctypes.c_int
        host_statistics64.argtypes = [ctypes.c_uint, ctypes.c_int, ctypes.c_void_p,
                                      ctypes.POINTER(ctypes.c_uint)]
        vmstat = _VmStatistics64()
        count = ctypes.c_uint(ctypes.sizeof(_VmStatistics64) // 4)
        kr = host_statistics64(mach_host_self(), 4, ctypes.byref(vmstat),
                               ctypes.byref(count))
        if kr != 0:
            return None, None
        page_size = self._page_size
        if page_size is None:
            page_size = self._sysctl_uint64("hw.pagesize")
            if page_size:
                self._page_size = page_size
        total = self._total_mem
        if total is None:
            total = self._sysctl_uint64("hw.memsize")
            if total:
                self._total_mem = total
        if not page_size or not total:
            return None, None
        used = (int(vmstat.active_count) + int(vmstat.wire_count) +
                int(vmstat.compressor_page_count)) * int(page_size)
        return used, int(total)

    def _sample_mem(self):
        if not self._use_vm_stat:
            try:
                used, total = self._mem_ctypes()
                if used is not None and total is not None:
                    self._mem_source = "ctypes"
                    return (used, total)
            except Exception:
                pass
            self._use_vm_stat = True
        try:
            total = self._total_mem
            if total is None:
                out = _run(["sysctl", "-n", "hw.memsize"])
                if out:
                    total = int(out.strip())
                    if total > 0:
                        self._total_mem = total
            if not total:
                return None
            out = _run(["vm_stat"])
            if not out:
                return None
            used = _parse_vm_stat(out)
            if used is None:
                return None
            self._mem_source = "vm_stat"
            return (used, total)
        except Exception:
            return None

    def _sample_net(self):
        try:
            out = _run(["netstat", "-ibn"])
            if not out:
                return None
            val = _parse_netstat(out)
            if val is not None:
                self._net_source = "netstat"
            return val
        except Exception:
            return None

    def _sample_batt(self):
        try:
            out = _run(["pmset", "-g", "batt"])
            if not out:
                return None
            return _parse_pmset(out)
        except Exception:
            return None

    def _sample_boot(self):
        try:
            out = _run(["sysctl", "-n", "kern.boottime"])
            if not out:
                return None
            return _parse_boottime(out)
        except Exception:
            return None

    def _sample_procs(self):
        try:
            out = _run(["ps", "-axo", "pid=,time=,comm="], timeout=2.0)
            if not out:
                return None
            rows = _parse_ps_rows(out)
            if rows is not None:
                self._procs_source = "ps"
            return rows
        except Exception:
            return None

    def snapshot(self):
        with self._lock:
            return {
                "mem": self._mem,
                "net": self._net,
                "batt": self._batt,
                "boot": self._boot,
                "procs": list(self._procs),
                "mem_source": self._mem_source,
                "net_source": self._net_source,
                "procs_source": self._procs_source,
            }

    def mem(self):
        with self._lock:
            return self._mem

    def net(self):
        with self._lock:
            return self._net

    def batt(self):
        with self._lock:
            return self._batt

    def uptime(self):
        with self._lock:
            boot = self._boot
        if boot is None:
            return None
        return max(0.0, time.time() - boot)

    def procs(self):
        with self._lock:
            return list(self._procs)

    def proc_cpu(self, pid):
        with self._lock:
            for p, secs, name in self._procs:
                if p == pid:
                    return secs
        return None


_sampler = None
_sampler_lock = threading.Lock()


def _get_sampler():
    global _sampler
    if _sampler is not None:
        return _sampler
    with _sampler_lock:
        if _sampler is None:
            s = MacSampler()
            s.start()
            _sampler = s
    return _sampler


def top_processes():
    """Newest [(pid, cpu_seconds, name)] on macOS, or None on Linux."""
    if not is_mac():
        return None
    try:
        return _get_sampler().procs()
    except Exception:
        return []


class Stats:
    """System numbers for the HUD; same meaning as the Linux /proc readers."""

    _mem_cache = None
    _mem_total = None
    _net_cache = None
    _batt_cache = None

    @staticmethod
    def cpu_times():
        if IS_MAC:
            return Stats._mac_cpu_times()
        try:
            with open("/proc/stat", "r") as f:
                line = f.readline()
            parts = line.split()
            if len(parts) < 5 or parts[0] != "cpu":
                return None
            vals = [int(p) for p in parts[1:9]]
            idle = vals[3] + (vals[4] if len(vals) > 4 else 0)
            tot = sum(vals)
            return (float(tot - idle), float(tot))
        except Exception:
            return None

    @staticmethod
    def _mac_cpu_times():
        try:
            lib = load_lib("c")
            mach_host_self = lib.mach_host_self
            mach_host_self.restype = ctypes.c_uint
            mach_host_self.argtypes = []
            host_statistics = lib.host_statistics
            host_statistics.restype = ctypes.c_int
            host_statistics.argtypes = [ctypes.c_uint, ctypes.c_int, ctypes.c_void_p,
                                        ctypes.POINTER(ctypes.c_uint)]
            arr = (ctypes.c_uint32 * 4)()
            count = ctypes.c_uint(4)
            kr = host_statistics(mach_host_self(), 3, ctypes.byref(arr),
                                 ctypes.byref(count))
            if kr != 0:
                return None
            user = int(arr[0])
            system = int(arr[1])
            idle = int(arr[2])
            nice = int(arr[3])
            busy = user + system + nice
            total = user + system + idle + nice
            return (float(busy), float(total))
        except Exception:
            return None

    @staticmethod
    def mem():
        if is_mac():
            try:
                return _get_sampler().mem()
            except Exception:
                return None
        try:
            with open("/proc/meminfo", "r") as f:
                txt = f.read()
        except OSError:
            return None
        info = {}
        for line in txt.splitlines():
            if ":" not in line:
                continue
            key, rest = line.split(":", 1)
            parts = rest.split()
            if not parts:
                continue
            try:
                info[key.strip()] = int(parts[0])
            except ValueError:
                continue
        total_kb = info.get("MemTotal", 0)
        if total_kb <= 0:
            return None
        avail_kb = info.get("MemAvailable")
        if avail_kb is None:
            avail_kb = info.get("MemFree", 0) + info.get("Buffers", 0) + info.get("Cached", 0)
        used_kb = max(0, total_kb - avail_kb)
        return (used_kb * 1024, total_kb * 1024)

    @staticmethod
    def _mac_mem():
        try:
            total = Stats._mem_total
            if total is None:
                out = _run(["sysctl", "-n", "hw.memsize"])
                if not out:
                    return None
                total = int(out.strip())
                if total <= 0:
                    return None
                Stats._mem_total = total
            out = _run(["vm_stat"])
            if not out:
                return None
            used = _parse_vm_stat(out)
            if used is None:
                return None
            return (used, total)
        except Exception:
            return None

    @staticmethod
    def net():
        if is_mac():
            try:
                return _get_sampler().net()
            except Exception:
                return None
        try:
            with open("/proc/net/dev", "r") as f:
                txt = f.read()
        except OSError:
            return None
        rx = 0
        tx = 0
        for line in txt.splitlines():
            if ":" not in line:
                continue
            name, rest = line.split(":", 1)
            if name.strip() == "lo":
                continue
            parts = rest.split()
            if len(parts) < 9:
                continue
            try:
                rx += int(parts[0])
                tx += int(parts[8])
            except ValueError:
                continue
        return (rx, tx)

    @staticmethod
    def temp():
        if IS_MAC:
            return None
        preferred = []
        first = None
        try:
            for zone in sorted(glob.glob("/sys/class/thermal/thermal_zone*")):
                raw = _read_int(os.path.join(zone, "temp"))
                if raw is None:
                    continue
                t = raw / 1000.0
                if t <= 0.0 or t > 200.0:
                    continue
                if first is None:
                    first = t
                ztype = (_read_text(os.path.join(zone, "type")) or "").strip().lower()
                if "x86_pkg_temp" in ztype or "cpu" in ztype or "acpitz" in ztype:
                    preferred.append(t)
            for hw in sorted(glob.glob("/sys/class/hwmon/hwmon*")):
                name = (_read_text(os.path.join(hw, "name")) or "").strip().lower()
                if "coretemp" not in name:
                    continue
                raw = _read_int(os.path.join(hw, "temp1_input"))
                if raw is None:
                    continue
                t = raw / 1000.0
                if 0.0 < t <= 200.0:
                    preferred.append(t)
        except Exception:
            pass
        if preferred:
            return max(preferred)
        return first

    @staticmethod
    def battery():
        if is_mac():
            try:
                return _get_sampler().batt()
            except Exception:
                return None
        try:
            for path in sorted(glob.glob("/sys/class/power_supply/BAT*/capacity")):
                val = _read_int(path)
                if val is None:
                    continue
                return max(0.0, min(1.0, val / 100.0))
        except Exception:
            pass
        return None

    @staticmethod
    def uptime():
        if is_mac():
            try:
                return _get_sampler().uptime()
            except Exception:
                return None
        try:
            with open("/proc/uptime", "r") as f:
                parts = f.read().split()
            if not parts:
                return None
            return float(parts[0])
        except Exception:
            return None


def _time_calls(fn, n=50):
    t0 = time.perf_counter()
    for _ in range(n):
        try:
            fn()
        except Exception:
            pass
    return (time.perf_counter() - t0) * 1000.0 / n


if __name__ == "__main__":
    print("NAME:", NAME)
    print("os_label:", os_label())
    print("brew_prefix:", brew_prefix())
    for _key in ("epoxy", "cairo", "gobject", "pangocairo", "gtk3", "c"):
        try:
            load_lib(_key)
            print("load_lib %s: ok" % _key)
        except Exception as _exc:
            print("load_lib %s: %s" % (_key, _exc))
    print("cpu_times:", Stats.cpu_times())
    print("mem:", Stats.mem())
    print("net:", Stats.net())
    print("uptime:", Stats.uptime())
    print("battery:", Stats.battery())
    print("player_argv:", player_argv("/tmp/x.wav", 0.25))
    print("recorder_argv:", recorder_argv(16000, 1))
    print("pid_cwd:", pid_cwd(os.getpid()))
    print("foreground_cmd:", foreground_cmd(os.getpid()))

    if is_mac():
        try:
            s = _get_sampler()
            deadline = time.time() + 3.0
            while time.time() < deadline:
                snap = s.snapshot()
                if snap["mem"] is not None and snap["net"] is not None and snap["procs"]:
                    break
                time.sleep(0.05)
        except Exception:
            pass

    dt_cpu = _time_calls(lambda: Stats.cpu_times())
    print("timing cpu_times: %.2f ms (ctypes)" % dt_cpu)
    dt_mem = _time_calls(lambda: Stats.mem())
    print("timing mem: %.2f ms (cache)" % dt_mem)
    dt_net = _time_calls(lambda: Stats.net())
    print("timing net: %.2f ms (cache)" % dt_net)
    dt_fg = _time_calls(lambda: foreground_cmd(os.getpid()))
    fg_src = "libproc" if _fg_source == "libproc" else "ps"
    print("timing foreground_cmd: %.2f ms (%s)" % (dt_fg, fg_src))
    dt_tp = _time_calls(lambda: top_processes())
    tp_rows = 0
    try:
        tp = top_processes()
        if tp:
            tp_rows = len(tp)
    except Exception:
        pass
    print("timing top_processes: %.2f ms (cache), %d rows" % (dt_tp, tp_rows))

    if is_mac():
        try:
            snap = _get_sampler().snapshot()
            print("sampler: mem=%s net=%s procs=%s" % (
                snap.get("mem_source", "?"), snap.get("net_source", "?"),
                snap.get("procs_source", "?")))
        except Exception:
            print("sampler: mem=? net=? procs=?")
    else:
        print("sampler: not used")

    if is_mac():
        try:
            pid = os.getpid()
            lib_tpgid = _mac_tpgid_libproc(pid)
            out = _run(["ps", "-o", "tpgid=", "-p", str(pid)], timeout=1.0)
            ps_tpgid = None
            if out:
                try:
                    ps_tpgid = int(out.strip().split()[0])
                except (ValueError, IndexError):
                    ps_tpgid = None
            if lib_tpgid is not None and ps_tpgid is not None:
                status = "OK" if lib_tpgid == ps_tpgid else "MISMATCH"
                print("crosscheck tpgid: libproc=%s ps=%s %s" % (lib_tpgid, ps_tpgid, status))
            else:
                print("crosscheck tpgid: libproc=%s ps=%s MISMATCH" % (lib_tpgid, ps_tpgid))
        except Exception:
            print("crosscheck tpgid: error")
        try:
            s = _get_sampler()
            mem_ct = s._mem_ctypes()
            out = _run(["vm_stat"])
            used_vm = _parse_vm_stat(out) if out else None
            total_vm = s._total_mem
            if mem_ct[0] is not None and used_vm is not None and total_vm:
                diff = abs(mem_ct[0] - used_vm) / float(max(1, used_vm))
                status = "OK" if diff < 0.10 else "MISMATCH"
                print("crosscheck mem: ctypes=(%d,%d) vm_stat=(%d,%d) %s" % (
                    mem_ct[0], mem_ct[1], used_vm, total_vm, status))
            else:
                print("crosscheck mem: ctypes=%s vm_stat=%s MISMATCH" % (mem_ct, used_vm))
        except Exception:
            print("crosscheck mem: error")

    if is_mac():
        _icon = mac_icon_path()
        mac_app_identity("Vaanam", _icon)
        _st = mac_identity_state() or {}
        _name_s = "ok" if _st.get("name") else "failed"
        if _st.get("icon"):
            _icon_s = "ok"
        elif _icon:
            _icon_s = "failed"
        else:
            _icon_s = "none"
        print("app_identity: name=%s icon=%s" % (_name_s, _icon_s))
    else:
        print("app_identity: not macOS")

    main_forks, worker_forks = fork_count()
    print("main_thread_forks: %d" % main_forks)
