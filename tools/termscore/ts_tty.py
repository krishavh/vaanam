"""Low level terminal I/O and check runner for Termscore."""

import collections
import errno
import fcntl
import os
import re
import select
import struct
import sys
import termios
import time
import tty

PASS = "pass"
FAIL = "fail"
NS = "not-supported"
NM = "not-measured"

Check = collections.namedtuple("Check", "id group title fn")

_DSR = re.compile(rb"\x1b\[0n")
_CPR = re.compile(rb"\x1b\[(\d+);(\d+)R")


def show(data):
    """Return bytes as short readable text."""
    if isinstance(data, str):
        text = data
    else:
        text = bytes(data).decode("utf-8", "replace")
    out = []
    for ch in text:
        code = ord(ch)
        if ch == "\x1b":
            out.append("ESC")
        elif ch == "\x07":
            out.append("BEL")
        elif code < 0x20 or code == 0x7f:
            out.append("\\x%02x" % code)
        else:
            out.append(ch)
    text = "".join(out)
    if len(text) > 60:
        text = text[:60] + "..."
    return text


class Tty:
    """Raw terminal access with bounded reads."""

    def __init__(self, fd_in=None, fd_out=None):
        self._owned = []
        if fd_in is None and fd_out is None:
            fd = os.open("/dev/tty", os.O_RDWR | os.O_NOCTTY | os.O_NONBLOCK)
            self.fd_in = fd
            self.fd_out = fd
            self._owned.append(fd)
        else:
            if fd_in is None:
                fd = os.open("/dev/tty", os.O_RDWR | os.O_NOCTTY | os.O_NONBLOCK)
                self.fd_in = fd
                self._owned.append(fd)
            else:
                self.fd_in = fd_in
            if fd_out is None:
                fd = os.open("/dev/tty", os.O_RDWR | os.O_NOCTTY | os.O_NONBLOCK)
                self.fd_out = fd
                self._owned.append(fd)
            else:
                self.fd_out = fd_out
        self._old_termios = None
        try:
            self._old_termios = termios.tcgetattr(self.fd_in)
        except (termios.error, OSError):
            self._old_termios = None

    def __enter__(self):
        if self._old_termios is not None:
            try:
                tty.setraw(self.fd_in, termios.TCSANOW)
            except (termios.error, OSError):
                pass
        return self

    def __exit__(self, exc_type, exc, tb):
        try:
            self.clean()
        except KeyboardInterrupt:
            raise
        except Exception as e:
            print("termscore: clean failed: %s" % e, file=sys.stderr)
        finally:
            if self._old_termios is not None:
                try:
                    termios.tcsetattr(self.fd_in, termios.TCSANOW, self._old_termios)
                except (termios.error, OSError):
                    pass
            for fd in self._owned:
                try:
                    os.close(fd)
                except OSError:
                    pass
            self._owned = []
        return False

    def size(self):
        fd = self.fd_out
        try:
            raw = fcntl.ioctl(fd, termios.TIOCGWINSZ, b"\x00" * 8)
            rows, cols, _, _ = struct.unpack("HHHH", raw)
            if cols > 0 and rows > 0:
                return (cols, rows)
        except (OSError, ValueError, struct.error):
            pass
        return (80, 24)

    def send(self, data):
        if isinstance(data, str):
            data = data.encode("utf-8")
        else:
            data = bytes(data)
        view = memoryview(data)
        deadline = time.monotonic() + 20.0
        while view:
            try:
                n = os.write(self.fd_out, view)
                if n <= 0:
                    raise OSError("write returned 0")
                view = view[n:]
            except BlockingIOError:
                remaining = deadline - time.monotonic()
                if remaining <= 0:
                    raise TimeoutError("send timed out")
                try:
                    _, w, _ = select.select([], [self.fd_out], [], remaining)
                except (OSError, ValueError) as e:
                    raise TimeoutError("send timed out") from e
                if not w:
                    raise TimeoutError("send timed out")
            except InterruptedError:
                continue
            except OSError as e:
                if e.errno in (errno.EAGAIN, errno.EWOULDBLOCK):
                    remaining = deadline - time.monotonic()
                    if remaining <= 0:
                        raise TimeoutError("send timed out")
                    try:
                        _, w, _ = select.select([], [self.fd_out], [], remaining)
                    except (OSError, ValueError) as e2:
                        raise TimeoutError("send timed out") from e2
                    if not w:
                        raise TimeoutError("send timed out")
                    continue
                raise

    def drain(self, quiet=0.0):
        out = bytearray()
        if quiet <= 0:
            while True:
                try:
                    r, _, _ = select.select([self.fd_in], [], [], 0)
                except (OSError, ValueError):
                    break
                if not r:
                    break
                try:
                    chunk = os.read(self.fd_in, 4096)
                except (BlockingIOError, InterruptedError):
                    continue
                except OSError:
                    break
                if not chunk:
                    break
                out.extend(chunk)
            return bytes(out)
        while True:
            try:
                r, _, _ = select.select([self.fd_in], [], [], quiet)
            except (OSError, ValueError):
                break
            if not r:
                break
            try:
                chunk = os.read(self.fd_in, 4096)
            except (BlockingIOError, InterruptedError):
                continue
            except OSError:
                break
            if not chunk:
                break
            out.extend(chunk)
        return bytes(out)

    def read_until(self, regex, timeout=1.0):
        if isinstance(regex, (bytes, bytearray)):
            pattern = re.compile(bytes(regex))
        elif isinstance(regex, str):
            pattern = re.compile(regex.encode("utf-8"))
        else:
            pattern = regex
        buf = bytearray()
        deadline = time.monotonic() + timeout
        while True:
            if pattern.search(buf):
                break
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                break
            try:
                r, _, _ = select.select([self.fd_in], [], [], remaining)
            except (OSError, ValueError):
                break
            if not r:
                break
            try:
                chunk = os.read(self.fd_in, 4096)
            except (BlockingIOError, InterruptedError):
                continue
            except OSError:
                break
            if not chunk:
                break
            buf.extend(chunk)
        return bytes(buf)

    def ask(self, data, timeout=1.0):
        self.drain()
        if isinstance(data, str):
            payload = data.encode("utf-8")
        else:
            payload = bytes(data)
        self.send(payload + b"\x1b[5n")
        buf = self.read_until(_DSR, timeout)
        matches = list(_DSR.finditer(buf))
        if not matches:
            return None
        last = matches[-1]
        return buf[:last.start()]

    def pos(self, data=b"", timeout=1.0):
        self.drain()
        if isinstance(data, str):
            payload = data.encode("utf-8")
        else:
            payload = bytes(data)
        self.send(payload + b"\x1b[6n")
        buf = self.read_until(_CPR, timeout)
        matches = list(_CPR.finditer(buf))
        if not matches:
            return None
        m = matches[-1]
        return (int(m.group(1)), int(m.group(2)))

    def mode(self, n):
        ans = self.ask(b"\x1b[?%d$p" % n, timeout=1.0)
        if ans is None:
            return None
        pat = re.compile(rb"\x1b\[\?%d;(\d)\$y" % n)
        m = pat.search(ans)
        if not m:
            return None
        return int(m.group(1))

    def prep(self):
        self.send(
            b"\x1b[!p"
            b"\x1b[r"
            b"\x1b[?6l"
            b"\x1b[?69l"
            b"\x1b[?7h"
            b"\x1b[?45l"
            b"\x1b[4l"
            b"\x1b[20l"
            b"\x1b[0m"
            b"\x1b(B"
            b"\x0f"
            b"\x1b[?25h"
        )
        self.default_tabs()
        self.send(b"\x1b[H\x1b[2J")

    def default_tabs(self):
        cols, _ = self.size()
        self.send(b"\x1b[3g")
        for col in range(9, cols + 1, 8):
            self.send(b"\x1b[1;%dH\x1bH" % col)
        self.send(b"\x1b[H")

    def clean(self):
        self.send(b"\x1b[?2026l\x1b[?1049l")
        self.prep()
        self.send(
            b"\x1b[?1000l"
            b"\x1b[?1002l"
            b"\x1b[?1003l"
            b"\x1b[?1004l"
            b"\x1b[?1006l"
            b"\x1b[?1016l"
            b"\x1b[?2004l"
            b"\x1b[?2026l"
            b"\x1b[0 q"
            b"\x1b]104\x1b\\"
            b"\x1b]110\x1b\\"
            b"\x1b]111\x1b\\"
            b"\x1b]112\x1b\\"
        )


def run_checks(t, checks):
    rows = []
    try:
        for check in checks:
            t.prep()
            try:
                status, raw = check.fn(t)
            except KeyboardInterrupt:
                raise
            except Exception as e:
                status, raw = FAIL, "error: %s" % e
            rows.append({
                "id": check.id,
                "group": check.group,
                "title": check.title,
                "status": status,
                "raw": raw,
            })
            try:
                t.drain()
            except KeyboardInterrupt:
                raise
            except Exception:
                pass
    finally:
        try:
            t.clean()
        except KeyboardInterrupt:
            raise
        except Exception as e:
            print("termscore: clean failed: %s" % e, file=sys.stderr)
    return rows
