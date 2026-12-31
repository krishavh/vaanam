#!/usr/bin/python3
"""Long soak test of the Rust window: ordinary work, measurements, growth verdict.
usage: soak.py [--minutes 60] [--restart-part 0.25] [--binary PATH] [--out DIR]
               [--cycles N] [--skip PART[,PART]] [--only PART[,PART]]
               [--theme aurora] [--json FILE]
       soak.py --report FILE.json
Needs a private headless screen (WAYLAND_DISPLAY starts with vaanam-test), except --report."""
import argparse, json, os, re, shutil, signal, statistics, subprocess, sys, tempfile, threading, time
from collections import OrderedDict, deque

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
DEFAULT_BIN = ROOT + "/rust/app/target/release/vaanam-rs"
STUBS = ("xdg-open", "notify-send", "ssh", "open", "osascript", "omarchy", "sudo", "paplay", "pw-play", "gio")

# ---------- pure verdict functions ----------
def slope(values):
    """Theil-Sen slope: median of pairwise slopes, at most last 200 values."""
    v = list(values)[-200:]
    n = len(v)
    if n < 2:
        return 0.0
    s = []
    for i in range(n):
        for j in range(i + 1, n):
            dx = j - i
            if dx:
                s.append((v[j] - v[i]) / dx)
    return statistics.median(s) if s else 0.0

