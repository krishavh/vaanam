#!/usr/bin/python3
"""keyshow.py - show exact keys (kitty keyboard protocol) and window sizes."""

import argparse
import json
import os
import select
import signal
import sys
import termios
import time
import tty

ESC = b"\x1b"
CSI = b"\x1b["

MOD_NAMES = ("shift", "alt", "ctrl", "super", "hyper", "meta", "caps", "num")
EVENT_NAMES = {1: "press", 2: "repeat", 3: "release"}

LETTER_KEYS = {
    "A": "up",
    "B": "down",
    "C": "right",
    "D": "left",
    "E": "begin",
    "F": "end",
    "H": "home",
    "P": "f1",
    "Q": "f2",
    "R": "f3",
    "S": "f4",
}

TILDE_KEYS = {
    2: "insert",
    3: "delete",
    5: "pageup",
    6: "pagedown",
    13: "f3",
    15: "f5",
    17: "f6",
    18: "f7",
    19: "f8",
    20: "f9",
    21: "f10",
    23: "f11",
    24: "f12",
}


def mods_from_number(n):
    try:
        n = int(n)
    except Exception:
        n = 1
    bits = max(0, n - 1)
    out = []
    for i, name in enumerate(MOD_NAMES):
        if bits & (1 << i):
            out.append(name)
    return out


def event_from_number(n):
    try:
        n = int(n)
    except Exception:
        n = 1
    return EVENT_NAMES.get(n, "press")


def _parse_mods_event(field):
    if not field:
        return 1, 1
    parts = field.split(":")
    try:
        mods = int(parts[0]) if parts[0] else 1
    except Exception:
        mods = 1
    try:
        ev = int(parts[1]) if len(parts) > 1 and parts[1] else 1
    except Exception:
        ev = 1
    return mods, ev


def _decode_text_field(field):
    if not field:
        return ""
    out = []
    for part in field.split(":"):
        if not part:
            continue
        try:
            out.append(chr(int(part)))
        except Exception:
            pass
    return "".join(out)


def _make_key(code, shifted, us, mods_num, ev_num, text, raw):
    return {
        "kind": "key",
        "code": code,
        "shifted": shifted,
        "us": us,
        "mods": mods_from_number(mods_num),
        "event": event_from_number(ev_num),
        "text": text,
        "raw": raw,
    }


def _parse_csi_u(content, raw):
    if content.startswith(b"?"):
        try:
            n = int(content[1:].decode("ascii"))
        except Exception:
            n = 0
        return {"kind": "flags", "flags": n, "raw": raw}

    fields = content.split(b";")
    first = fields[0].decode("ascii", "replace") if fields else ""
    parts = first.split(":")
    try:
        code = int(parts[0]) if parts[0] else 0
    except Exception:
        code = 0
    shifted = None
    us = None
    if len(parts) > 1 and parts[1] != "":
        try:
            shifted = int(parts[1])
        except Exception:
            shifted = None
    if len(parts) > 2 and parts[2] != "":
        try:
            us = int(parts[2])
        except Exception:
            us = None

    mods_num = 1
    ev_num = 1
    if len(fields) > 1:
        mods_num, ev_num = _parse_mods_event(fields[1].decode("ascii", "replace"))

    text = ""
    if len(fields) > 2:
        text = _decode_text_field(fields[2].decode("ascii", "replace"))

    return _make_key(code, shifted, us, mods_num, ev_num, text, raw)


def _parse_csi_letter(final, content, raw):
    name = LETTER_KEYS.get(final)
    if name is None:
        return None
    mods_num = 1
    ev_num = 1
    if content:
        fields = content.split(b";")
        if len(fields) >= 2:
            mods_num, ev_num = _parse_mods_event(fields[1].decode("ascii", "replace"))
        elif len(fields) == 1 and fields[0]:
            # Some terminals send only the modifier number.
            mods_num, ev_num = _parse_mods_event(fields[0].decode("ascii", "replace"))
    return _make_key(name, None, None, mods_num, ev_num, "", raw)


def _parse_csi_tilde(content, raw):
    fields = content.split(b";")
    try:
        n = int(fields[0].decode("ascii")) if fields and fields[0] else 0
    except Exception:
        n = 0
    mods_num = 1
    ev_num = 1
    if len(fields) > 1:
        mods_num, ev_num = _parse_mods_event(fields[1].decode("ascii", "replace"))
    code = TILDE_KEYS.get(n, n)
    return _make_key(code, None, None, mods_num, ev_num, "", raw)


