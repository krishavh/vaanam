"""Voice input/output: microphone capture, Wyoming/OpenAI speech-to-text, TTS playback."""
import array
import io
import json
import math
import os
import shlex
import shutil
import socket
import subprocess
import sys
import tempfile
import threading
import time
import urllib.parse
import urllib.request
import uuid
import wave

import gi
gi.require_version("GObject", "2.0")
gi.require_version("GLib", "2.0")
from gi.repository import GObject, GLib

from . import platform as _platform


# ---------------------------------------------------------------- Wyoming protocol

def _wy_send(sock, etype, data=None, payload=None):
    h = {"type": etype}
    if data is not None:
        h["data"] = data
    if payload is not None:
        h["payload_length"] = len(payload)
    sock.sendall(json.dumps(h).encode("utf-8") + b"\n")
    if payload:
        sock.sendall(payload)


def _wy_read(f):
    line = f.readline()
    if not line:
        raise ValueError("connection closed")
    h = json.loads(line.decode("utf-8"))
    data = h.get("data") or {}
    dl = h.get("data_length")
    if dl:
        raw = f.read(dl)
        if len(raw) < dl:
            raise ValueError("short data block")
        try:
            extra = json.loads(raw.decode("utf-8"))
            if isinstance(extra, dict):
                data.update(extra)
        except Exception:
            pass
    pl = h.get("payload_length") or 0
    payload = b""
    if pl:
        payload = f.read(pl)
        if len(payload) < pl:
            raise ValueError("short payload block")
    return h.get("type"), data, payload


def wyoming_transcribe(host, port, pcm, rate=16000, width=2, channels=1, language="en", timeout=20):
    """Send PCM to a Wyoming STT server and return the transcript text."""
    with socket.create_connection((host, port), timeout=timeout) as sock:
        sock.settimeout(timeout)
        _wy_send(sock, "transcribe", {"language": language})
        adata = {"rate": rate, "width": width, "channels": channels}
        _wy_send(sock, "audio-start", adata)
        for i in range(0, len(pcm), 4096):
            _wy_send(sock, "audio-chunk", adata, pcm[i:i + 4096])
        _wy_send(sock, "audio-stop", {})
        f = sock.makefile("rb")
        try:
            while True:
                t, data, payload = _wy_read(f)
                if t == "transcript":
                    return str(data.get("text", "")).strip()
                if t == "error":
                    raise ValueError(str(data.get("text") or data.get("message") or "speech error"))
        finally:
            try:
                f.close()
            except Exception:
                pass


def wyoming_synthesize(host, port, text, timeout=20):
    """Synthesize text on a Wyoming TTS server; returns (pcm, rate, width, channels)."""
    with socket.create_connection((host, port), timeout=timeout) as sock:
        sock.settimeout(timeout)
        _wy_send(sock, "synthesize", {"text": text})
        f = sock.makefile("rb")
        rate, width, channels = 22050, 2, 1
        chunks = []
        try:
            while True:
                t, data, payload = _wy_read(f)
                if t == "audio-start":
                    rate = int(data.get("rate", rate) or rate)
                    width = int(data.get("width", width) or width)
                    channels = int(data.get("channels", channels) or channels)
                elif t == "audio-chunk":
                    if data.get("rate"):
                        rate = int(data.get("rate"))
                    if data.get("width"):
                        width = int(data.get("width"))
                    if data.get("channels"):
                        channels = int(data.get("channels"))
                    if payload:
                        chunks.append(payload)
                elif t == "audio-stop":
                    break
                elif t == "error":
                    raise ValueError(str(data.get("text") or data.get("message") or "tts error"))
        finally:
            try:
                f.close()
            except Exception:
                pass
        return (b"".join(chunks), rate, width, channels)


# ---------------------------------------------------------------- helpers

def _short_err(e):
    s = str(e) or e.__class__.__name__
    s = " ".join(s.split())
    if len(s) > 140:
        s = s[:137] + "..."
    return s


def _has_words(text):
    for ch in text:
        if ch.isalnum():
            return True
    return False


def _parse_tcp(url):
    p = urllib.parse.urlparse(url)
    if p.scheme != "tcp" or not p.hostname:
        raise ValueError("bad tcp url: %s" % url)
    return p.hostname, int(p.port or 0)


