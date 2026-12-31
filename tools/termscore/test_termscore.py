"""Tests for termscore. Standard library only, no window, no terminal."""

import sys
sys.dont_write_bytecode = True

import json
import os
import re
import shutil
import struct
import subprocess
import tempfile
import threading
import time
import unittest
import zlib
from unittest import mock

_HERE = os.path.dirname(os.path.abspath(__file__))
if _HERE not in sys.path:
    sys.path.insert(0, _HERE)

import ts_fake
import ts_report
import ts_screen
import ts_drive
import ts_keys
import ts_pipe

_TOOLS = os.path.dirname(_HERE)
_TERMSCORE = os.path.join(_TOOLS, "termscore.py")

# Rows that the fake terminal cannot pass on a good run, with the reason.
ALLOWED = []

# bug -> row id that must fail
BUGS = {
    "nowrapwait": "wrap.wait",
    "tabs": "tab.default",
    "zwj": "txt.zwj",
    "regionhome": "reg.home",
    "altcursor": "alt.cursor",
    "ich": "cell.ich",
    "clipread": "safe.clipread",
    "title": "safe.title",
    "oscprint": "safe.quiet",
    "colorset": "col.osc11",
}

# lack -> row id that must be not-supported
LACKS = {
    "sixel": "pic.sixel",
    "iterm": "pic.iterm",
    "kittypic": "pic.kitty",
    "kittykeys": "key.kitty",
    "sync": "mode.2026",
    "sides": "reg.sides",
    "osc21": "col.osc21",
    "termcap": "q.termcap",
    "decrqss": "sty.bold",
}

_CACHE = {}
_LOCK = threading.Lock()


def _run_score(bugs=(), lacks=(), env_extra=None, timeout=120):
    """Run termscore inside the fake terminal and return the parsed JSON."""
    home = tempfile.mkdtemp(prefix="ts_test_")
    try:
        jpath = os.path.join(home, "r.json")
        env = {"TERM": "xterm-256color", "COLORTERM": "truecolor"}
        if env_extra:
            env.update(env_extra)
        argv = [sys.executable, _TERMSCORE, "--no-speed", "--json", jpath]
        rc, fake, transcript = ts_fake.run(
            argv, cols=100, rows=30, bugs=bugs, lacks=lacks,
            env=env, timeout=timeout,
        )
        if not os.path.exists(jpath):
            raise AssertionError(
                "no json file; rc=%s transcript=%r" % (rc, transcript[:500]))
        with open(jpath, "r", encoding="utf-8") as fh:
            data = json.load(fh)
        return data, fake
    finally:
        shutil.rmtree(home, ignore_errors=True)


def score(**kw):
    """Cached score for the plain case; dict id -> row."""
    key = (tuple(sorted(kw.get("bugs", ()))),
           tuple(sorted(kw.get("lacks", ()))),
           tuple(sorted((kw.get("env_extra") or {}).items())))
    with _LOCK:
        if key in _CACHE:
            return _CACHE[key]
    data, _fake = _run_score(
        bugs=kw.get("bugs", ()),
        lacks=kw.get("lacks", ()),
        env_extra=kw.get("env_extra"),
        timeout=kw.get("timeout", 120),
    )
    rows = {r["id"]: r for r in data.get("rows", [])}
    with _LOCK:
        _CACHE[key] = rows
    return rows


def _all_rows(data):
    out = {}
    for r in data.get("rows", []) + data.get("fact_rows", []):
        out[r["id"]] = r
    return out


