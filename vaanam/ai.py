"""OpenAI-compatible streaming client for the local AI cluster."""

import json
import os
import socket
import sys
import threading
import urllib.error
import urllib.request

from gi.repository import GLib

from . import platform as _platform


class AIError(Exception):
    """Internal error with a short user-readable message."""


def resolve_base_url(config) -> str:
    """Resolve the AI base URL: config, then VAANAM_AI_URL, then OPENAI_BASE_URL."""
    try:
        url = str(config.get("ai.base_url", "") or "").strip()
    except Exception:
        url = ""
    if not url:
        url = str(os.environ.get("VAANAM_AI_URL", "") or "").strip()
    if not url:
        url = str(os.environ.get("OPENAI_BASE_URL", "") or "").strip()
    return url.rstrip("/")


def resolve_api_key(config) -> str:
    """Resolve the API key: config, then VAANAM_AI_KEY, then OPENAI_API_KEY."""
    try:
        key = str(config.get("ai.api_key", "") or "").strip()
    except Exception:
        key = ""
    if not key:
        key = str(os.environ.get("VAANAM_AI_KEY", "") or "").strip()
    if not key:
        key = str(os.environ.get("OPENAI_API_KEY", "") or "").strip()
    return key


class AIRequest:
    """Handle for one in-flight AI request."""

    def __init__(self):
        self._lock = threading.Lock()
        self._cancelled = False
        self._response = None

    def cancel(self):
        with self._lock:
            self._cancelled = True
            resp = self._response
            self._response = None
        if resp is not None:
            try:
                resp.close()
            except Exception:
                pass

    def cancelled(self) -> bool:
        with self._lock:
            return self._cancelled

    def set_response(self, resp) -> bool:
        with self._lock:
            if self._cancelled:
                try:
                    resp.close()
                except Exception:
                    pass
                return False
            self._response = resp
            return True


def _invoke_callback(request, callback, args):
    if request is not None and request.cancelled():
        return False
    try:
        callback(*args)
    except Exception as exc:
        print(f"vaanam: ai callback failed: {exc}", file=sys.stderr)
    return False


def _friendly_error(exc: BaseException) -> str:
    if isinstance(exc, AIError):
        return str(exc)
    if isinstance(exc, urllib.error.HTTPError):
        return f"The AI cluster answered with HTTP {exc.code}"
    if isinstance(exc, urllib.error.URLError):
        reason = exc.reason
        text = str(reason).lower()
        if isinstance(reason, ConnectionRefusedError) or "refused" in text:
            return "The AI cluster did not answer (connection refused)"
        if isinstance(reason, (socket.timeout, TimeoutError)) or "timed out" in text or "timeout" in text:
            return "The AI cluster did not answer (timeout)"
        if isinstance(reason, socket.gaierror) or "name or service" in text or "nodename" in text:
            return "The AI cluster address could not be resolved"
        return f"The AI cluster did not answer ({reason})"
    if isinstance(exc, (socket.timeout, TimeoutError)):
        return "The AI cluster did not answer (timeout)"
    if isinstance(exc, ConnectionRefusedError):
        return "The AI cluster did not answer (connection refused)"
    if isinstance(exc, (json.JSONDecodeError, UnicodeDecodeError)):
        return "The AI cluster sent an invalid response"
    msg = str(exc).strip()
    if msg:
        msg = msg.splitlines()[0]
    else:
        msg = exc.__class__.__name__
    return f"AI request failed: {msg}"


def _clean_command(text: str) -> str:
    if not text:
        return ""
    lines = text.replace("\r\n", "\n").replace("\r", "\n").split("\n")
    cleaned = []
    for line in lines:
        s = line.strip()
        if not s:
            continue
        if s.startswith("```"):
            continue
        if s.startswith("$ "):
            s = s[2:].strip()
        elif s.startswith("$"):
            s = s[1:].strip()
        if len(s) >= 2 and s.startswith("`") and s.endswith("`"):
            s = s[1:-1].strip()
        if s:
            cleaned.append(s)
    if not cleaned:
        return ""
    logical = []
    buf = ""
    for s in cleaned:
        if buf:
            buf = buf + " " + s
        else:
            buf = s
        if buf.endswith("\\"):
            buf = buf[:-1].rstrip()
            continue
        logical.append(buf.strip())
        buf = ""
    if buf.strip():
        logical.append(buf.strip())
    return logical[0] if logical else ""


