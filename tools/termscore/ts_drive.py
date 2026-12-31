"""Outside part of termscore: starts the terminal from an adapter, proves facts, measures numbers."""

import json
import os
import re
import shlex
import shutil
import signal
import struct
import subprocess
import sys
import tempfile
import time
import zlib

import ts_report
import ts_screen
import ts_keys


TERMSCORE_PY = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "termscore.py")
KNOWN_KEYS = {
    "name", "root", "env", "files", "drop_env", "inside", "scripted", "shell",
    "gone", "cells_script", "tabs_script", "tabs20_script", "line_prefix",
    "facts", "window", "no_cmd_drop",
}
FACT_KEYS = {
    "id", "group", "title", "cmd", "script", "want", "never", "runs", "config",
    "absent", "pixels", "extra", "tries", "click",
}
RUN_KEYS = {"cmd", "script", "env", "config", "extra"}


class AdapterError(Exception):
    pass


def _die(msg):
    print("termscore: " + msg, file=sys.stderr)
    raise SystemExit(2)


def _me():
    return shlex.quote(sys.executable) + " " + shlex.quote(TERMSCORE_PY)


def _replace_basic(text, home, root, shot):
    out = text
    out = out.replace("{home}", home)
    out = out.replace("{root}", root)
    out = out.replace("{me}", _me())
    out = out.replace("{shot}", shot)
    return out


def _replace(text, home, root, cmd="", script="", shot=""):
    if not isinstance(text, str):
        return text
    cmd = _replace_basic(cmd, home, root, shot)
    script = _replace_basic(script, home, root, shot)
    out = _replace_basic(text, home, root, shot)
    out = out.replace("{cmd}", cmd)
    out = out.replace("{script}", script)
    return out


def _replace_list(items, home, root, cmd="", script="", shot=""):
    return [_replace(x, home, root, cmd, script, shot) for x in items]


def _replace_dict(d, home, root, cmd="", script="", shot=""):
    return {k: _replace(v, home, root, cmd, script, shot) for k, v in d.items()}


def _load_adapter(path):
    try:
        with open(path, "r", encoding="utf-8") as f:
            data = json.load(f)
    except Exception as exc:
        _die("cannot read adapter %s: %s" % (path, exc))
    if not isinstance(data, dict):
        _die("adapter is not an object")
    unknown = set(data) - KNOWN_KEYS
    if unknown:
        _die("unknown adapter keys: " + ", ".join(sorted(unknown)))
    if "name" not in data:
        _die("adapter has no name")
    base = os.path.dirname(os.path.abspath(path))
    root = data.get("root", ".")
    root = os.path.normpath(os.path.join(base, root))
    data["_root"] = root
    data["_dir"] = base
    for key in ("inside", "scripted"):
        if key in data:
            argv = data[key]
            if not isinstance(argv, list) or not argv:
                _die("adapter %s must be a non-empty list" % key)
            first = argv[0].replace("{root}", root)
            if not _binary_exists(first):
                _die("missing binary: %s" % first)
    facts = data.get("facts", [])
    if not isinstance(facts, list):
        _die("adapter facts must be a list")
    for fact in facts:
        if not isinstance(fact, dict):
            _die("fact is not an object")
        unknown = set(fact) - FACT_KEYS
        if unknown:
            _die("unknown fact keys: " + ", ".join(sorted(unknown)))
        if "runs" in fact:
            for run in fact["runs"]:
                if not isinstance(run, dict):
                    _die("run is not an object")
                unknown = set(run) - RUN_KEYS
                if unknown:
                    _die("unknown run keys: " + ", ".join(sorted(unknown)))
    return data


def _binary_exists(name):
    if os.path.sep in name:
        return os.path.isfile(name) and os.access(name, os.X_OK)
    return shutil.which(name) is not None


def _check_screen(adapter):
    if adapter.get("window", True) is False:
        return
    if os.environ.get("TERMSCORE_HERE") == "1":
        return
    wd = os.environ.get("WAYLAND_DISPLAY")
    if wd and re.match(r"^wayland-\d+$", wd):
        _die("refusing to open a window on a real Wayland screen (WAYLAND_DISPLAY=%s); "
             "set TERMSCORE_HERE=1 to allow" % wd)
    if not wd and os.environ.get("DISPLAY"):
        _die("refusing to open a window on a real X11 screen (DISPLAY=%s); "
             "set TERMSCORE_HERE=1 to allow" % os.environ.get("DISPLAY"))