def _http_transcribe(url, api_key, pcm, rate, width, channels, language, timeout=30):
    buf = io.BytesIO()
    with wave.open(buf, "wb") as w:
        w.setnchannels(channels)
        w.setsampwidth(width)
        w.setframerate(rate)
        w.writeframes(pcm)
    wav = buf.getvalue()
    boundary = "----vaanam" + uuid.uuid4().hex
    parts = []

    def field(name, value):
        parts.append(("--%s\r\nContent-Disposition: form-data; name=\"%s\"\r\n\r\n%s\r\n"
                      % (boundary, name, value)).encode("utf-8"))

    field("model", "whisper-1")
    if language:
        field("language", language)
    head = ("--%s\r\nContent-Disposition: form-data; name=\"file\"; filename=\"speech.wav\"\r\n"
            "Content-Type: audio/wav\r\n\r\n" % boundary).encode("utf-8")
    tail = ("\r\n--%s--\r\n" % boundary).encode("utf-8")
    body = b"".join(parts) + head + wav + tail
    req = urllib.request.Request(url.rstrip("/") + "/audio/transcriptions", data=body, method="POST")
    req.add_header("Content-Type", "multipart/form-data; boundary=" + boundary)
    if api_key:
        req.add_header("Authorization", "Bearer " + api_key)
    with urllib.request.urlopen(req, timeout=timeout) as resp:
        raw = resp.read()
    obj = json.loads(raw.decode("utf-8"))
    return str(obj.get("text", "")).strip()


# ---------------------------------------------------------------- Voice

