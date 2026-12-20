"""Cluster reachability monitor: TCP checks plus optional health probes."""

import json
import socket
import sys
import threading
import time
import urllib.request

from gi.repository import GLib

from . import intents

HISTORY_MAX = 40


def _fail_detail(exc):
    """Short human reason for a failed connect/GET."""
    if isinstance(exc, socket.gaierror):
        return "dns"
    if isinstance(exc, (socket.timeout, TimeoutError)):
        return "timeout"
    if isinstance(exc, ConnectionRefusedError):
        return "refused"
    if isinstance(exc, OSError):
        code = getattr(exc, "errno", None)
        if code in (101, 113):  # ENETUNREACH, EHOSTUNREACH
            return "no route"
    return type(exc).__name__


def _health_get(url):
    """GET a health URL. Returns (data_dict|None, ms|None, error_text)."""
    t0 = time.perf_counter()
    try:
        req = urllib.request.Request(url, headers={"Accept": "application/json"})
        with urllib.request.urlopen(req, timeout=2.0) as resp:
            status = getattr(resp, "status", None)
            if status is None:
                status = resp.getcode()
            if status != 200:
                return None, None, "http %s" % status
            raw = resp.read(65536)
        ms = (time.perf_counter() - t0) * 1000.0
        data = json.loads(raw.decode("utf-8", "replace"))
        if not isinstance(data, dict):
            return None, ms, "bad json"
        return data, ms, ""
    except Exception as exc:
        return None, None, _fail_detail(exc)


def check(entry, timeout=1.5):
    """Check one cluster entry. Never raises."""
    now = time.time()
    try:
        name = str(entry.get("name") or "")
        host = str(entry.get("host") or "")
        port = int(entry.get("port") or 22)
    except Exception:
        return {"name": "", "host": "", "port": 22, "ok": False, "ms": None,
                "detail": "bad entry", "ts": now}
    if not host:
        return {"name": name, "host": host, "port": port, "ok": False, "ms": None,
                "detail": "bad entry", "ts": now}

    res = {"name": name, "host": host, "port": port, "ok": False, "ms": None,
           "detail": "", "ts": now}

    t0 = time.perf_counter()
    try:
        sock = socket.create_connection((host, port), timeout)
        sock.close()
        res["ok"] = True
        res["ms"] = (time.perf_counter() - t0) * 1000.0
        res["detail"] = "reachable"
    except Exception as exc:
        res["ok"] = False
        res["ms"] = None
        res["detail"] = _fail_detail(exc)

    url = entry.get("health_url") or ""
    if url:
        data, gms, gerr = _health_get(url)
        if data is not None:
            res["ok"] = True
            if res["ms"] is None and gms is not None:
                res["ms"] = gms
            model = data.get("model")
            live = data.get("live")
            if not isinstance(live, dict):
                live = {}
            tps = live.get("decode_tokens_per_second")
            parts = []
            if model:
                parts.append(str(model))
            if isinstance(tps, (int, float)):
                parts.append("%.1f tok/s" % float(tps))
            res["detail"] = "  \u00b7  ".join(parts) if parts else "healthy"
        else:
            res["ok"] = False
            if res["detail"]:
                res["detail"] = res["detail"] + " \u00b7 health down"
            else:
                res["detail"] = "health down"

    res["ts"] = time.time()
    return res