def _build_env(adapter, home, root, extra=None):
    env = os.environ.copy()
    for name in adapter.get("drop_env", []):
        if name.endswith("*"):
            prefix = name[:-1]
            for k in list(env):
                if k.startswith(prefix):
                    del env[k]
        else:
            env.pop(name, None)
    for k, v in (adapter.get("env") or {}).items():
        env[k] = _replace(str(v), home, root)
    if extra:
        for k, v in extra.items():
            env[k] = _replace(str(v), home, root)
    env["PYTHONDONTWRITEBYTECODE"] = "1"
    return env


def _write_files(adapter, home, root):
    for rel, text in (adapter.get("files") or {}).items():
        path = os.path.join(home, rel)
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "w", encoding="utf-8") as f:
            f.write(_replace(str(text), home, root))


def _insert_extra(argv, extra):
    if not extra:
        return argv
    out = list(argv)
    try:
        idx = out.index("--script")
    except ValueError:
        out.extend(extra)
        return out
    return out[:idx] + list(extra) + out[idx:]


class Start:
    """One started terminal process with its own home folder."""

    def __init__(self, adapter, argv_fn, home=None, env_extra=None, config=None, extra=None, append=None):
        self.adapter = adapter
        self.root = adapter["_root"]
        self._owned = home is None
        self.home = home if home is not None else tempfile.mkdtemp(prefix="ts")
        self._log = None
        self.proc = None
        self.pid = None
        try:
            _write_files(adapter, self.home, self.root)
            if append:
                for rel, text in append.items():
                    path = os.path.join(self.home, rel)
                    os.makedirs(os.path.dirname(path), exist_ok=True)
                    with open(path, "a", encoding="utf-8") as f:
                        f.write(_replace(str(text), self.home, self.root))
            if config is not None:
                with open(os.path.join(self.home, "config.json"), "w", encoding="utf-8") as f:
                    json.dump(config, f)
            argv = argv_fn(self.home)
            argv = _insert_extra(argv, extra)
            env = _build_env(adapter, self.home, self.root, env_extra)
            self.log_path = os.path.join(self.home, "out.log")
            self._log = open(self.log_path, "wb")
            self.proc = subprocess.Popen(
                argv, cwd=self.home, env=env,
                stdin=subprocess.DEVNULL, stdout=self._log, stderr=subprocess.STDOUT,
                start_new_session=True,
            )
            self.pid = self.proc.pid
        except Exception:
            self.stop()
            if self._owned:
                self.remove()
            raise

    def text(self):
        try:
            with open(self.log_path, "rb") as f:
                return f.read().decode("utf-8", "replace")
        except OSError:
            return ""

    def stop(self):
        if self.proc is not None and self.proc.poll() is None:
            try:
                os.killpg(self.pid, signal.SIGTERM)
            except OSError:
                pass
            try:
                self.proc.wait(timeout=3.0)
            except subprocess.TimeoutExpired:
                if self.proc.poll() is None:
                    try:
                        os.killpg(self.pid, signal.SIGKILL)
                    except OSError:
                        pass
                    try:
                        self.proc.wait(timeout=3.0)
                    except Exception:
                        pass
        if self._log is not None:
            try:
                self._log.close()
            except Exception:
                pass
            self._log = None

    def remove(self):
        if self._owned and self.home:
            _drop_home(self.home)
            self._owned = False


def _wait_file(path, timeout):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if os.path.exists(path):
            return True
        time.sleep(0.1)
    return False


def _wait_exit(proc, timeout):
    try:
        proc.wait(timeout=timeout)
        return True
    except subprocess.TimeoutExpired:
        return False


def _make_argv(adapter, key, home, cmd="", script="", extra=None):
    tmpl = adapter.get(key)
    if tmpl is None:
        return None
    tmpl = list(tmpl)
    if not cmd:
        drop = adapter.get("no_cmd_drop")
        if drop:
            n = len(drop)
            for i in range(len(tmpl) - n + 1):
                if tmpl[i:i + n] == drop:
                    del tmpl[i:i + n]
                    break
            cmd = ""
        else:
            cmd = adapter.get("shell", "exec bash")
    argv = _replace_list(tmpl, home, adapter["_root"], cmd, script,
                         os.path.join(home, "shot.png"))
    return argv


def _start_inside(adapter, cmd, home=None, env_extra=None, config=None, extra=None, append=None):
    def argv_fn(h):
        return _make_argv(adapter, "inside", h, cmd=cmd)
    return Start(adapter, argv_fn, home=home, env_extra=env_extra, config=config, extra=extra, append=append)


