#!/usr/bin/python3
"""Real key presses at a real Vaanam window on a private screen.

Modes:
  realkeys.py --binary PATH [--relay 0|1|-]   drive the window and check the keys
  realkeys.py --emit slow|flood LOG           program inside the window: writes output
  realkeys.py --raw LOG FLAGS                 program inside the window: logs raw input
"""
import os
import sys
import time
import signal
import struct
import fcntl
import termios
import tty
import select
import subprocess
import tempfile
import shutil

HERE = os.path.dirname(os.path.abspath(__file__))


def emit(mode, log):
    """Write output forever (slow ticks or a flood); note size, cont and int."""
    n = 0

    def note(s):
        try:
            with open(log + ".ev", "a") as f:
                f.write("%.3f %s\n" % (time.monotonic(), s))
        except OSError:
            pass

    def size(*a):
        try:
            r, c, _, _ = struct.unpack("HHHH", fcntl.ioctl(1, termios.TIOCGWINSZ, b"\0" * 8))
            note("size %d %d" % (r, c))
        except OSError:
            pass

    signal.signal(signal.SIGWINCH, size)
    size()
    signal.signal(signal.SIGCONT, lambda *a: note("cont"))

    def bye(*a):
        note("int n=%d" % n)
        os._exit(130)

    signal.signal(signal.SIGINT, bye)
    f = os.open(log + ".n", os.O_CREAT | os.O_WRONLY)
    while True:
        n += 1
        if mode == "slow":
            b = b"tick %07d\n" % n
        else:
            b = (b"flood %07d \x1b[3%dm" % (n, n % 8) + b"x" * 60 + b"\x1b[0m\n") * 200
        while b:
            try:
                k = os.write(1, b)
                b = b[k:]
            except InterruptedError:
                pass
        os.pwrite(f, b"%d %.3f          " % (n, time.monotonic()), 0)
        if mode == "slow":
            time.sleep(.004)


def raw(log, flags):
    """Put the tty in raw mode, ask for keyboard flags, log every read."""
    old = termios.tcgetattr(0)
    tty.setraw(0)
    os.write(1, b"\x1b[>%su\x1b[?u" % flags.encode())
    with open(log, "a") as f:
        f.write("ready\n")
    t = time.monotonic()
    while time.monotonic() - t < 40:
        if select.select([0], [], [], .2)[0]:
            b = os.read(0, 999)
            with open(log, "a") as f:
                f.write(repr(b) + "\n")
            if b == b"q":
                break
    os.write(1, b"\x1b[<u")
    termios.tcsetattr(0, termios.TCSADRAIN, old)


