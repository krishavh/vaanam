"""Optional steady background noise for focus mode: generated locally, played in a loop."""
import array
import atexit
import math
import os
import random
import shutil
import subprocess
import sys
import tempfile
import threading
import time
import wave

from . import platform as _platform

KINDS = ("off", "brown", "pink", "rain")

_RATE = 22050
_SECONDS = 20.0
_FADE_S = 0.5
_SEED = 0x5EED


def _default_cache_dir():
    xdg = os.environ.get("XDG_CACHE_HOME")
    if xdg:
        return os.path.join(xdg, "vaanam")
    return os.path.join(os.path.expanduser("~"), ".cache", "vaanam")


def _scale_peak(samples, peak):
    m = 0.0
    for s in samples:
        a = s if s >= 0.0 else -s
        if a > m:
            m = a
    if m <= 0.0:
        return
    k = peak / m
    for i in range(len(samples)):
        samples[i] *= k


def _pink_samples(rng, n):
    b0 = b1 = b2 = 0.0
    out = [0.0] * n
    for i in range(n):
        w = rng.uniform(-1.0, 1.0)
        b0 = 0.99765 * b0 + w * 0.0990460
        b1 = 0.96300 * b1 + w * 0.2965164
        b2 = 0.57000 * b2 + w * 1.0526913
        out[i] = b0 + b1 + b2 + w * 0.1848
    return out


def _gen_samples(kind):
    n = int(_RATE * _SECONDS)
    rng = random.Random(_SEED)
    if kind == "brown":
        y = 0.0
        out = [0.0] * n
        for i in range(n):
            w = rng.uniform(-1.0, 1.0)
            y = 0.985 * y + 0.06 * w
            out[i] = y
        _scale_peak(out, 0.5)
        return out
    if kind == "pink":
        out = _pink_samples(rng, n)
        _scale_peak(out, 0.5)
        return out
    if kind == "rain":
        out = _pink_samples(rng, n)
        _scale_peak(out, 0.5)
        for i in range(n):
            out[i] *= 0.6
        clicks = int(60 * _SECONDS)
        for _ in range(clicks):
            pos = rng.randrange(0, max(1, n - 64))
            amp = rng.uniform(0.02, 0.12)
            length = rng.randint(8, 48)
            for j in range(length):
                env = math.exp(-j / (length * 0.3))
                out[pos + j] += amp * env * rng.uniform(-1.0, 1.0)
        _scale_peak(out, 0.5)
        return out
    raise ValueError("unknown kind: %s" % kind)


def _crossfade(samples):
    m = int(_RATE * _FADE_S)
    n = len(samples)
    if n <= 2 * m:
        return samples
    out = [0.0] * (n - m)
    half_pi = math.pi / 2.0
    for i in range(m):
        t = i / m
        a = math.cos(t * half_pi)
        b = math.sin(t * half_pi)
        out[i] = samples[i] * b + samples[n - m + i] * a
    out[m:] = samples[m:n - m]
    return out


def _to_pcm16(samples):
    arr = array.array("h")
    for s in samples:
        if s > 1.0:
            s = 1.0
        elif s < -1.0:
            s = -1.0
        arr.append(int(round(s * 32767.0)))
    if sys.byteorder == "big":
        arr.byteswap()
    return arr


def _write_wav(path, samples):
    arr = _to_pcm16(samples)
    directory = os.path.dirname(path) or "."
    fd, tmp = tempfile.mkstemp(prefix=".focus-", suffix=".wav.tmp", dir=directory)
    try:
        os.close(fd)
        with wave.open(tmp, "wb") as w:
            w.setnchannels(1)
            w.setsampwidth(2)
            w.setframerate(_RATE)
            w.writeframes(arr.tobytes())
        os.replace(tmp, path)
    except Exception:
        try:
            os.unlink(tmp)
        except OSError:
            pass
        raise


def _player_argv(volume, path):
    try:
        return _platform.player_argv(path, volume)
    except Exception as exc:
        print("focussound: player lookup failed: %s" % (exc,), file=sys.stderr)
        return None