def _start_scripted(adapter, cmd, script, home=None, env_extra=None, config=None, extra=None, append=None):
    def argv_fn(h):
        return _make_argv(adapter, "scripted", h, cmd=cmd, script=script)
    return Start(adapter, argv_fn, home=home, env_extra=env_extra, config=config, extra=extra, append=append)


def inside(adapter, speed=True):
    if "inside" not in adapter:
        return None
    home = tempfile.mkdtemp(prefix="ts")
    st = None
    try:
        cmd = "%s --json %s" % (_me(), os.path.join(home, "r.json"))
        if not speed:
            cmd += " --no-speed"
        st = _start_inside(adapter, cmd, home=home)
        rpath = os.path.join(home, "r.json")
        deadline = time.monotonic() + 180.0
        exited_at = None
        while True:
            if os.path.exists(rpath):
                break
            now = time.monotonic()
            if now >= deadline:
                break
            if st.proc.poll() is not None:
                if exited_at is None:
                    exited_at = now
                elif now - exited_at >= 1.0:
                    break
            time.sleep(0.1)
        if not os.path.exists(rpath):
            return None
        try:
            with open(rpath, "r", encoding="utf-8") as f:
                return json.load(f)
        except Exception as exc:
            print("termscore: inside: bad json: %s" % exc, file=sys.stderr)
            return None
    finally:
        if st is not None:
            st.stop()
        _drop_home(home)


def _runs_from_text(text, prefix):
    runs = []
    cur = []
    for line in text.splitlines():
        if line.startswith(prefix):
            cur.append(line[len(prefix):])
        else:
            if cur:
                runs.append(cur)
                cur = []
    if cur:
        runs.append(cur)
    return runs


def _cells_once(adapter, pages):
    if "scripted" not in adapter or "cells_script" not in adapter:
        return {}
    home = tempfile.mkdtemp(prefix="ts")
    st = None
    try:
        cmd = "%s --paint; sleep 5" % _me()
        st = _start_scripted(adapter, cmd, adapter["cells_script"], home=home)
        _wait_exit(st.proc, 60.0)
        st.stop()
        text = st.text()
        prefix = adapter.get("line_prefix", "| ")
        runs = _runs_from_text(text, prefix)
        found = {}
        for n in pages:
            for run in runs:
                rows = ts_screen.judge_page(n, run)
                if not all(r["status"] == "not-measured" for r in rows):
                    found[n] = rows
                    break
        return found
    finally:
        if st is not None:
            st.stop()
        _drop_home(home)


def cells(adapter):
    if "scripted" not in adapter or "cells_script" not in adapter:
        return []
    pages = list(range(len(ts_screen.PAGES)))
    found = _cells_once(adapter, pages)
    missing = [n for n in pages if n not in found]
    if missing:
        more = _cells_once(adapter, missing)
        found.update(more)
    rows = []
    for n in pages:
        if n in found:
            rows.extend(found[n])
        else:
            for c in ts_screen.PAGES[n]:
                rows.append({"id": c.id, "group": "cells", "title": c.title,
                             "status": "not-measured", "raw": "page not found"})
    return rows


def _strip_esc(text):
    return re.sub(r"\x1b\[[0-9;?]*[ -/]*[@-~]|\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)|\x1b[@-Z\\-_]", "", text)


def _drop_script_echo(text):
    out = []
    for line in text.splitlines():
        if line.startswith("SCRIPT bad step"):
            continue
        out.append(line)
    return "\n".join(out)


def _scale_waits(script, factor):
    return re.sub(r"wait:(\d+(?:\.\d+)?)", lambda m: "wait:%g" % (float(m.group(1)) * factor), script)


