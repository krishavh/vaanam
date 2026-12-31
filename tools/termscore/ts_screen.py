"""Screen checks for termscore: cursor, wrap, regions, tabs, alternate screen, text widths, painted cells."""

import collections
import ctypes
import ctypes.util
import locale
import re
import time

import ts_tty
from ts_tty import Check, show

CSI = b"\x1b["
ESC = b"\x1b"
CRC_RE = re.compile(rb"\x1bP1!\x7e([0-9A-Fa-f]+)\x1b\\")


def _c(s):
    return CSI + s.encode("ascii")


def _cup(r, c):
    return CSI + ("%d;%dH" % (r, c)).encode("ascii")


# ---------------------------------------------------------------- part 1: positions

POS = [
    ("cur.cup", "cursor", "move to row and column",
     lambda W, H: _c("5;7H"), lambda W, H: (5, 7)),
    ("cur.move", "cursor", "up, down, left, right",
     lambda W, H: _c("10;10H") + _c("3A") + _c("2B") + _c("5C") + _c("4D"),
     lambda W, H: (9, 11)),
    ("cur.clamp", "cursor", "stops at the last cell",
     lambda W, H: _c("999;999H"), lambda W, H: (H, W)),
    ("cur.clamp0", "cursor", "stops at the first cell",
     lambda W, H: _c("5;5H") + _c("999A") + _c("999D"), lambda W, H: (1, 1)),
    ("cur.cnl", "cursor", "next line, previous line",
     lambda W, H: _c("5;7H") + _c("3E") + _c("5G") + _c("1F"),
     lambda W, H: (7, 1)),
    ("cur.cha", "cursor", "column, then row",
     lambda W, H: _c("3;3H") + _c("9G") + _c("6d"), lambda W, H: (6, 9)),
    ("cur.hpr", "cursor", "relative column and row",
     lambda W, H: _c("3;3H") + _c("2a") + _c("3e"), lambda W, H: (6, 5)),
    ("cur.bs", "cursor", "backspace stops at column 1",
     lambda W, H: _c("3;2H") + b"\b\b\b", lambda W, H: (3, 1)),
    ("cur.lf", "cursor", "line feed keeps the column",
     lambda W, H: _c("3;3H") + b"\n", lambda W, H: (4, 3)),
    ("cur.ind", "cursor", "ESC D, ESC M",
     lambda W, H: _c("5;5H") + ESC + b"D" + ESC + b"D" + ESC + b"M",
     lambda W, H: (6, 5)),
    ("cur.nel", "cursor", "ESC E",
     lambda W, H: _c("5;5H") + ESC + b"E", lambda W, H: (6, 1)),
    ("cur.ri", "cursor", "ESC M at the top stays",
     lambda W, H: _c("1;5H") + ESC + b"M", lambda W, H: (1, 5)),
    ("cur.save", "cursor", "ESC 7 and ESC 8",
     lambda W, H: _c("5;7H") + ESC + b"7" + _c("9;9H") + ESC + b"8",
     lambda W, H: (5, 7)),
    ("cur.savecsi", "cursor", "CSI s and CSI u",
     lambda W, H: _c("5;7H") + _c("s") + _c("9;9H") + _c("u"),
     lambda W, H: (5, 7)),
    ("cur.aln", "cursor", "ESC # 8 sends the cursor home",
     lambda W, H: _c("5;5H") + ESC + b"#8", lambda W, H: (1, 1)),

    ("wrap.wait", "wrap", "the last column waits before it wraps",
     lambda W, H: _c("3;%dH" % W) + b"x", lambda W, H: (3, W)),
    ("wrap.next", "wrap", "the next letter goes to the next line",
     lambda W, H: _c("3;%dH" % W) + b"xy", lambda W, H: (4, 2)),
    ("wrap.cr", "wrap", "a carriage return at the last column stays on the line",
     lambda W, H: _c("3;%dH" % W) + b"x\r", lambda W, H: (3, 1)),
    ("wrap.off", "wrap", "wrap off",
     lambda W, H: _c("?7l") + _c("3;%dH" % (W - 2)) + b"abcdefgh",
     lambda W, H: (3, W)),
    ("wrap.wide", "wrap", "a wide character that does not fit wraps whole",
     lambda W, H: _c("3;%dH" % W) + "\u6f22".encode("utf-8"),
     lambda W, H: (4, 3)),

    ("reg.home", "region", "setting the region sends the cursor home",
     lambda W, H: _c("5;5H") + _c("3;10r"), lambda W, H: (1, 1)),
    ("reg.stay", "region", "line feed at the end of the region stays",
     lambda W, H: _c("3;10r") + _c("10;4H") + b"\n\n", lambda W, H: (10, 4)),
    ("reg.below", "region", "line feed below the region stops at the last row",
     lambda W, H: _c("3;10r") + _c("%d;4H" % H) + b"\n", lambda W, H: (H, 4)),
    ("reg.origin", "region", "origin mode counts from the region",
     lambda W, H: _c("3;10r") + _c("?6h") + _c("2;4H"), lambda W, H: (2, 4)),
    ("reg.originend", "region", "origin mode does not leave the region",
     lambda W, H: _c("3;10r") + _c("?6h") + _c("99;1H"), lambda W, H: (8, 1)),
    ("reg.up", "region", "cursor up stops at the region",
     lambda W, H: _c("3;10r") + _c("5;5H") + _c("99A"), lambda W, H: (3, 5)),
    ("reg.scroll", "region", "scroll up and down keep the cursor",
     lambda W, H: _c("5;5H") + _c("2S") + _c("1T"), lambda W, H: (5, 5)),

    ("tab.default", "tabs", "a tab stop at every 8th column",
     lambda W, H: _c("1;1H") + b"\t\t", lambda W, H: (1, 17)),
    ("tab.set", "tabs", "set a tab stop",
     lambda W, H: _c("1;4H") + ESC + b"H\r\t", lambda W, H: (1, 4)),
    ("tab.clear", "tabs", "clear one tab stop",
     lambda W, H: _c("1;9H") + _c("0g") + b"\r\t", lambda W, H: (1, 17)),
    ("tab.clearall", "tabs", "clear all tab stops",
     lambda W, H: _c("3g") + b"\r\t", lambda W, H: (1, W)),
    ("tab.fwd", "tabs", "CSI 2 I",
     lambda W, H: _c("1;1H") + _c("2I"), lambda W, H: (1, 17)),
    ("tab.back", "tabs", "CSI Z",
     lambda W, H: _c("1;20H") + _c("Z"), lambda W, H: (1, 17)),

    ("alt.cursor", "screen", "the alternate screen gives the cursor back (1049)",
     lambda W, H: _c("5;7H") + _c("?1049h") + _c("10;10H") + _c("?1049l"),
     lambda W, H: (5, 7)),
    ("alt.48", "screen", "save and restore by mode 1048",
     lambda W, H: _c("5;7H") + _c("?1048h") + _c("9;9H") + _c("?1048l"),
     lambda W, H: (5, 7)),
    ("scr.reset", "screen", "soft reset takes the region and origin mode away",
     lambda W, H: _c("3;10r") + _c("?6h") + _c("!p") + _c("%d;4H" % H),
     lambda W, H: (H, 4)),
]


