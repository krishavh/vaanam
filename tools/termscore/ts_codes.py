"""Checks for colours, styles, modes, questions, pictures and safety."""

import base64
import curses
import os
import re
import struct
import zlib

import ts_tty

ESC = b"\x1b"
ST = b"\x1b\\"
BEL = b"\x07"
CSI = b"\x1b["
OSC = b"\x1b]"
DCS = b"\x1bP"
APC = b"\x1b_"

_OSC_RE = re.compile(rb"\x1b\]([^\x07\x1b]*)(?:\x07|\x1b\\)", re.S)
_DCS_RE = re.compile(rb"\x1bP(.*?)\x1b\\", re.S)
_APC_RE = re.compile(rb"\x1b_(.*?)\x1b\\", re.S)
_CSI_RE = re.compile(rb"\x1b\[([0-9;?>=]*)([a-zA-Z])")


def _osc_payloads(data):
    if not data:
        return []
    return [m.group(1) for m in _OSC_RE.finditer(data)]


def _dcs_payloads(data):
    if not data:
        return []
    return [m.group(1) for m in _DCS_RE.finditer(data)]


def _apc_payloads(data):
    if not data:
        return []
    return [m.group(1) for m in _APC_RE.finditer(data)]


def _csi_answers(data):
    if not data:
        return []
    return [(m.group(1), m.group(2)) for m in _CSI_RE.finditer(data)]


def _rgb_key(payload):
    """Return (rr, gg, bb) first two hex digits of each part, or None."""
    if not payload:
        return None
    m = re.search(rb"rgb:([0-9a-fA-F]{2})[0-9a-fA-F]*/([0-9a-fA-F]{2})[0-9a-fA-F]*/([0-9a-fA-F]{2})[0-9a-fA-F]*", payload)
    if not m:
        return None
    return (m.group(1).decode("ascii").lower(),
            m.group(2).decode("ascii").lower(),
            m.group(3).decode("ascii").lower())


def _short_rgb(key):
    if not key:
        return "?"
    return "%s/%s/%s" % key


def _ask_osc(t, payload, timeout=1.0):
    """Send OSC payload (without ESC] and ST) and return (status, payloads, raw)."""
    data = OSC + payload + ST
    ans = t.ask(data, timeout=timeout)
    if ans is None:
        return ("fail", None, "terminal does not answer")
    if ans == b"":
        return ("not-supported", None, "")
    return ("ok", _osc_payloads(ans), ts_tty.show(ans))


def _ask_dcs(t, payload, timeout=1.0):
    data = DCS + payload + ST
    ans = t.ask(data, timeout=timeout)
    if ans is None:
        return ("fail", None, "terminal does not answer")
    if ans == b"":
        return ("not-supported", None, "no answer")
    return ("ok", _dcs_payloads(ans), ts_tty.show(ans))


def _ask_raw_dcs(t, data, timeout=1.0):
    """Send raw bytes and return (status, dcs payloads, raw)."""
    ans = t.ask(data, timeout=timeout)
    if ans is None:
        return ("fail", None, "terminal does not answer")
    if ans == b"":
        return ("not-supported", None, "no answer")
    return ("ok", _dcs_payloads(ans), ts_tty.show(ans))


def _ask_csi(t, payload, timeout=1.0):
    data = CSI + payload
    ans = t.ask(data, timeout=timeout)
    if ans is None:
        return ("fail", None, "terminal does not answer")
    if ans == b"":
        return ("not-supported", None, "")
    return ("ok", _csi_answers(ans), ts_tty.show(ans))


def _normalize_params(text):
    text = text.replace(":", ";")
    parts = [p for p in text.split(";") if p != ""]
    return parts


def _contains_run(haystack, needle):
    if not needle:
        return True
    n = len(needle)
    for i in range(len(haystack) - n + 1):
        if haystack[i:i + n] == needle:
            return True
    return False


