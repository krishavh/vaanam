"""Speed numbers measured from inside the terminal: throughput, answer time, key echo."""

import json
import os
import random
import re
import sys
import time
import unicodedata

import ts_tty
import ts_report

_DSR_RE = re.escape(b"\x1b[0n")
_DSR5 = b"\x1b[5n"
_PIECE = 65536

_WORDS = (
    "alpha", "bravo", "delta", "echo", "foxtrot", "gamma", "hotel", "india",
    "juliet", "kilo", "lima", "mike", "november", "oscar", "papa", "quebec",
    "romeo", "sierra", "tango", "uniform", "victor", "whiskey", "xray",
    "yankee", "zulu", "river", "stone", "cloud", "ember", "harbor", "lantern",
    "meadow", "orchard", "pebble", "quartz", "shadow", "thunder", "velvet",
    "willow", "window", "cipher", "kernel", "matrix", "packet", "signal",
    "socket", "stream", "thread", "vector", "buffer", "cursor", "display",
    "engine", "filter", "gadget", "header", "island", "jungle", "keyboard",
    "laptop", "memory", "network", "object", "pixel", "render", "script",
    "server", "target", "update", "violet", "wizard", "yellow", "zenith",
)

_LATIN = (
    "caf\u00e9", "na\u00efve", "r\u00e9sum\u00e9", "fa\u00e7ade", "jalape\u00f1o",
    "\u00fcber", "se\u00f1or", "cr\u00e8me", "pi\u00f1ata", "d\u00e9j\u00e0",
    "\u00e9lan", "gar\u00e7on", "ma\u00f1ana", "sch\u00f6n", "f\u00fcr",
)

_TAMIL = (
    "\u0ba4\u0bae\u0bbf\u0bb4\u0bcd", "\u0bb5\u0bbe\u0ba9\u0bae\u0bcd",
    "\u0b9a\u0bc1\u0baf\u0ba4\u0bbf\u0bb0\u0bcd", "\u0bae\u0bb2\u0bc8",
    "\u0b86\u0bb1\u0bc1", "\u0b95\u0b9f\u0bb2\u0bcd", "\u0bb5\u0bc6\u0bb3\u0bbf",
    "\u0b87\u0bb0\u0bb5\u0bc1", "\u0baa\u0b95\u0bb2\u0bcd", "\u0ba8\u0b9f\u0bcd\u0b9a\u0ba4\u0bcd\u0ba4\u0bbf\u0bb0\u0bae\u0bcd",
)

_CJK = (
    "\u4e2d\u6587", "\u6d4b\u8bd5", "\u7ec8\u7aef", "\u901f\u5ea6",
    "\u5c4f\u5e55", "\u7a97\u53e3", "\u5b57\u7b26", "\u989c\u8272",
    "\u5149\u6807", "\u7cfb\u7edf", "\u7f51\u7edc", "\u6570\u636e",
)

_EMOJI = (
    "\U0001f600", "\U0001f680", "\U0001f30a", "\U0001f525", "\U0001f31f",
    "\U0001f4a1", "\U0001f3af", "\U0001f9e0", "\U0001f4bb", "\U0001f310",
)

_BOX = (
    "\u2500\u2500\u2500", "\u2502", "\u250c\u2510", "\u2514\u2518",
    "\u251c\u2524", "\u253c", "\u2550\u2550", "\u2551", "\u256d\u256e",
    "\u2570\u256f", "\u2503", "\u250f\u2513",
)

_SGR = (
    "\x1b[1m", "\x1b[4m", "\x1b[0m",
    "\x1b[38;5;%dm", "\x1b[38;2;%d;%d;%dm",
)


def _width(ch):
    """Simple column count: wide = 2, combining marks = 0, else 1."""
    if unicodedata.combining(ch):
        return 0
    cat = unicodedata.category(ch)
    if cat in ("Mn", "Mc", "Me", "Cf"):
        return 0
    if unicodedata.east_asian_width(ch) in ("W", "F"):
        return 2
    return 1


def _text_width(s):
    return sum(_width(c) for c in s)


def _plain_line(rng):
    words = []
    n = 0
    while True:
        w = rng.choice(_WORDS)
        add = len(w) + (1 if words else 0)
        if n + add > 79:
            break
        words.append(w)
        n += add
    line = " ".join(words)
    return line + " " * (79 - len(line))