def _pos_check(send, want):
    def fn(t):
        W, H = t.size()
        t.send(send(W, H))
        p = t.pos()
        if p is None:
            return ("not-supported", "no answer")
        w = want(W, H)
        if p == w:
            return ("pass", "%d,%d" % p)
        return ("fail", "got %d,%d want %d,%d" % (p[0], p[1], w[0], w[1]))
    return fn


def _wrap_back(t):
    m = t.mode(45)
    if m is None or m in (0, 4):
        return ("not-supported", "mode 45 unknown")
    W, H = t.size()
    t.send(_c("?45h") + _c("3;%dH" % W) + b"xy\b\b")
    p = t.pos()
    if p is None:
        return ("not-supported", "no answer")
    if p == (3, W):
        return ("pass", "%d,%d" % p)
    return ("fail", "got %d,%d want %d,%d" % (p[0], p[1], 3, W))


def _reg_sides(t):
    m = t.mode(69)
    if m is None or m in (0, 4):
        return ("not-supported", "mode 69 unknown")
    W, H = t.size()
    t.send(_c("?69h") + _c("5;20s") + _c("3;10H") + b"\r")
    p = t.pos()
    t.send(_c("?69l"))
    if p is None:
        return ("not-supported", "no answer")
    if p == (3, 5):
        return ("pass", "%d,%d" % p)
    return ("fail", "got %d,%d want 3,5" % p)