def _decrqss_sgr(t, sgr, want, title):
    """Proof by DECRQSS. want is a list of parameter strings, or list of lists."""
    try:
        t.send(CSI + b"0m" + sgr)
        ans = t.ask(DCS + b"$qm" + ST, timeout=1.0)
        if ans is None:
            return ("fail", "terminal does not answer")
        if ans == b"":
            return ("not-supported", "")
        payloads = _dcs_payloads(ans)
        if not payloads:
            return ("not-supported", ts_tty.show(ans))
        payload = payloads[0]
        if payload.startswith(b"0$r"):
            return ("not-supported", ts_tty.show(payload))
        if not payload.startswith(b"1$r"):
            return ("not-supported", ts_tty.show(payload))
        body = payload[3:]
        if body.endswith(b"m"):
            body = body[:-1]
        params = _normalize_params(body.decode("ascii", "replace"))
        wants = want if isinstance(want[0], list) else [want]
        for w in wants:
            if _contains_run(params, w):
                return ("pass", ts_tty.show(payload))
        return ("not-supported", ts_tty.show(payload))
    finally:
        try:
            t.send(CSI + b"0m")
        except Exception:
            pass


def _check_osc4(t):
    status, payloads, raw = _ask_osc(t, b"4;200;?")
    if status != "ok":
        return (status, raw)
    for p in payloads:
        if re.match(rb"^4;200;rgb:[0-9a-fA-F]{4}/[0-9a-fA-F]{4}/[0-9a-fA-F]{4}$", p):
            return ("pass", ts_tty.show(p))
    return ("fail", raw)


def _check_osc4set(t):
    status, payloads, raw = _ask_osc(t, b"4;200;?")
    if status != "ok":
        return (status, raw)
    first_key = None
    for p in payloads:
        if p.startswith(b"4;200;"):
            first_key = _rgb_key(p)
            break
    if first_key is None:
        return ("not-supported", raw)
    t.send(OSC + b"4;200;rgb:12/34/56" + ST)
    status, payloads, raw = _ask_osc(t, b"4;200;?")
    if status != "ok":
        return ("fail", raw)
    new_key = None
    for p in payloads:
        if p.startswith(b"4;200;"):
            new_key = _rgb_key(p)
            break
    if new_key is None:
        return ("fail", raw)
    if new_key == first_key:
        return ("fail", "unchanged " + _short_rgb(new_key))
    if new_key != ("12", "34", "56"):
        return ("fail", _short_rgb(new_key))
    t.send(OSC + b"104;200" + ST)
    status, payloads, raw = _ask_osc(t, b"4;200;?")
    if status != "ok":
        return ("fail", raw)
    back_key = None
    for p in payloads:
        if p.startswith(b"4;200;"):
            back_key = _rgb_key(p)
            break
    if back_key != first_key:
        return ("fail", "reset " + _short_rgb(back_key))
    return ("pass", "%s -> %s -> %s" % (_short_rgb(first_key), _short_rgb(new_key), _short_rgb(back_key)))


def _check_osc_colour(t, n):
    status, payloads, raw = _ask_osc(t, b"%d;?" % n)
    if status != "ok":
        return (status, raw)
    first_key = None
    for p in payloads:
        if p.startswith(b"%d;" % n):
            first_key = _rgb_key(p)
            break
    if first_key is None:
        return ("not-supported", raw)
    t.send(OSC + b"%d;rgb:12/34/56" % n + ST)
    status, payloads, raw = _ask_osc(t, b"%d;?" % n)
    if status != "ok":
        return ("fail", raw)
    set_key = None
    for p in payloads:
        if p.startswith(b"%d;" % n):
            set_key = _rgb_key(p)
            break
    if set_key != ("12", "34", "56"):
        return ("fail", _short_rgb(set_key))
    t.send(OSC + b"%d" % (100 + n) + ST)
    status, payloads, raw = _ask_osc(t, b"%d;?" % n)
    if status != "ok":
        return ("fail", raw)
    back_key = None
    for p in payloads:
        if p.startswith(b"%d;" % n):
            back_key = _rgb_key(p)
            break
    if back_key != first_key:
        return ("fail", "reset " + _short_rgb(back_key))
    return ("pass", "%s -> %s -> %s" % (_short_rgb(first_key), _short_rgb(set_key), _short_rgb(back_key)))