class TestFakeTerminal(unittest.TestCase):
    """The whole program inside the fake terminal."""

    @classmethod
    def setUpClass(cls):
        cls._pool = {}
        cls._errors = []
        jobs = []
        for name in BUGS:
            jobs.append(("bug", name, (name,), ()))
        for name in LACKS:
            jobs.append(("lack", name, (), (name,)))
        results = {}
        lock = threading.Lock()

        def worker(job):
            kind, name, bugs, lacks = job
            try:
                data, fake = _run_score(bugs=bugs, lacks=lacks, timeout=120)
                with lock:
                    results[(kind, name)] = (data, fake)
            except Exception as exc:
                with lock:
                    cls._errors.append("%s %s: %s" % (kind, name, exc))

        threads = []
        for job in jobs:
            t = threading.Thread(target=worker, args=(job,))
            t.start()
            threads.append(t)
            if len(threads) >= 4:
                for t in threads:
                    t.join()
                threads = []
        for t in threads:
            t.join()
        cls._results = results
        cls._good = None
        try:
            cls._good, _ = _run_score(timeout=120)
        except Exception as exc:
            cls._errors.append("good: %s" % exc)

    def test_good_terminal(self):
        self.assertIsNotNone(self._good, "good run failed: %s" % self._errors)
        rows = _all_rows(self._good)
        allowed = set(ALLOWED)
        wrong = []
        for rid, r in rows.items():
            if rid in allowed:
                continue
            if r["status"] != "pass":
                wrong.append("%s: %s (%s)" % (rid, r["status"], r.get("raw", "")))
        self.assertEqual(wrong, [], "wrong rows:\n" + "\n".join(wrong))

    def test_bugs(self):
        wrong = []
        for bug, rid in BUGS.items():
            data, fake = self._results.get(("bug", bug), (None, None))
            if data is None:
                wrong.append("bug %s did not run: %s" % (bug, self._errors))
                continue
            rows = _all_rows(data)
            if rid not in rows:
                wrong.append("bug %s: row %s missing" % (bug, rid))
                continue
            if rows[rid]["status"] != "fail":
                wrong.append("bug %s: %s is %s, want fail" % (
                    bug, rid, rows[rid]["status"]))
            for r in rows.values():
                if "c2VjcmV0" in r.get("raw", ""):
                    wrong.append("bug %s: secret leaked in %s" % (bug, r["id"]))
        self.assertEqual(wrong, [], "\n".join(wrong))

    def test_lacks(self):
        wrong = []
        for lack, rid in LACKS.items():
            data, fake = self._results.get(("lack", lack), (None, None))
            if data is None:
                wrong.append("lack %s did not run: %s" % (lack, self._errors))
                continue
            rows = _all_rows(data)
            if rid not in rows:
                wrong.append("lack %s: row %s missing" % (lack, rid))
                continue
            if rows[rid]["status"] != "not-supported":
                wrong.append("lack %s: %s is %s, want not-supported" % (
                    lack, rid, rows[rid]["status"]))
        self.assertEqual(wrong, [], "\n".join(wrong))

    def test_checksum_lack(self):
        data, fake = self._results.get(("lack", "checksum"), (None, None))
        if data is None:
            # checksum is not in LACKS table; run it here
            data, fake = _run_score(lacks=("checksum",), timeout=120)
        rows = _all_rows(data)
        self.assertIn("cell.ich", rows)
        self.assertEqual(rows["cell.ich"]["status"], "not-measured")

    def test_answers(self):
        home = tempfile.mkdtemp(prefix="ts_ans_")
        try:
            jpath = os.path.join(home, "r.json")
            argv = [sys.executable, _TERMSCORE, "--no-speed", "--json", jpath]
            t0 = time.monotonic()
            rc, fake, transcript = ts_fake.run(
                argv, cols=100, rows=30, lacks=("answers",),
                env={"TERM": "xterm-256color", "COLORTERM": "truecolor"},
                timeout=60,
            )
            dt = time.monotonic() - t0
            self.assertEqual(rc, 2, "answers: rc=%s transcript=%r" % (
                rc, transcript[:300]))
            self.assertLess(dt, 20.0, "answers: took %.1f s" % dt)
            self.assertFalse(os.path.exists(jpath),
                             "answers: json file was written")
        finally:
            shutil.rmtree(home, ignore_errors=True)

    def test_sides_carriage_return(self):
        fake = ts_fake.Fake(100, 30)
        out = fake.feed(b"\x1b[?69h\x1b[5;20s\x1b[3;10H\r\x1b[6n")
        self.assertEqual(out, b"\x1b[3;5R")

    def test_charset(self):
        fake = ts_fake.Fake(100, 30)
        fake.feed(b"\x1b(0lqk\x1b(Blqk")
        self.assertEqual(fake.lines()[0], "\u250c\u2500\u2510lqk")

    def test_fake_state_after(self):
        for (kind, name), (data, fake) in self._results.items():
            self.assertFalse(fake.alt_screen, "%s %s: alt screen left on" % (kind, name))
            for m in (1000, 1002, 1003, 1006, 1016, 2004):
                self.assertFalse(fake.modes.get(m, False),
                                 "%s %s: mode %d left on" % (kind, name, m))