def drive(binary, relay):
    """Run the window, press real keys through the remote desktop, check results."""
    if not os.environ.get("WAYLAND_DISPLAY", "").startswith("vaanam-test") or os.environ.get("DISPLAY"):
        sys.stderr.write("realkeys: need a private screen (WAYLAND_DISPLAY=vaanam-test*, DISPLAY unset)\n")
        return 2
    sys.path.insert(0, os.path.join(HERE, "termscore"))
    import ts_keys
    ts_keys.leave_overview()
    K = ts_keys.Keys()
    G = K._GLib

    def rawkey(code, down):
        K._bus.call_sync(K._rd_name, K._session_path, K._session_iface,
                         "NotifyKeyboardKeycode", G.Variant("(ub)", (code, down)),
                         None, K._Gio.DBusCallFlags.NONE, -1, None)

    M = {"ctrl": 29, "shift": 42, "alt": 56}
    C = {c: k for r, k0 in (("qwertyuiop", 16), ("asdfghjkl", 30), ("zxcvbnm", 44), ("1234567890-=", 2))
         for k, c in enumerate(r, k0)}
    C.update({" ": 57, "\n": 28, "/": 53, ".": 52, "\t": 15, "enter": 28, "tab": 15,
              "esc": 1, "bs": 14, "f11": 87, "up": 103, ";": 39, ",": 51})

    def key(name, *mods):
        for m in mods:
            rawkey(M[m], True)
        if mods:
            time.sleep(.03)
        rawkey(C[name], True)
        time.sleep(.012)
        rawkey(C[name], False)
        for m in reversed(mods):
            rawkey(M[m], False)
        time.sleep(.02)

    def typ(s):
        for c in s:
            if c == ">":
                key(".", "shift")
            elif c == "_":
                key("-", "shift")
            elif c.isupper():
                key(c.lower(), "shift")
            else:
                key(c)
            time.sleep(.012)

    H = tempfile.mkdtemp(prefix="vaanam-keys-")
    D = os.path.join(H, "t")
    os.mkdir(D)
    with open(os.path.join(H, "config.json"), "w") as f:
        f.write("{}")
    me = os.path.abspath(__file__)
    for n, a in {"s": "--emit slow " + D + "/s", "f": "--emit flood " + D + "/f",
                 "r": "--raw " + D + "/r 5"}.items():
        p = os.path.join(D, n + ".sh")
        with open(p, "w") as f:
            f.write("#!/bin/bash\nexec /usr/bin/python3 %s %s\n" % (me, a))
        os.chmod(p, 0o755)
    env = {k: v for k, v in os.environ.items() if k != "VAANAM_RELAY"}
    env.update(HOME=H, VAANAM_CONFIG_DIR=H, XDG_DATA_HOME=H + "/d", XDG_CONFIG_HOME=H + "/c",
               VAANAM_ANCHOR_DIR=H + "/run", VAANAM_CTL_DIR=H + "/ctl", SHELL="/bin/bash",
               PATH=D + ":" + env["PATH"])
    if relay != "-":
        env["VAANAM_RELAY"] = relay
    W = subprocess.Popen([binary, "--theme", "aurora", "--seconds", "120"], env=env, cwd=H,
                         stdout=open(os.path.join(H, "out"), "w"), stderr=subprocess.STDOUT)
    res = []

    def say(name, ok, info=""):
        res.append(bool(ok))
        print(("ok   " if ok else "FAIL ") + name + "  " + str(info), flush=True)

    def num(p):
        try:
            with open(os.path.join(D, p + ".n")) as f:
                return int(f.read().split()[0])
        except Exception:
            return -1

    def ev(p):
        try:
            with open(os.path.join(D, p + ".ev")) as f:
                return f.read().splitlines()
        except OSError:
            return []

    def wait(f, t=10):
        e = time.monotonic() + t
        t0 = time.monotonic()
        while time.monotonic() < e:
            if f():
                return time.monotonic() - t0
            time.sleep(.004)
        return None

    try:
        time.sleep(7)
        K.move(600, 400)
        time.sleep(.5)
        typ("\n")
        time.sleep(1)
        typ("touch t/a\n")
        say("typing reaches the shell", wait(lambda: os.path.exists(D + "/a")) is not None)
        typ("s.sh\n")
        say("a program writes", wait(lambda: num("s") > 200) is not None, num("s"))
        key("s", "ctrl")
        time.sleep(.4)
        a = num("s")
        time.sleep(1.2)
        b = num("s")
        say("Ctrl+S stops the output", a == b, (a, b))
        key("q", "ctrl")
        say("Ctrl+Q goes on", wait(lambda: num("s") > b + 100) is not None, num("s"))
        key("z", "ctrl")
        time.sleep(.5)
        a = num("s")
        time.sleep(.6)
        b = num("s")
        say("Ctrl+Z stops the program", a == b, (a, b))
        typ("touch t/b\n")
        say("the shell is back", wait(lambda: os.path.exists(D + "/b")) is not None)
        typ("fg\n")
        say("fg goes on", wait(lambda: num("s") > b + 100) is not None, (b, num("s")))
        n0 = len([x for x in ev("s") if "size" in x])
        for i in range(3):
            key("=", "ctrl")
            time.sleep(.25)
        for i in range(3):
            key("-", "ctrl")
            time.sleep(.25)
        key("0", "ctrl")
        key("f11")
        time.sleep(1.5)
        key("f11")
        time.sleep(2)
        c = num("s")
        time.sleep(.5)
        sz = [x.split()[2:] for x in ev("s") if "size" in x]
        say("sizes arrive during output, output goes on", len(sz) > n0 and num("s") > c,
            (len(sz) - n0, sz[-1] if sz else None))
        t1 = time.monotonic()
        key("c", "ctrl")
        d = wait(lambda: any("int" in x for x in ev("s")))
        d = None if d is None else time.monotonic() - t1
        say("Ctrl+C ends it", d is not None, d)
        typ("stty size >t/z\n")
        wait(lambda: os.path.exists(D + "/z") and os.path.getsize(D + "/z"))
        try:
            with open(D + "/z") as f:
                z = f.read().split()
        except OSError:
            z = []
        last = sz[-1] if sz else None
        say("last size is the right one", last is not None and z == last, (z, last))
        for r in range(3):
            for x in (D + "/f.ev", D + "/f.n", D + "/c"):
                if os.path.exists(x):
                    os.unlink(x)
            typ("f.sh\n")
            wait(lambda: num("f") > 300, 20)
            m0 = num("f")
            t1 = time.monotonic()
            key("c", "ctrl")
            d = wait(lambda: any("int" in x for x in ev("f")))
            d = None if d is None else time.monotonic() - t1
            m1 = num("f")
            typ("touch t/c\n")
            e = wait(lambda: os.path.exists(D + "/c"))
            say("Ctrl+C at a flood", d is not None and d < 1 and e is not None,
                "program ended after %.0f ms, %.1f MB came meanwhile" % ((d or 9) * 1000, (m1 - m0) * 84 * 200 / 1e6))
        for r in range(2):
            for x in (D + "/f.ev", D + "/f.n"):
                if os.path.exists(x):
                    os.unlink(x)
            typ("f.sh\n")
            wait(lambda: num("f") > 300, 20)
            key("s", "ctrl")
            time.sleep(.6)
            a = num("f")
            time.sleep(.8)
            b = num("f")
            key("q", "ctrl")
            q = wait(lambda: num("f") > b + 50)
            key("z", "ctrl")
            time.sleep(.6)
            c1 = num("f")
            time.sleep(.5)
            c2 = num("f")
            typ("fg\n")
            g = wait(lambda: num("f") > c2 + 50)
            key("c", "ctrl")
            i = wait(lambda: any("int" in x for x in ev("f")))
            say("flood: Ctrl+S, Ctrl+Q, Ctrl+Z, fg, Ctrl+C",
                a == b and q is not None and c1 == c2 and g is not None and i is not None,
                (a, b, c1, c2))
        typ("r.sh\n")
        wait(lambda: os.path.exists(D + "/r"))
        time.sleep(.5)
        want = []

        def k(w, *a):
            key(*a)
            time.sleep(.08)
            want.append(w)

        k("i", "i")
        k("I", "i", "shift")
        k("\t", "tab")
        k("\x1b[105;5u", "i", "ctrl")
        k("\r", "enter")
        k("\x1b[13;2u", "enter", "shift")
        k("\x1b[27u", "esc")
        k("\x1b[109;5u", "m", "ctrl")
        k("\x1b[97;3u", "a", "alt")
        k("\x1b[97:65;4u", "a", "alt", "shift")
        k("\x1b[50:64;4u", "2", "alt", "shift")
        k("\x1b[99;5u", "c", "ctrl")
        k("\x7f", "bs")
        k("\x1b[127;5u", "bs", "ctrl")
        key("q")
        time.sleep(.5)
        try:
            with open(D + "/r") as f:
                lines = f.read().splitlines()[1:]
            got = "".join(eval(x).decode() for x in lines)
        except Exception:
            got = ""
        if relay == "0":
            old = "iI\t\t\r\r\x1b\r\x1ba\x1bA\x1b@\x03\x7f\x08q"
            say("exact keys, flags 1 and 4 (relay only)", got == old, repr(got))
            say("CSI ? u has no answer without the relay", "\x1b[?" not in got, repr(got))
        else:
            want_s = "".join(want) + "q"
            say("exact keys, flags 1 and 4 (relay only)",
                got.replace("\x1b[?5u", "") == want_s,
                repr(got) + ("" if got.replace("\x1b[?5u", "") == want_s else " want " + repr(want_s)))
            say("CSI ? u answered 5", got.startswith("\x1b[?5u"), "")
        typ("touch t/e\n")
        say("the shell is back after it", wait(lambda: os.path.exists(D + "/e")) is not None)
    finally:
        try:
            K.close()
        except Exception:
            pass
        try:
            W.terminate()
            W.wait(timeout=5)
        except Exception:
            try:
                W.kill()
            except Exception:
                pass
        try:
            out = subprocess.run(["pgrep", "-f", D], capture_output=True, text=True).stdout.split()
            for p in out:
                try:
                    os.kill(int(p), 15)
                except Exception:
                    pass
        except Exception:
            pass
        shutil.rmtree(H, ignore_errors=True)
    print("RESULT real keys relay=%s: %d ok, %d failed" % (relay, sum(res), len(res) - sum(res)))
    return 1 if len(res) - sum(res) > 0 else 0


def main(argv):
    if len(argv) >= 3 and argv[0] == "--emit":
        emit(argv[1], argv[2])
        return 0
    if len(argv) >= 3 and argv[0] == "--raw":
        raw(argv[1], argv[2])
        return 0
    binary = None
    relay = "-"
    i = 0
    while i < len(argv):
        if argv[i] == "--binary" and i + 1 < len(argv):
            binary = argv[i + 1]
            i += 2
        elif argv[i] == "--relay" and i + 1 < len(argv):
            relay = argv[i + 1]
            i += 2
        else:
            i += 1
    if binary:
        binary = os.path.abspath(binary)
    if not binary:
        sys.stderr.write("usage: realkeys.py --binary PATH [--relay 0|1|-]\n")
        return 2
    return drive(binary, relay)


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