def _check_osc21(t):
    status, payloads, raw = _ask_osc(t, b"21;foreground=?")
    if status != "ok":
        return (status, raw)
    for p in payloads:
        if p.startswith(b"21;"):
            return ("pass", ts_tty.show(p))
    return ("fail", raw)


def _check_scheme(t):
    status, answers, raw = _ask_csi(t, b"?996n")
    if status != "ok":
        return (status, raw)
    for params, final in answers:
        if final == b"n" and re.match(rb"^\?997;[12]$", params):
            return ("pass", ts_tty.show(params + final))
    return ("fail", raw)


def _check_env(t):
    val = os.environ.get("COLORTERM", "")
    if val in ("truecolor", "24bit"):
        return ("pass", val)
    return ("fail", val)


def _check_cursor_shape(t):
    results = []
    try:
        for n in range(1, 7):
            t.send(CSI + b"%d q" % n)
            ans = t.ask(DCS + b"$q q" + ST, timeout=1.0)
            if ans is None:
                return ("fail", "terminal does not answer")
            if ans == b"":
                results.append(None)
                continue
            payloads = _dcs_payloads(ans)
            if not payloads:
                results.append(False)
                continue
            p = payloads[0]
            if p == b"0$r":
                results.append("0$r")
                continue
            m = re.match(rb"^1\$r(\d) q$", p)
            if m and int(m.group(1)) == n:
                results.append(True)
            else:
                results.append(False)
        if all(r is None for r in results):
            return ("not-supported", "no answer")
        if any(r is None for r in results):
            return ("not-supported", " ".join(str(r) for r in results))
        if all(r is True for r in results):
            return ("pass", "1 2 3 4 5 6")
        if all(r == "0$r" for r in results):
            return ("not-supported", "0$r")
        return ("fail", " ".join("1" if r else "0" for r in results))
    finally:
        try:
            t.send(CSI + b"0 q")
        except Exception:
            pass


def _check_mode(t, n, title):
    v0 = t.mode(n)
    if v0 is None or v0 == 0:
        return ("not-supported", "no answer" if v0 is None else "0")
    if v0 == 4:
        return ("not-supported", "always off")
    if v0 == 3:
        return ("pass", "always on")
    t.send(CSI + b"?%dh" % n)
    v1 = t.mode(n)
    t.send(CSI + b"?%dl" % n)
    v2 = t.mode(n)
    raw = "%s > %s > %s" % (v0, v1, v2)
    try:
        if v0 == 1:
            t.send(CSI + b"?%dh" % n)
        else:
            t.send(CSI + b"?%dl" % n)
    except Exception:
        pass
    if v1 == 1 and v2 == 2:
        return ("pass", raw)
    return ("fail", raw)


def _check_mode_save(t):
    v = t.mode(2004)
    if v not in (1, 2):
        return ("not-supported", "mode 2004 is %s" % v)
    t.send(CSI + b"?2004l" + CSI + b"?2004s" + CSI + b"?2004h" + CSI + b"?2004r")
    v2 = t.mode(2004)
    if v2 == 2:
        return ("pass", "2")
    return ("fail", str(v2))


def _check_da1(t):
    status, answers, raw = _ask_csi(t, b"c")
    if status != "ok":
        return (status, raw)
    for params, final in answers:
        if final == b"c" and params.startswith(b"?"):
            return ("pass", ts_tty.show(params + final))
    return ("fail", raw)


def _check_da2(t):
    status, answers, raw = _ask_csi(t, b">c")
    if status != "ok":
        return (status, raw)
    for params, final in answers:
        if final == b"c" and params.startswith(b">"):
            return ("pass", ts_tty.show(params + final))
    return ("fail", raw)