def png_pixels(path):
    with open(path, "rb") as f:
        data = f.read()
    if data[:8] != b"\x89PNG\r\n\x1a\n":
        raise ValueError("not a PNG")
    pos = 8
    width = height = bitdepth = colortype = interlace = None
    idat = bytearray()
    while pos + 8 <= len(data):
        length = struct.unpack(">I", data[pos:pos + 4])[0]
        ctype = data[pos + 4:pos + 8]
        chunk = data[pos + 8:pos + 8 + length]
        pos += 12 + length
        if ctype == b"IHDR":
            width, height, bitdepth, colortype, _, _, interlace = struct.unpack(">IIBBBBB", chunk)
        elif ctype == b"IDAT":
            idat.extend(chunk)
        elif ctype == b"IEND":
            break
    if bitdepth != 8 or colortype not in (2, 6) or interlace != 0:
        raise ValueError("unsupported PNG")
    channels = 3 if colortype == 2 else 4
    raw = zlib.decompress(bytes(idat))
    stride = width * channels
    rows = []
    prev = bytearray(stride)
    p = 0
    for _ in range(height):
        ft = raw[p]
        p += 1
        line = bytearray(raw[p:p + stride])
        p += stride
        if ft == 1:
            for i in range(channels, stride):
                line[i] = (line[i] + line[i - channels]) & 0xFF
        elif ft == 2:
            for i in range(stride):
                line[i] = (line[i] + prev[i]) & 0xFF
        elif ft == 3:
            for i in range(stride):
                a = line[i - channels] if i >= channels else 0
                line[i] = (line[i] + ((a + prev[i]) >> 1)) & 0xFF
        elif ft == 4:
            for i in range(stride):
                a = line[i - channels] if i >= channels else 0
                b = prev[i]
                c = prev[i - channels] if i >= channels else 0
                pp = a + b - c
                pa = abs(pp - a)
                pb = abs(pp - b)
                pc = abs(pp - c)
                pr = a if (pa <= pb and pa <= pc) else (b if pb <= pc else c)
                line[i] = (line[i] + pr) & 0xFF
        rows.append(bytes(line))
        prev = line
    return width, height, rows, channels


def _first_line(text):
    lines = text.splitlines()
    if not lines:
        return ""
    return lines[0][:60]


def _judge_fact(adapter, fact, home, text):
    if "pixels" in fact:
        spec = fact["pixels"]
        rgb = spec.get("rgb", [0, 0, 0])
        near = int(spec.get("near", 12))
        need = int(spec.get("min", 200))
        shot = os.path.join(home, "shot.png")
        if not os.path.exists(shot):
            return ("not-supported", "no picture")
        try:
            w, h, rows, ch = png_pixels(shot)
        except Exception as exc:
            return ("not-supported", "bad picture: %s" % exc)
        count = 0
        for row in rows:
            for i in range(0, len(row), ch):
                r, g, b = row[i], row[i + 1], row[i + 2]
                if abs(r - rgb[0]) <= near and abs(g - rgb[1]) <= near and abs(b - rgb[2]) <= near:
                    count += 1
        if count >= need:
            return ("pass", "%d pixels" % count)
        return ("not-supported", "%d pixels, want %d" % (count, need))
    want = fact.get("want")
    never = fact.get("never")
    clean = _drop_script_echo(_strip_esc(text))
    if want:
        m = re.search(want, clean, re.M)
        if m:
            line = _first_line(m.group(0))
            if never and re.search(never, clean, re.M):
                m2 = re.search(never, clean, re.M)
                return ("fail", _first_line(m2.group(0)))
            return ("pass", line)
        if never:
            m2 = re.search(never, clean, re.M)
            if m2:
                return ("fail", _first_line(m2.group(0)))
        return ("not-supported", "not seen: " + want)
    if never:
        m2 = re.search(never, clean, re.M)
        if m2:
            return ("fail", _first_line(m2.group(0)))
        return ("pass", "not seen")
    return ("not-supported", "no want")


def _fact_run(adapter, fact, run, home, tries):
    cmd = run.get("cmd", fact.get("cmd"))
    if not cmd:
        cmd = None
    script = run.get("script", fact.get("script", ""))
    env_extra = run.get("env") or fact.get("env")
    config = run.get("config", fact.get("config"))
    extra = run.get("extra", fact.get("extra"))
    if "scripted" not in adapter:
        return ("not-supported", "no scripted start")
    st = None
    try:
        st = _start_scripted(adapter, cmd, script, home=home,
                             env_extra=env_extra, config=config, extra=extra)
        _wait_exit(st.proc, 60.0)
        st.stop()
        text = st.text()
        return _judge_fact(adapter, fact, home, text)
    finally:
        if st is not None:
            st.stop()


def _click_env(home):
    """No session bus means no desktop portal, so an opened link can only reach
    the handler inside the temp home, never the real browser of the owner."""
    addr = "unix:path=" + home + "/no-bus"
    return {
        "DBUS_SESSION_BUS_ADDRESS": addr,
        "DBUS_SYSTEM_BUS_ADDRESS": addr,
        "HOME": home,
        "XDG_CONFIG_HOME": home + "/.config",
    }


def _click_safe(environ_bytes, home, files):
    entries = environ_bytes.split(b"\x00")
    want = ("DBUS_SESSION_BUS_ADDRESS=unix:path=" + home + "/no-bus").encode("utf-8")
    if want not in entries:
        return False
    if ("HOME=" + home).encode("utf-8") not in entries:
        return False
    if ("XDG_CONFIG_HOME=" + home + "/.config").encode("utf-8") not in entries:
        return False
    if ".config/mimeapps.list" not in (files or {}):
        return False
    return True