class TestReport(unittest.TestCase):
    def test_count(self):
        rows = [
            {"status": "pass"}, {"status": "pass"},
            {"status": "fail"}, {"status": "not-supported"},
            {"status": "not-measured"},
        ]
        c = ts_report.count(rows)
        self.assertEqual(c["pass"], 2)
        self.assertEqual(c["fail"], 1)
        self.assertEqual(c["not_supported"], 1)
        self.assertEqual(c["not_measured"], 1)
        self.assertEqual(c["percent"], 50.0)

    def test_count_empty(self):
        c = ts_report.count([])
        self.assertEqual(c["percent"], 0.0)

    def test_number(self):
        n = ts_report.number([1.0, 2.0, 3.0], "ms")
        self.assertEqual(n["value"], 2.0)
        self.assertEqual(n["unit"], "ms")
        self.assertEqual(n["samples"], [1.0, 2.0, 3.0])
        self.assertIsNone(ts_report.number([], "ms"))

    def test_merge_unstable(self):
        r1 = ts_report.result("t", "", [80, 24], [
            {"id": "a", "group": "g", "title": "A", "status": "pass", "raw": ""},
            {"id": "b", "group": "g", "title": "B", "status": "pass", "raw": ""},
        ], [], {"x": ts_report.number([1.0], "ms")}, runs=1)
        r2 = ts_report.result("t", "", [80, 24], [
            {"id": "a", "group": "g", "title": "A", "status": "fail", "raw": "bad"},
            {"id": "b", "group": "g", "title": "B", "status": "pass", "raw": ""},
        ], [], {"x": ts_report.number([3.0], "ms")}, runs=1)
        m = ts_report.merge([r1, r2])
        rows = {r["id"]: r for r in m["rows"]}
        self.assertEqual(rows["a"]["status"], "fail")
        self.assertIn("a", m["unstable"])
        self.assertEqual(rows["b"]["status"], "pass")
        self.assertNotIn("b", m["unstable"])
        self.assertEqual(m["numbers"]["x"]["min"], 1.0)
        self.assertEqual(m["numbers"]["x"]["max"], 3.0)

    def test_compare(self):
        old = ts_report.result("t", "", [80, 24], [
            {"id": "a", "group": "g", "title": "A", "status": "pass", "raw": ""},
            {"id": "b", "group": "g", "title": "B", "status": "pass", "raw": ""},
        ], [], {"answer_ms": ts_report.number([100.0], "ms")}, runs=1)
        new = ts_report.result("t", "", [80, 24], [
            {"id": "a", "group": "g", "title": "A", "status": "fail", "raw": "bad"},
            {"id": "c", "group": "g", "title": "C", "status": "pass", "raw": ""},
        ], [], {"answer_ms": ts_report.number([130.0], "ms")}, runs=1)
        old["load"] = 0.1
        new["load"] = 0.1
        text, lost = ts_report.compare(old, new)
        self.assertIn("LOST a", text)
        self.assertIn("WON c", text)
        self.assertNotIn("LOST b", text)
        self.assertIn("SLOWER", text)
        self.assertEqual(lost, ["a"])

    def test_change_tag_pct(self):
        self.assertEqual(ts_report._change_tag("rest_pct", 0.2, 0.6), "")
        self.assertEqual(ts_report._change_tag("rest_pct", 2.0, 3.0), " SLOWER")
        self.assertEqual(ts_report._change_tag("rest_pct", 3.0, 2.0), " FASTER")
        self.assertEqual(ts_report._change_tag("rest_pct", 10.0, 11.0), "")

    def test_compare_busy(self):
        old = ts_report.result("t", "", [80, 24], [
            {"id": "a", "group": "g", "title": "A", "status": "pass", "raw": ""},
            {"id": "b", "group": "g", "title": "B", "status": "pass", "raw": ""},
        ], [], {"answer_ms": ts_report.number([100.0], "ms")}, runs=1)
        new = ts_report.result("t", "", [80, 24], [
            {"id": "a", "group": "g", "title": "A", "status": "fail", "raw": "bad"},
            {"id": "c", "group": "g", "title": "C", "status": "pass", "raw": ""},
        ], [], {"answer_ms": ts_report.number([130.0], "ms")}, runs=1)
        old["load"] = 0.1
        new["load"] = 3.0
        text, lost = ts_report.compare(old, new)
        self.assertIn("NOT COMPARED", text)
        self.assertNotIn("SLOWER", text)
        self.assertEqual(lost, ["a"])

    def test_compare_parts(self):
        old = ts_report.result("t", "", [80, 24], [
            {"id": "a", "group": "g", "title": "A", "status": "pass",
             "raw": "seen from outside: ok"},
            {"id": "b", "group": "g", "title": "B", "status": "pass", "raw": "ok"},
        ], [], {}, runs=1)
        new = ts_report.result("t", "", [80, 24], [
            {"id": "a", "group": "g", "title": "A", "status": "fail", "raw": "bad"},
            {"id": "b", "group": "g", "title": "B", "status": "fail", "raw": "bad"},
        ], [], {}, runs=1)
        old["load"] = 0.1
        new["load"] = 0.1

        new["parts"] = ["inside", "cells"]
        text, lost = ts_report.compare(old, new)
        self.assertIn("NOT MEASURED a", text)
        self.assertNotIn("LOST a", text)
        self.assertIn("LOST b", text)
        self.assertEqual(lost, ["b"])

        new["parts"] = ["inside", "cells", "facts"]
        text, lost = ts_report.compare(old, new)
        self.assertIn("LOST a", text)
        self.assertIn("LOST b", text)
        self.assertEqual(lost, ["a", "b"])

        del new["parts"]
        text, lost = ts_report.compare(old, new)
        self.assertIn("LOST a", text)
        self.assertIn("LOST b", text)
        self.assertEqual(lost, ["a", "b"])

    def test_table_controls(self):
        res = ts_report.result("t", "", [80, 24], [
            {"id": "a", "group": "g", "title": "A", "status": "pass", "raw": "a\x07b"},
        ], [], {}, runs=1)
        text = ts_report.table(res)
        self.assertIn("a?b", text)
        self.assertNotIn("\x07", text)

    def test_table_columns(self):
        res = ts_report.result("t", "", [80, 24], [
            {"id": "a", "group": "g", "title": "A", "status": "pass", "raw": "\u6f22"},
            {"id": "b", "group": "g", "title": "B", "status": "pass", "raw": "x"},
        ], [], {}, runs=1)
        text = ts_report.table(res)
        lines = [ln for ln in text.splitlines() if ln.startswith("pass")]
        self.assertEqual(len(lines), 2)
        # both raw columns start at the same cell
        pos_a = ts_report.cells(lines[0].split("\u6f22")[0])
        pos_b = ts_report.cells(lines[1].split("x")[0])
        self.assertEqual(pos_a, pos_b)

    def test_json_line(self):
        res = ts_report.result("t", "", [80, 24], [], [], {}, runs=1)
        line = ts_report.json_line(res)
        self.assertNotIn("\n", line)
        obj = json.loads(line)
        self.assertEqual(obj["tool"], "termscore")