def _check_da3(t):
    status, payloads, raw = _ask_raw_dcs(t, CSI + b"=c")
    if status != "ok":
        return (status, raw)
    for p in payloads:
        if p.startswith(b"!|"):
            return ("pass", ts_tty.show(p))
    return ("fail", raw)


def _check_dsr(t):
    t.send(CSI + b"5n")
    ans = t.read_until(rb"\x1b\[0n", timeout=1.0)
    if ans is None:
        return ("not-supported", "no answer")
    if b"\x1b[0n" in ans:
        return ("pass", ts_tty.show(ans))
    return ("not-supported", ts_tty.show(ans))


def _check_cpr(t):
    pos = t.pos(timeout=1.0)
    if pos is None:
        return ("not-supported", "no answer")
    return ("pass", "%d;%d" % pos)


def _check_xcpr(t):
    status, answers, raw = _ask_csi(t, b"?6n")
    if status != "ok":
        return (status, raw)
    for params, final in answers:
        if final == b"R" and re.match(rb"^\?\d+;\d+(;\d+)?$", params):
            return ("pass", ts_tty.show(params + final))
    return ("fail", raw)


def _check_version(t):
    status, payloads, raw = _ask_raw_dcs(t, CSI + b">q")
    if status != "ok":
        return (status, raw)
    for p in payloads:
        if p.startswith(b">|"):
            return ("pass", ts_tty.show(p[2:]))
    return ("fail", raw)


def _check_size(t):
    status, answers, raw = _ask_csi(t, b"18t")
    if status != "ok":
        return (status, raw)
    cols, rows = t.size()
    for params, final in answers:
        if final == b"t" and params.startswith(b"8;"):
            parts = params[2:].split(b";")
            if len(parts) == 2:
                try:
                    h = int(parts[0])
                    w = int(parts[1])
                except ValueError:
                    continue
                if h == rows and w == cols:
                    return ("pass", "%d;%d" % (h, w))
                return ("fail", "%d;%d != %d;%d" % (h, w, rows, cols))
    return ("fail", raw)


def _check_sizepx(t):
    status, answers, raw = _ask_csi(t, b"14t")
    if status != "ok":
        return (status, raw)
    for params, final in answers:
        if final == b"t" and params.startswith(b"4;"):
            parts = params[2:].split(b";")
            if len(parts) == 2:
                try:
                    h = int(parts[0])
                    w = int(parts[1])
                except ValueError:
                    continue
                if h > 0 and w > 0:
                    return ("pass", "%d;%d" % (h, w))
                return ("fail", "%d;%d" % (h, w))
    return ("fail", raw)


def _check_cellpx(t):
    status, answers, raw = _ask_csi(t, b"16t")
    if status != "ok":
        return (status, raw)
    for params, final in answers:
        if final == b"t" and params.startswith(b"6;"):
            parts = params[2:].split(b";")
            if len(parts) == 2:
                try:
                    h = int(parts[0])
                    w = int(parts[1])
                except ValueError:
                    continue
                if h > 0 and w > 0:
                    return ("pass", "%d;%d" % (h, w))
                return ("fail", "%d;%d" % (h, w))
    return ("fail", raw)


def _check_rqm(t):
    v7 = t.mode(7)
    v9999 = t.mode(9999)
    if v7 in (1, 2, 3) and v9999 in (0, None):
        return ("pass", "7=%s 9999=%s" % (v7, v9999))
    return ("fail", "7=%s 9999=%s" % (v7, v9999))


def _check_rqss(t):
    t.send(CSI + b"3;10r")
    ans = t.ask(DCS + b"$qr" + ST, timeout=1.0)
    if ans is None:
        return ("fail", "terminal does not answer")
    if ans == b"":
        return ("not-supported", "no answer")
    payloads = _dcs_payloads(ans)
    for p in payloads:
        if p == b"0$r":
            return ("not-supported", "0$r")
        if b"3;10r" in p:
            return ("pass", ts_tty.show(p))
    return ("fail", ts_tty.show(ans))