def _click_run(adapter, fact, home):
    if "inside" not in adapter:
        return ("not-supported", "no inside start")
    x, y = fact["click"]
    if not ts_keys.leave_overview():
        return ("not-measured", "no real pointer here")
    st = None
    try:
        cmd = fact.get("cmd") or None
        st = _start_inside(adapter, cmd, home=home, env_extra=_click_env(home))
        try:
            with open("/proc/%d/environ" % st.pid, "rb") as f:
                environ = f.read()
        except OSError:
            environ = b""
        if not _click_safe(environ, home, adapter.get("files") or {}):
            return ("not-measured", "no safe place for an opened link")
        if not _wait_file(os.path.join(home, "ready"), 30.0):
            return ("not-measured", "no ready file")
        time.sleep(4.0)
        opened = os.path.join(home, "opened")
        for _ in range(4):
            if not ts_keys.ctrl_click(x, y):
                return ("not-measured", "no real pointer here")
            deadline = time.monotonic() + 1.5
            while time.monotonic() < deadline:
                if os.path.exists(opened):
                    break
                time.sleep(0.1)
            if os.path.exists(opened):
                break
        st.stop()
        text = st.text()
        if os.path.exists(opened):
            try:
                with open(opened, "r", encoding="utf-8") as f:
                    text = text + "\n" + f.read()
            except OSError:
                pass
        return _judge_fact(adapter, fact, home, text)
    finally:
        if st is not None:
            st.stop()


def facts(adapter):
    rows = []
    for fact in adapter.get("facts", []):
        fid = fact.get("id", "")
        group = fact.get("group", "facts")
        title = fact.get("title", "")
        if "absent" in fact:
            rows.append({"id": fid, "group": group, "title": title,
                         "status": "not-supported", "raw": str(fact["absent"])})
            continue
        if "click" in fact:
            status = "not-supported"
            raw = ""
            for attempt in range(2):
                home = tempfile.mkdtemp(prefix="ts")
                try:
                    status, raw = _click_run(adapter, fact, home)
                finally:
                    _drop_home(home)
                if status != "not-supported":
                    break
            if status != "pass":
                print("  %s %s: %s" % (status, fid, raw), file=sys.stderr)
            rows.append({"id": fid, "group": group, "title": title,
                         "status": status, "raw": raw})
            continue
        if "scripted" not in adapter:
            rows.append({"id": fid, "group": group, "title": title,
                         "status": "not-measured", "raw": "no scripted start"})
            continue
        runs = fact.get("runs")
        if runs is None:
            runs = [{"cmd": fact.get("cmd", ""), "script": fact.get("script", ""),
                     "env": fact.get("env"), "config": fact.get("config"),
                     "extra": fact.get("extra")}]
        tries = int(fact.get("tries", 2))
        status = "not-supported"
        raw = ""
        for attempt in range(tries):
            home = tempfile.mkdtemp(prefix="ts")
            try:
                last = None
                for run in runs:
                    r = dict(run)
                    if attempt > 0 and r.get("script"):
                        r["script"] = _scale_waits(r["script"], 2)
                    last = _fact_run(adapter, fact, r, home, attempt)
                status, raw = last if last else ("not-supported", "no run")
            finally:
                _drop_home(home)
            if status == "pass":
                break
        if status != "pass":
            print("  %s %s: %s" % (status, fid, raw), file=sys.stderr)
        rows.append({"id": fid, "group": group, "title": title,
                     "status": status, "raw": raw})
    return rows


def join(rows, fact_rows):
    by_id = {r["id"]: r for r in rows}
    out_facts = []
    for fr in fact_rows:
        fid = fr["id"]
        if fid in by_id:
            r = by_id[fid]
            if fr["status"] == "pass" and r["status"] != "pass":
                r["status"] = "pass"
                r["raw"] = "seen from outside: " + fr.get("raw", "")
            continue
        out_facts.append(fr)
    return rows, out_facts


def _own_kb(text):
    """Memory in kB that the program alone needs: anon + shmem + swap, without program files."""
    anon = shmem = swap = pss = None
    for line in text.splitlines():
        if line.startswith("Pss_Anon:"):
            anon = int(line.split()[1])
        elif line.startswith("Pss_Shmem:"):
            shmem = int(line.split()[1])
        elif line.startswith("SwapPss:"):
            swap = int(line.split()[1])
        elif line.startswith("Pss:"):
            pss = int(line.split()[1])
    if anon is not None:
        return (anon or 0) + (shmem or 0) + (swap or 0)
    return (pss or 0) + (swap or 0)


