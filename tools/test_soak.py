#!/usr/bin/env python3
"""Plain asserts for tools/soak.py. Run: /usr/bin/python3 tools/test_soak.py"""
import json
import os
import shutil
import subprocess
import sys
import tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import soak  # noqa: E402


def S(**kw):
    d = {"cycle": 1, "t": 1.0, "cpu": 1.0, "anon": 1000, "swap": 0, "heap": 100,
         "threads": 5, "fds": 10, "procs": 1, "tmp": 0, "run": 0, "data": 0,
         "data_kb": 0, "live": {}, "fd_kinds": {}, "thread_names": {},
         "names": {}, "work_s": 1.0}
    d.update(kw)
    return d


# 1. slope of a line and of noise with one spike.
assert soak.slope([0, 1, 2, 3, 4]) == 1.0, soak.slope([0, 1, 2, 3, 4])
assert soak.slope([0, 0, 0, 0, 100, 0, 0, 0]) == 0.0, soak.slope([0, 0, 0, 0, 100, 0, 0, 0])

# 2. trend drops the warm-up.
vals = [{"v": 100}] * 4 + [{"v": i} for i in range(10)]
sl, first, last = soak.trend(vals, "v")
assert first < 5, first
assert last > 5, last

# 3. judge: flat = ok.
flat = [S() for _ in range(10)]
rows = {r[0]: r for r in soak.judge(flat, 0)}
for k in ("anon", "threads", "fds", "procs", "tmp", "run", "data_kb", "cpu", "work_s"):
    assert rows[k][4] == "ok", (k, rows[k])

# 4. judge: 100 KB for a cycle over 60 cycles = GROWS.
grow = [S(anon=1000 + 100 * i) for i in range(60)]
rows = {r[0]: r for r in soak.judge(grow, 0)}
assert rows["anon"][4] == "GROWS", rows["anon"]

# 5. judge: one spike = ok.
spike = [S(anon=1000) for _ in range(20)]
spike[10] = S(anon=5000)
rows = {r[0]: r for r in soak.judge(spike, 0)}
assert rows["anon"][4] == "ok", rows["anon"]

# 6. judge: fds +1 every cycle = GROWS.
fds = [S(fds=10 + i) for i in range(20)]
rows = {r[0]: r for r in soak.judge(fds, 0)}
assert rows["fds"][4] == "GROWS", rows["fds"]

# 7. judge: fewer than 8 samples = "?".
few = [S() for _ in range(5)]
rows = soak.judge(few, 0)
assert all(r[4] == "?" for r in rows), rows

# 8. judge_rounds.
assert all(r[4] == "?" for r in soak.judge_rounds([S() for _ in range(5)]))
rg = [S(anon=1000 + 2000 * i) for i in range(10)]
rows = {r[0]: r for r in soak.judge_rounds(rg)}
assert rows["anon"][4] == "GROWS", rows["anon"]

# 9. scripts: no step contains a ';', part A < 120000 bytes, two live? per cycle.
for name, steps in soak.PARTS.items():
    for s in steps:
        assert ";" not in s, (name, s)
        assert s == s.strip(), (name, repr(s))
for s in soak.cycle_steps(list(soak.PARTS)):
    assert ";" not in s, s
    assert s == s.strip(), repr(s)
for r in (1, 2, 3, 4):
    for s in soak.part_b_script(r).split(";"):
        assert s == s.strip(), repr(s)
cyc = soak.cycle_steps(list(soak.PARTS))
assert cyc.count("live?") == 2, cyc.count("live?")
script, n = soak.part_a_script(list(soak.PARTS), 1)
assert len(script.encode("utf-8")) < 120000, len(script.encode("utf-8"))
assert script.endswith(";quit"), script[-20:]

# 10. parse_live.
assert soak.parse_live("LIVE a=1 b=2 c=x") == {"a": 1, "b": 2, "c": "x"}

# 11. names helper.
T = tempfile.mkdtemp(prefix="vaanam-soak-test-")
try:
    for sub in ("tmp", "run", "data"):
        os.makedirs(os.path.join(T, sub), exist_ok=True)
    for p in ("tmp/foo1", "tmp/foo2", "run/bar", "data/baz1"):
        open(os.path.join(T, p), "w").close()
    names = soak.names_of(T)
    assert names.get("tmp/fooN") == 2, names
    assert names.get("run/bar") == 1, names
    assert names.get("data/bazN") == 1, names
finally:
    shutil.rmtree(T, ignore_errors=True)

# 12. --report of a small made JSON gives the right exit code.
here = os.path.dirname(os.path.abspath(__file__))
soak_py = os.path.join(here, "soak.py")
with tempfile.NamedTemporaryFile("w", suffix=".json", delete=False) as f:
    json.dump({"samples": [], "round_samples": [], "rounds": 0, "findings": [],
               "bad_lines": [], "cycles": 0}, f)
    good = f.name
with tempfile.NamedTemporaryFile("w", suffix=".json", delete=False) as f:
    json.dump({"samples": [], "round_samples": [], "rounds": 0, "findings": ["x"],
               "bad_lines": [], "cycles": 0}, f)
    bad = f.name
try:
    rc = subprocess.run([sys.executable, soak_py, "--report", good],
                        capture_output=True).returncode
    assert rc == 0, rc
    rc = subprocess.run([sys.executable, soak_py, "--report", bad],
                        capture_output=True).returncode
    assert rc == 1, rc
finally:
    os.unlink(good)
    os.unlink(bad)

print("OK 12")