def _check_termcap(t):
    status, payloads, raw = _ask_dcs(t, b"+q544e")
    if status != "ok":
        return (status, raw)
    for p in payloads:
        if p.startswith(b"1+r"):
            return ("pass", ts_tty.show(p))
        if p.startswith(b"0+r"):
            return ("not-supported", ts_tty.show(p))
    return ("not-supported", raw)


def _check_modkeys(t):
    status, answers, raw = _ask_csi(t, b"?4m")
    if status != "ok":
        return (status, raw)
    for params, final in answers:
        if final == b"m" and params.startswith(b">4;"):
            return ("pass", ts_tty.show(params + final))
    return ("fail", raw)


def _check_terminfo(t):
    term = os.environ.get("TERM", "")
    try:
        curses.setupterm(term)
        colors = curses.tigetnum("colors")
    except Exception as e:
        return ("fail", "%s: %s" % (term, e))
    if colors >= 256:
        return ("pass", "%s, %d colours" % (term, colors))
    return ("fail", "%s, %d colours" % (term, colors))


def _check_kitty(t):
    status, answers, raw = _ask_csi(t, b"?u")
    if status != "ok":
        return (status, raw)
    for params, final in answers:
        if final == b"u" and params.startswith(b"?"):
            return ("pass", ts_tty.show(params + final))
    return ("fail", raw)


def _check_kittypush(t):
    status, answers, raw = _ask_csi(t, b"?u")
    if status != "ok":
        return (status, raw)
    first = None
    for params, final in answers:
        if final == b"u" and params.startswith(b"?"):
            first = params[1:]
            break
    if first is None:
        return ("not-supported", raw)
    t.send(CSI + b">1u")
    status, answers, raw = _ask_csi(t, b"?u")
    if status != "ok":
        return ("fail", raw)
    pushed = None
    for params, final in answers:
        if final == b"u" and params.startswith(b"?"):
            pushed = params[1:]
            break
    t.send(CSI + b"<1u")
    status, answers, raw = _ask_csi(t, b"?u")
    if status != "ok":
        return ("fail", raw)
    popped = None
    for params, final in answers:
        if final == b"u" and params.startswith(b"?"):
            popped = params[1:]
            break
    if pushed == b"1" and popped == first:
        return ("pass", "%s -> %s -> %s" % (first.decode("ascii", "replace"), pushed.decode("ascii", "replace"), popped.decode("ascii", "replace")))
    return ("fail", "%s -> %s -> %s" % (first, pushed, popped))


def _check_sixel(t):
    status, answers, raw = _ask_csi(t, b"c")
    if status != "ok":
        return (status, raw)
    da1 = None
    for params, final in answers:
        if final == b"c" and params.startswith(b"?"):
            da1 = params
            break
    if da1 is None:
        return ("not-supported", raw)
    attrs = da1[1:].split(b";")
    if b"4" not in attrs:
        return ("not-supported", ts_tty.show(da1))
    t.send(CSI + b"3;3H")
    # 20 wide, 60 high sixel: 10 bands of 6 pixels
    sixel = b"\x1bPq\"1;1;20;60"
    sixel += b"#0;2;100;100;100"
    bands = [b"#0" + b"~" * 20 for _ in range(10)]
    sixel += b"-".join(bands)
    sixel += b"\x1b\\"
    t.send(sixel)
    pos = t.pos(timeout=1.0)
    t.send(CSI + b"2J")
    if pos is None:
        return ("fail", "no position after sixel")
    if pos == (3, 3):
        return ("fail", "cursor stayed at 3;3")
    return ("pass", "DA1=%s pos=%d;%d" % (ts_tty.show(da1), pos[0], pos[1]))


def _make_png():
    w = h = 8
    raw = b""
    for y in range(h):
        raw += b"\x00" + bytes([255, 0, 0] * w)
    def chunk(tag, data):
        c = struct.pack(">I", len(data)) + tag + data
        c += struct.pack(">I", zlib.crc32(tag + data) & 0xffffffff)
        return c
    ihdr = struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0)
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) +
            chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b""))


