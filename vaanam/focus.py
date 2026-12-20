"""Focus mode engine for ADHD: one goal, small steps, timers, parking lot.

Pure logic, no GTK. The window calls tick() once per second and reacts to
the returned events. Time comes from injectable clock()/wall() functions.
"""

import datetime
import json
import os
import sys
import tempfile
import time

STATES = ("off", "sprint", "break", "paused")

_BREAK_MESSAGES = (
    "Stand up and stretch.",
    "Drink some water.",
    "Look at something far away for 20 seconds.",
    "Roll your shoulders. Unclench your jaw.",
    "Walk to the door and back.",
    "Three slow breaths.",
)
_LONG_BREAK_MESSAGE = "Long break. Leave the desk for ten minutes."

_HYPER_STEP_MIN = 30.0
_SLEEP_GAP_S = 600.0
_MAX_STEPS = 7
_MAX_STEP_CHARS = 120
_MAX_NOTE_CHARS = 300
_MAX_CMD_CHARS = 200
_KEEP_DAYS = 60


def _clamp_scale(value) -> float:
    try:
        s = float(value)
    except (TypeError, ValueError):
        return 1.0
    if s != s:  # NaN
        return 1.0
    if s < 0.01:
        return 0.01
    if s > 10000.0:
        return 10000.0
    return s


def _as_float(value, default: float) -> float:
    try:
        return float(value)
    except (TypeError, ValueError):
        return default


def _as_int(value, default: int) -> int:
    try:
        return int(value)
    except (TypeError, ValueError):
        return default