class FocusSound:
    def __init__(self, config, cache_dir=None):
        self._config = config
        self._cache_dir = cache_dir or _default_cache_dir()
        self._lock = threading.Lock()
        self._want = False
        self._kind = None
        self._ducked = False
        self._proc = None
        self._seq = 0
        self._wake = threading.Event()
        try:
            v = float(config.get("focus.sound_volume", 0.25))
        except Exception:
            v = 0.25
        self._volume = max(0.0, min(1.0, v))
        atexit.register(self.stop)

    # -- public API

    def start(self, kind=None):
        if kind is None:
            kind = self._config.get("focus.sound", "off") or "off"
        if kind not in KINDS or kind == "off":
            self.stop()
            return False
        if _player_argv(self._volume, "x") is None:
            print("focussound: no player (pw-play, paplay or aplay)", file=sys.stderr)
            return False
        with self._lock:
            if self._want and self._kind == kind:
                if self._ducked:
                    self._ducked = False
                    self._wake.set()
                return True
            self._seq += 1
            seq = self._seq
            self._want = True
            self._kind = kind
            self._ducked = False
            old = self._proc
            self._proc = None
            self._wake.set()
        if old is not None:
            self._terminate(old)
        t = threading.Thread(target=self._run, args=(kind, seq), daemon=True)
        t.start()
        return True

    def stop(self):
        with self._lock:
            self._want = False
            self._seq += 1
            self._kind = None
            self._ducked = False
            proc = self._proc
            self._proc = None
            self._wake.set()
        if proc is not None:
            self._terminate(proc)

    def set_volume(self, v):
        try:
            v = float(v)
        except Exception:
            return
        self._volume = max(0.0, min(1.0, v))

    def playing(self):
        with self._lock:
            p = self._proc
            return bool(self._want and p is not None and p.poll() is None)

    def duck(self, on):
        on = bool(on)
        proc = None
        with self._lock:
            if self._ducked == on:
                return
            self._ducked = on
            if on:
                proc = self._proc
                self._proc = None
            else:
                self._wake.set()
                if self._want and self._kind:
                    self._seq += 1
                    seq = self._seq
                    kind = self._kind
                    t = threading.Thread(target=self._run, args=(kind, seq), daemon=True)
                    t.start()
        if proc is not None:
            self._terminate(proc)

    # -- internals

    def _terminate(self, proc):
        try:
            if proc.poll() is None:
                proc.terminate()
        except Exception:
            pass
        t = threading.Thread(target=self._reap, args=(proc,), daemon=True)
        t.start()

    def _reap(self, proc):
        try:
            proc.wait(timeout=1.0)
        except Exception:
            try:
                proc.kill()
            except Exception:
                pass
            try:
                proc.wait(timeout=1.0)
            except Exception:
                pass

    def _ensure_file(self, kind):
        path = os.path.join(self._cache_dir, "focus-%s-v1.wav" % kind)
        if os.path.isfile(path) and os.path.getsize(path) > 1024:
            return path
        try:
            os.makedirs(self._cache_dir, exist_ok=True)
        except Exception as e:
            print("focussound: cannot create cache dir: %s" % e, file=sys.stderr)
            return None
        samples = _gen_samples(kind)
        samples = _crossfade(samples)
        try:
            _write_wav(path, samples)
        except Exception as e:
            print("focussound: cannot write wav: %s" % e, file=sys.stderr)
            return None
        return path

    def _run(self, kind, seq):
        path = self._ensure_file(kind)
        if path is None:
            with self._lock:
                if seq == self._seq:
                    self._want = False
            return
        short_fails = 0
        while True:
            with self._lock:
                if seq != self._seq or not self._want:
                    return
                if self._ducked:
                    ducked = True
                else:
                    ducked = False
            if ducked:
                self._wake.wait(0.5)
                self._wake.clear()
                continue
            argv = _player_argv(self._volume, path)
            if argv is None:
                print("focussound: no player (pw-play, paplay or aplay)", file=sys.stderr)
                with self._lock:
                    if seq == self._seq:
                        self._want = False
                return
            t0 = time.monotonic()
            try:
                proc = subprocess.Popen(argv, stdin=subprocess.DEVNULL,
                                        stdout=subprocess.DEVNULL,
                                        stderr=subprocess.DEVNULL,
                                        start_new_session=True)
            except Exception as e:
                print("focussound: cannot start player: %s" % e, file=sys.stderr)
                with self._lock:
                    if seq == self._seq:
                        self._want = False
                return
            with self._lock:
                if seq != self._seq or not self._want:
                    self._proc = None
                    self._terminate(proc)
                    return
                self._proc = proc
            try:
                proc.wait()
            except Exception:
                pass
            elapsed = time.monotonic() - t0
            with self._lock:
                if self._proc is proc:
                    self._proc = None
                if seq != self._seq or not self._want:
                    return
                if self._ducked:
                    continue
            if elapsed < 1.0:
                short_fails += 1
                if short_fails >= 3:
                    print("focussound: player exits immediately, giving up", file=sys.stderr)
                    with self._lock:
                        if seq == self._seq:
                            self._want = False
                    return
            else:
                short_fails = 0
            time.sleep(0.02)


def _selftest(argv):
    kind = argv[1] if len(argv) > 1 else "brown"
    secs = float(argv[2]) if len(argv) > 2 else 5.0
    if kind not in KINDS or kind == "off":
        print("usage: python3 -m vaanam.focussound KIND SECONDS", file=sys.stderr)
        return 2

    class _Cfg:
        def get(self, key, default=None):
            if key == "focus.sound":
                return kind
            if key == "focus.sound_volume":
                return 0.25
            return default

    fs = FocusSound(_Cfg())
    if not fs.start(kind):
        print("focussound: could not start", file=sys.stderr)
        return 1
    try:
        time.sleep(secs)
    finally:
        fs.stop()
    return 0


if __name__ == "__main__":
    raise SystemExit(_selftest(sys.argv))
