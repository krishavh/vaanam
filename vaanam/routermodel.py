"""On-device router model helper: find, start and query vaanam-router."""

import atexit
import json
import os
import select
import subprocess
import sys
import threading
import time

from . import config


def _clean_text(text: str) -> str:
    """Replace control characters with spaces and cut to 400 characters."""
    out = []
    for ch in text:
        code = ord(ch)
        if code < 32 or code == 127:
            out.append(" ")
        else:
            out.append(ch)
    return "".join(out)[:400]


def find(env=None, home=None):
    """Return (binary, model_dir) when both exist, else None."""
    try:
        if env is None:
            env = os.environ
        if home is None:
            home = os.path.expanduser("~")
        data_home = env.get("XDG_DATA_HOME") or os.path.join(home, ".local", "share")
        data = os.path.join(data_home, "vaanam")
        pkg = os.path.dirname(os.path.abspath(__file__))
        repo = os.path.dirname(pkg)

        binary = env.get("VAANAM_ROUTER_BIN")
        if not binary:
            cand = os.path.join(data, "bin", "vaanam-router")
            if os.path.isfile(cand) and os.access(cand, os.X_OK):
                binary = cand
            else:
                binary = os.path.join(repo, "rust", "router", "target", "release", "vaanam-router")

        model_dir = env.get("VAANAM_ROUTER_MODEL")
        if not model_dir:
            cand = os.path.join(data, "models", "router")
            if os.path.isdir(cand):
                model_dir = cand
            else:
                model_dir = os.path.join(repo, "router", "out", "final")

        if not (os.path.isfile(binary) and os.access(binary, os.X_OK) and os.path.isdir(model_dir)):
            return None
        return (binary, model_dir)
    except Exception:
        return None