def _parse_csi_t(content, raw):
    fields = content.split(b";")
    try:
        which = int(fields[0].decode("ascii")) if fields and fields[0] else 0
    except Exception:
        which = 0
    if which == 48 and len(fields) >= 5:
        try:
            rows = int(fields[1])
            cols = int(fields[2])
            height = int(fields[3])
            width = int(fields[4])
        except Exception:
            return None
        return {
            "kind": "news",
            "rows": rows,
            "cols": cols,
            "height": height,
            "width": width,
            "raw": raw,
        }
    if which in (4, 6, 8) and len(fields) >= 3:
        try:
            height = int(fields[1])
            width = int(fields[2])
        except Exception:
            return None
        return {
            "kind": "size",
            "which": which,
            "height": height,
            "width": width,
            "raw": raw,
        }
    return None


def _parse_csi_mode(content, raw):
    # content is like b"?2048;1$"
    if not content.startswith(b"?"):
        return None
    body = content[1:]
    if body.endswith(b"$"):
        body = body[:-1]
    fields = body.split(b";")
    if len(fields) < 2:
        return None
    try:
        mode = int(fields[0])
        value = int(fields[1])
    except Exception:
        return None
    return {"kind": "mode", "mode": mode, "value": value, "raw": raw}


def _parse_csi(seq):
    # seq includes ESC [ and final byte.
    if len(seq) < 3:
        return None
    final = chr(seq[-1])
    content = seq[2:-1]
    if final == "u":
        return _parse_csi_u(content, seq)
    if final in LETTER_KEYS:
        return _parse_csi_letter(final, content, seq)
    if final == "~":
        return _parse_csi_tilde(content, seq)
    if final == "t":
        return _parse_csi_t(content, seq)
    if final == "y":
        return _parse_csi_mode(content, seq)
    return None


def _utf8_len(b):
    if b < 0x80:
        return 1
    if 0xC2 <= b <= 0xDF:
        return 2
    if 0xE0 <= b <= 0xEF:
        return 3
    if 0xF0 <= b <= 0xF4:
        return 4
    return 0


def _decode_one_utf8(data, pos):
    if pos >= len(data):
        return None, 0
    b = data[pos]
    n = _utf8_len(b)
    if n == 0:
        return None, 0
    if n == 1:
        return chr(b), 1
    if pos + n > len(data):
        return None, -1
    chunk = data[pos:pos + n]
    try:
        ch = chunk.decode("utf-8")
    except Exception:
        return None, 0
    if len(ch) != 1:
        return None, 0
    return ch, n


def parse(data):
    events = []
    i = 0
    n = len(data)
    while i < n:
        b = data[i]
        if b == 0x1B:
            if i + 1 >= n:
                return events, data[i:]
            nxt = data[i + 1]
            if nxt == ord("["):
                # CSI: find final byte 0x40..0x7e
                j = i + 2
                while j < n and not (0x40 <= data[j] <= 0x7E):
                    j += 1
                if j >= n:
                    return events, data[i:]
                seq = data[i:j + 1]
                ev = _parse_csi(seq)
                if ev is None:
                    events.append({"kind": "byte", "raw": seq})
                else:
                    events.append(ev)
                i = j + 1
                continue
            if nxt == ord("]"):
                # OSC: consume until BEL or ST
                j = i + 2
                found = False
                while j < n:
                    if data[j] == 0x07:
                        j += 1
                        found = True
                        break
                    if data[j] == 0x1B and j + 1 < n and data[j + 1] == ord("\\"):
                        j += 2
                        found = True
                        break
                    j += 1
                if not found:
                    return events, data[i:]
                events.append({"kind": "byte", "raw": data[i:j]})
                i = j
                continue
            # ESC + one byte (old Alt)
            events.append({"kind": "byte", "raw": data[i:i + 2]})
            i += 2
            continue

        if b < 0x20 or b == 0x7F:
            events.append({"kind": "byte", "raw": data[i:i + 1]})
            i += 1
            continue

        # Printable text run
        start = i
        chars = []
        while i < n:
            if data[i] == 0x1B or data[i] < 0x20 or data[i] == 0x7F:
                break
            ch, used = _decode_one_utf8(data, i)
            if used == -1:
                # incomplete UTF-8 at end
                if chars:
                    events.append({"kind": "text", "text": "".join(chars), "raw": data[start:i]})
                return events, data[i:]
            if used == 0:
                break
            if not ch.isprintable():
                break
            chars.append(ch)
            i += used
        if chars:
            events.append({"kind": "text", "text": "".join(chars), "raw": data[start:i]})
        else:
            # invalid byte
            events.append({"kind": "byte", "raw": data[i:i + 1]})
            i += 1
    return events, b""


