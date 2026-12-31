"""Start a PipeWire of our own for a private test screen.

Standard library only. The private runtime folder of the test screen has no
PipeWire socket, and Mutter refuses to start a RemoteDesktop session that has
a screen cast without one.
"""

import atexit
import os
import subprocess
import time

_proc = None


def _stop():
    global _proc
    p = _proc
    _proc = None
    if p is None:
        return
    try:
        p.terminate()
        try:
            p.wait(timeout=2)
        except Exception:
            p.kill()
    except Exception:
        pass


def need():
    """Start a PipeWire of our own when this private runtime folder has none. True when a socket is there."""
    global _proc
    d = os.environ.get("XDG_RUNTIME_DIR", "")
    if not d:
        return False
    sock = os.path.join(d, "pipewire-0")
    if os.path.exists(sock):
        return True
    wd = os.path.basename(os.environ.get("WAYLAND_DISPLAY", ""))
    if not wd.startswith("vaanam-test"):
        return False
    if os.path.realpath(d).startswith("/run/user/"):
        return False
    try:
        p = subprocess.Popen(
            ["pipewire"],
            stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
    except Exception:
        return False
    _proc = p
    atexit.register(_stop)
    deadline = time.monotonic() + 3.0
    while time.monotonic() < deadline:
        if os.path.exists(sock):
            return True
        time.sleep(0.05)
    return os.path.exists(sock)