class ModelRouter:
    """Thread-safe client for the vaanam-router --serve helper."""

    def __init__(self, binary, model_dir, idle_seconds=600, start_timeout=20.0,
                 popen=subprocess.Popen, clock=time.monotonic):
        self._binary = binary
        self._model_dir = model_dir
        self._idle_seconds = float(idle_seconds)
        self._start_timeout = float(start_timeout)
        self._popen = popen
        self._clock = clock
        self._lock = threading.Lock()
        self._proc = None
        self._buf = b""
        self._idle_timer = None
        self._last_ask = clock()
        self._asks = 0
        self._last_ms = None
        self._load_ms = None
        self._restarts = 0
        self._started_once = False
        try:
            atexit.register(self.close)
        except Exception:
            pass

    def available(self) -> bool:
        try:
            if not (os.path.isfile(self._binary) and os.access(self._binary, os.X_OK)):
                return False
            if not os.path.isdir(self._model_dir):
                return False
            for name in ("config.json", "tokenizer.json", "model.safetensors"):
                if not os.path.isfile(os.path.join(self._model_dir, name)):
                    return False
            return True
        except Exception:
            return False

    def _is_running_locked(self) -> bool:
        proc = self._proc
        if proc is None:
            return False
        try:
            return proc.poll() is None
        except Exception:
            return False

    def _cancel_idle_locked(self) -> None:
        timer = self._idle_timer
        self._idle_timer = None
        if timer is not None:
            try:
                timer.cancel()
            except Exception:
                pass

    def _schedule_idle_locked(self) -> None:
        self._cancel_idle_locked()
        if self._idle_seconds <= 0:
            return
        timer = threading.Timer(self._idle_seconds, self._idle_close)
        timer.daemon = True
        self._idle_timer = timer
        timer.start()

    def _idle_close(self) -> None:
        try:
            with self._lock:
                if self._proc is None:
                    return
                elapsed = self._clock() - self._last_ask
                if elapsed < self._idle_seconds - 0.5:
                    remaining = max(0.1, self._idle_seconds - elapsed)
                    timer = threading.Timer(remaining, self._idle_close)
                    timer.daemon = True
                    self._idle_timer = timer
                    timer.start()
                    return
                self._kill_locked(1.0)
        except Exception:
            pass

    def _kill_locked(self, grace: float = 0.0) -> None:
        proc = self._proc
        self._proc = None
        self._buf = b""
        self._cancel_idle_locked()
        if proc is None:
            return
        try:
            if proc.stdin is not None:
                proc.stdin.close()
        except Exception:
            pass
        try:
            if grace > 0.0:
                proc.wait(timeout=grace)
        except Exception:
            pass
        try:
            if proc.poll() is None:
                proc.kill()
        except Exception:
            pass
        try:
            proc.wait(timeout=0.5)
        except Exception:
            pass

    def _read_line_locked(self, deadline: float):
        proc = self._proc
        if proc is None or proc.stdout is None:
            return None
        try:
            fd = proc.stdout.fileno()
        except Exception:
            return None
        while True:
            idx = self._buf.find(b"\n")
            if idx >= 0:
                line = self._buf[:idx]
                self._buf = self._buf[idx + 1:]
                return line
            remaining = deadline - self._clock()
            if remaining <= 0:
                return None
            try:
                ready, _, _ = select.select([fd], [], [], remaining)
            except Exception:
                return None
            if not ready:
                return None
            try:
                chunk = os.read(fd, 4096)
            except Exception:
                return None
            if not chunk:
                return None
            self._buf += chunk
            if len(self._buf) > 1024 * 1024:
                return None

    def _start_locked(self) -> bool:
        if self._is_running_locked():
            return True
        self._kill_locked(0.0)
        self._buf = b""
        try:
            proc = self._popen(
                [self._binary, "--serve", "--model", self._model_dir],
                stdin=subprocess.PIPE,
                stdout=subprocess.PIPE,
                stderr=subprocess.DEVNULL,
                start_new_session=True,
                text=False,
                bufsize=0,
            )
        except Exception as exc:
            print(f"vaanam: router model start failed: {exc}", file=sys.stderr)
            self._proc = None
            return False
        self._proc = proc
        if self._started_once:
            self._restarts += 1
        self._started_once = True
        deadline = self._clock() + self._start_timeout
        line = self._read_line_locked(deadline)
        if line is None:
            self._kill_locked(0.0)
            return False
        try:
            data = json.loads(line.decode("utf-8", "replace"))
        except Exception:
            self._kill_locked(0.0)
            return False
        if not isinstance(data, dict) or not data.get("ready"):
            self._kill_locked(0.0)
            return False
        load_ms = data.get("load_ms")
        if isinstance(load_ms, (int, float)):
            self._load_ms = float(load_ms)
        self._last_ask = self._clock()
        self._schedule_idle_locked()
        return True

    def ask(self, text, timeout=4.0):
        if not isinstance(text, str):
            return None
        cleaned = _clean_text(text)
        if not cleaned.strip():
            return None
        with self._lock:
            self._asks += 1
            try:
                if not self._is_running_locked():
                    if not self._start_locked():
                        return None
                self._last_ask = self._clock()
                self._cancel_idle_locked()
                payload = (cleaned + "\n").encode("utf-8", "replace")
                try:
                    self._proc.stdin.write(payload)
                    self._proc.stdin.flush()
                except Exception:
                    self._kill_locked(0.0)
                    return None
                deadline = self._clock() + float(timeout)
                line = self._read_line_locked(deadline)
                if line is None:
                    self._kill_locked(0.0)
                    return None
                try:
                    obj = json.loads(line.decode("utf-8", "replace"))
                except Exception:
                    self._kill_locked(0.0)
                    return None
                if not isinstance(obj, dict):
                    self._kill_locked(0.0)
                    return None
                if "error" in obj:
                    self._schedule_idle_locked()
                    return None
                ms = obj.get("ms")
                if isinstance(ms, (int, float)):
                    self._last_ms = float(ms)
                name = obj.get("name")
                args = obj.get("args")
                if (isinstance(name, str) and isinstance(args, dict)
                        and all(isinstance(k, str) and isinstance(v, str)
                                for k, v in args.items())):
                    self._schedule_idle_locked()
                    return (name, args)
                self._schedule_idle_locked()
                return None
            except Exception as exc:
                print(f"vaanam: router model error: {exc}", file=sys.stderr)
                self._kill_locked(0.0)
                return None

    def warm(self) -> None:
        def run():
            try:
                with self._lock:
                    if not self._is_running_locked():
                        self._start_locked()
            except Exception:
                pass
        try:
            thread = threading.Thread(target=run, daemon=True)
            thread.start()
        except Exception:
            pass

    def close(self) -> None:
        try:
            with self._lock:
                self._kill_locked(1.0)
        except Exception:
            pass

    def stats(self) -> dict:
        with self._lock:
            return {
                "running": self._is_running_locked(),
                "asks": self._asks,
                "last_ms": self._last_ms,
                "load_ms": self._load_ms,
                "restarts": self._restarts,
            }


_shared = None
_shared_done = False
_shared_lock = threading.Lock()


def shared():
    """Return the process-wide ModelRouter, or None when unavailable/off."""
    global _shared, _shared_done
    with _shared_lock:
        if _shared_done:
            return _shared
        try:
            cfg = config.load()
            mode = cfg.get("suggest.model", "auto")
            if mode == "off":
                _shared_done = True
                _shared = None
                return None
            found = find()
            if not found:
                _shared_done = True
                _shared = None
                return None
            binary, model_dir = found
            idle_min = cfg.get("suggest.model_idle_minutes", 10)
            try:
                idle_seconds = float(idle_min) * 60.0
            except Exception:
                idle_seconds = 600.0
            router = ModelRouter(binary, model_dir, idle_seconds=idle_seconds)
            if not router.available():
                _shared_done = True
                _shared = None
                return None
            _shared = router
            _shared_done = True
            return _shared
        except Exception as exc:
            print(f"vaanam: router model unavailable: {exc}", file=sys.stderr)
            _shared_done = True
            _shared = None
            return None