def is_stop(event):
    kind = event.get("kind")
    if kind == "text":
        text = event.get("text", "")
        return text == "q" or text.endswith("q")
    if kind == "key":
        if event.get("code") != 113:
            return False
        if event.get("event", "press") != "press":
            return False
        mods = event.get("mods") or []
        for m in mods:
            if m not in ("caps", "num"):
                return False
        return True
    return False


def _code_display(code):
    if isinstance(code, str):
        return code
    if isinstance(code, int) and 32 <= code < 0x110000:
        try:
            ch = chr(code)
            if ch.isprintable():
                return ch
        except Exception:
            pass
    return str(code)


def _raw_display(raw):
    if isinstance(raw, bytes):
        s = raw.decode("utf-8", "replace")
    else:
        s = str(raw)
    return s.replace("\x1b", "ESC")


def line(event):
    kind = event.get("kind")
    raw = event.get("raw", b"")
    raw_s = _raw_display(raw)
    if kind == "key":
        code = event.get("code")
        mods = event.get("mods") or []
        mod_s = "+".join(mods) if mods else ""
        ev = event.get("event", "press")
        parts = ["key", _code_display(code), ev]
        if mod_s:
            parts.append(mod_s)
        parts.append("code " + str(code))
        if event.get("shifted") is not None:
            parts.append("shifted " + str(event["shifted"]))
        if event.get("us") is not None:
            parts.append("us " + str(event["us"]))
        if event.get("text"):
            parts.append("text " + json.dumps(event["text"], ensure_ascii=False))
        parts.append(raw_s)
        return "  ".join(parts)
    if kind == "text":
        return "text " + json.dumps(event.get("text", ""), ensure_ascii=False)
    if kind == "flags":
        return "flags " + str(event.get("flags", 0))
    if kind == "news":
        return "news %s x %s cells, %s x %s pixels" % (
            event.get("cols", 0),
            event.get("rows", 0),
            event.get("width", 0),
            event.get("height", 0),
        )
    if kind == "size":
        which = event.get("which", 0)
        h = event.get("height", 0)
        w = event.get("width", 0)
        if which == 4:
            return "size of the text area %s x %s pixels" % (w, h)
        if which == 6:
            return "size of a cell %s x %s pixels" % (w, h)
        if which == 8:
            return "size %s x %s cells" % (w, h)
        return "size %s: %s x %s" % (which, w, h)
    if kind == "mode":
        return "mode %s = %s" % (event.get("mode", 0), event.get("value", 0))
    if kind == "byte":
        return "byte " + raw_s
    return "event " + str(event)


def _write_all(fd, data):
    view = memoryview(data)
    while view:
        try:
            n = os.write(fd, view)
        except OSError:
            return
        if n <= 0:
            return
        view = view[n:]


def _log_line(log_path, obj):
    if not log_path:
        return
    try:
        with open(log_path, "a", encoding="utf-8") as f:
            f.write(json.dumps(obj, ensure_ascii=False) + "\n")
            f.flush()
    except Exception as e:
        print("keyshow: log: %s" % e, file=sys.stderr)


def _event_for_log(ev):
    out = {}
    for k, v in ev.items():
        if k == "raw":
            out[k] = _raw_display(v)
        else:
            out[k] = v
    return out


