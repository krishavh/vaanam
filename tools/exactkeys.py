#!/usr/bin/python3
"""Real key presses at a real Vaanam window, all kitty keyboard flags."""
import os
import sys
import time
import json
import shlex
import subprocess
import tempfile
import shutil

HERE = os.path.dirname(os.path.abspath(__file__))
KEYS = os.path.join(HERE, "keyshow.py")


def _read_lines(path):
    try:
        with open(path, "r", encoding="utf-8") as f:
            return f.read().splitlines()
    except OSError:
        return []


def _wait(f, timeout=10.0, step=0.004):
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        try:
            if f():
                return True
        except Exception:
            pass
        time.sleep(step)
    return False


def _strip_mod_bits(raw, bits):
    """Remove lock modifier bits from a kitty CSI raw string."""
    if not raw.startswith("ESC["):
        return raw
    s = raw[3:]
    if not s:
        return raw
    final = s[-1]
    content = s[:-1]
    if final == "u":
        fields = content.split(";")
        if len(fields) < 2:
            return raw
        parts = fields[1].split(":")
        try:
            mod = int(parts[0]) if parts[0] else 1
        except Exception:
            mod = 1
        ev = parts[1] if len(parts) > 1 else ""
        m = (mod - 1) & ~bits
        nm = m + 1
        if nm == 1 and not ev:
            fields[1] = ""
        else:
            fields[1] = str(nm) + (":" + ev if ev else "")
        if len(fields) == 2 and fields[1] == "":
            fields = fields[:1]
        return "ESC[" + ";".join(fields) + "u"
    if final == "~":
        fields = content.split(";")
        if len(fields) < 2:
            return raw
        parts = fields[1].split(":")
        try:
            mod = int(parts[0]) if parts[0] else 1
        except Exception:
            mod = 1
        ev = parts[1] if len(parts) > 1 else ""
        nm = ((mod - 1) & ~bits) + 1
        if nm == 1 and not ev:
            fields = fields[:1]
        else:
            fields[1] = str(nm) + (":" + ev if ev else "")
        return "ESC[" + ";".join(fields) + "~"
    if final in "ABCDEFHPQRS":
        fields = content.split(";")
        if len(fields) == 1:
            try:
                mod = int(fields[0]) if fields[0] else 1
            except Exception:
                mod = 1
            nm = ((mod - 1) & ~bits) + 1
            if nm == 1:
                return "ESC[" + final
            return "ESC[" + str(nm) + final
        parts = fields[1].split(":")
        try:
            mod = int(parts[0]) if parts[0] else 1
        except Exception:
            mod = 1
        ev = parts[1] if len(parts) > 1 else ""
        nm = ((mod - 1) & ~bits) + 1
        if nm == 1 and not ev:
            if fields[0] == "1":
                return "ESC[" + final
            return "ESC[" + fields[0] + final
        fields[1] = str(nm) + (":" + ev if ev else "")
        return "ESC[" + ";".join(fields) + final
    return raw


def _normalize(evs):
    """Remove num/caps lock modifiers when every key event has them."""
    keys = [e for e in evs if e.get("kind") == "key"]
    if not keys:
        return evs, ""
    note = ""
    bits = 0
    for name, bit in (("num", 128), ("caps", 64)):
        if all(name in (e.get("mods") or []) for e in keys):
            bits |= bit
            note += name + " "
    if not bits:
        return evs, ""
    out = []
    for e in evs:
        c = dict(e)
        mods = list(c.get("mods") or [])
        if bits & 128 and "num" in mods:
            mods.remove("num")
        if bits & 64 and "caps" in mods:
            mods.remove("caps")
        c["mods"] = mods
        if "raw" in c:
            c["raw"] = _strip_mod_bits(c["raw"], bits)
        out.append(c)
    return out, note.strip()