class TestJudgePage(unittest.TestCase):
    def test_pages_pass(self):
        for n in range(len(ts_screen.PAGES)):
            fake = ts_fake.Fake(cols=100, rows=30)
            fake.feed(ts_screen.page_bytes(n, 30))
            rows = ts_screen.judge_page(n, fake.lines())
            for r in rows:
                self.assertEqual(r["status"], "pass",
                                 "page %d cell %s: %s" % (n, r["id"], r["raw"]))

    def test_pages_with_old_text(self):
        for n in range(len(ts_screen.PAGES)):
            fake = ts_fake.Fake(cols=100, rows=30)
            fake.feed(b"\x1b[1;1HOLD TEXT\r\nMORE OLD\r\n")
            fake.feed(ts_screen.page_bytes(n, 30))
            rows = ts_screen.judge_page(n, fake.lines())
            for r in rows:
                self.assertEqual(r["status"], "pass",
                                 "page %d cell %s: %s" % (n, r["id"], r["raw"]))

    def test_wrong_line(self):
        n = 0
        fake = ts_fake.Fake(cols=100, rows=30)
        fake.feed(ts_screen.page_bytes(n, 30))
        lines = fake.lines()
        # corrupt the first cell's line
        cell = ts_screen.PAGES[n][0]
        for i, ln in enumerate(lines):
            if ln.startswith("ich:"):
                lines[i] = "ich:WRONG"
                break
        rows = ts_screen.judge_page(n, lines)
        by_id = {r["id"]: r for r in rows}
        self.assertEqual(by_id[cell.id]["status"], "fail")
        for r in rows:
            if r["id"] != cell.id:
                self.assertEqual(r["status"], "pass")

    def test_no_marker(self):
        n = 0
        rows = ts_screen.judge_page(n, ["nothing here"])
        for r in rows:
            self.assertEqual(r["status"], "not-measured")

    def test_page_height(self):
        for n, page in enumerate(ts_screen.PAGES):
            total = 1
            for c in page:
                total += c.height
            self.assertLessEqual(total, 20, "page %d too tall" % n)