def _own_mb(pid):
    try:
        with open("/proc/%d/smaps_rollup" % pid, "r") as f:
            text = f.read()
    except OSError:
        return 0.0
    return _own_kb(text) * 1024 / 1e6


def _cpu_s(pid):
    """Seconds of CPU of all threads of the process."""
    total = 0
    try:
        names = os.listdir("/proc/%d/task" % pid)
    except OSError:
        return 0.0
    for name in names:
        try:
            with open("/proc/%d/task/%s/schedstat" % (pid, name), "r") as f:
                total += int(f.read().split()[0])
        except (OSError, ValueError, IndexError):
            continue
    return total / 1e9


def _cpu_pct(pid, secs):
    """Percent of one core by the measured time between two readings."""
    a = _cpu_s(pid)
    t0 = time.monotonic()
    time.sleep(secs)
    b = _cpu_s(pid)
    dt = time.monotonic() - t0
    if dt <= 0:
        return 0.0
    return (b - a) / dt * 100.0


def _exe_of(pid):
    try:
        return os.readlink("/proc/%d/exe" % pid)
    except OSError:
        return None


def _descendants(pid):
    out = []
    try:
        for name in os.listdir("/proc"):
            if not name.isdigit():
                continue
            try:
                with open("/proc/%s/stat" % name, "r") as f:
                    data = f.read()
                rp = data.rfind(")")
                parts = data[rp + 2:].split()
                ppid = int(parts[1])
                if ppid == pid:
                    out.append(int(name))
                    out.extend(_descendants(int(name)))
            except Exception:
                continue
    except OSError:
        pass
    return out


def _mem_mb(pid):
    exe = _exe_of(pid)
    total = _own_mb(pid)
    for d in _descendants(pid):
        if exe is not None and _exe_of(d) == exe:
            total += _own_mb(d)
    return round(total, 1)


def _prompt_samples(adapter, n=3):
    samples = []
    prompt_line = "PROMPT_COMMAND='[ -e \"$HOME/p.$$\" ] || echo \"$EPOCHREALTIME\" > \"$HOME/p.$$\"'\n"
    for _ in range(n):
        home = tempfile.mkdtemp(prefix="ts")
        st = None
        try:
            t0 = time.time()
            st = _start_inside(adapter, None, home=home, append={".bashrc": prompt_line})
            deadline = time.monotonic() + 30.0
            found = None
            while time.monotonic() < deadline:
                for name in os.listdir(home):
                    if name.startswith("p."):
                        try:
                            with open(os.path.join(home, name), "r") as f:
                                val = f.read().strip().replace(",", ".")
                            found = float(val)
                        except Exception:
                            pass
                        break
                if found is not None:
                    break
                time.sleep(0.05)
            if found is not None:
                samples.append((found - t0) * 1000.0)
        finally:
            if st is not None:
                st.stop()
            _drop_home(home)
    return samples


def _memory_samples(adapter):
    out = {}
    cmd = ("touch {home}/ready; while [ ! -e {home}/go ]; do sleep 0.1; done; "
           "i=0; seq -f 'line %07.0f the quick brown fox jumps over the lazy dog' 100000; "
           "touch {home}/done; exec sleep 300")
    home = tempfile.mkdtemp(prefix="ts")
    st = None
    try:
        st = _start_inside(adapter, cmd, home=home)
        if not _wait_file(os.path.join(home, "ready"), 60.0):
            return out
        time.sleep(4.0)
        out["mem_start_mb"] = _mem_mb(st.pid)
        open(os.path.join(home, "go"), "w").close()
        if not _wait_file(os.path.join(home, "done"), 60.0):
            return out
        time.sleep(3.0)
        out["mem_100k_mb"] = _mem_mb(st.pid)
    finally:
        if st is not None:
            st.stop()
        _drop_home(home)
    return out


def _rest(adapter):
    out = {}
    home = tempfile.mkdtemp(prefix="ts")
    st = None
    try:
        ts_keys.leave_overview()
        st = _start_inside(adapter, None, home=home)
        time.sleep(8.0)
        out["rest_pct"] = _cpu_pct(st.pid, 10.0)
        if ts_keys.minimize():
            time.sleep(6.0)
            out["rest_hidden_pct"] = _cpu_pct(st.pid, 10.0)
    finally:
        if st is not None:
            st.stop()
        _drop_home(home)
    return out