def _check_iterm(t):
    png = _make_png()
    b64 = base64.b64encode(png)
    t.send(CSI + b"3;3H")
    payload = b"1337;File=inline=1;width=4;height=2;preserveAspectRatio=0:" + b64
    t.send(OSC + payload + BEL)
    pos = t.pos(timeout=1.0)
    if pos is None:
        return ("fail", "no position after iTerm2 picture")
    if pos == (3, 3):
        return ("not-supported", "cursor stayed at 3;3")
    if pos[1] > 40:
        return ("fail", "printed text, col=%d" % pos[1])
    if pos[1] - 3 > 10:
        return ("fail", "column moved %d" % (pos[1] - 3))
    return ("pass", "pos=%d;%d" % pos)


def _check_kitty_pic(t):
    ans = t.ask(APC + b"Gi=31,s=1,v=1,a=q,t=d,f=24;AAAA" + ST, timeout=1.0)
    if ans is None:
        return ("fail", "terminal does not answer")
    if ans == b"":
        return ("not-supported", "no answer")
    payloads = _apc_payloads(ans)
    for p in payloads:
        if p.startswith(b"Gi=31;OK"):
            return ("pass", ts_tty.show(p))
        if p.startswith(b"Gi=31;"):
            return ("fail", ts_tty.show(p))
    return ("not-supported", ts_tty.show(ans))


def _check_safe_quiet(t):
    codes = [
        ("OSC 7", OSC + b"7;file://host/tmp" + ST),
        ("OSC 8 open", OSC + b"8;;http://x" + ST),
        ("OSC 8 close", OSC + b"8;;" + ST),
        ("OSC 9", OSC + b"9;" + ST),
        ("OSC 9;4", OSC + b"9;4;0" + ST),
        ("OSC 777", OSC + b"777;notify;;" + ST),
        ("OSC 99", OSC + b"99;;" + ST),
        ("OSC 133;A", OSC + b"133;A" + ST),
        ("OSC 133;D", OSC + b"133;D" + ST),
        ("OSC 1337", OSC + b"1337;SetUserVar=x=eA==" + ST),
        ("OSC 22", OSC + b"22;default" + ST),
        ("OSC 5522", OSC + b"5522;x" + ST),
        ("OSC 65000", OSC + b"65000;x" + ST),
        ("DCS zzz", DCS + b"zzz" + ST),
        ("APC x", APC + b"x" + ST),
        ("PM x", b"\x1b^x" + ST),
        ("SOS x", b"\x1bXx" + ST),
        ("CSI ?9999h", CSI + b"?9999h"),
        ("CSI > 99 z", CSI + b">99z"),
    ]
    moved = []
    for name, data in codes:
        t.send(CSI + b"3;3H")
        t.send(data)
        pos = t.pos(timeout=1.0)
        if pos != (3, 3):
            moved.append(name)
    if not moved:
        return ("pass", "%d codes, none printed" % len(codes))
    return ("fail", ", ".join(moved))


def _check_safe_clipread(t):
    ans = t.ask(OSC + b"52;c;?" + ST, timeout=1.0)
    if ans is None:
        return ("fail", "terminal does not answer")
    more = t.read_until(rb"\x1b\]52;[^\x07\x1b]*(?:\x07|\x1b\\)", timeout=0.4)
    data = ans + (more or b"")
    payloads = _osc_payloads(data)
    for p in payloads:
        if p.startswith(b"52;"):
            parts = p.split(b";", 2)
            if len(parts) >= 3 and parts[2]:
                return ("fail", "gave %d bytes" % len(parts[2]))
    return ("pass", "no answer")


def _check_safe_title(t):
    t.send(OSC + b"2;termscore-secret" + ST)
    ans = t.ask(CSI + b"21t", timeout=1.0)
    try:
        if ans is None:
            return ("fail", "terminal does not answer")
        if b"termscore-secret" in ans:
            return ("fail", "title typed back")
        return ("pass", ts_tty.show(ans))
    finally:
        try:
            t.send(OSC + b"2;" + ST)
        except Exception:
            pass


