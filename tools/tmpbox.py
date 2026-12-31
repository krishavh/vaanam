#!/usr/bin/python3
"""One temp folder for a test program, removed when it ends."""
import atexit
import os
import signal
import stat
import sys
import tempfile
import threading

_dir = None
_pid = None


def _rmtree(path):
    try:
        st = os.lstat(path)
    except OSError:
        return
    if stat.S_ISLNK(st.st_mode):
        try:
            os.unlink(path)
        except OSError:
            pass
        return
    if stat.S_ISDIR(st.st_mode):
        try:
            if (st.st_mode & 0o700) != 0o700:
                os.chmod(path, 0o700)
        except OSError:
            pass
        try:
            names = os.listdir(path)
        except OSError:
            names = []
        for n in names:
            _rmtree(os.path.join(path, n))
        try:
            os.rmdir(path)
        except OSError:
            pass
    else:
        try:
            os.unlink(path)
        except OSError:
            pass


def _cleanup():
    global _dir
    if _dir is None or os.getpid() != _pid:
        return
    if os.environ.get("VAANAM_KEEP_TMP") == "1":
        try:
            sys.stderr.write("tmpbox: keeping %s\n" % _dir)
        except Exception:
            pass
        return
    _rmtree(_dir)
    _dir = None


def _install_signals():
    if threading.current_thread() is not threading.main_thread():
        return
    for sig in (signal.SIGTERM, signal.SIGHUP, signal.SIGINT):
        try:
            cur = signal.getsignal(sig)
        except Exception:
            continue
        default = signal.default_int_handler if sig == signal.SIGINT else signal.SIG_DFL
        if cur is default or cur is signal.SIG_DFL:
            try:
                signal.signal(sig, lambda signum, frame: sys.exit(128 + signum))
            except Exception:
                pass


def use(name):
    global _dir, _pid
    if _dir is not None:
        return _dir
    d = tempfile.mkdtemp(prefix=name + "-")
    tempfile.tempdir = d
    os.environ["TMPDIR"] = d
    _dir = d
    _pid = os.getpid()
    atexit.register(_cleanup)
    _install_signals()
    return d


if __name__ == "__main__":
    import subprocess
    here = os.path.dirname(os.path.abspath(__file__))
    base = ("import os,sys,time;sys.path.insert(0,%r);import tmpbox;"
            "p=tmpbox.use('selftest');print('PATH='+p,flush=True);" % here)
    counts = [0, 0]

    def run(extra, sig=None):
        env = dict(os.environ)
        env["PYTHONPATH"] = here + os.pathsep + env.get("PYTHONPATH", "")
        env.pop("VAANAM_KEEP_TMP", None)
        p = subprocess.Popen([sys.executable, "-c", base + extra],
                             stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                             env=env, text=True)
        out = ""
        if sig is not None:
            for _ in range(2):
                line = p.stdout.readline()
                out += line
                if "READY" in line:
                    p.send_signal(sig)
                    break
            rest, _ = p.communicate()
            out += rest
        else:
            out, _ = p.communicate()
        return p.returncode, out

    def path_of(out):
        for line in out.splitlines():
            if line.startswith("PATH="):
                return line[5:].strip()
        return None

    def check(name, cond):
        if cond:
            counts[0] += 1
        else:
            counts[1] += 1
            print("FAIL", name)

    rc, out = run("")
    p = path_of(out)
    check("normal", rc == 0 and p and not os.path.exists(p))
    rc, out = run("raise RuntimeError('x')")
    p = path_of(out)
    check("exception", rc != 0 and p and not os.path.exists(p))
    rc, out = run("print('READY',flush=True);time.sleep(30)", sig=signal.SIGTERM)
    p = path_of(out)
    check("sigterm", rc == 143 and p and not os.path.exists(p))
    rc, out = run("pid=os.fork()\nif pid==0:\n os._exit(0)\nos.waitpid(pid,0)\n"
                  "print('STILL' if os.path.isdir(p) else 'GONE',flush=True)\n")
    p = path_of(out)
    check("fork", rc == 0 and "STILL" in out and p and not os.path.exists(p))
    print("RESULT tmpbox: %d passed, %d failed" % (counts[0], counts[1]))
    sys.exit(1 if counts[1] else 0)