class AIClient:
    """Streaming client for an OpenAI-compatible local endpoint."""

    def __init__(self, config):
        self.config = config
        self._model_cache = ""
        self._model_lock = threading.Lock()
        self._router_obj = None
        self._router_lock = threading.Lock()

    def enabled(self) -> bool:
        try:
            return bool(self.config.get("ai.enabled", True)) and bool(resolve_base_url(self.config))
        except Exception:
            return False

    def _base_url(self) -> str:
        return resolve_base_url(self.config)

    def _auth_headers(self, accept: str) -> dict:
        headers = {
            "Accept": accept,
            "User-Agent": "vaanam/0.1",
        }
        key = resolve_api_key(self.config)
        if key:
            headers["Authorization"] = "Bearer " + key
        return headers

    def _emit(self, request, callback, *args):
        if callback is None:
            return
        if request is not None and request.cancelled():
            return
        GLib.idle_add(_invoke_callback, request, callback, args,
                      priority=GLib.PRIORITY_DEFAULT)

    def _fetch_model(self, request) -> str:
        url = self._base_url() + "/models"
        headers = self._auth_headers("application/json")
        req = urllib.request.Request(url, headers=headers, method="GET")
        resp = urllib.request.urlopen(req, timeout=4)
        try:
            raw = resp.read(1024 * 1024)
        finally:
            try:
                resp.close()
            except Exception:
                pass
        if request.cancelled():
            return ""
        obj = json.loads(raw.decode("utf-8", "replace"))
        items = obj.get("data") if isinstance(obj, dict) else obj
        if isinstance(items, list):
            for item in items:
                if isinstance(item, dict):
                    mid = item.get("id")
                    if isinstance(mid, str) and mid.strip():
                        return mid.strip()
                elif isinstance(item, str) and item.strip():
                    return item.strip()
        return ""

    def _resolve_model(self, request) -> str:
        model = str(self.config.get("ai.model", "") or "").strip()
        if model:
            return model
        with self._model_lock:
            if self._model_cache:
                return self._model_cache
        model = self._fetch_model(request)
        with self._model_lock:
            if self._model_cache:
                return self._model_cache
            if model:
                self._model_cache = model
                return model
        raise AIError("No model available on the AI cluster")

    def _run_stream(self, request, messages, on_delta, on_done, on_error, max_tokens, temperature):
        resp = None
        try:
            if not self.enabled():
                self._emit(request, on_error, "AI is off: set ai.base_url in ~/.config/vaanam/config.json")
                return
            model = self._resolve_model(request)
            if request.cancelled():
                return
            url = self._base_url() + "/chat/completions"
            payload = {
                "model": model,
                "messages": messages,
                "stream": True,
                "max_tokens": int(max_tokens),
                "temperature": float(temperature),
                "reasoning_effort": "none",
            }
            body = json.dumps(payload).encode("utf-8")
            headers = self._auth_headers("text/event-stream")
            headers["Content-Type"] = "application/json"
            req = urllib.request.Request(url, data=body, headers=headers, method="POST")
            resp = urllib.request.urlopen(req, timeout=60)
            if not request.set_response(resp):
                return
            full = []
            for raw in resp:
                if request.cancelled():
                    break
                line = raw.decode("utf-8", "replace").strip()
                if not line or not line.startswith("data:"):
                    continue
                data = line[5:].strip()
                if data == "[DONE]":
                    break
                try:
                    obj = json.loads(data)
                except Exception:
                    continue
                choices = obj.get("choices") if isinstance(obj, dict) else None
                if not choices:
                    continue
                delta = choices[0].get("delta") if isinstance(choices[0], dict) else None
                if not isinstance(delta, dict):
                    continue
                content = delta.get("content")
                if isinstance(content, str) and content:
                    full.append(content)
                    self._emit(request, on_delta, content)
            if request.cancelled():
                return
            self._emit(request, on_done, "".join(full))
        except Exception as exc:
            if isinstance(exc, urllib.error.HTTPError):
                try:
                    exc.close()
                except Exception:
                    pass
            if request.cancelled():
                return
            self._emit(request, on_error, _friendly_error(exc))
        finally:
            if resp is not None:
                try:
                    resp.close()
                except Exception:
                    pass
            with request._lock:
                if request._response is resp:
                    request._response = None

    def stream(self, messages, on_delta, on_done, on_error, max_tokens: int = 500, temperature: float = 0.2) -> AIRequest:
        request = AIRequest()
        thread = threading.Thread(
            target=self._run_stream,
            args=(request, messages, on_delta, on_done, on_error, max_tokens, temperature),
            daemon=True,
        )
        thread.start()
        return request

    def _get_router(self):
        with self._router_lock:
            if self._router_obj is not None:
                return self._router_obj
        try:
            from .nl import Router
            router = Router()
        except Exception as exc:
            print(f"vaanam: nl router unavailable: {exc}", file=sys.stderr)
            router = None
        with self._router_lock:
            if self._router_obj is None:
                self._router_obj = router
            return self._router_obj

    def _suggest_messages(self, query, context):
        context = context or {}
        shell = str(context.get("shell") or os.environ.get("SHELL") or "bash")
        shell_name = os.path.basename(shell) or shell
        cwd = context.get("cwd") or "(unknown)"
        recent = str(context.get("recent") or "")[-3000:]
        os_name = _platform.os_label()
        system = (
            f"You are a shell expert inside a terminal emulator on {os_name}. "
            f"The user's shell is {shell_name}. "
            "Answer with EXACTLY ONE command line that does what the user asks. "
            "No explanation, no markdown, no backticks, no leading '$'. "
            "Prefer safe, standard tools. Chain with && when needed. "
            "If the request is unclear or dangerous to guess, answer with a single line that starts with '#' and says what is missing."
        )
        user = (
            f"Working directory: {cwd}\n\n"
            f"Last terminal lines:\n{recent}\n\n"
            f"Request: {query}"
        )
        return [
            {"role": "system", "content": system},
            {"role": "user", "content": user},
        ]

    def _run_suggest(self, request, query, context, on_delta, on_done, on_error):
        ans = None
        try:
            router = self._get_router()
            if router is not None:
                ans = router.resolve(query)
        except Exception as exc:
            print(f"vaanam: ai router: {exc}", file=sys.stderr)
            ans = None
        if request.cancelled():
            return
        cmd = ""
        if ans is not None:
            try:
                cmd = str(getattr(ans, "command", "") or "")
            except Exception:
                cmd = ""
        if cmd:
            self._emit(request, on_delta, cmd)
            self._emit(request, on_done, cmd)
            return
        messages = self._suggest_messages(query, context)
        done_cb = None
        if on_done is not None:
            def done_cb(full):
                on_done(_clean_command(full))
        self._run_stream(request, messages, on_delta, done_cb, on_error, 300, 0.1)

    def suggest_command(self, query: str, context: dict, on_delta, on_done, on_error) -> AIRequest:
        request = AIRequest()
        thread = threading.Thread(
            target=self._run_suggest,
            args=(request, query, context, on_delta, on_done, on_error),
            daemon=True,
        )
        thread.start()
        return request

    def explain(self, text: str, context: dict, on_delta, on_done, on_error) -> AIRequest:
        context = context or {}
        shell = str(context.get("shell") or os.environ.get("SHELL") or "bash")
        shell_name = os.path.basename(shell) or shell
        cwd = context.get("cwd") or "(unknown)"
        cut = str(text or "")[-6000:]
        system = (
            "You explain terminal output or an error to a developer. "
            "Say what it means, the likely cause, and the fix, in at most 8 short lines. "
            "Use plain text. Put commands on their own lines prefixed with two spaces."
        )
        user = (
            f"Working directory: {cwd}\n"
            f"Shell: {shell_name}\n\n"
            f"Terminal output:\n{cut}"
        )
        messages = [
            {"role": "system", "content": system},
            {"role": "user", "content": user},
        ]
        return self.stream(messages, on_delta, on_done, on_error, max_tokens=600, temperature=0.3)