# ---------------------------------------------------------------- part 2: text widths

TEXTS = [
    ("txt.cjk", "Chinese character", "\u6f22", 2),
    ("txt.full", "full-width letter", "\uff21", 2),
    ("txt.hangul", "Korean syllable", "\ud55c", 2),
    ("txt.jamo", "Korean from parts", "\u1112\u1161\u11ab", 2),
    ("txt.emoji", "emoji", "\U0001f600", 2),
    ("txt.vs16", "heart with emoji selector", "\u2764\ufe0f", 2),
    ("txt.keycap", "key cap 1", "1\ufe0f\u20e3", 2),
    ("txt.skin", "emoji with skin colour", "\U0001f44d\U0001f3fd", 2),
    ("txt.flag", "flag", "\U0001f1ee\U0001f1f3", 2),
    ("txt.zwj", "family emoji", "\U0001f468\u200d\U0001f469\u200d\U0001f467", 2),
    ("txt.comb", "e with a combining accent", "e\u0301", 1),
    ("txt.comb3", "three marks on one letter", "a\u0301\u0323\u0308", 1),
    ("txt.zws", "zero-width joiner and mark take no room", "a\u200bb", 2),
    ("txt.pulli", "Tamil letter with pulli", "\u0bb4\u0bcd", 1),
    ("txt.bad", "a wrong UTF-8 byte takes one cell", b"a\xffb", 3),
]

TAMIL = [
    "\u0ba4\u0bae\u0bbf\u0bb4\u0bcd",
    "\u0b95\u0bcb\u0bb2\u0bae\u0bcd",
    "\u0bb5\u0ba3\u0b95\u0bcd\u0b95\u0bae\u0bcd",
]


def _width_check(text, want):
    data = text if isinstance(text, bytes) else text.encode("utf-8")

    def fn(t):
        t.send(_c("3;1H") + data)
        p = t.pos()
        if p is None:
            return ("not-supported", "no answer")
        w = p[1] - 1
        if w == want:
            return ("pass", "width %d" % w)
        return ("fail", "width %d want %d" % (w, want))
    return fn


def _wcswidth():
    try:
        libc = ctypes.CDLL(ctypes.util.find_library("c") or "libc.so.6")
        fn = libc.wcswidth
        fn.argtypes = [ctypes.c_wchar_p, ctypes.c_size_t]
        fn.restype = ctypes.c_int
    except Exception:
        return None
    for loc in ("C.UTF-8", "", "en_US.UTF-8"):
        try:
            locale.setlocale(locale.LC_CTYPE, loc)
        except locale.Error:
            continue
        try:
            if fn("\u6f22", 1) == 2:
                return fn
        except Exception:
            return None
    return None


def _txt_tamil(t):
    fn = _wcswidth()
    if fn is None:
        return ("not-measured", "libc wcswidth not usable")
    W, H = t.size()
    parts = []
    ok = True
    for word in TAMIL:
        t.send(_c("3;1H") + word.encode("utf-8"))
        p = t.pos()
        if p is None:
            return ("not-supported", "no answer")
        term = p[1] - 1
        try:
            lib = fn(word, len(word))
        except Exception:
            return ("not-measured", "libc wcswidth not usable")
        parts.append("%d/%d" % (term, lib))
        if term != lib:
            ok = False
    raw = " ".join(parts)
    return ("pass" if ok else "fail", raw)


def _txt_split(t):
    b = "\u6f22".encode("utf-8")
    t.send(_c("3;1H") + b[:2])
    time.sleep(0.03)
    t.send(b[2:])
    p = t.pos()
    if p is None:
        return ("not-supported", "no answer")
    w = p[1] - 1
    if w == 2:
        return ("pass", "width 2")
    return ("fail", "width %d want 2" % w)


# ---------------------------------------------------------------- part 3: painted cells

Cell = collections.namedtuple("Cell", "id title height paint want never")


def put(r, text):
    data = text if isinstance(text, bytes) else text.encode("utf-8")
    return _cup(r, 1) + data