def trend(samples, key):
    """Drop warm-up quarter (at least 3 when >=8), return (slope, first, last)."""
    vals = [s.get(key, 0) for s in samples]
    n = len(vals)
    if n == 0:
        return 0.0, 0.0, 0.0
    if n >= 8:
        cut = max(3, n // 4)
        vals = vals[cut:]
    if not vals:
        return 0.0, 0.0, 0.0
    m = len(vals)
    third = max(1, m // 3)
    first = statistics.median(vals[:third])
    last = statistics.median(vals[-third:])
    return slope(vals), first, last

def judge(samples, rounds):
    """Return rows (name, first, last, slope, status)."""
    keys = ["anon", "threads", "fds", "procs", "tmp", "run", "data_kb", "cpu", "work_s"]
    live_keys = []
    for s in samples:
        for k in (s.get("live") or {}):
            if k not in live_keys:
                live_keys.append(k)
    rows = []
    if len(samples) < 8:
        for k in keys + ["live." + x for x in live_keys]:
            rows.append((k, 0, 0, 0.0, "?"))
        return rows
    def add(name, first, last, sl, grows):
        rows.append((name, first, last, sl, "GROWS" if grows else "ok"))
    for k in keys:
        if k == "anon":
            vals = [s.get("anon", 0) + s.get("swap", 0) for s in samples]
            sl, first, last = trend([{"v": v} for v in vals], "v")
            grows = sl > 30 and (last - first) > 2048
        elif k == "work_s":
            sl, first, last = trend(samples, k)
            grows = last > first * 1.5
        else:
            sl, first, last = trend(samples, k)
            if k == "data_kb":
                grows = (last - first) > 2048 and sl > 20
            elif k == "cpu":
                grows = last > first * 1.5 and (last - first) > 3
            else:
                grows = (last - first) >= 2 and sl > 0
        add(k, first, last, sl, grows)
    for lk in live_keys:
        vals = []
        for s in samples:
            lv = (s.get("live") or {}).get(lk)
            if isinstance(lv, (int, float)):
                vals.append(lv)
        if len(vals) < 8:
            rows.append(("live." + lk, 0, 0, 0.0, "?"))
            continue
        sl, first, last = trend([{"v": v} for v in vals], "v")
        grows = (last - first) >= 2 and sl > 0
        add("live." + lk, first, last, sl, grows)
    return rows

def judge_rounds(round_samples):
    """Judge part B rounds: anon of starts, run, tmp, data_kb. Fewer than 6: ?."""
    keys = ["anon", "run", "tmp", "data_kb"]
    rows = []
    if len(round_samples) < 6:
        for k in keys:
            rows.append((k, 0, 0, 0.0, "?"))
        return rows
    def add(name, first, last, sl, grows):
        rows.append((name, first, last, sl, "GROWS" if grows else "ok"))
    for k in keys:
        if k == "anon":
            vals = [s.get("anon", 0) + s.get("swap", 0) for s in round_samples]
            sl, first, last = trend([{"v": v} for v in vals], "v")
            grows = (last - first) > 8192
        else:
            sl, first, last = trend(round_samples, k)
            if k == "data_kb":
                grows = (last - first) > 2048 and sl > 20
            else:
                grows = (last - first) >= 2 and sl > 0
        add(k, first, last, sl, grows)
    return rows

# ---------- helpers ----------
def count_entries(path):
    n = 0
    try:
        for root, dirs, files in os.walk(path):
            n += len(dirs) + len(files)
    except OSError:
        pass
    return n

def count_files_kb(path):
    n = 0
    kb = 0
    try:
        for root, dirs, files in os.walk(path):
            for f in files:
                n += 1
                try:
                    kb += os.path.getsize(os.path.join(root, f)) // 1024
                except OSError:
                    pass
    except OSError:
        pass
    return n, kb

def read_kb(path, field):
    try:
        with open(path, "r", errors="replace") as f:
            for line in f:
                if line.startswith(field + ":"):
                    m = re.search(r"(\d+)", line)
                    return int(m.group(1)) if m else 0
    except OSError:
        pass
    return 0

def heap_kb(pid):
    try:
        with open("/proc/%d/smaps" % pid, "r", errors="replace") as f:
            in_heap = False
            for line in f:
                if re.match(r"^[0-9a-f]+-[0-9a-f]+\s", line):
                    in_heap = "[heap]" in line
                elif in_heap and line.startswith("Pss_Anon:"):
                    m = re.search(r"(\d+)", line)
                    return int(m.group(1)) if m else 0
    except OSError:
        pass
    return 0

def proc_cpu(pid):
    try:
        with open("/proc/%d/stat" % pid, "r") as f:
            s = f.read()
        rest = s[s.rfind(")") + 2:].split()
        return (int(rest[11]) + int(rest[12])) / os.sysconf("SC_CLK_TCK")
    except (OSError, ValueError, IndexError):
        return 0.0

def proc_threads(pid):
    try:
        with open("/proc/%d/status" % pid, "r") as f:
            for line in f:
                if line.startswith("Threads:"):
                    return int(line.split()[1])
    except (OSError, ValueError, IndexError):
        pass
    return 0

def fd_kinds(pid):
    out = {}
    try:
        for fd in os.listdir("/proc/%d/fd" % pid):
            try:
                t = os.readlink("/proc/%d/fd/%s" % (pid, fd))
            except OSError:
                continue
            if t.startswith("socket:"):
                k = "socket"
            elif t.startswith("pipe:"):
                k = "pipe"
            elif t.startswith("anon_inode:"):
                k = t
            elif t.startswith("/dev/pts"):
                k = "/dev/pts"
            elif t.startswith("/dev/ptmx"):
                k = "/dev/ptmx"
            elif t.startswith("memfd:"):
                k = "memfd"
            else:
                parts = [p for p in t.split("/") if p]
                k = "/" + "/".join(parts[:2]) if len(parts) >= 2 else ("/" + parts[0] if parts else t)
            out[k] = out.get(k, 0) + 1
    except OSError:
        pass
    return out

def thread_names(pid):
    out = {}
    try:
        for tid in os.listdir("/proc/%d/task" % pid):
            try:
                with open("/proc/%d/task/%s/comm" % (pid, tid), "r") as f:
                    c = f.read().strip()
                out[c] = out.get(c, 0) + 1
            except OSError:
                pass
    except OSError:
        pass
    return out

def count_procs(home, exclude=None):
    hb = ("HOME=" + home).encode()
    n = 0
    try:
        for q in os.listdir("/proc"):
            if not q.isdigit():
                continue
            pid = int(q)
            if pid == exclude:
                continue
            try:
                with open("/proc/%s/environ" % q, "rb") as f:
                    env = f.read().split(b"\0")
                if hb in env:
                    n += 1
            except OSError:
                pass
    except OSError:
        pass
    return n

def parse_live(line):
    d = {}
    for tok in line.split()[1:]:
        if "=" in tok:
            k, v = tok.split("=", 1)
            try:
                d[k] = int(v)
            except ValueError:
                d[k] = v
    return d

def norm_name(s):
    return re.sub(r"\d+", "N", s)

def names_of(home):
    """Dict of at most 40 entries of tmp, run and data with numbers replaced by N -> count."""
    out = {}
    for sub in ("tmp", "run", "data"):
        base = os.path.join(home, sub)
        try:
            for root, dirs, files in os.walk(base):
                for n in dirs + files:
                    rel = os.path.relpath(os.path.join(root, n), base)
                    k = sub + "/" + norm_name(rel)
                    out[k] = out.get(k, 0) + 1
                    if len(out) >= 40:
                        return out
        except OSError:
            pass
    return out

def procs_of(home):
    """List of (pid, command line) for processes whose environment holds HOME=home."""
    hb = ("HOME=" + home).encode()
    out = []
    try:
        for q in os.listdir("/proc"):
            if not q.isdigit():
                continue
            pid = int(q)
            try:
                with open("/proc/%s/environ" % q, "rb") as f:
                    env = f.read().split(b"\0")
                if hb in env:
                    try:
                        with open("/proc/%s/cmdline" % q, "rb") as f:
                            cmd = f.read().replace(b"\0", b" ").decode("utf-8", "replace").strip()
                    except OSError:
                        cmd = ""
                    out.append((pid, cmd))
            except OSError:
                pass
    except OSError:
        pass
    return out

def make_sample(pid, cycle, t0, cpu0, t_cpu0, home, live):
    now = time.time()
    cpu1 = proc_cpu(pid)
    dt = max(1e-6, now - t_cpu0)
    cpu = (cpu1 - cpu0) / dt * 100.0
    anon = read_kb("/proc/%d/smaps_rollup" % pid, "Pss_Anon")
    swap = read_kb("/proc/%d/smaps_rollup" % pid, "SwapPss")
    heap = heap_kb(pid)
    threads = proc_threads(pid)
    try:
        fds = len(os.listdir("/proc/%d/fd" % pid))
    except OSError:
        fds = 0
    procs = count_procs(home, exclude=pid)
    tmp = count_entries(home + "/tmp")
    run = count_entries(home + "/run") + count_entries(home + "/ctl")
    data, data_kb = count_files_kb(home + "/data")
    return {
        "cycle": cycle, "t": round(now - t0, 1), "cpu": round(cpu, 2),
        "anon": anon, "swap": swap, "heap": heap, "threads": threads,
        "fds": fds, "procs": procs, "tmp": tmp, "run": run,
        "data": data, "data_kb": data_kb, "live": live,
        "fd_kinds": fd_kinds(pid), "thread_names": thread_names(pid),
        "names": names_of(home),
    }

def make_home():
    T = tempfile.mkdtemp(prefix="vaanam-soak-")
    for d in ("bin", ".ssh", "data", ".config", "cache", "state", "tmp", "run", "ctl", "work"):
        os.makedirs(os.path.join(T, d), exist_ok=True)
    b = os.path.join(T, "bin")
    for n in STUBS:
        p = os.path.join(b, n)
        with open(p, "w") as f:
            f.write("#!/bin/sh\nexit 0\n")
        os.chmod(p, 0o755)
    with open(os.path.join(T, ".ssh", "config"), "w") as f:
        f.write("Host orion\n  HostName orion.example.org\nHost atlas\n  HostName atlas.example.org\n")
    with open(os.path.join(T, ".bashrc"), "w") as f:
        f.write("PS1='$ '\nPATH=%s:$PATH\n" % b)
    with open(os.path.join(T, ".bash_history"), "w") as f:
        f.write("echo vaanam\ngit status\necho kolam\n")
    with open(os.path.join(T, "config.json"), "w") as f:
        json.dump({"voice": {"enabled": False, "speak": False}, "clusters": []}, f)
    w = os.path.join(T, "work")
    with open(os.path.join(w, "big.txt"), "w") as f:
        line = ("abcdefghijklmnopqrstuvwxyz" * 4)[:80]
        for i in range(20000):
            f.write("%s %d\n" % (line, i))
    with open(os.path.join(w, "colours.txt"), "w", encoding="utf-8") as f:
        for i in range(3000):
            f.write("\x1b[31mred %d\x1b[0m \x1b[32mgreen\x1b[0m \u0bb5\u0bbe\u0ba9\u0bae\u0bcd \u2614 \U0001f469\u200d\U0001f469\u200d\U0001f467\n" % i)
    with open(os.path.join(w, "pic.six"), "w") as f:
        f.write("\x1bPq\"1;1;200;100#0;2;100;0;0#1;2;0;0;100")
        band = "#0" + "~" * 100 + "#1" + "~" * 100 + "-"
        f.write(band * 17)
        f.write("\x1b\\")
    slow = os.path.join(w, "slow.sh")
    with open(slow, "w") as f:
        f.write("#!/bin/bash\nfor i in $(seq 1 200); do echo \"slow $i\"; sleep 0.005; done\n")
    os.chmod(slow, 0o755)
    return T

def base_env(T):
    env = dict(os.environ)
    env.update({
        "HOME": T, "VAANAM_CONFIG_DIR": T, "XDG_DATA_HOME": T + "/data",
        "XDG_CONFIG_HOME": T + "/.config", "XDG_CACHE_HOME": T + "/cache",
        "XDG_STATE_HOME": T + "/state", "TMPDIR": T + "/tmp",
        "VAANAM_ANCHOR_DIR": T + "/run", "VAANAM_CTL_DIR": T + "/ctl",
        "VAANAM_RESTORE": "1", "VAANAM_TEST_FLOW": "1", "VAANAM_SCRIPT_GAP": "60",
        "G_ENABLE_DIAGNOSTIC": "0", "RUST_BACKTRACE": "1", "SHELL": "/bin/bash",
        "VAANAM_NEW_WINDOW_DRY": "1", "PATH": T + "/bin:" + os.environ.get("PATH", ""),
    })
    env.pop("DISPLAY", None)
    env["GDK_BACKEND"] = "wayland"
    return env

# ---------- script parts ----------
def _cmd(text):
    """A command step: keys:TEXT then press:Enter (a trailing newline would be trimmed)."""
    return ["keys:" + text, "press:Enter"]

def build_parts():
    P = OrderedDict()
    P["tabs"] = []
    for _ in range(3):
        P["tabs"] += ["newtab", "ready"] + _cmd("echo hi") + ["ready"]
    P["tabs"] += ["next", "prev", "goto:2", "closetab", "closetab", "closetab"]
    P["splits"] = ["newtab", "ready", "act:split-right", "ready", "act:split-down", "ready",
                   "act:next-pane", "act:pane-zoom", "act:pane-zoom", "act:pane-equal",
                   "act:close-pane", "act:close-pane", "closetab"]
    P["output"] = _cmd("cat ~/work/big.txt") + ["ready"] + _cmd("cat ~/work/colours.txt") + ["ready"] + \
                  _cmd("bash ~/work/slow.sh") + ["ready"] + _cmd("clear") + ["ready"]
    P["programs"] = _cmd("less ~/work/big.txt") + ["wait:400", "press:Space", "keys:G", "keys:q", "ready"] + \
                    _cmd("top -b -n 1 | head -20") + ["ready"] + _cmd("false") + ["ready"] + \
                    _cmd("python3 -c 'print(sum(range(10)))'") + ["ready"]
    P["typed-ahead"] = ["keys:sleep 0.3\nfalse\nseq 3\necho ok", "press:Enter", "wait:900", "ready"]
    P["resize"] = ["size:900x600", "wait:300", "size:1300x800", "wait:300", "size:1100x700", "wait:300",
                   "zoom+", "zoom+", "zoom0"]
    P["search"] = ["find:line", "wait:300", "find:[0-9]+7", "findopt:r", "wait:300", "findopt:-", "press:Esc"]
    P["copy"] = ["act:copy-mode", "copy:k", "copy:k", "copy:V", "copy:k", "copy:y", "copy:Esc", "press:Esc"]
    P["pictures"] = []
    for _ in range(3):
        P["pictures"] += _cmd("cat ~/work/pic.six") + ["ready"]
    P["pictures"] += _cmd("clear") + ["ready"]
    P["themes"] = ["sky:ember", "wait:500", "sky:nebula", "wait:500", "sky:kolam", "wait:500", "sky:aurora", "wait:500"]
    P["cards"] = ["bar", "wait:200", "press:Esc", "settings", "wait:300", "press:Esc", "shortcuts", "press:Esc",
                  "stars", "wait:300", "stars:key:Esc", "lens", "wait:300", "press:Esc", "complete", "press:Esc",
                  "peek:/etc/hostname", "press:Esc", "act:colours", "pick:key:Esc"]
    P["reopen"] = ["newtab", "ready"] + _cmd("echo back") + ["ready", "closetab", "act:reopen-tab", "wait:600", "closetab"]
    P["save"] = ["save"]
    return P

PARTS = build_parts()

def cycle_steps(parts):
    steps = []
    for name in parts:
        steps += PARTS[name]
    steps += ["press:Esc", "press:Esc"] + _cmd("clear") + ["ready", "wait:1500", "live?", "wait:4000", "live?", "state"]
    return steps

def part_a_script(parts, cycles):
    cyc = ";".join(cycle_steps(parts))
    head = "wait:2000;ready;"
    tail = ";quit"
    s = head + ";".join([cyc] * cycles) + tail
    while len(s.encode("utf-8")) >= 120000 and cycles > 1:
        cycles -= 1
        s = head + ";".join([cyc] * cycles) + tail
    return s, cycles

def part_b_script(round_no):
    steps = ["wait:1500", "ready"] + _cmd("echo round") + ["ready", "newtab", "ready",
             "act:split-right", "ready", "save", "wait:1500", "live?", "wait:3000", "live?"]
    steps.append("quit" if round_no % 2 == 0 else "die")
    return ";".join(steps)

# ---------- reporting ----------
def _print_table(rows, samples, label):
    print("%-14s %12s %12s %12s %s" % ("name", "first", "last", "slope", "status"))
    for name, first, last, sl, st in rows:
        print("%-14s %12.1f %12.1f %12.2f %s" % (name, first, last, sl, st))
        if st == "GROWS" and name in ("fds", "threads", "tmp", "data") and samples:
            cut = max(3, len(samples) // 4) if len(samples) >= 8 else 0
            a = samples[cut] if cut < len(samples) else samples[0]
            b = samples[-1]
            if name == "fds":
                key = "fd_kinds"
            elif name == "threads":
                key = "thread_names"
            else:
                key = "names"
            da, db = a.get(key, {}), b.get(key, {})
            if name in ("tmp", "data"):
                da = {k: v for k, v in da.items() if k.startswith(name + "/")}
                db = {k: v for k, v in db.items() if k.startswith(name + "/")}
            for k in sorted(set(da) | set(db)):
                if da.get(k, 0) != db.get(k, 0):
                    print("    %s %s: %d -> %d" % (name, k, da.get(k, 0), db.get(k, 0)))

def print_report(data):
    samples = data.get("samples", [])
    round_samples = data.get("round_samples", [])
    rounds = data.get("rounds", 0)
    rows = judge(samples, rounds)
    rrows = judge_rounds(round_samples)
    print("Part A:")
    _print_table(rows, samples, "A")
    print("\nPart B:")
    _print_table(rrows, round_samples, "B")
    findings = list(data.get("findings", []))
    for name, first, last, sl, st in rows:
        if st == "GROWS":
            findings.append("grows: %s %.1f -> %.1f, %.2f for a cycle" % (name, first, last, sl))
    for name, first, last, sl, st in rrows:
        if st == "GROWS":
            findings.append("grows: round %s %.1f -> %.1f, %.2f for a round" % (name, first, last, sl))
    bad_lines = data.get("bad_lines", [])
    seen = set()
    for l in bad_lines:
        norm = re.sub(r"\d+", "N", l)
        if norm in seen:
            continue
        seen.add(norm)
        if len(seen) > 10:
            break
        findings.append("log: " + l[:260])
    print("\nFindings: %d" % len(findings))
    for f in findings:
        print("  - %s" % f)
    if bad_lines:
        print("\nLog lines:")
        for l in bad_lines[:40]:
            print("  " + l[:260])
    nrounds = len(rounds) if isinstance(rounds, (list, tuple)) else rounds
    print("\nRESULT soak: %d cycles, %d restarts, %d findings" % (data.get("cycles", 0), nrounds, len(findings)))
    return 1 if findings else 0

# ---------- run ----------
class Runner:
    def __init__(self, args):
        self.args = args
        self.T = None
        self.out = None
        self.logf = None
        self.lines = deque(maxlen=4000)
        self.lock = threading.Lock()
        self.last_line = time.time()
        self.live_count = 0
        self.live_data = {}
        self.cpu_start = None
        self.cpu_t = None
        self.samples = []
        self.round_samples = []
        self.findings = []
        self.rounds = 0
        self.proc = None
        self.stop = False
        self.cur_round = None
        self.first_line_t = None
        self.prev_t = None
        self.bad_step = False

    def cleanup(self):
        if self.proc and self.proc.poll() is None:
            try:
                self.proc.terminate()
                self.proc.wait(timeout=5)
            except Exception:
                try:
                    self.proc.kill()
                except Exception:
                    pass
        if self.T:
            for pid, cmd in procs_of(self.T):
                try:
                    os.kill(pid, signal.SIGTERM)
                except OSError:
                    pass
            time.sleep(2)
            for pid, cmd in procs_of(self.T):
                try:
                    os.kill(pid, signal.SIGKILL)
                except OSError:
                    pass
        if self.logf:
            try:
                self.logf.close()
            except Exception:
                pass
        if self.T:
            shutil.rmtree(self.T, ignore_errors=True)

    def reader(self, proc, logf):
        try:
            for raw in iter(proc.stdout.readline, b""):
                line = raw.decode("utf-8", "replace").rstrip("\n")
                now = time.time()
                with self.lock:
                    self.lines.append((now, line))
                    self.last_line = now
                    if line.startswith("SCRIPT bad step"):
                        self.bad_step = True
                    if self.first_line_t is None:
                        self.first_line_t = now
                    if line.startswith("LIVE "):
                        self.live_count += 1
                        self.live_data = parse_live(line)
                        if self.live_count % 2 == 1:
                            self.cpu_start = proc_cpu(proc.pid)
                            self.cpu_t = now
                        else:
                            if self.cpu_start is not None:
                                s = make_sample(proc.pid, self.live_count // 2, self.t0,
                                                self.cpu_start, self.cpu_t, self.T, self.live_data)
                                if self.prev_t is not None:
                                    s["work_s"] = round(s["t"] - self.prev_t, 1)
                                else:
                                    s["work_s"] = 0.0
                                self.prev_t = s["t"]
                                if self.cur_round is None:
                                    self.samples.append(s)
                                else:
                                    s["round"] = self.cur_round
                                    s["start_s"] = round((self.first_line_t - self.t0), 1) if self.first_line_t else 0.0
                                    self.round_samples.append(s)
                                print("cycle %d t=%.0fs cpu=%.1f%% anon=%dKB threads=%d fds=%d procs=%d tmp=%d run=%d data=%dKB" %
                                      (s["cycle"], s["t"], s["cpu"], s["anon"], s["threads"], s["fds"],
                                       s["procs"], s["tmp"], s["run"], s["data_kb"]), flush=True)
                try:
                    logf.write(line + "\n")
                    logf.flush()
                except Exception:
                    pass
        except Exception as e:
            print("reader: %s" % e, file=sys.stderr)

    def start_window(self, script, env, round_no=None):
        cmd = [self.args.binary, "--theme", self.args.theme, "--script", script]
        self.proc = subprocess.Popen(cmd, env=env, cwd=self.T, stdout=subprocess.PIPE,
                                     stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL)
        self.t0 = time.time()
        self.last_line = time.time()
        self.live_count = 0
        self.live_data = {}
        self.cpu_start = None
        self.cpu_t = None
        self.cur_round = round_no
        self.first_line_t = None
        self.prev_t = None
        self.logf = open(os.path.join(self.out, "run.log"), "a")
        th = threading.Thread(target=self.reader, args=(self.proc, self.logf), daemon=True)
        th.start()
        return th

    def wait_window(self, deadline, allow_exit=False):
        """Wait until deadline or process exit/hang. Returns (ended, rc)."""
        while self.proc.poll() is None:
            if self.stop:
                self.proc.terminate()
                try:
                    self.proc.wait(timeout=5)
                except Exception:
                    self.proc.kill()
                return True, self.proc.returncode
            if time.time() > deadline:
                return False, None
            if time.time() - self.last_line > 120:
                self.findings.append("hang: no output for 120 s")
                self.proc.kill()
                self.proc.wait()
                return True, self.proc.returncode
            time.sleep(0.2)
        return True, self.proc.returncode

    def run(self):
        a = self.args
        if not os.environ.get("WAYLAND_DISPLAY", "").startswith("vaanam-test"):
            sys.exit("this needs a private headless screen, see docs/TESTING.md")
        self.out = a.out or tempfile.mkdtemp(prefix="vaanam-soak-out-")
        os.makedirs(self.out, exist_ok=True)
        print("output: %s" % self.out, flush=True)
        self.T = make_home()
        env = base_env(self.T)
        parts = list(PARTS)
        if a.only:
            want = [x.strip() for x in a.only.split(",") if x.strip()]
            parts = [p for p in parts if p in want]
        if a.skip:
            skip = {x.strip() for x in a.skip.split(",") if x.strip()}
            parts = [p for p in parts if p not in skip]
        if not parts:
            sys.exit("no parts selected")
        total = a.minutes * 60.0
        part_a_time = total * (1.0 - a.restart_part)
        part_b_time = total * a.restart_part
        cyc = ";".join(cycle_steps(parts))
        max_cycles = max(1, (119000 - len("wait:2000;ready;")) // max(1, len(cyc.encode("utf-8")) + 1))
        if a.cycles:
            cycles = min(a.cycles, max_cycles)
        else:
            cycles = min(max(1, int(part_a_time / 45.0) + 1), max_cycles)
        script, cycles = part_a_script(parts, cycles)
        print("part A: %d cycles, script %d bytes" % (cycles, len(script.encode("utf-8"))), flush=True)
        if "SCRIPT bad step" in script:
            sys.exit("this program has no step live?: build it first")
        th = self.start_window(script, env)
        deadline = time.time() + part_a_time
        stopping = False
        stop_t = None
        stop_live = None
        sigterm_t = None
        while self.proc.poll() is None:
            if self.bad_step:
                self.proc.terminate()
                break
            if self.stop:
                self.proc.terminate()
                sigterm_t = time.time()
                break
            if not stopping and time.time() >= deadline:
                stopping = True
                stop_t = time.time()
                stop_live = self.live_count
            if stopping and sigterm_t is None:
                if self.live_count > stop_live and self.live_count % 2 == 0:
                    self.proc.terminate()
                    sigterm_t = time.time()
                elif time.time() - stop_t > 120:
                    self.proc.terminate()
                    sigterm_t = time.time()
            if sigterm_t is not None and time.time() - sigterm_t > 10:
                self.findings.append("does not end after SIGTERM")
                self.proc.kill()
                break
            if time.time() - self.last_line > 120:
                self.findings.append("hang: no output for 120 s")
                self.proc.kill()
                break
            time.sleep(0.2)
        rc = self.proc.wait()
        if self.bad_step:
            print("this program has no step live?: build it first", file=sys.stderr)
            sys.exit(2)
        if sigterm_t is not None:
            if rc not in (0, -15, 143):
                self.findings.append("crash: exit code %s" % rc)
        else:
            if rc != 0:
                self.findings.append("crash: exit code %s" % rc)
        th.join(timeout=2)
        try:
            self.logf.close()
        except Exception:
            pass
        # Part B
        if part_b_time > 0 or a.minutes > 0:
            b_deadline = time.time() + max(part_b_time, 1.0)
            r = 0
            while True:
                if self.stop:
                    break
                if r >= 4 and time.time() >= b_deadline and r % 2 == 0:
                    break
                r += 1
                self.rounds += 1
                # the previous round ended with quit, so its shells are gone; drop the saved session
                if r > 1 and r % 4 == 1:
                    try:
                        os.remove(os.path.join(self.T, "session.json"))
                    except OSError:
                        pass
                script_b = part_b_script(r)
                th = self.start_window(script_b, env, round_no=r)
                end = time.time() + 60
                while self.proc.poll() is None and time.time() < end:
                    if self.bad_step:
                        self.proc.terminate()
                        break
                    if self.stop:
                        self.proc.terminate()
                        break
                    if time.time() - self.last_line > 120:
                        self.findings.append("hang: round %d no output for 120 s" % r)
                        self.proc.kill()
                        break
                    time.sleep(0.2)
                if self.proc.poll() is None:
                    self.findings.append("round %d did not end" % r)
                    self.proc.kill()
                rc = self.proc.wait()
                th.join(timeout=2)
                try:
                    self.logf.close()
                except Exception:
                    pass
                if self.bad_step:
                    print("this program has no step live?: build it first", file=sys.stderr)
                    sys.exit(2)
                if r % 2 == 0:
                    if rc != 0:
                        self.findings.append("round %d quit exit code %s" % (r, rc))
                    time.sleep(3)
                    left = procs_of(self.T)
                    if left:
                        self.findings.append("round %d left %d processes: %s" % (r, len(left), left[:5]))
                    for d in ("run", "ctl", "tmp"):
                        n = count_entries(os.path.join(self.T, d))
                        if n:
                            self.findings.append("round %d left %d entries in %s" % (r, n, d))
                else:
                    if rc != -9:
                        self.findings.append("round %d die exit code %s" % (r, rc))
                if self.stop:
                    break
        # final cleanup check
        time.sleep(5)
        left = procs_of(self.T)
        if left:
            self.findings.append("left processes: %d %s" % (len(left), left[:5]))
        for d in ("run", "ctl", "tmp"):
            n = count_entries(os.path.join(self.T, d))
            if n:
                names = names_of(self.T)
                kinds = {}
                for k, v in names.items():
                    if k.startswith(d + "/"):
                        kinds[k] = v
                self.findings.append("left %d entries in %s: %s" % (n, d, kinds))
        bad = []
        try:
            with open(os.path.join(self.out, "run.log"), "r", errors="replace") as f:
                for line in f:
                    if re.search(r"panicked|CRITICAL|assertion|already borrowed|not saved", line):
                        bad.append(line.rstrip())
        except OSError:
            pass
        data = {"samples": self.samples, "round_samples": self.round_samples,
                "rounds": self.rounds, "findings": self.findings,
                "bad_lines": bad[:40], "cycles": cycles}
        jf = a.json or os.path.join(self.out, "soak.json")
        with open(jf, "w") as f:
            json.dump(data, f, indent=1)
        rc = print_report(data)
        return rc

def main():
    p = argparse.ArgumentParser()
    p.add_argument("--minutes", type=float, default=60)
    p.add_argument("--restart-part", type=float, default=0.25)
    p.add_argument("--binary", default=DEFAULT_BIN)
    p.add_argument("--out", default="")
    p.add_argument("--cycles", type=int, default=0)
    p.add_argument("--skip", default="")
    p.add_argument("--only", default="")
    p.add_argument("--theme", default="aurora")
    p.add_argument("--json", default="")
    p.add_argument("--report", default="")
    a = p.parse_args()
    if a.report:
        with open(a.report) as f:
            data = json.load(f)
        sys.exit(print_report(data))
    r = Runner(a)
    def on_sig(signum, frame):
        r.stop = True
    signal.signal(signal.SIGTERM, on_sig)
    signal.signal(signal.SIGINT, on_sig)
    try:
        rc = r.run()
    finally:
        r.cleanup()
    sys.exit(rc)

if __name__ == "__main__":
    main()