def _colour_line(rng):
    parts = []
    n = 0
    while True:
        w = rng.choice(_WORDS)
        add = len(w) + (1 if parts else 0)
        if n + add > 79:
            break
        pick = rng.randrange(4)
        if pick == 0:
            sgr = "\x1b[38;5;%dm" % rng.randrange(16, 232)
        elif pick == 1:
            sgr = "\x1b[38;2;%d;%d;%dm" % (
                rng.randrange(256), rng.randrange(256), rng.randrange(256))
        elif pick == 2:
            sgr = "\x1b[1m"
        else:
            sgr = "\x1b[4m"
        parts.append(sgr + w)
        n += add
    line = " ".join(parts)
    pad = 79 - n
    if pad > 0:
        line += " " * pad
    return line + "\x1b[0m"


def _unicode_line(rng):
    pools = (_LATIN, _TAMIL, _CJK, _EMOJI, _BOX)
    parts = []
    n = 0
    while True:
        pool = pools[rng.randrange(len(pools))]
        tok = rng.choice(pool)
        w = _text_width(tok)
        add = w + (1 if parts else 0)
        if n + add > 79:
            break
        parts.append(tok)
        n += add
    line = " ".join(parts)
    pad = 79 - n
    if pad > 0:
        line += " " * pad
    return line


def make(kind, size):
    """Test text of about `size` bytes, always the same for a given kind."""
    rng = random.Random(7)
    if kind == "plain":
        gen = _plain_line
    elif kind == "colour":
        gen = _colour_line
    elif kind == "unicode":
        gen = _unicode_line
    else:
        raise ValueError("unknown kind: %r" % (kind,))
    out = []
    total = 0
    target = int(size)
    while total < target:
        line = gen(rng) + "\r\n"
        out.append(line)
        total += len(line.encode("utf-8"))
    return "".join(out).encode("utf-8")


def throughput(t, kind, mb=8.0, samples=3):
    """MB/s for `kind`; stops early when the terminal stops answering."""
    data = make(kind, int(mb * 1000000))
    total = len(data)
    out = []
    for i in range(samples):
        t.prep()
        t.ask(b"")
        start = time.monotonic()
        for off in range(0, total, _PIECE):
            t.send(data[off:off + _PIECE])
        t.send(_DSR5)
        ans = t.read_until(_DSR_RE, timeout=60.0)
        end = time.monotonic()
        if b"\x1b[0n" not in ans:
            break
        dt = end - start
        if dt <= 0:
            dt = 1e-6
        out.append(total / 1e6 / dt)
        if i == 0 and dt > 10.0:
            break
    return out


def answer_ms(t, n=60):
    """Round-trip time of an empty DSR query, in milliseconds."""
    out = []
    for _ in range(n):
        start = time.monotonic()
        ans = t.ask(b"")
        end = time.monotonic()
        if ans is None:
            break
        out.append((end - start) * 1000.0)
        time.sleep(0.005)
    return out


def _spread9(samples):
    """Nine samples spread evenly from smallest to largest; median stays."""
    s = sorted(samples)
    if len(s) <= 9:
        return list(s)
    out = []
    last = len(s) - 1
    for i in range(9):
        out.append(s[(i * last) // 8])
    return out


def numbers(t, mb=8.0):
    """All speed numbers as ts_report.number entries; missing ones are left out."""
    out = {}
    try:
        for kind, name in (("plain", "plain_mbs"),
                           ("colour", "colour_mbs"),
                           ("unicode", "unicode_mbs")):
            vals = throughput(t, kind, mb=mb)
            if vals:
                out[name] = ts_report.number(vals, "MB/s")
        vals = answer_ms(t)
        if vals:
            out["answer_ms"] = ts_report.number(_spread9(vals), "ms")
    finally:
        try:
            t.clean()
        except Exception as exc:
            print("termscore: clean failed: %s" % (exc,), file=sys.stderr)
    return out


def echo_loop(t, path):
    """Raw key loop: echo each printable key and time the round trip to the terminal."""
    with open(path, "a", encoding="utf-8") as fh:
        fh.write(json.dumps({"ready": True}) + "\n")
        fh.flush()
        last = time.monotonic()
        while True:
            if time.monotonic() - last > 120.0:
                break
            chunk = t.read_until(b".", timeout=0.5)
            if not chunk:
                continue
            for byte in chunk:
                if byte in (0x03, 0x04):
                    return
                if byte == 0x71:
                    return
                if 0x20 <= byte <= 0x7e:
                    a = time.monotonic_ns()
                    t.send(bytes([byte]) + _DSR5)
                    ans = t.read_until(_DSR_RE, timeout=1.0)
                    b = time.monotonic_ns()
                    if b"\x1b[0n" not in ans:
                        continue
                    fh.write(json.dumps({"key": chr(byte), "in": a, "done": b}) + "\n")
                    fh.flush()
                    last = time.monotonic()