def _tabs20(adapter):
    if "tabs20_script" not in adapter or "scripted" not in adapter:
        return {}
    out = {}
    home = tempfile.mkdtemp(prefix="ts")
    st = None
    bashrc = (
        'n=1\n'
        'while ! mkdir "$HOME/n.$n" 2>/dev/null; do n=$((n+1)); done\n'
        "seq -f 'line %06.0f the quick brown fox jumps over the lazy dog' 10000\n"
        'touch "$HOME/r.$n"\n'
        'if [ "$n" -le 4 ]; then\n'
        '  while [ ! -e "$HOME/busy" ]; do sleep 0.1; done\n'
        '  while :; do\n'
        '    i=0\n'
        '    while [ $i -lt 40 ]; do echo "line $i the quick brown fox jumps over the lazy dog"; i=$((i+1)); done\n'
        '    sleep 0.05\n'
        '  done\n'
        'fi\n'
    )
    try:
        st = _start_scripted(adapter, None, adapter["tabs20_script"], home=home,
                             append={".bashrc": bashrc})
        deadline = time.monotonic() + 60.0
        ready = False
        while time.monotonic() < deadline:
            if all(os.path.exists(os.path.join(home, "r.%d" % i)) for i in range(1, 21)):
                ready = True
                break
            time.sleep(0.1)
        if not ready:
            print("termscore: tabs20: not all 20 tabs ready", file=sys.stderr)
            return {}
        time.sleep(4.0)
        out["tabs20_mb"] = _mem_mb(st.pid)
        deadline = time.monotonic() + 40.0
        med = None
        while time.monotonic() < deadline:
            m = re.search(r"TABTIME n=\d+ median=(\d+(?:\.\d+)?) worst=", st.text())
            if m:
                med = float(m.group(1))
                break
            time.sleep(0.2)
        if med is not None:
            out["tab_change_ms"] = med
        open(os.path.join(home, "busy"), "w").close()
        time.sleep(2.0)
        out["tabs20_pct"] = _cpu_pct(st.pid, 10.0)
    finally:
        if st is not None:
            st.stop()
        _drop_home(home)
    return out


def _tabs_memory(adapter):
    if "tabs_script" not in adapter or "scripted" not in adapter:
        return None
    home = tempfile.mkdtemp(prefix="ts")
    st = None
    prompt_line = "PROMPT_COMMAND='[ -e \"$HOME/p.$$\" ] || echo \"$EPOCHREALTIME\" > \"$HOME/p.$$\"'\n"
    try:
        st = _start_scripted(adapter, None,
                             adapter["tabs_script"], home=home,
                             append={".bashrc": prompt_line})
        deadline = time.monotonic() + 60.0
        while time.monotonic() < deadline:
            if len([n for n in os.listdir(home) if n.startswith("p.")]) >= 10:
                break
            time.sleep(0.1)
        count = len([n for n in os.listdir(home) if n.startswith("p.")])
        if count < 10:
            print("termscore: mem_10tabs_mb: only %d of 10 tabs opened" % count, file=sys.stderr)
            return None
        time.sleep(4.0)
        return _mem_mb(st.pid)
    finally:
        if st is not None:
            st.stop()
        _drop_home(home)


def numbers(adapter):
    out = {}
    try:
        ps = _prompt_samples(adapter)
        n = ts_report.number(ps, "ms")
        if n:
            out["prompt_ms"] = n
    except Exception as exc:
        print("termscore: prompt_ms: %s" % exc, file=sys.stderr)
    try:
        mem = _memory_samples(adapter)
        for k, v in mem.items():
            out[k] = ts_report.number([v], "MB")
    except Exception as exc:
        print("termscore: memory: %s" % exc, file=sys.stderr)
    try:
        v = _tabs_memory(adapter)
        if v is not None:
            out["mem_10tabs_mb"] = ts_report.number([v], "MB")
    except Exception as exc:
        print("termscore: mem_10tabs_mb: %s" % exc, file=sys.stderr)
    try:
        r = _rest(adapter)
        for k, v in r.items():
            out[k] = ts_report.number([v], "%")
    except Exception as exc:
        print("termscore: rest: %s" % exc, file=sys.stderr)
    try:
        t = _tabs20(adapter)
        for k, v in t.items():
            if k.endswith("_mb"):
                unit = "MB"
            elif k.endswith("_pct"):
                unit = "%"
            else:
                unit = "ms"
            out[k] = ts_report.number([v], unit)
    except Exception as exc:
        print("termscore: tabs20: %s" % exc, file=sys.stderr)
    try:
        if "inside" in adapter:
            home = tempfile.mkdtemp(prefix="ts")
            try:
                path = os.path.join(home, "echo.jsonl")
                cmd = "%s --echo %s" % (_me(), path)

                def start():
                    st = _start_inside(adapter, cmd, home=home)
                    return st.stop

                samples = ts_keys.key_echo(start, path)
                if samples:
                    out["key_echo_ms"] = ts_report.number(samples[:15], "ms")
            finally:
                _drop_home(home)
    except Exception as exc:
        print("termscore: key_echo_ms: %s" % exc, file=sys.stderr)
    return out