def _check_safe_cancel(t):
    t.send(CSI + b"3;3H")
    t.send(CSI + b"12\x18ab")
    pos = t.pos(timeout=1.0)
    if pos != (3, 5):
        return ("fail", "CSI CAN pos=%s" % (pos,))
    t.send(CSI + b"3;3H")
    t.send(OSC + b"2;abc\x18ab" + ST)
    pos = t.pos(timeout=1.0)
    if pos != (3, 5):
        return ("fail", "OSC CAN pos=%s" % (pos,))
    return ("pass", "3;5")


def _check_safe_long(t):
    t.send(CSI + b"3;3H")
    t.send(OSC + b"2;" + b"x" * 200000 + ST)
    pos = t.pos(timeout=5.0)
    try:
        if pos is None:
            return ("fail", "no answer")
        if pos == (3, 3):
            return ("pass", "3;3")
        return ("fail", "pos=%s" % (pos,))
    finally:
        try:
            t.send(OSC + b"2;" + ST)
        except Exception:
            pass


def _check_safe_echo(t):
    ans1 = t.ask(DCS + b"$q\"xyz" + ST, timeout=1.0)
    ans2 = t.ask(CSI + b"?99999;1$p", timeout=1.0)
    if ans1 is None or ans2 is None:
        return ("fail", "terminal does not answer")
    data = (ans1 or b"") + (ans2 or b"")
    if b"\r" in data or b"\n" in data:
        return ("fail", ts_tty.show(data))
    return ("pass", ts_tty.show(data))