class Runner:
    def __init__(self, binary, only):
        self.binary = os.path.abspath(binary)
        self.only = set(only.split(",")) if only else None
        self.res = []
        self.seen = 0
        self.H = None
        self.D = None
        self.klog = None
        self.ksh = None
        self._folder()
        self.K = None
        self.W = None
        self.G = None
        self.M = {"ctrl": 29, "shift": 42, "alt": 56}
        self.C = {}
        for r, k0 in (("qwertyuiop", 16), ("asdfghjkl", 30),
                      ("zxcvbnm", 44), ("1234567890-=", 2)):
            for k, c in enumerate(r, k0):
                self.C[c] = k
        self.C.update({" ": 57, "\n": 28, "/": 53, ".": 52, "\t": 15,
                       "enter": 28, "tab": 15, "esc": 1, "bs": 14,
                       "f11": 87, "up": 103, ";": 39, ",": 51,
                       "'": 40, "[": 26, "]": 27, "`": 41, "\\": 43})
        self._write_ksh("--flags 31")

    def _folder(self):
        self.H = tempfile.mkdtemp(prefix="vaanam-exact-")
        self.D = os.path.join(self.H, "t")
        os.mkdir(self.D)
        with open(os.path.join(self.H, "config.json"), "w") as f:
            f.write("{}")
        self.klog = os.path.join(self.D, "k.log")
        self.ksh = os.path.join(self.D, "k.sh")

    def _write_ksh(self, args):
        line = "#!/bin/bash\nexec /usr/bin/python3 %s --log %s %s\n" % (
            shlex.quote(KEYS), shlex.quote(self.klog), args)
        with open(self.ksh, "w") as f:
            f.write(line)
        os.chmod(self.ksh, 0o755)

    def _env(self, extra=None):
        env = {k: v for k, v in os.environ.items() if k != "VAANAM_RELAY"}
        env.update(HOME=self.H, VAANAM_CONFIG_DIR=self.H,
                   XDG_DATA_HOME=self.H + "/d", XDG_CONFIG_HOME=self.H + "/c",
                   VAANAM_ANCHOR_DIR=self.H + "/run", VAANAM_CTL_DIR=self.H + "/ctl",
                   SHELL="/bin/bash", PATH=self.D + ":" + env.get("PATH", "/usr/bin:/bin"))
        if extra:
            env.update(extra)
        return env

    def start(self, extra_args=None, env_extra=None):
        args = [self.binary, "--theme", "aurora", "--seconds", "300"]
        if extra_args:
            args += extra_args
        out = open(os.path.join(self.H, "out"), "w")
        self.W = subprocess.Popen(args, env=self._env(env_extra), cwd=self.H,
                                  stdout=out, stderr=subprocess.STDOUT)
        time.sleep(7)
        self.K.move(600, 400)
        time.sleep(.5)
        self.typ("\n")
        time.sleep(1)

    def connect(self):
        sys.path.insert(0, os.path.join(HERE, "termscore"))
        import ts_keys
        ts_keys.leave_overview()
        self.K = ts_keys.Keys()
        self.G = self.K._GLib

    def rawkey(self, code, down):
        K = self.K
        K._bus.call_sync(K._rd_name, K._session_path, K._session_iface,
                         "NotifyKeyboardKeycode", self.G.Variant("(ub)", (code, down)),
                         None, K._Gio.DBusCallFlags.NONE, -1, None)

    def down(self, name):
        self.rawkey(self.C[name], True)

    def up(self, name):
        self.rawkey(self.C[name], False)

    def key(self, name, *mods):
        for m in mods:
            self.rawkey(self.M[m], True)
        if mods:
            time.sleep(.03)
        self.rawkey(self.C[name], True)
        time.sleep(.012)
        self.rawkey(self.C[name], False)
        for m in reversed(mods):
            self.rawkey(self.M[m], False)
        time.sleep(.02)

    def typ(self, text):
        for c in text:
            if c == ">":
                self.key(".", "shift")
            elif c == "_":
                self.key("-", "shift")
            elif c.isupper():
                self.key(c.lower(), "shift")
            else:
                self.key(c)
            time.sleep(.012)

    def say(self, name, ok, info=""):
        self.res.append(bool(ok))
        print(("ok   " if ok else "FAIL ") + name + "  " + str(info), flush=True)

    def events(self, all=False):
        lines = _read_lines(self.klog)
        out = []
        ready = False
        for ln in lines:
            try:
                obj = json.loads(ln)
            except Exception:
                continue
            if obj.get("ready"):
                ready = True
                continue
            if ready:
                out.append(obj)
        if all:
            return out
        return out[self.seen:]

    def fresh(self):
        time.sleep(.12)
        self.seen = len(self.events(all=True))

    def raws(self, evs=None):
        if evs is None:
            evs = self.events()
        return [e.get("raw", "") for e in evs
                if e.get("kind") in ("key", "text", "byte")]

    def wait_events(self, pred, timeout=1.5):
        end = time.monotonic() + timeout
        while time.monotonic() < end:
            evs = self.events()
            if pred(evs):
                return evs
            time.sleep(.02)
        return self.events()

    def show(self, args):
        self.seen = 0
        try:
            os.unlink(self.klog)
        except OSError:
            pass
        self._write_ksh(args)
        self.typ("k.sh\n")
        ok = _wait(lambda: any(json.loads(x).get("ready")
                               for x in _read_lines(self.klog)
                               if x.strip().startswith("{")), 10)
        if not ok:
            return False
        ok = _wait(lambda: any(e.get("kind") == "flags"
                               for e in self.events(all=True)), 10)
        if ok:
            self.seen = len(self.events(all=True))
        return ok

    def stop(self):
        self.key("q")
        time.sleep(.6)
        f = os.path.join(self.D, "stop")
        try:
            os.unlink(f)
        except OSError:
            pass
        self.typ("touch t/stop\n")
        return _wait(lambda: os.path.exists(f), 10)

    def end_window(self):
        try:
            if self.W:
                self.W.terminate()
                self.W.wait(timeout=5)
        except Exception:
            try:
                if self.W:
                    self.W.kill()
            except Exception:
                pass
        try:
            out = subprocess.run(["pgrep", "-f", self.D], capture_output=True,
                                 text=True).stdout.split()
            for p in out:
                try:
                    os.kill(int(p), 15)
                except Exception:
                    pass
        except Exception:
            pass
        shutil.rmtree(self.H, ignore_errors=True)

    def close(self):
        try:
            if self.K:
                self.K.close()
        except Exception:
            pass
        self.end_window()

    def want(self, name):
        return self.only is None or name in self.only

    def check_flags(self):
        if not self.want("flags"):
            return
        ok = self.show("--flags 31")
        evs = self.events(all=True)
        fl = [e for e in evs if e.get("kind") == "flags"]
        good = ok and bool(fl) and fl[0].get("raw") == "ESC[?31u"
        self.say("flags", good, fl[0].get("raw") if fl else "no flags")
        self.stop()

    def check_events(self):
        if not self.want("events"):
            return
        if not self.show("--flags 31"):
            self.say("events", False, "no flags")
            self.stop()
            return
        self.fresh()
        self.down("a")
        time.sleep(.05)
        self.up("a")
        evs = self.wait_events(lambda e: len(self.raws(e)) >= 2)
        evs, note = _normalize(evs)
        got = self.raws(evs)
        exp = ["ESC[97;;97u", "ESC[97;1:3u"]
        self.say("events a down/up", got == exp, (got, note))

        self.fresh()
        self.down("a")
        time.sleep(.9)
        self.up("a")
        evs = self.wait_events(lambda e: any(x.get("event") == "release" for x in e))
        evs, note = _normalize(evs)
        reps = [e for e in evs if e.get("event") == "repeat" and e.get("text") == "a"]
        rel = [e for e in evs if e.get("event") == "release"]
        self.say("events hold repeat", len(reps) >= 2 and len(rel) == 1,
                 (len(reps), len(rel), note))

        self.fresh()
        self.key("a", "shift")
        evs = self.wait_events(lambda e: len(self.raws(e)) >= 4)
        evs, note = _normalize(evs)
        got = self.raws(evs)
        exp = ["ESC[57441;2u", "ESC[97:65;2;65u", "ESC[97:65;2:3u", "ESC[57441;1:3u"]
        self.say("events shift+a", got == exp, (got, note))

        self.fresh()
        self.key("enter")
        evs = self.wait_events(lambda e: len(self.raws(e)) >= 2)
        evs, note = _normalize(evs)
        got = self.raws(evs)
        self.say("events enter", got == ["ESC[13u", "ESC[13;1:3u"], (got, note))

        self.fresh()
        self.key("up")
        evs = self.wait_events(lambda e: len(self.raws(e)) >= 2)
        evs, note = _normalize(evs)
        got = self.raws(evs)
        self.say("events up", got == ["ESC[A", "ESC[1;1:3A"], (got, note))

        self.fresh()
        self.key("c", "ctrl")
        evs = self.wait_events(lambda e: len(self.raws(e)) >= 4)
        evs, note = _normalize(evs)
        got = self.raws(evs)
        exp = ["ESC[57442;5u", "ESC[99;5u", "ESC[99;5:3u", "ESC[57442;1:3u"]
        alive = self.stop()
        self.say("events ctrl+c", got == exp and alive, (got, alive, note))

    def check_flag2(self):
        if not self.want("flag2"):
            return
        if not self.show("--flags 3"):
            self.say("flag2", False, "no flags")
            self.stop()
            return
        self.fresh()
        self.down("a")
        time.sleep(.05)
        self.up("a")
        evs = self.wait_events(lambda e: len(self.raws(e)) >= 2)
        evs, note = _normalize(evs)
        got = self.raws(evs)
        self.say("flag2 a", got == ["a", "ESC[97;1:3u"], (got, note))
        self.fresh()
        self.key("enter")
        evs = self.wait_events(lambda e: len(self.raws(e)) >= 1)
        evs, note = _normalize(evs)
        got = self.raws(evs)
        self.say("flag2 enter", got == ["\r"], (got, note))
        self.fresh()
        self.key("esc")
        evs = self.wait_events(lambda e: len(self.raws(e)) >= 2)
        evs, note = _normalize(evs)
        got = self.raws(evs)
        self.say("flag2 esc", got == ["ESC[27u", "ESC[27;1:3u"], (got, note))
        self.stop()

    def check_flag8(self):
        if not self.want("flag8"):
            return
        if not self.show("--flags 8"):
            self.say("flag8", False, "no flags")
            self.stop()
            return
        self.fresh()
        self.down("a")
        time.sleep(.05)
        self.up("a")
        evs = self.wait_events(lambda e: len(self.raws(e)) >= 1)
        evs, note = _normalize(evs)
        got = self.raws(evs)
        self.say("flag8 a", got == ["ESC[97u"], (got, note))
        self.stop()

    def check_shortcut(self):
        if not self.want("shortcut"):
            return
        if not self.show("--flags 31"):
            self.say("shortcut", False, "no flags")
            self.stop()
            return
        self.fresh()
        self.key("t", "ctrl", "shift")
        time.sleep(2.2)
        f = os.path.join(self.D, "tab")
        try:
            os.unlink(f)
        except OSError:
            pass
        self.typ("touch t/tab\n")
        ok = _wait(lambda: os.path.exists(f), 10)
        self.typ("exit\n")
        time.sleep(1)
        evs = self.events()
        evs, note = _normalize(evs)
        raws = self.raws(evs)
        no_t = not any("116" in r or r == "t" for r in raws)
        mods = [e.get("code") for e in evs
                if e.get("kind") == "key" and isinstance(e.get("code"), int)
                and 57441 <= e.get("code") <= 57452]
        rels = [e.get("code") for e in evs if e.get("event") == "release"]
        mods_ok = all(c in rels for c in mods)
        self.fresh()
        self.key("a")
        evs2 = self.wait_events(lambda e: len(self.raws(e)) >= 2)
        evs2, note2 = _normalize(evs2)
        got = self.raws(evs2)
        self.say("shortcut", ok and no_t and mods_ok and
                 got == ["ESC[97;;97u", "ESC[97;1:3u"],
                 (ok, no_t, mods_ok, got, note))
        self.stop()

    def check_die(self):
        if not self.want("die"):
            return
        if not self.show("--flags 31 --no-clean"):
            self.say("die", False, "no flags")
            self.stop()
            return
        self.key("q")
        time.sleep(.5)
        f = os.path.join(self.D, "die1")
        try:
            os.unlink(f)
        except OSError:
            pass
        self.typ("touch t/die1\n")
        ok1 = _wait(lambda: os.path.exists(f), 10)
        f2 = os.path.join(self.D, "die2")
        try:
            os.unlink(f2)
        except OSError:
            pass
        self.typ("sleep 30\n")
        time.sleep(.3)
        self.key("c", "ctrl")
        time.sleep(.2)
        self.typ("touch t/die2\n")
        ok2 = _wait(lambda: os.path.exists(f2), 10)
        self.say("die", ok1 and ok2, (ok1, ok2))

    def _die_test(self, name, flags):
        if not self.show(flags):
            self.say(name, False, "no flags")
            self.stop()
            return
        self.key("q")
        time.sleep(.5)
        f = os.path.join(self.D, "ns1")
        try:
            os.unlink(f)
        except OSError:
            pass
        self.typ("touch t/ns1\n")
        ok1 = _wait(lambda: os.path.exists(f), 10)
        f2 = os.path.join(self.D, "ns2")
        try:
            os.unlink(f2)
        except OSError:
            pass
        self.typ("sleep 30\n")
        time.sleep(.3)
        self.key("c", "ctrl")
        time.sleep(.2)
        self.typ("touch t/ns2\n")
        ok2 = _wait(lambda: os.path.exists(f2), 10)
        self.say(name, ok1 and ok2, (ok1, ok2))

    def check_noshell(self):
        if not self.want("noshell"):
            return
        self.end_window()
        self._folder()
        self._write_ksh("--flags 31 --no-clean")
        self.start(["--exec", "/bin/bash --norc --noprofile"])
        self._die_test("noshell", "--flags 31 --no-clean")
        self._die_test("noshell alt", "--flags 31 --alt --no-clean")

    def check_stack(self):
        if not self.want("stack"):
            return
        if not self.show("--flags 1 --alt"):
            self.say("stack", False, "no flags")
            self.stop()
            return
        self.stop()
        f = os.path.join(self.D, "st1")
        try:
            os.unlink(f)
        except OSError:
            pass
        self.typ("touch t/st1\n")
        ok1 = _wait(lambda: os.path.exists(f), 10)
        if not self.show("--flags 31"):
            self.say("stack", False, "no flags 31")
            self.stop()
            return
        self.stop()
        if not self.show("--flags 1"):
            self.say("stack", False, "no flags 1")
            self.stop()
            return
        self.fresh()
        self.key("a")
        evs = self.wait_events(lambda e: len(self.raws(e)) >= 1)
        evs, note = _normalize(evs)
        got = self.raws(evs)
        self.say("stack", ok1 and got == ["a"], (ok1, got, note))
        self.stop()

    def check_news(self):
        if not self.want("news"):
            return
        if not self.show("--flags 31 --news --sizes"):
            self.say("news", False, "no flags")
            self.stop()
            return
        def _news_ready():
            all_evs = self.events(all=True)
            kinds = [x.get("kind") for x in all_evs]
            if "news" not in kinds or "mode" not in kinds:
                return False
            whiches = set(x.get("which") for x in all_evs
                          if x.get("kind") == "size")
            return {4, 6, 8} <= whiches
        _wait(_news_ready, 5)
        evs = self.events(all=True)
        news = [e for e in evs if e.get("kind") == "news"]
        sizes = [e for e in evs if e.get("kind") == "size"]
        modes = [e for e in evs if e.get("kind") == "mode"]
        ok_news = len(news) == 1
        ok_sizes = all(any(s.get("which") == w for s in sizes) for w in (4, 6, 8))
        ok_mode = any(m.get("raw") == "ESC[?2048;1$y" for m in modes)
        ok_geom = False
        if news and ok_sizes:
            n = news[0]
            s8 = next((s for s in sizes if s.get("which") == 8), None)
            s4 = next((s for s in sizes if s.get("which") == 4), None)
            s6 = next((s for s in sizes if s.get("which") == 6), None)
            if s8 and s4 and s6:
                ok_geom = (n.get("rows") == s8.get("height") and
                           n.get("cols") == s8.get("width") and
                           bool(s8.get("height")) and bool(s8.get("width")) and
                           s6.get("height") == s4.get("height") // s8.get("height") and
                           s6.get("width") == s4.get("width") // s8.get("width"))
        self.say("news", ok_news and ok_sizes and ok_mode and ok_geom,
                 (len(news), ok_sizes, ok_mode, ok_geom))
        self.fresh()
        self.key("=", "ctrl")
        evs2 = self.wait_events(lambda e: len([x for x in e if x.get("kind") == "news"]) >= 1, 5)
        news2 = [e for e in evs2 if e.get("kind") == "news"]
        changed = bool(news2) and bool(news) and (
            (news2[-1].get("rows"), news2[-1].get("cols")) !=
            (news[0].get("rows"), news[0].get("cols")))
        self.say("news zoom", changed, len(news2))
        self.stop()
        self.key("0", "ctrl")
        f = os.path.join(self.D, "nz")
        try:
            os.unlink(f)
        except OSError:
            pass
        self.typ("touch t/nz\n")
        ok = _wait(lambda: os.path.exists(f), 10)
        self.say("news shell", ok, ok)

    def check_newsdie(self):
        if not self.want("newsdie"):
            return
        if not self.show("--flags 31 --news --no-clean"):
            self.say("newsdie", False, "no flags")
            self.stop()
            return
        self.key("q")
        time.sleep(.5)
        self.key("=", "ctrl")
        time.sleep(.3)
        f = os.path.join(self.D, "nd")
        try:
            os.unlink(f)
        except OSError:
            pass
        self.typ("touch t/nd\n")
        ok = _wait(lambda: os.path.exists(f), 10)
        self.say("newsdie", ok, ok)

    def _gsettings(self, layout):
        gs = "/usr/bin/gsettings" if os.path.exists("/usr/bin/gsettings") else "gsettings"
        env = dict(os.environ)
        env.update(HOME=os.environ.get("SCREEN_HOME", ""),
                   XDG_CONFIG_HOME=os.path.join(os.environ.get("SCREEN_HOME", ""), "c"),
                   GSETTINGS_BACKEND="dconf")
        try:
            subprocess.run([gs, "set", "org.gnome.desktop.input-sources", "sources",
                            "[('xkb', '%s')]" % layout], env=env,
                           stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=5)
        except Exception:
            pass
        time.sleep(1.5)

    def check_layout(self):
        if not self.want("layout") and not any(n.startswith("layout-") for n in (self.only or [])):
            return
        if not os.environ.get("SCREEN_HOME"):
            return
        self._gsettings("us")
        if not self.show("--flags 31"):
            self.say("layout", False, "no flags")
            self.stop()
            return
        self._gsettings("ru")
        self.fresh()
        self.key("a")
        evs = self.wait_events(lambda e: len(self.raws(e)) >= 2)
        evs, note = _normalize(evs)
        got = self.raws(evs)
        self.say("layout-ru", got[:1] == ["ESC[1092::97;;1092u"], (got, note))
        self.fresh()
        self.key("c", "ctrl")
        evs = self.wait_events(lambda e: any(x.get("kind") == "key" and x.get("code") == 1089 for x in e))
        ok = any(x.get("code") == 1089 and x.get("us") == 99 and "ctrl" in (x.get("mods") or [])
                 for x in evs)
        self.say("layout-ru-ctrl", ok, [x.get("raw") for x in evs])

        self._gsettings("in+tam")
        self.fresh()
        self.key("a")
        evs = self.wait_events(lambda e: len(self.raws(e)) >= 1)
        ok = any((isinstance(x.get("code"), int) and x.get("code") > 2900) or
                 (isinstance(x.get("text"), str) and any(ord(c) > 2900 for c in x.get("text")))
                 for x in evs if x.get("us") == 97)
        self.say("layout-in+tam", ok, [x.get("raw") for x in evs])
        self.fresh()
        self.key("c", "ctrl")
        evs = self.wait_events(lambda e: any(x.get("us") == 99 for x in e))
        ok = any(x.get("us") == 99 and "ctrl" in (x.get("mods") or []) for x in evs)
        self.say("layout-in+tam-ctrl", ok, [x.get("raw") for x in evs])

        self._gsettings("us+intl")
        self.fresh()
        self.key("'")
        time.sleep(.1)
        self.key("e")
        evs = self.wait_events(lambda e: any(x.get("raw") in ("\u00e9", "ESC[0;;233u")
                                             for x in e))
        raws = self.raws(evs)
        ok = bool(raws) and raws[0] in ("\u00e9", "ESC[0;;233u")
        self.say("layout-us+intl", ok, raws)

        self._gsettings("de")
        self.fresh()
        self.key("z")
        evs = self.wait_events(lambda e: len(self.raws(e)) >= 1)
        ok = any(x.get("code") == 121 and x.get("us") == 122 for x in evs)
        self.say("layout-de", ok, [x.get("raw") for x in evs])
        self._gsettings("us")
        self.stop()

    def run(self):
        try:
            self.connect()
            self.start()
            self.check_flags()
            self.check_events()
            self.check_flag2()
            self.check_flag8()
            self.check_shortcut()
            self.check_die()
            self.check_stack()
            self.check_news()
            self.check_newsdie()
            self.check_layout()
            self.check_noshell()
        finally:
            self.close()
        print("RESULT exact keys: %d ok, %d failed" %
              (sum(self.res), len(self.res) - sum(self.res)))
        return 1 if len(self.res) - sum(self.res) > 0 else 0


def main(argv):
    binary = None
    only = None
    i = 0
    while i < len(argv):
        if argv[i] == "--binary" and i + 1 < len(argv):
            binary = argv[i + 1]
            i += 2
        elif argv[i] == "--only" and i + 1 < len(argv):
            only = argv[i + 1]
            i += 2
        else:
            i += 1
    if not binary:
        sys.stderr.write("usage: exactkeys.py --binary PATH [--only NAME,NAME]\n")
        return 2
    if not os.environ.get("WAYLAND_DISPLAY", "").startswith("vaanam-test") or os.environ.get("DISPLAY"):
        sys.stderr.write("exactkeys: need a private screen (WAYLAND_DISPLAY=vaanam-test*, DISPLAY unset)\n")
        return 2
    return Runner(binary, only).run()


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