def _p_ich(r):
    return put(r, "ich:abcdef") + _cup(r, 7) + _c("2@")


def _p_dch(r):
    return put(r, "dch:abcdef") + _cup(r, 7) + _c("2P")


def _p_ech(r):
    return put(r, "ech:abcdef") + _cup(r, 7) + _c("2X")


def _p_el0(r):
    return put(r, "el0:abcdef") + _cup(r, 7) + _c("K")


def _p_el1(r):
    return put(r, "abcdef:el1") + _cup(r, 3) + _c("1K")


def _p_irm(r):
    return put(r, "irm:abef") + _cup(r, 7) + _c("4h") + b"cd" + _c("4l")


def _p_rep(r):
    return put(r, "rep:x") + _c("3b")


def _p_acs(r):
    return put(r, "acs:") + ESC + b"(0lqk" + ESC + b"(B"


def _p_wide(r):
    return put(r, "wid:\u6f22x") + _cup(r, 6) + b"y"


def _p_sync(r):
    return _cup(r, 1) + _c("?2026h") + b"syn:ok" + _c("?2026l")


def _p_alt(r):
    return put(r, "alt:main") + _c("?1049h") + put(r, "alt:other") + _c("?1049l")


def _three(mark, action):
    def paint(r):
        out = put(r, mark + ":A") + put(r + 1, mark + ":B") + put(r + 2, mark + ":C")
        out += _c("%d;%dr" % (r, r + 2))
        out += action(r)
        out += _c("r")
        return out
    return paint


def _act_il(r):
    return _cup(r, 1) + _c("L")


def _act_dl(r):
    return _cup(r, 1) + _c("M")


def _act_su(r):
    return _c("S")


def _act_ri(r):
    return _cup(r, 1) + ESC + b"M"


PAGES = [
    [
        Cell("cell.ich", "insert characters", 1, _p_ich,
             [(0, "ich:ab  cdef")], []),
        Cell("cell.dch", "delete characters", 1, _p_dch,
             [(0, "dch:abef")], []),
        Cell("cell.ech", "erase characters", 1, _p_ech,
             [(0, "ech:ab  ef")], []),
        Cell("cell.el0", "erase to the end of the line", 1, _p_el0,
             [(0, "el0:ab")], []),
        Cell("cell.el1", "erase to the start of the line", 1, _p_el1,
             [(0, "   def:el1")], []),
        Cell("cell.irm", "insert mode", 1, _p_irm,
             [(0, "irm:abcdef")], []),
        Cell("cell.rep", "repeat a character", 1, _p_rep,
             [(0, "rep:xxxx")], []),
        Cell("cell.acs", "line drawing letters", 1, _p_acs,
             [(0, "acs:\u250c\u2500\u2510")], []),
        Cell("cell.wide", "half of a wide character overwritten", 1, _p_wide,
             [(0, "wid: yx")], []),
        Cell("cell.sync", "text inside a synchronized update", 1, _p_sync,
             [(0, "syn:ok")], []),
    ],
    [
        Cell("cell.il", "insert a line", 3, _three("il", _act_il),
             [(1, "il:A"), (2, "il:B")], ["il:C"]),
        Cell("cell.dl", "delete a line", 3, _three("dl", _act_dl),
             [(0, "dl:B"), (1, "dl:C")], ["dl:A"]),
        Cell("cell.su", "scroll a region up", 3, _three("su", _act_su),
             [(0, "su:B"), (1, "su:C")], ["su:A"]),
        Cell("cell.ri", "ESC M at the top of a region", 3, _three("ri", _act_ri),
             [(1, "ri:A"), (2, "ri:B")], ["ri:C"]),
        Cell("cell.alt", "the alternate screen leaves the main one alone", 1, _p_alt,
             [(0, "alt:main")], ["alt:other"]),
    ],
]


def page_bytes(n, H):
    page = PAGES[n]
    out = _c("r") + _c("H") + _c("2J")
    out += put(1, "page:%d" % (n + 1))
    r = 2
    for cell in page:
        out += cell.paint(r)
        r += cell.height
    out += _cup(min(r, H), 1)
    return out


def _all_cells():
    for n, page in enumerate(PAGES):
        for cell in page:
            yield n, cell