class Voice(GObject.Object):
    __gsignals__ = {
        "state": (GObject.SignalFlags.RUN_FIRST, None, (str,)),
        "level": (GObject.SignalFlags.RUN_FIRST, None, (float,)),
        "transcript": (GObject.SignalFlags.RUN_FIRST, None, (str,)),
        "failed": (GObject.SignalFlags.RUN_FIRST, None, (str,)),
    }

    def __init__(self, config):
        super().__init__()
        self._config = config
        self.state = "idle"
        self._lock = threading.Lock()
        self._rec = None
        self._play = None
        self._audio = bytearray()
        self._recording = False
        self._speak_thread = None
        self._speak_seq = 0
        self._tx_seq = 0
        self._level_pending = False

    # -- signals on the main loop

    def _emit(self, name, *args):
        if name == "level":
            with self._lock:
                if self._level_pending:
                    return
                self._level_pending = True
            GLib.idle_add(self._emit_idle, name, args,
                          priority=GLib.PRIORITY_LOW)
            return
        GLib.idle_add(self._emit_idle, name, args,
                      priority=GLib.PRIORITY_DEFAULT)

    def _emit_idle(self, name, args):
        if name == "level":
            with self._lock:
                self._level_pending = False
        try:
            self.emit(name, *args)
        except Exception as e:
            print("voice: emit %s failed: %s" % (name, e), file=sys.stderr)
        return False

    def _set_state(self, state):
        if self.state == state:
            return
        self.state = state
        self._emit("state", state)

    # -- configuration helpers

    def _recorder_argv(self):
        cmd = (self._config.get("voice.record_command", "") or "").strip()
        if cmd:
            try:
                return shlex.split(cmd)
            except ValueError:
                pass
        try:
            return _platform.recorder_argv(16000, 1)
        except Exception as exc:
            print("voice: recorder lookup failed: %s" % _short_err(exc), file=sys.stderr)
            return None

    def _player_argv(self, rate, channels):
        try:
            return _platform.stream_player_argv(rate, channels)
        except Exception as exc:
            print("voice: player lookup failed: %s" % _short_err(exc), file=sys.stderr)
            return None

    def available(self):
        if not self._config.get("voice.enabled", True):
            return (False, "voice is off (voice.enabled)")
        if not self._recorder_argv():
            return (False, "no recorder: install pipewire-bin or alsa-utils")
        if not (self._config.get("voice.stt_url", "") or "").strip():
            return (False, "voice.stt_url is not set")
        return (True, "")

    # -- recording

    def start(self):
        ok, reason = self.available()
        if not ok:
            self._emit("failed", reason)
            return False
        if self.state != "idle":
            self._emit("failed", "voice is busy")
            return False
        argv = self._recorder_argv()
        if not argv:
            self._emit("failed", "no recorder: install pipewire-bin or alsa-utils")
            return False
        try:
            proc = subprocess.Popen(argv, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                                    stdin=subprocess.DEVNULL)
        except Exception as e:
            self._emit("failed", "cannot start recorder: %s" % _short_err(e))
            return False
        with self._lock:
            self._rec = proc
            self._audio = bytearray()
            self._recording = True
        self._set_state("listening")
        t = threading.Thread(target=self._read_loop, args=(proc,), daemon=True)
        t.start()
        return True

    def _read_loop(self, proc):
        block = 1600  # 50 ms of 16 kHz s16 mono
        speech_blocks = 0
        heard = False
        silence = 0.0
        start_t = time.monotonic()
        try:
            max_s = float(self._config.get("voice.max_seconds", 12) or 12)
        except Exception:
            max_s = 12.0
        try:
            out = proc.stdout
            while True:
                with self._lock:
                    if not self._recording or self._rec is not proc:
                        break
                data = out.read(block)
                if not data:
                    break
                with self._lock:
                    self._audio.extend(data)
                n = len(data) // 2
                rms = 0.0
                if n > 0:
                    samples = array.array("h")
                    samples.frombytes(data[:n * 2])
                    if sys.byteorder == "big":
                        samples.byteswap()
                    total = 0
                    for s in samples:
                        total += s * s
                    rms = math.sqrt(total / n)
                level = min(1.0, rms / 6000.0)
                self._emit("level", level)
                if level > 0.08:
                    speech_blocks += 1
                    if speech_blocks >= 3:
                        heard = True
                if heard:
                    if level < 0.04:
                        silence += 0.05
                    else:
                        silence = 0.0
                elapsed = time.monotonic() - start_t
                if heard and silence >= 1.1:
                    break
                if elapsed >= max_s:
                    break
                if not heard and elapsed >= 6.0:
                    self._finish_recording(proc, cancel=True)
                    return
        except Exception as e:
            print("voice: recorder read failed: %s" % e, file=sys.stderr)
        finally:
            try:
                if proc.stdout:
                    proc.stdout.close()
            except Exception:
                pass
        self._finish_recording(proc)

    def _stop_recorder(self, proc):
        try:
            if proc.poll() is None:
                proc.terminate()
                try:
                    proc.wait(timeout=1.0)
                except subprocess.TimeoutExpired:
                    proc.kill()
                    try:
                        proc.wait(timeout=1.0)
                    except Exception:
                        pass
        except Exception:
            pass

    def _finish_recording(self, proc, cancel=False):
        with self._lock:
            if self._rec is not proc:
                return
            self._recording = False
            self._rec = None
            audio = bytes(self._audio)
            self._audio = bytearray()
        self._stop_recorder(proc)
        if cancel:
            self._set_state("idle")
            self._emit("failed", "I heard nothing")
            return
        if len(audio) < int(16000 * 2 * 0.3):
            self._set_state("idle")
            self._emit("failed", "too short")
            return
        self._start_transcribe(audio, 16000)

    def stop(self):
        if self.state != "listening":
            return
        with self._lock:
            proc = self._rec
            if proc is None:
                self._set_state("idle")
                return
            self._recording = False
            self._rec = None
            audio = bytes(self._audio)
            self._audio = bytearray()
        self._stop_recorder(proc)
        if len(audio) < int(16000 * 2 * 0.3):
            self._set_state("idle")
            self._emit("failed", "too short")
            return
        self._start_transcribe(audio, 16000)

    def cancel(self):
        with self._lock:
            proc = self._rec
            self._rec = None
            self._recording = False
            self._audio = bytearray()
            play = self._play
            self._play = None
            self._speak_seq += 1
            self._tx_seq += 1
        if proc is not None:
            self._stop_recorder(proc)
        if play is not None:
            self._stop_player(play)
        self._set_state("idle")

    def toggle(self):
        if self.state == "idle":
            self.start()
        elif self.state == "listening":
            self.stop()
        else:
            self.cancel()

    # -- transcription

    def _start_transcribe(self, pcm, rate):
        with self._lock:
            self._tx_seq += 1
            seq = self._tx_seq
        self._set_state("thinking")
        t = threading.Thread(target=self._transcribe_thread, args=(pcm, rate, seq), daemon=True)
        t.start()

    def transcribe_pcm(self, pcm, rate=16000):
        if not pcm:
            self._set_state("idle")
            self._emit("failed", "I heard nothing")
            return
        self._start_transcribe(bytes(pcm), int(rate))

    def _stt(self, pcm, rate):
        url = (self._config.get("voice.stt_url", "") or "").strip()
        if not url:
            raise ValueError("voice.stt_url is not set")
        lang = (self._config.get("voice.language", "en") or "en").strip() or "en"
        p = urllib.parse.urlparse(url)
        if url == "local://whisper":
            from .config import WHISPER_MODEL
            if lang != "en":
                raise ValueError("The local English model requires voice.language=en")
            with tempfile.NamedTemporaryFile(suffix=".wav") as audio:
                with wave.open(audio.name, "wb") as wav:
                    wav.setnchannels(1)
                    wav.setsampwidth(2)
                    wav.setframerate(rate)
                    wav.writeframes(pcm)
                result = subprocess.run(
                    ["whisper-cli", "-m", WHISPER_MODEL, "-nt", "-np", "-sns", "-f", audio.name],
                    capture_output=True, text=True, timeout=30)
                if result.returncode:
                    raise RuntimeError(result.stderr.strip()[-180:])
                return result.stdout.strip()
        if p.scheme in ("http", "https"):
            key = (self._config.get("voice.api_key", "") or "").strip()
            return _http_transcribe(url, key, pcm, rate, 2, 1, lang)
        host, port = _parse_tcp(url)
        return wyoming_transcribe(host, port, pcm, rate=rate, width=2, channels=1, language=lang)

    def _transcribe_thread(self, pcm, rate, seq):
        try:
            text = self._stt(pcm, rate)
        except Exception as e:
            with self._lock:
                if seq != self._tx_seq:
                    return
            self._set_state("idle")
            self._emit("failed", "speech server not reachable: %s" % _short_err(e))
            return
        with self._lock:
            if seq != self._tx_seq:
                return
        text = (text or "").strip()
        if not _has_words(text):
            self._set_state("idle")
            self._emit("failed", "I heard nothing")
            return
        self._set_state("idle")
        self._emit("transcript", text)

    # -- speech output

    def speak(self, text):
        if not self._config.get("voice.speak", True):
            return
        url = (self._config.get("voice.tts_url", "") or "").strip()
        if not url or not text or not text.strip():
            return
        if self.state == "listening":
            return
        with self._lock:
            old = self._play
            self._play = None
            self._speak_seq += 1
            seq = self._speak_seq
        if old is not None:
            self._stop_player(old)
        t = threading.Thread(target=self._speak_thread_fn, args=(url, text, seq), daemon=True)
        t.start()

    def _stop_player(self, proc):
        try:
            if proc.poll() is None:
                proc.terminate()
                try:
                    proc.wait(timeout=1.0)
                except subprocess.TimeoutExpired:
                    proc.kill()
                    try:
                        proc.wait(timeout=1.0)
                    except Exception:
                        pass
        except Exception:
            pass
        try:
            if proc.stdin:
                proc.stdin.close()
        except Exception:
            pass

    def _speak_thread_fn(self, url, text, seq):
        try:
            if url == "local://say":
                argv = ["/usr/bin/say"]
                pcm = text.encode("utf-8")
            else:
                pcm, rate, width, channels = self._remote_speech(url, text)
                argv = self._player_argv(rate, channels)
        except Exception as e:
            print("voice: tts failed: %s" % _short_err(e), file=sys.stderr)
            self._set_state("idle")
            return
        self._play_audio(argv, pcm, seq)

    @staticmethod
    def _remote_speech(url, text):
        p = urllib.parse.urlparse(url)
        if p.scheme != "tcp":
            raise ValueError("bad tts url: %s" % url)
        host, port = _parse_tcp(url)
        return wyoming_synthesize(host, port, text)

    def _play_audio(self, argv, pcm, seq):
        if not pcm:
            self._set_state("idle")
            return
        with self._lock:
            if seq != self._speak_seq:
                return
        if not argv:
            print("voice: no player: install pipewire-bin or alsa-utils", file=sys.stderr)
            self._set_state("idle")
            return
        try:
            proc = subprocess.Popen(argv, stdin=subprocess.PIPE, stdout=subprocess.DEVNULL,
                                    stderr=subprocess.DEVNULL)
        except Exception as e:
            print("voice: cannot start player: %s" % _short_err(e), file=sys.stderr)
            self._set_state("idle")
            return
        with self._lock:
            if seq != self._speak_seq:
                self._stop_player(proc)
                return
            self._play = proc
        self._set_state("speaking")
        try:
            proc.stdin.write(pcm)
            proc.stdin.close()
        except Exception:
            pass
        try:
            proc.wait()
        except Exception:
            pass
        with self._lock:
            if self._play is proc:
                self._play = None
            current = (seq == self._speak_seq)
        if current:
            self._set_state("idle")
