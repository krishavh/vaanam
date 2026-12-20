"""System and AI-cluster monitors: /proc and /sys sampling plus a /health poller."""

import glob
import json
import os
import sys
import threading
import time
import urllib.request

from . import platform as _platform


def _read_text(path):
    try:
        with open(path, "r") as f:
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


def _to_float(value, default=0.0):
    try:
        return float(value)
    except (TypeError, ValueError):
        return default


def _to_int(value, default=0):
    try:
        return int(value)
    except (TypeError, ValueError):
        return default


def _read_cpu():
    if _platform.IS_MAC:
        try:
            total = _platform.Stats.cpu_times()
        except Exception:
            total = None
        return total, []
    txt = _read_text("/proc/stat")
    if txt is None:
        return None, []
    total = None
    cores = []
    for line in txt.splitlines():
        if not line.startswith("cpu"):
            continue
        parts = line.split()
        if len(parts) < 5:
            continue
        try:
            vals = [int(p) for p in parts[1:9]]
        except ValueError:
            continue
        idle = vals[3] + (vals[4] if len(vals) > 4 else 0)
        tot = sum(vals)
        busy = tot - idle
        if parts[0] == "cpu":
            total = (busy, tot)
        else:
            cores.append((busy, tot))
    return total, cores


def _read_mem():
    if _platform.IS_MAC:
        try:
            val = _platform.Stats.mem()
        except Exception:
            val = None
        if not val:
            return 0, 0
        return val
    txt = _read_text("/proc/meminfo")
    if txt is None:
        return 0, 0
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
    avail_kb = info.get("MemAvailable")
    if avail_kb is None:
        avail_kb = info.get("MemFree", 0) + info.get("Buffers", 0) + info.get("Cached", 0)
    used_kb = max(0, total_kb - avail_kb)
    return used_kb * 1024, total_kb * 1024


def _read_net():
    if _platform.IS_MAC:
        try:
            val = _platform.Stats.net()
        except Exception:
            val = None
        if not val:
            return 0, 0
        return val
    txt = _read_text("/proc/net/dev")
    if txt is None:
        return 0, 0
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
    return rx, tx


def _read_temp():
    if _platform.IS_MAC:
        try:
            return _platform.Stats.temp()
        except Exception:
            return None
    preferred = []
    first = None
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
    if preferred:
        return max(preferred)
    return first


def _read_disk():
    try:
        st = os.statvfs("/")
    except OSError:
        return 0, 0
    total = st.f_blocks * st.f_frsize
    used = (st.f_blocks - st.f_bfree) * st.f_frsize
    return used, total


def _read_battery():
    if _platform.IS_MAC:
        try:
            return _platform.Stats.battery()
        except Exception:
            return None
    for path in sorted(glob.glob("/sys/class/power_supply/BAT*/capacity")):
        val = _read_int(path)
        if val is None:
            continue
        return max(0.0, min(1.0, val / 100.0))
    return None


def _read_uptime():
    if _platform.IS_MAC:
        try:
            val = _platform.Stats.uptime()
        except Exception:
            val = None
        return float(val) if val is not None else 0.0
    txt = _read_text("/proc/uptime")
    if txt is None:
        return 0.0
    parts = txt.split()
    if not parts:
        return 0.0
    try:
        return float(parts[0])
    except ValueError:
        return 0.0


class SysMon:
    """Samples CPU, memory, network, disk, temperature and battery from /proc and /sys."""

    def __init__(self):
        self._prev_cpu = None
        self._prev_cores = []
        self._prev_net = None
        self._prev_net_t = None

    def sample(self):
        now = time.monotonic()

        cpu = 0.0
        cores = []
        total, core_vals = _read_cpu()
        if total is not None:
            busy, tot = total
            if self._prev_cpu is not None:
                pb, pt = self._prev_cpu
                dt = tot - pt
                if dt > 0:
                    cpu = max(0.0, min(1.0, (busy - pb) / dt))
            self._prev_cpu = total
            for i, (cb, ct) in enumerate(core_vals):
                val = 0.0
                if i < len(self._prev_cores):
                    pcb, pct = self._prev_cores[i]
                    d = ct - pct
                    if d > 0:
                        val = max(0.0, min(1.0, (cb - pcb) / d))
                cores.append(val)
            self._prev_cores = core_vals
        else:
            cores = [0.0] * len(self._prev_cores)

        net_rx = 0.0
        net_tx = 0.0
        rxb, txb = _read_net()
        if self._prev_net is not None and self._prev_net_t is not None:
            dt = now - self._prev_net_t
            if dt > 0:
                net_rx = max(0.0, (rxb - self._prev_net[0]) / dt)
                net_tx = max(0.0, (txb - self._prev_net[1]) / dt)
        self._prev_net = (rxb, txb)
        self._prev_net_t = now

        try:
            load1 = float(os.getloadavg()[0])
        except OSError:
            load1 = 0.0

        mem_used, mem_total = _read_mem()
        disk_used, disk_total = _read_disk()

        return {
            "cpu": cpu,
            "cores": cores,
            "mem_used": mem_used,
            "mem_total": mem_total,
            "net_rx": net_rx,
            "net_tx": net_tx,
            "load1": load1,
            "temp_c": _read_temp(),
            "disk_used": disk_used,
            "disk_total": disk_total,
            "uptime_s": _read_uptime(),
            "battery": _read_battery(),
        }


class ServerMon:
    """Polls the local model server health endpoint from a daemon thread."""

    def __init__(self, url):
        self.url = url
        self.latest = None
        self._stop = threading.Event()
        self._thread = None
        self._was_failing = False

    def start(self):
        if self._thread is not None and self._thread.is_alive():
            return
        self._stop.clear()
        self._thread = threading.Thread(target=self._run, name="server-mon", daemon=True)
        self._thread.start()

    def stop(self):
        self._stop.set()
        t = self._thread
        if t is not None and t.is_alive():
            t.join(timeout=3.0)
        self._thread = None

    def _run(self):
        fails = 0
        while not self._stop.is_set():
            if self._poll():
                fails = 0
                delay = 5.0
            else:
                fails += 1
                delay = 15.0 if fails >= 3 else 5.0
            if self._stop.wait(delay):
                break

    def _poll(self):
        data = None
        if self.url:
            try:
                req = urllib.request.Request(self.url, headers={"Accept": "application/json"})
                with urllib.request.urlopen(req, timeout=2.5) as resp:
                    raw = resp.read(65536)
                data = json.loads(raw.decode("utf-8", "replace"))
            except Exception as exc:
                data = None
                if not self._was_failing:
                    print("server: health poll failed: %s" % (exc,), file=sys.stderr)
        if isinstance(data, dict):
            self._was_failing = False
            live = data.get("live")
            if not isinstance(live, dict):
                live = {}
            self.latest = {
                "ok": data.get("status") == "ok",
                "model": str(data.get("model", "") or ""),
                "decode_tps": _to_float(live.get("decode_tokens_per_second"), 0.0),
                "prefill_tps": _to_float(live.get("prefill_tokens_per_second"), 0.0),
                "connections": _to_int(live.get("connections"), 0),
                "waiting": _to_int(live.get("waiting"), 0),
                "vision": str(data.get("vision", "") or ""),
                "ts": time.time(),
            }
            return True
        self._was_failing = True
        prev = self.latest
        if prev is not None:
            copy = dict(prev)
            copy["ok"] = False
            copy["decode_tps"] = 0.0
            copy["prefill_tps"] = 0.0
            copy["ts"] = time.time()
            self.latest = copy
        return False