class ClusterMon:
    """Background poller for the configured cluster list."""

    def __init__(self, config):
        self._config = config
        self._lock = threading.Lock()
        self._entries = []
        self._state = {}
        self._inflight = set()
        self._stop = threading.Event()
        self._thread = None
        try:
            raw = config.get("clusters") or []
        except Exception:
            raw = []
        if isinstance(raw, list):
            for e in raw:
                if not isinstance(e, dict):
                    continue
                name = str(e.get("name") or "").strip()
                host = str(e.get("host") or "").strip()
                if not name or not host:
                    continue
                self._entries.append(dict(e))
                self._state[name] = {"result": None, "history": []}

    def names(self):
        return [str(e.get("name")) for e in self._entries]

    def start(self):
        if not self._entries:
            return
        t = self._thread
        if t is not None and t.is_alive():
            return
        self._stop.clear()
        t = threading.Thread(target=self._loop, name="vaanam-clusters", daemon=True)
        self._thread = t
        t.start()

    def stop(self):
        self._stop.set()
        t = self._thread
        if t is not None and t.is_alive():
            try:
                t.join(timeout=1.0)
            except Exception:
                pass

    def _loop(self):
        try:
            interval = max(3, int(self._config.get("clusters_interval", 10)))
        except Exception:
            interval = 10
        while not self._stop.is_set():
            try:
                self._run_all()
            except Exception as exc:
                print("clusters: poll failed: %s" % exc, file=sys.stderr)
            self._stop.wait(interval)

    def _run_all(self):
        results = [None] * len(self._entries)
        threads = []

        with self._lock:
            todo = [i for i in range(len(self._entries))
                    if i not in self._inflight]
            for i in todo:
                self._inflight.add(i)

        def worker(i, entry):
            try:
                try:
                    res = check(entry)
                except Exception:
                    res = {"name": str(entry.get("name")),
                           "host": str(entry.get("host")),
                           "port": 22, "ok": False, "ms": None,
                           "detail": "bad entry", "ts": time.time()}
                with self._lock:
                    results[i] = res
            finally:
                with self._lock:
                    self._inflight.discard(i)

        for i in todo:
            t = threading.Thread(target=worker, args=(i, self._entries[i]),
                                 daemon=True)
            t.start()
            threads.append(t)
        deadline = time.monotonic() + 4.0
        for t in threads:
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                break
            t.join(remaining)
        with self._lock:
            snapshot = list(results)
        self._store(snapshot)
        return snapshot

    def _store(self, results):
        with self._lock:
            for res in results:
                if not res:
                    continue
                name = res.get("name")
                st = self._state.get(name)
                if st is None:
                    continue
                st["result"] = dict(res)
                hist = st["history"]
                hist.append(res.get("ms") if res.get("ok") else None)
                if len(hist) > HISTORY_MAX:
                    del hist[:len(hist) - HISTORY_MAX]

    def snapshot(self):
        out = []
        with self._lock:
            for e in self._entries:
                name = str(e.get("name"))
                st = self._state.get(name) or {}
                res = st.get("result")
                hist = list(st.get("history") or [])
                if res is None:
                    try:
                        port = int(e.get("port") or 22)
                    except Exception:
                        port = 22
                    out.append({"name": name, "host": str(e.get("host")),
                                "port": port, "ok": None, "ms": None,
                                "detail": "", "ts": 0.0, "history": hist})
                else:
                    d = dict(res)
                    d["history"] = hist
                    out.append(d)
        return out

    def ping_now(self, name, on_done):
        if name is None:
            entries = list(self._entries)
        else:
            entries = [e for e in self._entries if str(e.get("name")) == name]

        def worker():
            results = []
            for e in entries:
                try:
                    r = check(e)
                except Exception:
                    r = {"name": str(e.get("name")), "host": str(e.get("host")),
                         "port": 22, "ok": False, "ms": None,
                         "detail": "bad entry", "ts": time.time()}
                results.append(r)
            self._store(results)
            if on_done is not None:
                def cb():
                    try:
                        on_done(results)
                    except Exception as exc:
                        print("clusters: on_done failed: %s" % exc, file=sys.stderr)
                    return False
                GLib.idle_add(cb, priority=GLib.PRIORITY_DEFAULT)

        t = threading.Thread(target=worker, name="vaanam-ping", daemon=True)
        t.start()

    def find(self, spoken):
        try:
            return intents.best_match(spoken, self.names())
        except Exception:
            return None