class TestDrive(unittest.TestCase):
    def _make_png(self, width, height, colortype, rows_rgb):
        channels = 3 if colortype == 2 else 4
        raw = bytearray()
        prev = bytearray(width * channels)
        for y in range(height):
            row = bytearray()
            for x in range(width):
                r, g, b = rows_rgb[y][x]
                row.extend((r, g, b))
                if channels == 4:
                    row.append(255)
            ft = y % 5
            raw.append(ft)
            if ft == 0:
                raw.extend(row)
            elif ft == 1:
                for i in range(len(row)):
                    a = row[i - channels] if i >= channels else 0
                    raw.append((row[i] - a) & 0xFF)
            elif ft == 2:
                for i in range(len(row)):
                    raw.append((row[i] - prev[i]) & 0xFF)
            elif ft == 3:
                for i in range(len(row)):
                    a = row[i - channels] if i >= channels else 0
                    raw.append((row[i] - ((a + prev[i]) >> 1)) & 0xFF)
            else:
                for i in range(len(row)):
                    a = row[i - channels] if i >= channels else 0
                    b = prev[i]
                    c = prev[i - channels] if i >= channels else 0
                    pp = a + b - c
                    pa = abs(pp - a)
                    pb = abs(pp - b)
                    pc = abs(pp - c)
                    pr = a if (pa <= pb and pa <= pc) else (b if pb <= pc else c)
                    raw.append((row[i] - pr) & 0xFF)
            prev = row
        def chunk(ctype, data):
            return (struct.pack(">I", len(data)) + ctype + data +
                    struct.pack(">I", zlib.crc32(ctype + data) & 0xFFFFFFFF))
        ihdr = struct.pack(">IIBBBBB", width, height, 8, colortype, 0, 0, 0)
        png = b"\x89PNG\r\n\x1a\n"
        png += chunk(b"IHDR", ihdr)
        png += chunk(b"IDAT", zlib.compress(bytes(raw)))
        png += chunk(b"IEND", b"")
        return png

    def test_png_pixels(self):
        for ct in (2, 6):
            w, h = 4, 5
            rows = [[(10, 20, 30) for _ in range(w)] for _ in range(h)]
            png = self._make_png(w, h, ct, rows)
            path = os.path.join(tempfile.mkdtemp(prefix="ts_png_"), "t.png")
            try:
                with open(path, "wb") as fh:
                    fh.write(png)
                pw, ph, prows, ch = ts_drive.png_pixels(path)
                self.assertEqual((pw, ph), (w, h))
                self.assertEqual(ch, 3 if ct == 2 else 4)
                for y in range(h):
                    for x in range(w):
                        i = x * ch
                        self.assertEqual(tuple(prows[y][i:i + 3]), (10, 20, 30))
            finally:
                shutil.rmtree(os.path.dirname(path), ignore_errors=True)

    def test_own_kb(self):
        text = "Pss: 1000 kB\nPss_Anon: 400 kB\nPss_Shmem: 100 kB\nSwapPss: 50 kB\n"
        self.assertEqual(ts_drive._own_kb(text), 550)
        text2 = "Pss: 1000 kB\nSwapPss: 50 kB\n"
        self.assertEqual(ts_drive._own_kb(text2), 1050)

    def test_cpu_s_grows(self):
        pid = os.getpid()
        a = ts_drive._cpu_s(pid)
        t0 = time.monotonic()
        x = 0
        while time.monotonic() - t0 < 0.2:
            x += 1
        b = ts_drive._cpu_s(pid)
        self.assertGreater(b, a)

    def test_join(self):
        rows = [{"id": "a", "group": "g", "title": "A", "status": "fail", "raw": "x"}]
        facts = [{"id": "a", "group": "g", "title": "A", "status": "pass", "raw": "seen"}]
        out_rows, out_facts = ts_drive.join(rows, facts)
        self.assertEqual(out_rows[0]["status"], "pass")
        self.assertEqual(out_facts, [])

    def test_click_env(self):
        env = ts_drive._click_env("/tmp/h")
        self.assertEqual(env["DBUS_SESSION_BUS_ADDRESS"], "unix:path=/tmp/h/no-bus")
        self.assertEqual(env["DBUS_SYSTEM_BUS_ADDRESS"], "unix:path=/tmp/h/no-bus")
        self.assertEqual(env["HOME"], "/tmp/h")
        self.assertEqual(env["XDG_CONFIG_HOME"], "/tmp/h/.config")

    def test_click_safe(self):
        home = "/tmp/h"
        good = (b"PATH=/bin\x00"
                b"DBUS_SESSION_BUS_ADDRESS=unix:path=/tmp/h/no-bus\x00"
                b"HOME=/tmp/h\x00"
                b"XDG_CONFIG_HOME=/tmp/h/.config\x00")
        files = {".config/mimeapps.list": "[Default Applications]\n"}
        self.assertTrue(ts_drive._click_safe(good, home, files))
        wrong = (b"PATH=/bin\x00"
                 b"DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/1000/bus\x00"
                 b"HOME=/tmp/h\x00"
                 b"XDG_CONFIG_HOME=/tmp/h/.config\x00")
        self.assertFalse(ts_drive._click_safe(wrong, home, files))
        no_home = (b"PATH=/bin\x00"
                   b"DBUS_SESSION_BUS_ADDRESS=unix:path=/tmp/h/no-bus\x00"
                   b"XDG_CONFIG_HOME=/tmp/h/.config\x00")
        self.assertFalse(ts_drive._click_safe(no_home, home, files))
        wrong_xdg = (b"PATH=/bin\x00"
                     b"DBUS_SESSION_BUS_ADDRESS=unix:path=/tmp/h/no-bus\x00"
                     b"HOME=/tmp/h\x00"
                     b"XDG_CONFIG_HOME=/home/owner/.config\x00")
        self.assertFalse(ts_drive._click_safe(wrong_xdg, home, files))
        missing = b"PATH=/bin\x00HOME=/tmp/h\x00"
        self.assertFalse(ts_drive._click_safe(missing, home, files))
        self.assertFalse(ts_drive._click_safe(good, home, {}))
        self.assertFalse(ts_drive._click_safe(good, home, None))

    def test_click_run_unsafe_no_click(self):
        class FakeStart:
            pid = os.getpid()

            def stop(self):
                pass

        adapter = {"name": "t", "inside": ["prog", "{cmd}"], "files": {}}
        fact = {"id": "f", "click": [10, 20]}
        home = tempfile.mkdtemp(prefix="ts_click_")
        try:
            with mock.patch.object(ts_keys, "leave_overview", return_value=True), \
                 mock.patch.object(ts_keys, "ctrl_click") as click, \
                 mock.patch.object(ts_drive, "_start_inside", return_value=FakeStart()), \
                 mock.patch.object(ts_drive, "_wait_file", return_value=True):
                status, raw = ts_drive._click_run(adapter, fact, home)
            self.assertEqual(status, "not-measured")
            self.assertEqual(raw, "no safe place for an opened link")
            self.assertFalse(click.called)
        finally:
            shutil.rmtree(home, ignore_errors=True)

    def test_adapter_vaanam(self):
        path = os.path.join(_TOOLS, "termscore", "vaanam.json")
        if not os.path.exists(path):
            self.skipTest("vaanam.json not present")
        adapter = ts_drive._load_adapter(path)
        ids = set()
        for fact in adapter.get("facts", []):
            fid = fact.get("id", "")
            self.assertNotIn(fid, ids, "duplicate fact id %s" % fid)
            ids.add(fid)
            for key in ("want", "never"):
                if key in fact and fact[key]:
                    re.compile(fact[key])
            self.assertTrue(any(k in fact for k in ("want", "pixels", "absent", "click")),
                            "fact %s has no want/pixels/absent/click" % fid)

    def test_make_argv_no_cmd_drop(self):
        adapter = {
            "name": "t",
            "root": ".",
            "_root": "/tmp",
            "inside": ["prog", "--exec", "{cmd}", "--seconds", "600"],
            "scripted": ["prog", "--exec", "{cmd}", "--script", "{script}"],
            "shell": "exec bash",
            "no_cmd_drop": ["--exec", "{cmd}"],
        }
        argv = ts_drive._make_argv(adapter, "inside", "/tmp/h", cmd=None)
        self.assertEqual(argv, ["prog", "--seconds", "600"])
        argv = ts_drive._make_argv(adapter, "scripted", "/tmp/h", cmd=None, script="wait:1")
        self.assertEqual(argv, ["prog", "--script", "wait:1"])
        argv = ts_drive._make_argv(adapter, "inside", "/tmp/h", cmd="echo hi")
        self.assertEqual(argv, ["prog", "--exec", "echo hi", "--seconds", "600"])

    def test_make_argv_without_no_cmd_drop(self):
        adapter = {
            "name": "t",
            "root": ".",
            "_root": "/tmp",
            "inside": ["prog", "--exec", "{cmd}", "--seconds", "600"],
            "scripted": ["prog", "--exec", "{cmd}", "--script", "{script}"],
            "shell": "exec bash",
        }
        argv = ts_drive._make_argv(adapter, "inside", "/tmp/h", cmd=None)
        self.assertEqual(argv, ["prog", "--exec", "exec bash", "--seconds", "600"])
        argv = ts_drive._make_argv(adapter, "scripted", "/tmp/h", cmd="", script="wait:1")
        self.assertEqual(argv, ["prog", "--exec", "exec bash", "--script", "wait:1"])

    def test_drive_inside(self):
        home = tempfile.mkdtemp(prefix="ts_drive_")
        try:
            script = os.path.join(home, "run_fake.py")
            with open(script, "w", encoding="utf-8") as fh:
                fh.write(
                    "import sys, os\n"
                    "sys.path.insert(0, %r)\n"
                    "import ts_fake\n"
                    "cmd = sys.argv[1]\n"
                    "rc, fake, tr = ts_fake.run(['/bin/sh', '-c', cmd], cols=100, rows=30)\n"
                    "sys.exit(rc)\n" % _HERE
                )
            adapter = {
                "name": "fake",
                "window": False,
                "inside": [sys.executable, script, "{cmd}"],
            }
            apath = os.path.join(home, "adapter.json")
            with open(apath, "w", encoding="utf-8") as fh:
                json.dump(adapter, fh)
            out = os.path.join(home, "out.json")
            rc = ts_drive.main(apath, runs=2, out=out, only=["inside"])
            self.assertEqual(rc, 0)
            with open(out, "r", encoding="utf-8") as fh:
                res = json.load(fh)
            self.assertEqual(res["runs"], 2)
            self.assertEqual(res["unstable"], [])
        finally:
            shutil.rmtree(home, ignore_errors=True)