def _self_test():
    rows = [
        (b"a", [{"kind": "text", "text": "a"}], b""),
        (b"\x1b[97:65;6u", [{"kind": "key", "code": 97, "shifted": 65, "us": None,
                              "mods": ["shift", "ctrl"], "event": "press", "text": ""}], b""),
        (b"\x1b[1;2A", [{"kind": "key", "code": "up", "shifted": None, "us": None,
                         "mods": ["shift"], "event": "press", "text": ""}], b""),
        (b"\x1b[3~", [{"kind": "key", "code": "delete", "shifted": None, "us": None,
                       "mods": [], "event": "press", "text": ""}], b""),
        (b"\x1b[?31u", [{"kind": "flags", "flags": 31}], b""),
        (b"\x1b[48;24;80;480;800t", [{"kind": "news", "rows": 24, "cols": 80,
                                      "height": 480, "width": 800}], b""),
        (b"\x1b[4;800;480t", [{"kind": "size", "which": 4, "height": 800, "width": 480}], b""),
        (b"\x1b[?2048;1$y", [{"kind": "mode", "mode": 2048, "value": 1}], b""),
        (b"\x1b", [], b"\x1b"),
        (b"\x1b[", [], b"\x1b["),
        (b"\x1b[97", [], b"\x1b[97"),
        (b"\x1b[97;6", [], b"\x1b[97;6"),
        (b"\x1b[97;6u", [{"kind": "key", "code": 97, "shifted": None, "us": None,
                          "mods": ["shift", "ctrl"], "event": "press", "text": ""}], b""),
        (b"\x1b[97;6:2u", [{"kind": "key", "code": 97, "shifted": None, "us": None,
                            "mods": ["shift", "ctrl"], "event": "repeat", "text": ""}], b""),
        (b"\x1b[97;6:3;97u", [{"kind": "key", "code": 97, "shifted": None, "us": None,
                               "mods": ["shift", "ctrl"], "event": "release", "text": "a"}], b""),
        (b"\x1b[13~", [{"kind": "key", "code": "f3", "shifted": None, "us": None,
                        "mods": [], "event": "press", "text": ""}], b""),
        (b"\x1b[15~", [{"kind": "key", "code": "f5", "shifted": None, "us": None,
                        "mods": [], "event": "press", "text": ""}], b""),
        (b"\x1b[24~", [{"kind": "key", "code": "f12", "shifted": None, "us": None,
                        "mods": [], "event": "press", "text": ""}], b""),
        (b"\x1b[97;1;97u", [{"kind": "key", "code": 97, "shifted": None, "us": None,
                             "mods": [], "event": "press", "text": "a"}], b""),
        (b"\x1b[97:65:97;6u", [{"kind": "key", "code": 97, "shifted": 65, "us": 97,
                                "mods": ["shift", "ctrl"], "event": "press", "text": ""}], b""),
    ]
    ok = 0
    bad = []
    for idx, (data, expected, rest_expected) in enumerate(rows):
        try:
            got, rest = parse(data)
        except Exception as e:
            bad.append((idx, data, "exception: %s" % e))
            continue
        if rest != rest_expected:
            bad.append((idx, data, "rest %r != %r" % (rest, rest_expected)))
            continue
        if len(got) != len(expected):
            bad.append((idx, data, "events %r != %r" % (got, expected)))
            continue
        good = True
        for g, e in zip(got, expected):
            for k, v in e.items():
                if g.get(k) != v:
                    good = False
                    break
            if not good:
                break
        if not good:
            bad.append((idx, data, "events %r != %r" % (got, expected)))
        else:
            ok += 1
    stop_rows = [
        ({"kind": "text", "text": "q"}, True),
        ({"kind": "text", "text": "aq"}, True),
        ({"kind": "key", "code": 113, "event": "press", "mods": []}, True),
        ({"kind": "key", "code": 113, "event": "release", "mods": []}, False),
        ({"kind": "key", "code": 113, "event": "press", "mods": ["ctrl"]}, False),
    ]
    for idx, (ev, expected) in enumerate(stop_rows):
        try:
            got = is_stop(ev)
        except Exception as e:
            bad.append((idx, ev, "exception: %s" % e))
            continue
        if got != expected:
            bad.append((idx, ev, "is_stop %r != %r" % (got, expected)))
        else:
            ok += 1
    total = len(rows) + len(stop_rows)
    if bad:
        for idx, data, msg in bad:
            print("row %d %r: %s" % (idx, data, msg))
        print("FAIL %d/%d" % (ok, total))
        return 1
    print("OK %d" % ok)
    return 0