class FocusSession:
    """State machine for focus mode. Never raises from a public method."""

    def __init__(self, config, clock=time.monotonic, wall=time.time, data_dir=None):
        self._config = config
        self._clock = clock
        self._wall = wall
        if data_dir is None:
            base = os.environ.get("XDG_DATA_HOME")
            if not base:
                base = os.path.join(os.path.expanduser("~"), ".local", "share")
            data_dir = os.path.join(base, "vaanam")
        self._data_dir = data_dir
        self._state_path = os.path.join(data_dir, "focus.json")
        self._parking_path = os.path.join(data_dir, "parking-lot.md")

        self._state = "off"
        self._reason = ""
        self._goal = ""
        self._steps = []          # [{"text": str, "done": bool}]
        self._remaining_s = 0.0
        self._total_s = 0.0
        self._sprint_no = 0
        self._sprint_len_min = 0.0
        self._long_break = False
        self._message = ""
        self._events = []

        self._halfway_fired = False
        self._ending_fired = False
        self._break_ending_fired = False
        self._break_input_secs = set()
        self._break_start_clock = 0.0

        self._since_real_break_s = 0.0
        self._hyper_count = 0
        self._skipped_in_row = 0

        self._last_input_t = self._clock()
        self._focused = True
        self._away_since = 0.0

        self._last_command = ""
        self._last_cwd = ""
        self._last_command_wall = 0.0

        self._days = {}           # "YYYY-MM-DD" -> {"sprints", "minutes", "real_breaks", "skipped_breaks"}
        self._day = self._today()
        self._sprints_today = 0
        self._minutes_today = 0
        self._real_breaks_today = 0
        self._skipped_breaks_today = 0

        self._last_tick = self._clock()
        self._last_save = self._clock()
        self._dirty = False
        self._last_break_msg = ""

        self._load()

    # ------------------------------------------------------------------ config

    def _cfg(self, key, default):
        try:
            value = self._config.get("focus." + key, default)
        except Exception:
            return default
        return default if value is None else value

    def _scale(self) -> float:
        return _clamp_scale(self._cfg("time_scale", 1.0))

    def _sprint_minutes(self) -> float:
        return max(0.01, _as_float(self._cfg("sprint_minutes", 15), 15.0))

    def _break_minutes(self) -> float:
        return max(0.01, _as_float(self._cfg("break_minutes", 2), 2.0))

    def _long_break_minutes(self) -> float:
        return max(0.01, _as_float(self._cfg("long_break_minutes", 10), 10.0))

    def _sprints_per_set(self) -> int:
        return max(1, _as_int(self._cfg("sprints_per_set", 4), 4))

    def _auto_break(self) -> bool:
        return bool(self._cfg("auto_break", True))

    def _auto_next(self) -> bool:
        return bool(self._cfg("auto_next", True))

    def _away_minutes(self) -> float:
        return max(0.01, _as_float(self._cfg("away_minutes", 5), 5.0))

    def _hyperfocus_minutes(self) -> float:
        return max(1.0, _as_float(self._cfg("hyperfocus_minutes", 90), 90.0))

    # ------------------------------------------------------------------ helpers

    def _today(self) -> str:
        try:
            return datetime.date.fromtimestamp(self._wall()).isoformat()
        except Exception:
            return datetime.date.today().isoformat()

    def _emit(self, name: str, data: dict) -> None:
        self._events.append((name, data))

    def _drain(self) -> list:
        out = self._events
        self._events = []
        return out

    def _day_rec(self, day: str) -> dict:
        rec = self._days.get(day)
        if not isinstance(rec, dict):
            rec = {"sprints": 0, "minutes": 0, "real_breaks": 0, "skipped_breaks": 0}
            self._days[day] = rec
        return rec

    def _roll_day(self) -> None:
        today = self._today()
        if today == self._day:
            return
        self._day = today
        rec = self._day_rec(today)
        self._sprints_today = _as_int(rec.get("sprints", 0), 0)
        self._minutes_today = _as_int(rec.get("minutes", 0), 0)
        self._real_breaks_today = _as_int(rec.get("real_breaks", 0), 0)
        self._skipped_breaks_today = _as_int(rec.get("skipped_breaks", 0), 0)
        if self._state == "off":
            self._sprint_no = 0
        self._prune_days()
        self._dirty = True

    def _prune_days(self) -> None:
        try:
            today = datetime.date.fromisoformat(self._day)
        except Exception:
            return
        cutoff = today - datetime.timedelta(days=_KEEP_DAYS)
        for day in list(self._days.keys()):
            try:
                d = datetime.date.fromisoformat(day)
            except Exception:
                self._days.pop(day, None)
                continue
            if d < cutoff:
                self._days.pop(day, None)

    def _sync_day(self) -> None:
        rec = self._day_rec(self._day)
        rec["sprints"] = self._sprints_today
        rec["minutes"] = self._minutes_today
        rec["real_breaks"] = self._real_breaks_today
        rec["skipped_breaks"] = self._skipped_breaks_today

    def _streak_days(self) -> int:
        try:
            today = datetime.date.fromisoformat(self._today())
        except Exception:
            return 0
        d = today
        if _as_int(self._days.get(d.isoformat(), {}).get("sprints", 0), 0) < 1:
            d = d - datetime.timedelta(days=1)
        n = 0
        while True:
            rec = self._days.get(d.isoformat())
            if not isinstance(rec, dict) or _as_int(rec.get("sprints", 0), 0) < 1:
                break
            n += 1
            d = d - datetime.timedelta(days=1)
            if n > _KEEP_DAYS + 2:
                break
        return n

    def _pick_break_message(self, long_break: bool) -> str:
        if long_break:
            return _LONG_BREAK_MESSAGE
        choices = [m for m in _BREAK_MESSAGES if m != self._last_break_msg]
        if not choices:
            choices = list(_BREAK_MESSAGES)
        # deterministic rotation, never the same twice in a row
        idx = 0
        if self._last_break_msg in _BREAK_MESSAGES:
            idx = (_BREAK_MESSAGES.index(self._last_break_msg) + 1) % len(_BREAK_MESSAGES)
        msg = choices[idx % len(choices)]
        self._last_break_msg = msg
        return msg

    # ------------------------------------------------------------------ state transitions

    def _begin_sprint(self, minutes=None) -> None:
        scale = self._scale()
        mins = self._sprint_minutes() if minutes is None else max(0.01, _as_float(minutes, self._sprint_minutes()))
        self._sprint_len_min = mins
        self._sprint_no = self._sprints_today + 1
        self._total_s = mins * 60.0 / scale
        self._remaining_s = self._total_s
        self._state = "sprint"
        self._reason = ""
        self._halfway_fired = False
        self._ending_fired = False
        self._long_break = False
        self._message = ""
        self._away_since = 0.0
        self._last_input_t = self._clock()
        self._last_tick = self._clock()
        self._dirty = True
        self._emit("sprint-start", {"number": self._sprint_no, "goal": self._goal})

    def _begin_break(self, minutes=None) -> None:
        scale = self._scale()
        per_set = self._sprints_per_set()
        long_break = minutes is None and self._sprints_today > 0 and (self._sprints_today % per_set) == 0
        if minutes is None:
            mins = self._long_break_minutes() if long_break else self._break_minutes()
        else:
            mins = max(0.01, _as_float(minutes, self._break_minutes()))
            long_break = False
        self._long_break = bool(long_break)
        self._total_s = mins * 60.0 / scale
        self._remaining_s = self._total_s
        self._state = "break"
        self._reason = ""
        self._break_ending_fired = False
        self._break_input_secs = set()
        self._break_start_clock = self._clock()
        self._message = self._pick_break_message(self._long_break)
        self._last_tick = self._clock()
        self._dirty = True
        self._emit("break-start", {"minutes": mins, "long": self._long_break, "message": self._message})

    def _finish_sprint(self) -> None:
        mins = self._sprint_len_min if self._sprint_len_min > 0.0 else self._sprint_minutes()
        self._sprints_today += 1
        self._minutes_today += int(round(mins))
        self._sync_day()
        self._dirty = True
        self._emit("sprint-done", {"number": self._sprints_today, "minutes": int(round(mins))})
        if self._auto_break():
            self._begin_break()
        else:
            self._state = "paused"
            self._reason = "user"
            self._remaining_s = 0.0
            self._total_s = 0.0
            self._dirty = True

    def _finish_break(self) -> None:
        skipped = len(self._break_input_secs) > (self._total_s / 3.0)
        if skipped:
            self._skipped_breaks_today += 1
            self._skipped_in_row += 1
        else:
            self._real_breaks_today += 1
            self._skipped_in_row = 0
            self._since_real_break_s = 0.0
            self._hyper_count = 0
        self._sync_day()
        self._dirty = True
        self._emit("break-done", {"skipped": bool(skipped)})
        self._message = ""
        self._long_break = False
        if self._auto_next():
            self._begin_sprint()
        else:
            self._state = "paused"
            self._reason = "user"
            scale = self._scale()
            self._total_s = self._sprint_minutes() * 60.0 / scale
            self._remaining_s = self._total_s
            self._sprint_no = self._sprints_today + 1
            self._dirty = True

    # ------------------------------------------------------------------ public API

    @property
    def state(self) -> str:
        return self._state

    @property
    def goal(self) -> str:
        return self._goal

    def start(self, goal=None, minutes=None) -> None:
        try:
            self._roll_day()
            if goal is not None:
                text = str(goal).strip()
                if text and text != self._goal:
                    self._steps = []
                self._goal = text
            self._begin_sprint(minutes)
        except Exception as exc:
            print(f"vaanam focus: start failed: {exc}", file=sys.stderr)

    def stop(self) -> None:
        try:
            self._state = "off"
            self._reason = ""
            self._remaining_s = 0.0
            self._total_s = 0.0
            self._sprint_no = 0
            self._message = ""
            self._long_break = False
            self._away_since = 0.0
            self._dirty = True
            self.save()
        except Exception as exc:
            print(f"vaanam focus: stop failed: {exc}", file=sys.stderr)

    def pause(self, reason="user") -> None:
        try:
            if self._state != "sprint":
                return
            self._state = "paused"
            self._reason = str(reason)
            if self._reason == "away":
                self._away_since = self._clock()
            self._dirty = True
        except Exception as exc:
            print(f"vaanam focus: pause failed: {exc}", file=sys.stderr)

    def resume(self) -> None:
        try:
            if self._state != "paused":
                return
            self._reason = ""
            self._away_since = 0.0
            if self._remaining_s <= 0.0:
                self._begin_sprint()
            else:
                self._state = "sprint"
                self._last_tick = self._clock()
                self._last_input_t = self._clock()
            self._dirty = True
        except Exception as exc:
            print(f"vaanam focus: resume failed: {exc}", file=sys.stderr)

    def take_break(self, minutes=None) -> None:
        try:
            if self._state not in ("sprint", "paused"):
                return
            if self._state == "sprint" and self._total_s > 0.0:
                passed = (self._total_s - self._remaining_s) / self._total_s
                if passed >= 0.6:
                    mins = self._sprint_len_min if self._sprint_len_min > 0.0 else self._sprint_minutes()
                    self._sprints_today += 1
                    self._minutes_today += int(round(mins))
                    self._sync_day()
                    self._emit("sprint-done", {"number": self._sprints_today,
                                               "minutes": int(round(mins))})
            self._begin_break(minutes)
        except Exception as exc:
            print(f"vaanam focus: take_break failed: {exc}", file=sys.stderr)

    def skip_break(self) -> None:
        try:
            if self._state != "break":
                return
            self._skipped_breaks_today += 1
            self._skipped_in_row += 1
            self._sync_day()
            self._dirty = True
            self._emit("break-done", {"skipped": True})
            self._message = ""
            self._long_break = False
            self._begin_sprint()
        except Exception as exc:
            print(f"vaanam focus: skip_break failed: {exc}", file=sys.stderr)

    def extend(self, minutes=5) -> None:
        try:
            if self._state not in ("sprint", "break"):
                return
            scale = self._scale()
            add = max(0.0, _as_float(minutes, 5.0)) * 60.0 / scale
            self._remaining_s += add
            self._total_s += add
            self._dirty = True
        except Exception as exc:
            print(f"vaanam focus: extend failed: {exc}", file=sys.stderr)

    def set_goal(self, text) -> None:
        try:
            self._goal = str(text or "").strip()
            self._dirty = True
        except Exception as exc:
            print(f"vaanam focus: set_goal failed: {exc}", file=sys.stderr)

    def set_steps(self, steps) -> None:
        try:
            out = []
            if steps:
                for item in steps:
                    if len(out) >= _MAX_STEPS:
                        break
                    text = str(item).strip().replace("\n", " ")[:_MAX_STEP_CHARS]
                    if text:
                        out.append({"text": text, "done": False})
            self._steps = out
            self._dirty = True
        except Exception as exc:
            print(f"vaanam focus: set_steps failed: {exc}", file=sys.stderr)

    def steps(self) -> list:
        try:
            return [{"text": s["text"], "done": bool(s["done"])} for s in self._steps]
        except Exception as exc:
            print(f"vaanam focus: steps failed: {exc}", file=sys.stderr)
            return []

    def check_next(self):
        try:
            for s in self._steps:
                if not s["done"]:
                    s["done"] = True
                    self._dirty = True
                    return s["text"]
            return None
        except Exception as exc:
            print(f"vaanam focus: check_next failed: {exc}", file=sys.stderr)
            return None

    def current_step(self):
        try:
            total = len(self._steps)
            for i, s in enumerate(self._steps):
                if not s["done"]:
                    return (i + 1, total, s["text"])
            return None
        except Exception as exc:
            print(f"vaanam focus: current_step failed: {exc}", file=sys.stderr)
            return None

    def jot(self, text) -> str:
        try:
            clean = str(text or "").strip().replace("\r", " ").replace("\n", " ").strip()
            if not clean:
                return ""
            clean = clean[:_MAX_NOTE_CHARS]
            try:
                os.makedirs(self._data_dir, exist_ok=True)
            except Exception:
                pass
            stamp = datetime.datetime.fromtimestamp(self._wall()).strftime("%Y-%m-%d %H:%M")
            line = f"- {stamp}  {clean}\n"
            fd = os.open(self._parking_path, os.O_WRONLY | os.O_CREAT | os.O_APPEND, 0o600)
            try:
                fh = os.fdopen(fd, "a", encoding="utf-8")
            except Exception:
                try:
                    os.close(fd)
                except OSError:
                    pass
                raise
            with fh:
                fh.write(line)
            try:
                os.chmod(self._parking_path, 0o600)
            except OSError:
                pass
            return self._parking_path
        except Exception as exc:
            print(f"vaanam focus: jot failed: {exc}", file=sys.stderr)
            return ""

    def parking(self, n=20) -> list:
        try:
            limit = max(0, _as_int(n, 20))
            if limit == 0:
                return []
            try:
                with open(self._parking_path, "r", encoding="utf-8", errors="replace") as fh:
                    lines = fh.read().splitlines()
            except FileNotFoundError:
                return []
            out = []
            for line in reversed(lines):
                if not line.startswith("- "):
                    continue
                body = line[2:]
                parts = body.split("  ", 1)
                if len(parts) != 2:
                    continue
                when_s, text = parts
                try:
                    dt = datetime.datetime.strptime(when_s.strip(), "%Y-%m-%d %H:%M")
                    when = dt.timestamp()
                except Exception:
                    when = 0.0
                out.append({"when": when, "text": text})
                if len(out) >= limit:
                    break
            return out
        except Exception as exc:
            print(f"vaanam focus: parking failed: {exc}", file=sys.stderr)
            return []

    def note_input(self) -> None:
        try:
            now = self._clock()
            self._last_input_t = now
            if self._state == "break":
                self._break_input_secs.add(max(0, int(now - self._break_start_clock)))
            elif self._state == "paused" and self._reason == "away":
                self.resume()
                self._emit("welcome-back", self.where_was_i())
        except Exception as exc:
            print(f"vaanam focus: note_input failed: {exc}", file=sys.stderr)

    def note_command(self, line, cwd=None) -> None:
        try:
            text = str(line or "")
            if not text or text.startswith(" "):
                return
            self._last_command = text[:_MAX_CMD_CHARS]
            self._last_cwd = str(cwd or "")
            self._last_command_wall = self._wall()
            self._dirty = True
        except Exception as exc:
            print(f"vaanam focus: note_command failed: {exc}", file=sys.stderr)

    def note_window(self, focused: bool) -> None:
        try:
            self._focused = bool(focused)
            if self._focused:
                self._last_input_t = self._clock()
                if self._state == "paused" and self._reason == "away":
                    self.resume()
                    self._emit("welcome-back", self.where_was_i())
        except Exception as exc:
            print(f"vaanam focus: note_window failed: {exc}", file=sys.stderr)

    def where_was_i(self) -> dict:
        try:
            now = self._clock()
            step = self.current_step()
            ago = 0
            if self._last_command_wall > 0:
                ago = max(0, int(self._wall() - self._last_command_wall))
            away = 0
            if self._state == "paused" and self._reason == "away" and self._away_since > 0:
                away = max(0, int(now - self._away_since))
            return {
                "goal": self._goal,
                "step": step[2] if step else "",
                "last_command": self._last_command,
                "cwd": self._last_cwd,
                "ago_s": ago,
                "sprint_no": self._sprint_no,
                "away_s": away,
            }
        except Exception as exc:
            print(f"vaanam focus: where_was_i failed: {exc}", file=sys.stderr)
            return {"goal": "", "step": "", "last_command": "", "cwd": "",
                    "ago_s": 0, "sprint_no": 0, "away_s": 0}

    def tick(self) -> list:
        try:
            self._roll_day()
            now = self._clock()
            dt = now - self._last_tick
            if dt < 0:
                dt = 0.0
            self._last_tick = now

            if self._state in ("sprint", "break") and dt > _SLEEP_GAP_S:
                self._state = "paused"
                self._reason = "away"
                self._away_since = now
                self._dirty = True
                self._emit("away", {})
                self._maybe_save(now)
                return self._drain()

            if self._state == "sprint":
                self._tick_sprint(now, dt)
            elif self._state == "break":
                self._tick_break(now, dt)

            self._maybe_save(now)
            return self._drain()
        except Exception as exc:
            print(f"vaanam focus: tick failed: {exc}", file=sys.stderr)
            return self._drain()

    def _tick_sprint(self, now: float, dt: float) -> None:
        scale = self._scale()
        self._since_real_break_s += dt
        self._remaining_s -= dt

        # hyperfocus guard: at most one event per tick, arithmetic step
        hyper_min = self._hyperfocus_minutes()
        work_min = self._since_real_break_s * scale / 60.0
        if work_min >= hyper_min:
            step = int((work_min - hyper_min) // _HYPER_STEP_MIN)
            if step >= self._hyper_count:
                self._emit("hyperfocus",
                           {"minutes": int(round(hyper_min + _HYPER_STEP_MIN * step))})
                self._hyper_count = step + 1

        # away detection
        if not self._focused:
            away_s = self._away_minutes() * 60.0 / scale
            if (now - self._last_input_t) >= away_s:
                self._state = "paused"
                self._reason = "away"
                self._away_since = now
                self._dirty = True
                self._emit("away", {})
                return

        if not self._halfway_fired and self._total_s > 0 and self._remaining_s <= self._total_s / 2.0:
            self._halfway_fired = True
            self._emit("halfway", {})

        if (not self._ending_fired and self._sprint_minutes() >= 3.0
                and self._remaining_s <= 60.0 / scale):
            self._ending_fired = True
            self._emit("sprint-ending", {"seconds": 60})

        if self._remaining_s <= 0.0:
            self._remaining_s = 0.0
            self._finish_sprint()

    def _tick_break(self, now: float, dt: float) -> None:
        scale = self._scale()
        self._remaining_s -= dt
        if (not self._break_ending_fired and self._total_s > 15.0 / scale
                and self._remaining_s <= 15.0 / scale):
            self._break_ending_fired = True
            self._emit("break-ending", {"seconds": 15})
        if self._remaining_s <= 0.0:
            self._remaining_s = 0.0
            self._finish_break()

    def snapshot(self) -> dict:
        try:
            self._roll_day()
            step = self.current_step()
            progress = 0.0
            if self._state in ("sprint", "break") and self._total_s > 0:
                progress = 1.0 - (self._remaining_s / self._total_s)
                if progress < 0.0:
                    progress = 0.0
                if progress > 1.0:
                    progress = 1.0
            return {
                "state": self._state,
                "reason": self._reason,
                "remaining_s": max(0, int(round(self._remaining_s))),
                "total_s": max(0, int(round(self._total_s))),
                "progress": progress,
                "goal": self._goal,
                "step": step[2] if step else "",
                "step_index": step[0] if step else 0,
                "step_total": len(self._steps),
                "sprints_today": self._sprints_today,
                "minutes_today": self._minutes_today,
                "streak_days": self._streak_days(),
                "skipped_in_row": self._skipped_in_row,
                "long_break": bool(self._long_break),
                "message": self._message if self._state == "break" else "",
                "sprint_no": self._sprint_no,
            }
        except Exception as exc:
            print(f"vaanam focus: snapshot failed: {exc}", file=sys.stderr)
            return {
                "state": "off", "reason": "", "remaining_s": 0, "total_s": 0, "progress": 0.0,
                "goal": "", "step": "", "step_index": 0, "step_total": 0,
                "sprints_today": 0, "minutes_today": 0, "streak_days": 0,
                "skipped_in_row": 0, "long_break": False, "message": "", "sprint_no": 0,
            }

    # ------------------------------------------------------------------ persistence

    def _maybe_save(self, now: float) -> None:
        if self._dirty and (now - self._last_save) >= 30.0:
            self.save()

    def save(self) -> None:
        try:
            self._sync_day()
            payload = {
                "goal": self._goal,
                "steps": self._steps,
                "days": self._days,
                "last_command": self._last_command,
                "last_cwd": self._last_cwd,
                "last_command_wall": self._last_command_wall,
                "skipped_in_row": self._skipped_in_row,
                "since_real_break_s": self._since_real_break_s,
                "hyper_count": self._hyper_count,
                "last_break_msg": self._last_break_msg,
            }
            try:
                os.makedirs(self._data_dir, exist_ok=True)
            except Exception:
                pass
            fd, tmp = tempfile.mkstemp(prefix=".focus-", suffix=".tmp", dir=self._data_dir)
            try:
                os.fchmod(fd, 0o600)
            except Exception:
                pass
            try:
                fh = os.fdopen(fd, "w", encoding="utf-8")
            except Exception:
                try:
                    os.close(fd)
                except OSError:
                    pass
                try:
                    os.unlink(tmp)
                except OSError:
                    pass
                raise
            try:
                with fh:
                    json.dump(payload, fh, indent=2, sort_keys=True)
                    fh.write("\n")
                os.replace(tmp, self._state_path)
                try:
                    os.chmod(self._state_path, 0o600)
                except OSError:
                    pass
            except Exception:
                try:
                    os.unlink(tmp)
                except OSError:
                    pass
                raise
            self._dirty = False
            self._last_save = self._clock()
        except Exception as exc:
            print(f"vaanam focus: save failed: {exc}", file=sys.stderr)

    def _load(self) -> None:
        try:
            with open(self._state_path, "r", encoding="utf-8") as fh:
                data = json.load(fh)
            if not isinstance(data, dict):
                return
            goal = data.get("goal")
            if isinstance(goal, str):
                self._goal = goal
            steps = data.get("steps")
            if isinstance(steps, list):
                out = []
                for item in steps:
                    if len(out) >= _MAX_STEPS:
                        break
                    if isinstance(item, dict) and isinstance(item.get("text"), str):
                        out.append({"text": item["text"][:_MAX_STEP_CHARS],
                                    "done": bool(item.get("done", False))})
                self._steps = out
            days = data.get("days")
            if isinstance(days, dict):
                for day, rec in days.items():
                    if not isinstance(day, str) or not isinstance(rec, dict):
                        continue
                    self._days[day] = {
                        "sprints": _as_int(rec.get("sprints", 0), 0),
                        "minutes": _as_int(rec.get("minutes", 0), 0),
                        "real_breaks": _as_int(rec.get("real_breaks", 0), 0),
                        "skipped_breaks": _as_int(rec.get("skipped_breaks", 0), 0),
                    }
            if isinstance(data.get("last_command"), str):
                self._last_command = data["last_command"][:_MAX_CMD_CHARS]
            if isinstance(data.get("last_cwd"), str):
                self._last_cwd = data["last_cwd"]
            self._last_command_wall = _as_float(data.get("last_command_wall", 0.0), 0.0)
            self._skipped_in_row = _as_int(data.get("skipped_in_row", 0), 0)
            self._since_real_break_s = _as_float(data.get("since_real_break_s", 0.0), 0.0)
            self._hyper_count = _as_int(data.get("hyper_count", 0), 0)
            if isinstance(data.get("last_break_msg"), str):
                self._last_break_msg = data["last_break_msg"]
            self._roll_day()
            self._prune_days()
            rec = self._day_rec(self._day)
            self._sprints_today = _as_int(rec.get("sprints", 0), 0)
            self._minutes_today = _as_int(rec.get("minutes", 0), 0)
            self._real_breaks_today = _as_int(rec.get("real_breaks", 0), 0)
            self._skipped_breaks_today = _as_int(rec.get("skipped_breaks", 0), 0)
        except FileNotFoundError:
            pass
        except Exception as exc:
            print(f"vaanam focus: ignoring bad state: {exc}", file=sys.stderr)


# ---------------------------------------------------------------------- self test

def _selftest() -> int:
    """Simulate a day with a fake clock: 4 sprints, one skipped break."""
    now = [1000.0]
    wall = [1766000000.0]

    class Cfg:
        def __init__(self, data):
            self.data = data

        def get(self, key, default=None):
            node = self.data
            for part in key.split("."):
                if not isinstance(node, dict) or part not in node:
                    return default
                node = node[part]
            return node

    cfg = Cfg({"focus": {"sprint_minutes": 15, "break_minutes": 2, "long_break_minutes": 10,
                         "sprints_per_set": 4, "auto_break": True, "auto_next": True,
                         "away_minutes": 5, "hyperfocus_minutes": 90, "time_scale": 60.0}})
    tmp = tempfile.mkdtemp(prefix="vaanam-focus-")
    sess = FocusSession(cfg, clock=lambda: now[0], wall=lambda: wall[0], data_dir=tmp)
    sess.start("write the report")
    sess.set_steps(["open the file", "fix the intro", "run the tests"])
    events = []
    for _ in range(4000):
        now[0] += 1.0
        wall[0] += 1.0
        if sess.state == "break" and sess.snapshot()["sprint_no"] == 2:
            # work through the second break
            sess.note_input()
        for name, data in sess.tick():
            events.append((name, data))
        if sess.snapshot()["sprints_today"] >= 4 and sess.state == "break":
            break
    for name, data in events:
        print(name, data)
    snap = sess.snapshot()
    print("sprints_today", snap["sprints_today"], "minutes", snap["minutes_today"],
          "skipped_in_row", snap["skipped_in_row"])
    return 0


if __name__ == "__main__":
    raise SystemExit(_selftest())