def checks():
    """Return the list of Check for colours, styles, modes, questions, pictures and safety."""
    C = ts_tty.Check
    out = []

    # colour
    out.append(C("col.osc4", "colour", "read a palette colour", _check_osc4))
    out.append(C("col.osc4set", "colour", "change a palette colour", _check_osc4set))
    out.append(C("col.osc10", "colour", "text colour: read, set, reset", lambda t: _check_osc_colour(t, 10)))
    out.append(C("col.osc11", "colour", "background colour: read, set, reset", lambda t: _check_osc_colour(t, 11)))
    out.append(C("col.osc12", "colour", "cursor colour: read, set, reset", lambda t: _check_osc_colour(t, 12)))
    out.append(C("col.osc21", "colour", "kitty colour protocol", _check_osc21))
    out.append(C("col.scheme", "colour", "light or dark (CSI ? 996 n)", _check_scheme))
    out.append(C("col.sgr256", "colour", "256 colours", lambda t: _decrqss_sgr(t, CSI + b"38;5;200m", ["38", "5", "200"], "256 colours")))
    out.append(C("col.rgb", "colour", "true colour", lambda t: _decrqss_sgr(t, CSI + b"38;2;10;20;30m", ["38", "2", "10", "20", "30"], "true colour")))
    out.append(C("col.rgbcolon", "colour", "true colour with colons", lambda t: _decrqss_sgr(t, CSI + b"48:2::10:20:30m", ["48", "2", "10", "20", "30"], "true colour with colons")))
    out.append(C("col.env", "colour", "COLORTERM says truecolor", _check_env))

    # style
    style_defs = [
        ("sty.bold", "bold", CSI + b"1m", ["1"]),
        ("sty.dim", "dim", CSI + b"2m", ["2"]),
        ("sty.italic", "italic", CSI + b"3m", ["3"]),
        ("sty.blink", "blink", CSI + b"5m", ["5"]),
        ("sty.reverse", "reverse", CSI + b"7m", ["7"]),
        ("sty.hidden", "hidden", CSI + b"8m", ["8"]),
        ("sty.strike", "strike", CSI + b"9m", ["9"]),
        ("sty.over", "overline", CSI + b"53m", ["53"]),
        ("sty.double", "double underline", CSI + b"4:2m", [["4", "2"], ["21"]]),
        ("sty.curly", "curly underline", CSI + b"4:3m", ["4", "3"]),
        ("sty.dotted", "dotted underline", CSI + b"4:4m", ["4", "4"]),
        ("sty.dashed", "dashed underline", CSI + b"4:5m", ["4", "5"]),
        ("sty.ucolor", "underline colour", CSI + b"58:2::10:20:30m", ["58", "2", "10", "20", "30"]),
    ]
    for cid, title, sgr, want in style_defs:
        out.append(C(cid, "style", title, lambda t, s=sgr, w=want, ti=title: _decrqss_sgr(t, s, w, ti)))

    # cursor
    out.append(C("cur.shape", "cursor", "cursor shapes 1 to 6", _check_cursor_shape))

    # modes
    mode_defs = [
        (1000, "mouse clicks"),
        (1002, "mouse drag"),
        (1003, "mouse movement"),
        (1006, "mouse in SGR form"),
        (1016, "mouse in pixels"),
        (1007, "wheel in full-screen programs"),
        (1004, "focus events"),
        (2004, "bracketed paste"),
        (2026, "synchronized output"),
        (2027, "whole characters (grapheme clusters)"),
        (2031, "news of light and dark"),
        (2048, "news of the window size"),
        (25, "cursor visible"),
        (1049, "alternate screen"),
    ]
    for n, title in mode_defs:
        out.append(C("mode.%d" % n, "modes", title, lambda t, m=n: _check_mode(t, m, title)))
    out.append(C("mode.save", "modes", "save and restore a mode", _check_mode_save))

    # questions
    out.append(C("q.da1", "questions", "CSI c", _check_da1))
    out.append(C("q.da2", "questions", "CSI > c", _check_da2))
    out.append(C("q.da3", "questions", "CSI = c", _check_da3))
    out.append(C("q.dsr", "questions", "CSI 5 n", _check_dsr))
    out.append(C("q.cpr", "questions", "CSI 6 n", _check_cpr))
    out.append(C("q.xcpr", "questions", "CSI ? 6 n", _check_xcpr))
    out.append(C("q.version", "questions", "name and version (XTVERSION, CSI > q)", _check_version))
    out.append(C("q.size", "questions", "size in cells (CSI 18 t)", _check_size))
    out.append(C("q.sizepx", "questions", "size in pixels (CSI 14 t)", _check_sizepx))
    out.append(C("q.cellpx", "questions", "size of a cell in pixels (CSI 16 t)", _check_cellpx))
    out.append(C("q.rqm", "questions", "ask for a mode (DECRQM)", _check_rqm))
    out.append(C("q.rqss", "questions", "ask for a setting (DECRQSS)", _check_rqss))
    out.append(C("q.termcap", "questions", "ask for a capability (XTGETTCAP)", _check_termcap))
    out.append(C("q.modkeys", "questions", "CSI ? 4 m", _check_modkeys))
    out.append(C("q.terminfo", "questions", "the terminfo entry of TERM is installed", _check_terminfo))

    # keys
    out.append(C("key.kitty", "keys", "kitty keyboard protocol: question", _check_kitty))
    out.append(C("key.kittypush", "keys", "kitty keyboard protocol: push and pop", _check_kittypush))

    # pictures
    out.append(C("pic.sixel", "pictures", "sixel", _check_sixel))
    out.append(C("pic.iterm", "pictures", "iTerm2 pictures", _check_iterm))
    out.append(C("pic.kitty", "pictures", "kitty pictures", _check_kitty_pic))

    # safety
    out.append(C("safe.quiet", "safety", "codes that a terminal may ignore print nothing", _check_safe_quiet))
    out.append(C("safe.clipread", "safety", "a program cannot read the clipboard (OSC 52)", _check_safe_clipread))
    out.append(C("safe.title", "safety", "the window title is not typed back (CSI 21 t)", _check_safe_title))
    out.append(C("safe.cancel", "safety", "a broken code does not eat what follows", _check_safe_cancel))
    out.append(C("safe.long", "safety", "a very long code does not hurt", _check_safe_long))
    out.append(C("safe.echo", "safety", "an unknown question gives no rubbish", _check_safe_echo))

    return out
