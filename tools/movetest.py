#!/usr/bin/python3
"""movetest.py: a counted stream while its tab moves between two windows.

Usage:
  movetest.py --binary PATH [--relay 0|1|-] [--moves 10] [--lines 3000]
              [--seed 1] [--keep]
  movetest.py --count LINES SEED SECONDS

Standard library only.  Exit 0 only when the stream is intact and the tab
moved the expected number of times.
"""

import argparse
import glob
import json
import os
import random
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import time


# ---------------------------------------------------------------------------
# The program that runs inside the terminal (the draft count.py).
# ---------------------------------------------------------------------------

def count_main(lines: int, seed: int, seconds: float) -> int:
    r = random.Random(seed)
    out = bytearray()
    for i in range(lines):
        if i % 3 == 0:
            out += b"\x1b[3%d;1m" % (i % 8)
        out += b"tick "
        if i % 5 == 0:
            out += b"\x1b[38;2;%d;9;200m" % (i % 256)
        out += b"%06d" % i
        if i % 4 == 0:
            out += " \u0bb5\u0bbe".encode("utf-8")
        out += b"\x1b[0m\r\n"
        if i % 50 == 0:
            out += b"\x1b]9;4;1;%d\x07" % (i * 100 // lines)
    at = 0
    t0 = time.monotonic()
    while at < len(out):
        k = r.choice([1, 3, 17, 200, 900, 4000])
        b = bytes(out[at:at + k])
        at += len(b)
        while b:
            b = b[os.write(1, b):]
        d = t0 + seconds * at / len(out) - time.monotonic()
        if d > 0:
            time.sleep(d)
    sys.stdout.write("COUNT-END\n")
    sys.stdout.flush()
    time.sleep(30)
    return 0


# ---------------------------------------------------------------------------
# Helpers for the main test.
# ---------------------------------------------------------------------------

def _die(msg: str, code: int = 2) -> None:
    sys.stderr.write("movetest: %s\n" % msg)
    raise SystemExit(code)


def _check_display() -> None:
    wd = os.environ.get("WAYLAND_DISPLAY", "")
    if not wd.startswith("vaanam-test"):
        _die("WAYLAND_DISPLAY must start with vaanam-test (got %r)" % wd)
    disp = os.environ.get("DISPLAY", "")
    if disp:
        _die("DISPLAY must be empty or unset (got %r)" % disp)


def _wait_for_socket(anchor_dir: str, timeout: float = 10.0) -> bool:
    pattern = os.path.join(anchor_dir + "-windows", "*.sock")
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if glob.glob(pattern):
            return True
        time.sleep(0.1)
    return False


def _read_session_text(home: str) -> str:
    """Find session.json under home and return the longest string with 'tick'."""
    best = ""
    for root, _dirs, files in os.walk(home):
        for name in files:
            if "session" not in name or not name.endswith(".json"):
                continue
            path = os.path.join(root, name)
            try:
                with open(path, "r", encoding="utf-8", errors="replace") as fh:
                    data = json.load(fh)
            except Exception:
                continue
            stack = [data]
            while stack:
                obj = stack.pop()
                if isinstance(obj, dict):
                    for v in obj.values():
                        if isinstance(v, str) and "tick" in v and len(v) > len(best):
                            best = v
                        elif isinstance(v, (dict, list)):
                            stack.append(v)
                elif isinstance(obj, list):
                    for v in obj:
                        if isinstance(v, str) and "tick" in v and len(v) > len(best):
                            best = v
                        elif isinstance(v, (dict, list)):
                            stack.append(v)
    return best


def _kill_pid(pid: int) -> None:
    try:
        os.kill(pid, signal.SIGTERM)
    except ProcessLookupError:
        return
    except Exception:
        return
    deadline = time.monotonic() + 2.0
    while time.monotonic() < deadline:
        try:
            os.kill(pid, 0)
        except ProcessLookupError:
            return
        except Exception:
            return
        time.sleep(0.05)
    try:
        os.kill(pid, signal.SIGKILL)
    except Exception:
        pass


def _kill_counters(home: str) -> None:
    """Kill any process whose command line contains the temp home path."""
    try:
        out = subprocess.run(
            ["ps", "-eo", "pid=,args="],
            capture_output=True, text=True, timeout=5,
        ).stdout
    except Exception:
        return
    for line in out.splitlines():
        line = line.strip()
        if not line:
            continue
        parts = line.split(None, 1)
        if len(parts) != 2:
            continue
        pid_s, args = parts
        if "--count" in args and home in args:
            try:
                _kill_pid(int(pid_s))
            except Exception:
                pass


def _print_logs(home: str) -> None:
    """Print the interesting lines of a.log and b.log (at most 20)."""
    shown = 0
    for name in ("a.log", "b.log"):
        path = os.path.join(home, name)
        try:
            with open(path, "r", encoding="utf-8", errors="replace") as fh:
                lines = fh.read().splitlines()
        except OSError:
            continue
        for line in lines:
            if shown >= 20:
                return
            if (line.startswith("TOAST")
                    or line.startswith("UNTIL late")
                    or line.startswith("ACTION tab")
                    or "panic" in line):
                print("%s: %s" % (name, line))
                shown += 1


def _first_diff(a: str, b: str) -> tuple:
    n = min(len(a), len(b))
    for i in range(n):
        if a[i] != b[i]:
            return i, a[i:i + 60], b[i:i + 60]
    if len(a) != len(b):
        return n, a[n:n + 60], b[n:n + 60]
    return -1, "", ""


# ---------------------------------------------------------------------------
# Main test.
# ---------------------------------------------------------------------------

def main() -> int:
    ap = argparse.ArgumentParser(prog="movetest.py")
    ap.add_argument("--binary", default=None)
    ap.add_argument("--relay", default=None)
    ap.add_argument("--moves", type=int, default=10)
    ap.add_argument("--lines", type=int, default=3000)
    ap.add_argument("--seed", type=int, default=1)
    ap.add_argument("--keep", action="store_true")
    ap.add_argument("--count", nargs="+", metavar="ARG", default=None)
    args = ap.parse_args()

    if args.count is not None:
        try:
            lines = int(args.count[0])
            seed = int(args.count[1])
            seconds = float(args.count[2])
        except ValueError:
            _die("--count needs LINES SEED SECONDS")
        return count_main(lines, seed, seconds)

    if not args.binary:
        _die("--binary PATH is required")
    _check_display()

    moves = args.moves
    if moves < 0 or moves % 2 != 0:
        _die("--moves must be an even number (got %d)" % moves)

    home = tempfile.mkdtemp(prefix="vaanam-move-")
    procs = []
    try:
        with open(os.path.join(home, "config.json"), "w", encoding="utf-8") as fh:
            json.dump({"restore_lines": 20000, "scrollback_lines": 30000}, fh)

        env = os.environ.copy()
        env["HOME"] = home
        env["VAANAM_CONFIG_DIR"] = home
        env["XDG_DATA_HOME"] = os.path.join(home, "d")
        env["XDG_CONFIG_HOME"] = os.path.join(home, "c")
        env["VAANAM_ANCHOR_DIR"] = os.path.join(home, "run")
        env["VAANAM_CTL_DIR"] = os.path.join(home, "ctl")
        env["SHELL"] = "/bin/bash"
        env["VAANAM_SCRIPT_GAP"] = "20"
        if args.relay == "-":
            env.pop("VAANAM_RELAY", None)
        elif args.relay is not None:
            env["VAANAM_RELAY"] = args.relay

        hop = "act:tab-to-window;wait:1600;until:tick;wait:400;"
        hops_a = hop * (moves // 2)
        hops_b = hop * (moves // 2 - 1)

        # Window B: gives the tab away, then waits.
        script_b = (
            "wait:2500;until:tick;wait:400;"
            + hops_b
            + "act:tab-to-window;wait:40000;quit"
        )
        b_log = open(os.path.join(home, "b.log"), "w", encoding="utf-8")
        b = subprocess.Popen(
            [args.binary, "--theme", "aurora", "--script", script_b],
            env=env, stdout=b_log, stderr=subprocess.STDOUT,
        )
        procs.append(b)

        # Window A starts only when B's socket is there, then 1 s later.
        if not _wait_for_socket(env["VAANAM_ANCHOR_DIR"]):
            _die("window B socket did not appear")
        time.sleep(1.0)

        count_cmd = "/usr/bin/python3 %s --count %d %d 24 %s" % (
            os.path.abspath(__file__), args.lines, args.seed, home)
        script_a = (
            "wait:1500;newtab;ready;keys:%s;press:Enter;until:tick;wait:600;"
            % count_cmd
            + hops_a
            + "until:COUNT-END;wait:500;prog?;state;save;wait:300;quit"
        )
        env_a = env.copy()
        env_a["VAANAM_RESTORE"] = "1"
        a_log = open(os.path.join(home, "a.log"), "w", encoding="utf-8")
        a = subprocess.Popen(
            [args.binary, "--theme", "aurora", "--script", script_a],
            env=env_a, stdout=a_log, stderr=subprocess.STDOUT,
        )
        procs.append(a)

        try:
            a.wait(timeout=120)
        except subprocess.TimeoutExpired:
            pass

        # Read the pane text out of session.json in the temp home.
        best = _read_session_text(home)

        marks = best.count("still running")
        t = "".join(
            line for line in best.split("\n")
            if "still running" not in line and "restored" not in line
        )
        i = t.find("tick 000000")
        j = t.find("COUNT-END")
        end = j != -1
        if i == -1:
            got = ""
        elif j == -1:
            got = t[i:]
        else:
            got = t[i:j]
        got = re.sub(r"\s", "", got)

        want = re.sub(
            r"\s", "",
            "".join(
                "tick %06d%s" % (k, " \u0bb5\u0bbe" if k % 4 == 0 else "")
                for k in range(args.lines)
            ),
        )

        g = [int(x) for x in re.findall(r"tick(\d{6})", got)]
        miss = sorted(set(range(args.lines)) - set(g))
        dbl = len(g) - len(set(g))
        bad = got.count("\ufffd")
        same = got == want

        print(
            "MOVE moves=%d same=%s missing=%d double=%d bad=%d end=%s"
            % (marks, "true" if same else "false", len(miss), dbl, bad,
               "true" if end else "false")
        )
        if not same:
            pos, ga, wa = _first_diff(got, want)
            print("DIFF at %d: got=%r want=%r" % (pos, ga, wa))

        ok = same and marks == moves and end
        if not ok:
            _print_logs(home)
        return 0 if ok else 1
    finally:
        for p in procs:
            try:
                if p.poll() is None:
                    p.terminate()
            except Exception:
                pass
        for p in procs:
            try:
                p.wait(timeout=3)
            except Exception:
                try:
                    p.kill()
                except Exception:
                    pass
        _kill_counters(home)
        if not args.keep:
            shutil.rmtree(home, ignore_errors=True)


if __name__ == "__main__":
    raise SystemExit(main())
