"""JSON configuration for Vaanam: defaults, dotted get/set, atomic save."""

import copy
import json
import os
import sys
import tempfile

from . import platform as _platform

WHISPER_MODEL = os.path.expanduser("~/.local/share/vaanam/models/ggml-base.en.bin")

DEFAULTS = {
    "theme": "ursid",
    "font": "Ubuntu Mono 13",
    "font_scale": 1.0,
    "fps": 30,
    "idle_fps": 15,
    "glass_blur": 5.0,
    "render_scale": 0.5,
    "dim": None,
    "opacity": 1.0,
    "hud": True,
    "reactive": True,
    "suggest": {
        "enabled": True,
        "plain_english": True,
        "tab_accepts": True,
        "model": "auto",
        "model_idle_minutes": 10,
    },
    "notify_after": 10,
    "restore_session": True,
    "sky_time": None,
    "scrollback": 10000,
    "shell": None,
    "cursor_shape": "ibeam",
    "cursor_blink": True,
    "window": {
        "width": 1320,
        "height": 820,
    },
    "ai": {
        "enabled": True,
        "base_url": "",
        "model": "",
        "api_key": "",
        "health_url": "",
        "label": "LOCAL AI",
        "monitor": True,
    },
    "clusters": [],
    "clusters_interval": 10,
    "ssh": {
        "command": "ssh",
    },
    "voice": {
        "enabled": True,
        "stt_url": "local://whisper" if _platform.IS_MAC else "tcp://127.0.0.1:10300",
        "tts_url": "local://say" if _platform.IS_MAC else "tcp://127.0.0.1:10200",
        "speak": True,
        "language": "en",
        "max_seconds": 12,
        "record_command": "",
        "api_key": "",
    },
    "focus": {
        "sprint_minutes": 15,
        "break_minutes": 2,
        "long_break_minutes": 10,
        "sprints_per_set": 4,
        "auto_break": True,
        "auto_next": True,
        "away_minutes": 5,
        "hyperfocus_minutes": 90,
        "calm": True,
        "hide_hud": True,
        "speak": True,
        "notify": True,
        "sound": "off",
        "sound_volume": 0.25,
        "time_scale": 1.0,
    },
}


def _config_dir() -> str:
    base = os.environ.get("XDG_CONFIG_HOME")
    if not base:
        base = os.path.join(os.path.expanduser("~"), ".config")
    return os.path.join(base, "vaanam")


def _deep_merge(base: dict, over: dict) -> dict:
    """Merge `over` into `base` in place: dicts merge, lists and scalars replace."""
    for key, value in over.items():
        if isinstance(value, dict) and isinstance(base.get(key), dict):
            _deep_merge(base[key], value)
        else:
            base[key] = copy.deepcopy(value)
    return base


def _diff(data: dict, defaults: dict) -> dict:
    """Return only the leaves of `data` that differ from `defaults`.

    Nested dicts are compared leaf by leaf; lists and scalars are single
    values. Keys unknown to `defaults` are kept unchanged.
    """
    out = {}
    for key, value in data.items():
        if key not in defaults:
            out[key] = copy.deepcopy(value)
            continue
        base = defaults[key]
        if isinstance(value, dict) and isinstance(base, dict):
            sub = _diff(value, base)
            if sub:
                out[key] = sub
        elif value != base:
            out[key] = copy.deepcopy(value)
    return out


def _migrate_legacy(loaded: dict) -> None:
    """Map a legacy 'sparks' block onto the new 'ai' keys.

    Only fills keys that the user's file does not already set under 'ai'.
    """
    legacy = loaded.pop("sparks", None)
    if not isinstance(legacy, dict):
        return
    ai = loaded.get("ai")
    if not isinstance(ai, dict):
        ai = {}
        loaded["ai"] = ai
    for old, new in (("health_url", "health_url"),
                     ("label", "label"),
                     ("enabled", "monitor")):
        if old in legacy and new not in ai:
            ai[new] = legacy[old]


class Config:
    """Dotted-key access to a JSON config file."""

    def __init__(self, path: str, data: dict):
        self.path = path
        self.data = data
        self.local_path = os.path.join(os.path.dirname(path) or ".", "local.json")
        self.has_local = False
        self.local_keys = 0
        self._file_data = {}
        self._local = {}

    def get(self, key: str, default=None):
        node = self.data
        for part in key.split("."):
            if not isinstance(node, dict) or part not in node:
                return default
            node = node[part]
        return node

    def set(self, key: str, value, persist: bool = True) -> None:
        parts = key.split(".")
        node = self.data
        for part in parts[:-1]:
            nxt = node.get(part)
            if not isinstance(nxt, dict):
                nxt = {}
                node[part] = nxt
            node = nxt
        node[parts[-1]] = value
        if not persist:
            return
        node = self._file_data
        for part in parts[:-1]:
            nxt = node.get(part)
            if not isinstance(nxt, dict):
                nxt = {}
                node[part] = nxt
            node = nxt
        node[parts[-1]] = copy.deepcopy(value)

    def save(self) -> None:
        try:
            directory = os.path.dirname(self.path) or "."
            os.makedirs(directory, exist_ok=True)
            merged = copy.deepcopy(DEFAULTS)
            _deep_merge(merged, self._file_data)
            payload = _diff(merged, DEFAULTS)
            fd, tmp = tempfile.mkstemp(prefix=".config-", suffix=".tmp", dir=directory)
            try:
                with os.fdopen(fd, "w", encoding="utf-8") as fh:
                    json.dump(payload, fh, indent=2, sort_keys=True)
                    fh.write("\n")
                os.replace(tmp, self.path)
            except Exception:
                try:
                    os.unlink(tmp)
                except OSError:
                    pass
                raise
        except Exception as exc:
            print(f"vaanam: could not save config: {exc}", file=sys.stderr)


def load() -> Config:
    """Load config: defaults deep-merged with config.json, then local.json on top.

    local.json is read-only for the app: it is never written back.
    """
    directory = _config_dir()
    path = os.path.join(directory, "config.json")
    local_path = os.path.join(directory, "local.json")
    data = copy.deepcopy(DEFAULTS)
    file_data = {}
    try:
        with open(path, "r", encoding="utf-8") as fh:
            loaded = json.load(fh)
        if isinstance(loaded, dict):
            _migrate_legacy(loaded)
            file_data = loaded
            _deep_merge(data, loaded)
    except FileNotFoundError:
        pass
    except Exception as exc:
        print(f"vaanam: ignoring bad config: {exc}", file=sys.stderr)
    local = {}
    has_local = False
    try:
        with open(local_path, "r", encoding="utf-8") as fh:
            loaded_local = json.load(fh)
        if isinstance(loaded_local, dict):
            _migrate_legacy(loaded_local)
            local = loaded_local
            has_local = True
            _deep_merge(data, loaded_local)
        else:
            print("vaanam: local.json ignored: not a JSON object", file=sys.stderr)
    except FileNotFoundError:
        pass
    except Exception as exc:
        print(f"vaanam: local.json ignored: {exc}", file=sys.stderr)
    if "font" not in file_data and "font" not in local:
        try:
            data["font"] = _platform.default_term_font()
        except Exception as exc:
            print(f"vaanam: font default failed: {exc}", file=sys.stderr)
    cfg = Config(path, data)
    cfg.local_path = local_path
    cfg.has_local = has_local
    cfg.local_keys = len(local)
    cfg._file_data = file_data
    cfg._local = local
    return cfg
