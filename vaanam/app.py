"""Application entry point: CLI parsing and the Gtk.Application."""

import argparse
import re
import signal
import sys

import gi

gi.require_version("Gtk", "3.0")
gi.require_version("Gdk", "3.0")

from gi.repository import Gio, GLib, Gtk

from . import __version__, config, platform, themes
from .window import VaanamWindow


def _build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        prog="vaanam",
        description="Vaanam: a terminal emulator whose window is a living sky.",
        epilog=(
            "Keys: Ctrl+Shift+P palette, Ctrl+Shift+S ssh, Ctrl+Shift+M voice, "
            "Ctrl+Shift+Space ask AI. Config: ~/.config/vaanam/config.json. "
            "Quick links: --ssh HOST, --clusters, --ssh-picker."
        ),
    )
    parser.add_argument(
        "--theme",
        choices=themes.ORDER,
        default=None,
        help="backdrop theme for this run only",
    )
    parser.add_argument(
        "--working-directory",
        metavar="DIR",
        default=None,
        help="start directory for the first terminal",
    )
    parser.add_argument(
        "-e",
        "--execute",
        nargs=argparse.REMAINDER,
        metavar="CMD",
        default=None,
        help="run CMD instead of the shell",
    )
    parser.add_argument(
        "--screenshot",
        metavar="PNG",
        default=None,
        help="save a PNG of the window and quit",
    )
    parser.add_argument(
        "--delay",
        type=float,
        default=3.0,
        metavar="SECONDS",
        help="seconds to wait before --screenshot (default 3)",
    )
    parser.add_argument(
        "--demo",
        action="store_true",
        help="type a few harmless commands and open the HUD",
    )
    parser.add_argument(
        "--ssh",
        metavar="HOST",
        default=None,
        help="connect the first terminal to HOST (ssh alias, user@host or ssh:// URL)",
    )
    parser.add_argument(
        "--clusters",
        action="store_true",
        help="open the cluster grid at start",
    )
    parser.add_argument(
        "--ssh-picker",
        action="store_true",
        help="open the SSH picker at start",
    )
    parser.add_argument(
        "--focus",
        action="store_true",
        help="start in focus mode",
    )
    parser.add_argument(
        "--goal",
        metavar="TEXT",
        default=None,
        help="start in focus mode with this goal",
    )
    parser.add_argument(
        "--keys",
        action="store_true",
        help="print the keyboard shortcuts and exit",
    )
    parser.add_argument(
        "--doctor",
        action="store_true",
        help="print a health report for optional features and exit",
    )
    parser.add_argument(
        "--version",
        action="version",
        version="vaanam %s" % __version__,
    )
    return parser


_SSH_USER = re.compile(r"^[A-Za-z0-9_][A-Za-z0-9._-]*$")
_SSH_HOST = re.compile(r"^[A-Za-z0-9:][A-Za-z0-9._:-]*$")  # names, IPv4, bare IPv6


def _normalize_ssh_target(raw):
    """Validate an --ssh value (alias, user@host or ssh:// URL). Returns one safe ssh argument or None.

    Only a strict set of characters is accepted (allow list): the value can come from a link.
    """
    s = str(raw).strip() if raw is not None else ""
    if not s or len(s) > 255:
        return None
    port = None
    if s.startswith("ssh://"):
        rest = s[len("ssh://"):].split("/", 1)[0]
        user, _, hostport = rest.rpartition("@")
        if hostport.startswith("["):  # [IPv6]:port
            host, _, tail = hostport[1:].partition("]")
            if tail.startswith(":"):
                port = tail[1:]
            elif tail:
                return None
        elif hostport.count(":") == 1:
            host, _, port = hostport.partition(":")
        else:
            host = hostport
    else:
        user, _, host = s.rpartition("@")
    if user and not _SSH_USER.match(user):
        return None
    if not _SSH_HOST.match(host):
        return None
    if port is not None:
        if not port.isdigit() or not 0 < int(port) < 65536:
            return None
        if ":" in host:
            host = "[%s]" % host
        # OpenSSH takes the URL form as one argument; this keeps the port without a second option.
        return "ssh://%s%s:%s" % (user + "@" if user else "", host, port)
    return (user + "@" if user else "") + host


class VaanamApp(Gtk.Application):
    """Gtk.Application that owns the single VaanamWindow."""

    def __init__(self, opts):
        super().__init__(
            application_id="net.hd.Vaanam",
            flags=Gio.ApplicationFlags.NON_UNIQUE,
        )
        self.opts = opts
        self.win = None
        self.exit_code = 0
        self._shot_id = 0

    def do_activate(self):
        GLib.set_prgname("vaanam")
        GLib.set_application_name("Vaanam")
        try:
            Gtk.Window.set_default_icon_name("vaanam")
        except Exception as exc:
            print("vaanam: %s" % exc, file=sys.stderr)

        settings = Gtk.Settings.get_default()
        if settings is not None:
            try:
                settings.set_property("gtk-application-prefer-dark-theme", True)
            except Exception as exc:
                print("vaanam: %s" % exc, file=sys.stderr)

        cfg = config.load()
        if self.opts.theme:
            # Override for this run only; never saved.
            cfg.set("theme", self.opts.theme, persist=False)

        try:
            self.win = VaanamWindow(self, cfg, self.opts)
        except Exception as exc:
            print("vaanam: could not create window: %s" % exc, file=sys.stderr)
            self.exit_code = 1
            self.quit()
            return

        self.win.present()

        if self.opts.screenshot:
            try:
                delay = max(0.0, float(self.opts.delay))
            except (TypeError, ValueError):
                delay = 3.0
            self._shot_id = GLib.timeout_add(int(delay * 1000), self._take_screenshot)

    def _take_screenshot(self):
        self._shot_id = 0
        path = self.opts.screenshot
        ok = False
        try:
            if self.win is not None:
                ok = bool(self.win.screenshot(path))
        except Exception as exc:
            print("vaanam: screenshot failed: %s" % exc, file=sys.stderr)
            ok = False
        if ok:
            print("screenshot saved: %s" % path)
            self.exit_code = 0
        else:
            print("vaanam: screenshot failed: %s" % path, file=sys.stderr)
            self.exit_code = 1
        self.quit()
        return False


def main(argv=None) -> int:
    parser = _build_parser()
    opts = parser.parse_args(argv)

    if opts.keys:
        try:
            from . import keymap
            print(keymap.as_text())
        except Exception as exc:
            print("vaanam: keys failed: %s" % exc, file=sys.stderr)
            return 1
        return 0

    if opts.doctor:
        try:
            from . import doctor
            return int(doctor.main())
        except Exception as exc:
            print("vaanam: doctor failed: %s" % exc, file=sys.stderr)
            return 1

    if opts.ssh is not None:
        target = _normalize_ssh_target(opts.ssh)
        if target is None:
            print("vaanam: bad ssh target", file=sys.stderr)
            return 2
        opts.ssh = target

    try:
        platform.mac_app_identity("Vaanam", platform.mac_icon_path())
    except Exception as exc:
        print("vaanam: app identity: %s" % exc, file=sys.stderr)

    app = VaanamApp(opts)
    try:
        GLib.unix_signal_add(GLib.PRIORITY_DEFAULT, signal.SIGINT, app.quit)
    except Exception as exc:
        print("vaanam: %s" % exc, file=sys.stderr)

    try:
        app.run([])
    except Exception as exc:
        print("vaanam: %s" % exc, file=sys.stderr)
        return 1
    return int(app.exit_code or 0)