def judge_page(n, lines):
    page = PAGES[n]
    marker = "page:%d" % (n + 1)
    trimmed = [ln.rstrip() for ln in lines]
    start = None
    for i, ln in enumerate(trimmed):
        if ln == marker:
            start = i
    if start is None:
        return [{"id": c.id, "group": "cells", "title": c.title,
                 "status": "not-measured", "raw": "no page marker"} for c in page]
    body = trimmed[start + 1:]
    rows = []
    for c in page:
        ok = True
        for off, text in c.want:
            if text.rstrip() not in body:
                ok = False
                break
        if ok:
            for bad in c.never:
                if bad.rstrip() in body:
                    ok = False
                    break
        if ok:
            rows.append({"id": c.id, "group": "cells", "title": c.title,
                         "status": "pass", "raw": c.want[0][1].strip()})
        else:
            mark = c.id.split(".")[1][:3]
            seen = [ln for ln in body if ln.startswith(mark) or ln.endswith(mark)]
            rows.append({"id": c.id, "group": "cells", "title": c.title,
                         "status": "fail", "raw": " / ".join(seen)})
    return rows


def _checksum(t, r, c, h, w):
    t.drain()
    t.send(_c("1;1;%d;%d;%d;%d*y" % (r, c, r + h - 1, c + w - 1)))
    data = t.read_until(rb"\x1b\\", timeout=1.0)
    m = None
    for m in CRC_RE.finditer(data):
        pass
    if m is None:
        return None
    try:
        return int(m.group(1), 16)
    except ValueError:
        return None


def _line_sums(t, r, w):
    t.drain()
    out = bytearray()
    for c in range(1, w + 1):
        out += _c("%d;1;%d;%d;%d;%d*y" % (c, r, c, r, c))
    out += _c("5n")
    t.send(bytes(out))
    data = t.read_until(rb"\x1b\[0n", timeout=2.0)
    found = {}
    for m in re.finditer(rb"\x1bP(\d+)!~([0-9A-Fa-f]+)\x1b\\", data):
        try:
            found[int(m.group(1))] = int(m.group(2), 16)
        except ValueError:
            pass
    res = []
    for c in range(1, w + 1):
        if c not in found:
            return None
        res.append(found[c])
    return res


def cell_checks(t):
    W, H = t.size()
    t.prep()
    t.send(_c("H") + _c("2J"))
    blank = _checksum(t, 3, 1, 1, 1)
    t.send(_cup(3, 1) + b"A")
    filled = _checksum(t, 3, 1, 1, 1)
    t.clean()
    if blank is None or filled is None or blank == filled:
        return [{"id": c.id, "group": "cells", "title": c.title,
                 "status": "not-measured", "raw": "the terminal gives no screen checksum"}
                for _, c in _all_cells()]
    rows = []
    w = min(W, 16)
    for n, cell in _all_cells():
        t.prep()
        t.send(_c("H") + _c("2J"))
        t.send(cell.paint(3))
        got = []
        for off, text in cell.want:
            got.append(_line_sums(t, 3 + off, w))
        t.send(_c("H") + _c("2J"))
        for off, text in cell.want:
            t.send(put(3 + off, text))
        want = []
        for off, text in cell.want:
            want.append(_line_sums(t, 3 + off, w))
        ok = all(g is not None and g == w for g, w in zip(got, want))
        rows.append({"id": cell.id, "group": "cells", "title": cell.title,
                     "status": "pass" if ok else "fail",
                     "raw": "checksum" if ok else "checksum differs"})
    t.clean()
    return rows


# ---------------------------------------------------------------- check list

def checks():
    out = []
    for cid, group, title, send, want in POS:
        out.append(Check(cid, group, title, _pos_check(send, want)))
    out.append(Check("wrap.back", "wrap", "reverse wrap (mode 45)", _wrap_back))
    out.append(Check("reg.sides", "region", "left and right margins (mode 69)", _reg_sides))
    for cid, title, text, want in TEXTS:
        out.append(Check(cid, "text", title, _width_check(text, want)))
    out.append(Check("txt.tamil", "text", "Tamil words are as wide as the C library says", _txt_tamil))
    out.append(Check("txt.split", "text", "a character that comes in two parts", _txt_split))
    return out