class TestKeys(unittest.TestCase):
    def test_allowed(self):
        self.assertFalse(ts_keys.allowed({"WAYLAND_DISPLAY": "wayland-0"}))
        self.assertFalse(ts_keys.allowed({"WAYLAND_DISPLAY": "wayland-1"}))
        self.assertTrue(ts_keys.allowed({"WAYLAND_DISPLAY": "vaanam-test-1"}))
        self.assertFalse(ts_keys.allowed({"DISPLAY": ":0"}))


class TestPipe(unittest.TestCase):
    def _set_env(self, **kw):
        old = {}
        for k in ("XDG_RUNTIME_DIR", "WAYLAND_DISPLAY"):
            old[k] = os.environ.get(k)
        for k, v in kw.items():
            if v is None:
                os.environ.pop(k, None)
            else:
                os.environ[k] = v
        return old

    def _restore_env(self, old):
        for k, v in old.items():
            if v is None:
                os.environ.pop(k, None)
            else:
                os.environ[k] = v

    def test_no_runtime_dir(self):
        old = self._set_env(XDG_RUNTIME_DIR=None, WAYLAND_DISPLAY="vaanam-test-1")
        try:
            with mock.patch.object(ts_pipe, "subprocess") as sub:
                sub.DEVNULL = subprocess.DEVNULL
                self.assertFalse(ts_pipe.need())
                self.assertFalse(sub.Popen.called)
        finally:
            self._restore_env(old)

    def test_socket_present(self):
        d = tempfile.mkdtemp(prefix="ts_pipe_")
        try:
            open(os.path.join(d, "pipewire-0"), "w").close()
            old = self._set_env(XDG_RUNTIME_DIR=d, WAYLAND_DISPLAY="vaanam-test-1")
            try:
                with mock.patch.object(ts_pipe, "subprocess") as sub:
                    sub.DEVNULL = subprocess.DEVNULL
                    self.assertTrue(ts_pipe.need())
                    self.assertFalse(sub.Popen.called)
            finally:
                self._restore_env(old)
        finally:
            shutil.rmtree(d, ignore_errors=True)

    def test_not_private_screen(self):
        d = tempfile.mkdtemp(prefix="ts_pipe_")
        try:
            old = self._set_env(XDG_RUNTIME_DIR=d, WAYLAND_DISPLAY="wayland-0")
            try:
                with mock.patch.object(ts_pipe, "subprocess") as sub:
                    sub.DEVNULL = subprocess.DEVNULL
                    self.assertFalse(ts_pipe.need())
                    self.assertFalse(sub.Popen.called)
            finally:
                self._restore_env(old)
        finally:
            shutil.rmtree(d, ignore_errors=True)

    def test_run_user_dir(self):
        if os.path.exists("/run/user/1/pipewire-0"):
            self.skipTest("/run/user/1 has a pipewire socket")
        old = self._set_env(XDG_RUNTIME_DIR="/run/user/1", WAYLAND_DISPLAY="vaanam-test-1")
        try:
            with mock.patch.object(ts_pipe, "subprocess") as sub:
                sub.DEVNULL = subprocess.DEVNULL
                self.assertFalse(ts_pipe.need())
                self.assertFalse(sub.Popen.called)
        finally:
            self._restore_env(old)


if __name__ == "__main__":
    unittest.main()