def _main():
    ap = argparse.ArgumentParser(add_help=True)
    ap.add_argument("--flags", type=int, default=31)
    ap.add_argument("--set", action="store_true")
    ap.add_argument("--alt", action="store_true")
    ap.add_argument("--news", action="store_true")
    ap.add_argument("--sizes", action="store_true")
    ap.add_argument("--seconds", type=float, default=60.0)
    ap.add_argument("--log", default=None)
    ap.add_argument("--no-clean", action="store_true")
    ap.add_argument("--self-test", action="store_true")
    args = ap.parse_args()

    if args.self_test:
        return _self_test()

    fd_in = sys.stdin.fileno()
    fd_out = sys.stdout.fileno()
    old_attr = None
    raw_set = False
    alt_entered = False
    news_set = False
    set_done = False

    def out(data):
        if isinstance(data, str):
            data = data.encode("utf-8")
        _write_all(fd_out, data)

    def cleanup():
        nonlocal alt_entered, news_set, set_done, raw_set
        if args.no_clean:
            try:
                os.kill(os.getpid(), signal.SIGKILL)
            except Exception:
                pass
            return
        try:
            if news_set:
                out(b"\x1b[?2048l")
                news_set = False
            if set_done:
                if args.set:
                    out(b"\x1b[=0;1u")
                else:
                    out(b"\x1b[<u")
                set_done = False
            if alt_entered:
                out(b"\x1b[?1049l")
                alt_entered = False
        except Exception as e:
            print("keyshow: cleanup: %s" % e, file=sys.stderr)
        if raw_set and old_attr is not None:
            try:
                time.sleep(0.08)
            except Exception:
                pass
            try:
                termios.tcsetattr(fd_in, termios.TCSAFLUSH, old_attr)
            except Exception as e:
                print("keyshow: tty restore: %s" % e, file=sys.stderr)
            raw_set = False

    try:
        old_attr = termios.tcgetattr(fd_in)
        tty.setraw(fd_in)
        raw_set = True

        if args.alt:
            out(b"\x1b[?1049h")
            alt_entered = True
        if args.set:
            out(("\x1b[=%d;1u" % args.flags).encode("ascii"))
        else:
            out(("\x1b[>%du" % args.flags).encode("ascii"))
        set_done = True
        out(b"\x1b[?u")
        if args.news:
            out(b"\x1b[?2048h")
            news_set = True
        if args.sizes:
            out(b"\x1b[14t\x1b[16t\x1b[18t\x1b[?2048$p")

        out(b"press q to stop\r\n")
        _log_line(args.log, {"ready": True})

        deadline = time.monotonic() + max(0.0, args.seconds)
        pending = b""
        esc_deadline = None
        stop = False

        while not stop:
            now = time.monotonic()
            if now >= deadline:
                break
            timeout = min(0.1, max(0.0, deadline - now))
            if esc_deadline is not None:
                timeout = min(timeout, max(0.0, esc_deadline - now))
            try:
                r, _, _ = select.select([fd_in], [], [], timeout)
            except Exception:
                break
            if r:
                try:
                    chunk = os.read(fd_in, 4096)
                except OSError:
                    break
                if not chunk:
                    break
                pending += chunk
                esc_deadline = None
                events, rest = parse(pending)
                pending = rest
                for ev in events:
                    out((line(ev) + "\r\n").encode("utf-8"))
                    _log_line(args.log, _event_for_log(ev))
                    if is_stop(ev):
                        stop = True
                        break
                if stop:
                    break
                if pending == b"\x1b":
                    esc_deadline = time.monotonic() + 0.1
            else:
                if pending == b"\x1b":
                    ev = {"kind": "byte", "raw": b"\x1b"}
                    out((line(ev) + "\r\n").encode("utf-8"))
                    _log_line(args.log, _event_for_log(ev))
                    pending = b""
                    esc_deadline = None
                elif pending:
                    # Incomplete sequence with no more data: emit as bytes.
                    for b in pending:
                        ev = {"kind": "byte", "raw": bytes([b])}
                        out((line(ev) + "\r\n").encode("utf-8"))
                        _log_line(args.log, _event_for_log(ev))
                    pending = b""
                    esc_deadline = None
    except Exception as e:
        print("keyshow: %s" % e, file=sys.stderr)
    finally:
        cleanup()
    return 0


if __name__ == "__main__":
    sys.exit(_main())