def _warmup(adapter):
    if "inside" not in adapter:
        return
    home = tempfile.mkdtemp(prefix="ts")
    st = None
    try:
        cmd = "touch %s/warm; sleep 1" % home
        st = _start_inside(adapter, cmd, home=home)
        _wait_file(os.path.join(home, "warm"), 60.0)
    finally:
        if st is not None:
            st.stop()
        _drop_home(home)


def sweep(home):
    if not home:
        return
    me = os.getpid()
    uid = os.getuid()
    needle = ("HOME=" + home).encode("utf-8")
    victims = []
    try:
        names = os.listdir("/proc")
    except OSError:
        return
    for name in names:
        if not name.isdigit():
            continue
        pid = int(name)
        if pid == me:
            continue
        try:
            st = os.stat("/proc/%d" % pid)
            if st.st_uid != uid:
                continue
        except OSError:
            continue
        try:
            with open("/proc/%d/environ" % pid, "rb") as f:
                data = f.read()
        except OSError:
            continue
        if needle in data.split(b"\x00"):
            victims.append(pid)
    for pid in victims:
        try:
            os.kill(pid, signal.SIGTERM)
        except OSError:
            pass
    if not victims:
        return
    deadline = time.monotonic() + 1.0
    while time.monotonic() < deadline:
        alive = []
        for pid in victims:
            try:
                os.kill(pid, 0)
                alive.append(pid)
            except OSError:
                pass
        if not alive:
            return
        time.sleep(0.05)
    for pid in victims:
        try:
            os.kill(pid, signal.SIGKILL)
        except OSError:
            pass


def _drop_home(home):
    if not home:
        return
    try:
        sweep(home)
    except Exception as exc:
        print("termscore: sweep: %s" % exc, file=sys.stderr)
    shutil.rmtree(home, ignore_errors=True)


def main(adapter_path, runs=3, out=None, only=None):
    adapter = _load_adapter(adapter_path)
    _check_screen(adapter)
    if only is None:
        only = {"inside", "cells", "facts", "numbers"}
    else:
        only = set(only)
    _warmup(adapter)
    results = []
    for run in range(runs):
        t0 = time.monotonic()
        rows = []
        fact_rows = []
        nums = {}
        term_version = ""
        size = [0, 0]
        if "inside" in only:
            res = inside(adapter, speed=("numbers" in only))
            if res is None:
                print("termscore: inside run failed for adapter %s" % adapter.get("name", ""), file=sys.stderr)
                return 2
            rows = res.get("rows", [])
            fact_rows = res.get("fact_rows", [])
            nums = res.get("numbers", {})
            term_version = res.get("term_version", "")
            size = res.get("size", [0, 0])
            print("run %d/%d inside: %d rows" % (run + 1, runs, len(rows)), file=sys.stderr)
        if "cells" in only:
            crows = cells(adapter)
            if crows:
                rows = [r for r in rows if not (r["id"].startswith("cell.") and r["status"] == "not-measured")]
                rows.extend(crows)
            print("run %d/%d cells: %d rows" % (run + 1, runs, len(crows)), file=sys.stderr)
        if "facts" in only:
            frows = facts(adapter)
            rows, fact_rows = join(rows, fact_rows + frows)
            print("run %d/%d facts: %d pass of %d, %d s" % (
                run + 1, runs,
                sum(1 for r in frows if r["status"] == "pass"), len(frows),
                int(time.monotonic() - t0)), file=sys.stderr)
        if "numbers" in only:
            n = numbers(adapter)
            nums.update(n)
            print("run %d/%d numbers: %d" % (run + 1, runs, len(n)), file=sys.stderr)
        results.append(ts_report.result(
            adapter.get("name", ""), term_version, size, rows, fact_rows, nums, runs=1))
    merged = ts_report.merge(results)
    merged["parts"] = sorted(only)
    print(ts_report.table(merged))
    print(ts_report.json_line(merged))
    if out:
        tmp = out + ".tmp"
        with open(tmp, "w", encoding="utf-8") as f:
            json.dump(merged, f, indent=1, ensure_ascii=True, sort_keys=False)
        os.replace(tmp, out)
    return 1 if merged.get("unstable") else 0
