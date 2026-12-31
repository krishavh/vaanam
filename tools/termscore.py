"""Termscore: a repeatable score of how complete a terminal is.

Usage (inside a terminal):
    termscore.py [--json FILE] [--no-speed]
    termscore.py --paint
    termscore.py --catch [--focus] [--paste] [--mouse]
    termscore.py --echo FILE

Usage (outside a terminal):
    termscore.py --drive ADAPTER.json [--runs 3] [--out FILE] [--only inside,cells,facts,numbers]
    termscore.py --compare OLD.json NEW.json

Exit codes:
    0   the run was complete (failed rows are still a complete run)
    1   --compare: a row that passed does not pass any more
    2   no terminal, or it does not answer (or a bad command line)
    130 interrupted by the user
"""

import argparse
import os
import re
import select
import signal
import sys
import time

sys.dont_write_bytecode = True
_HERE = os.path.dirname(os.path.abspath(__file__))
_TOOLS = os.path.join(_HERE, "termscore")
if _TOOLS not in sys.path:
    sys.path.insert(0, _TOOLS)

import ts_tty
import ts_screen
import ts_codes
import ts_speed
import ts_report

_XTV = re.compile(rb"\x1bP>\|(.*?)\x1b\\", re.S)
_ANY = re.compile(rb"[\s\S]")


def _xtversion(t):
    """Ask ESC[>q; return the DCS >| text ST payload, or ''."""
    try:
        ans = t.ask(b"\x1b[>q", timeout=1.0)
    except Exception:
        return ""
    if not ans:
        return ""
    m = _XTV.search(ans)
    if not m:
        return ""
    try:
        return m.group(1).decode("utf-8", "replace").strip()
    except Exception:
        return ""


def _term_name(xt):
    """Terminal name: first word of the XTVERSION text, else TERM_PROGRAM, else TERM."""
    if xt:
        parts = xt.split()
        tok = parts[0] if parts else xt
        tok = tok.split("(")[0].strip()
        if tok:
            return tok
    tp = os.environ.get("TERM_PROGRAM", "")
    if tp:
        return tp
    return os.environ.get("TERM", "") or "unknown"


def _write_json(path, line):
    """Atomic write: FILE.tmp then rename to FILE."""
    tmp = path + ".tmp"
    try:
        with open(tmp, "w", encoding="utf-8") as fh:
            fh.write(line + "\n")
        os.replace(tmp, path)
    except OSError as e:
        print("termscore: cannot write %s: %s" % (path, e), file=sys.stderr)
        try:
            os.unlink(tmp)
        except OSError:
            pass


def _run_inside(args):
    """Measure the terminal we are running in. Returns the exit code."""
    rows = []
    numbers = {}
    size = (80, 24)
    term_name = ""
    term_version = ""
    try:
        with ts_tty.Tty() as t:
            if t.ask(b"", timeout=3.0) is None:
                if t.ask(b"", timeout=3.0) is None:
                    print("termscore: this terminal does not answer (ESC [ 5 n)",
                          file=sys.stderr)
                    return 2
            size = t.size()
            xt = _xtversion(t)
            term_version = xt
            term_name = _term_name(xt)
            rows.extend(ts_tty.run_checks(t, ts_screen.checks()))
            rows.extend(ts_screen.cell_checks(t))
            rows.extend(ts_tty.run_checks(t, ts_codes.checks()))
            if not args.no_speed:
                numbers = ts_speed.numbers(t)
    except OSError as e:
        print("termscore: no terminal: %s" % e, file=sys.stderr)
        return 2

    res = ts_report.result(term_name, term_version, size, rows, [], numbers, runs=1)
    line = ts_report.json_line(res)
    print(ts_report.table(res))
    print(line)
    if args.json:
        _write_json(args.json, line)
    return 0


def _paint():
    """Show the painted pages; next page at each key press."""
    try:
        with ts_tty.Tty() as t:
            W, H = t.size()
            for n in range(len(ts_screen.PAGES)):
                t.send(ts_screen.page_bytes(n, H))
                t.read_until(_ANY, timeout=60.0)
    except OSError as e:
        print("termscore: no terminal: %s" % e, file=sys.stderr)
        return 2
    return 0


def _catch(args):
    """Print what arrives from the terminal, one readable line per read."""
    winch = [False]

    def on_winch(signum, frame):
        winch[0] = True

    try:
        signal.signal(signal.SIGWINCH, on_winch)
    except (ValueError, OSError):
        pass

    try:
        with ts_tty.Tty() as t:
            W, H = t.size()
            sys.stdout.write("SIZE %d %d\r\n" % (W, H))
            sys.stdout.flush()
            modes = b""
            if args.focus:
                modes += b"\x1b[?1004h"
            if args.paste:
                modes += b"\x1b[?2004h"
            if args.mouse:
                modes += b"\x1b[?1000h\x1b[?1006h"
            if modes:
                t.send(modes)
            last = time.monotonic()
            try:
                while True:
                    if winch[0]:
                        winch[0] = False
                        W, H = t.size()
                        sys.stdout.write("SIZE %d %d\r\n" % (W, H))
                        sys.stdout.flush()
                    try:
                        r, _, _ = select.select([t.fd_in], [], [], 0.1)
                    except (OSError, ValueError):
                        break
                    if r:
                        try:
                            chunk = os.read(t.fd_in, 4096)
                        except (BlockingIOError, InterruptedError):
                            continue
                        except OSError:
                            break
                        if not chunk:
                            break
                        last = time.monotonic()
                        sys.stdout.write("GOT " + ts_tty.show(chunk) + "\r\n")
                        sys.stdout.flush()
                        if chunk == b"q":
                            break
                    if time.monotonic() - last > 120.0:
                        break
            finally:
                off = b""
                if args.focus:
                    off += b"\x1b[?1004l"
                if args.paste:
                    off += b"\x1b[?2004l"
                if args.mouse:
                    off += b"\x1b[?1000l\x1b[?1006l"
                if off:
                    try:
                        t.send(off)
                    except Exception:
                        pass
    except OSError as e:
        print("termscore: no terminal: %s" % e, file=sys.stderr)
        return 2
    return 0


def _echo(path):
    """Raw key loop: write one JSON line per key."""
    try:
        with ts_tty.Tty() as t:
            ts_speed.echo_loop(t, path)
    except OSError as e:
        print("termscore: no terminal: %s" % e, file=sys.stderr)
        return 2
    return 0


def _drive(args):
    """Outside part: start the terminal, prove facts, measure memory and start time."""
    import ts_drive
    only = None
    if args.only:
        only = [p.strip() for p in args.only.split(",") if p.strip()]
    return ts_drive.main(args.drive, args.runs, args.out, only)


def _compare(old_path, new_path):
    """What was won, what was lost. Exit 1 when a passing row does not pass any more."""
    import json
    try:
        with open(old_path, "r", encoding="utf-8") as fh:
            old = json.load(fh)
        with open(new_path, "r", encoding="utf-8") as fh:
            new = json.load(fh)
    except (OSError, ValueError) as e:
        print("termscore: cannot read: %s" % e, file=sys.stderr)
        return 2
    text, lost = ts_report.compare(old, new)
    print(text)
    return 1 if lost else 0


def _parser():
    p = argparse.ArgumentParser(
        prog="termscore.py",
        description="A repeatable score of how complete a terminal is.",
    )
    p.add_argument("--json", metavar="FILE",
                   help="write the JSON line to FILE (atomic)")
    p.add_argument("--no-speed", action="store_true",
                   help="skip the speed numbers")
    p.add_argument("--paint", action="store_true",
                   help="show the painted pages, one key per page")
    p.add_argument("--catch", action="store_true",
                   help="print what arrives from the terminal")
    p.add_argument("--focus", action="store_true",
                   help="with --catch: enable focus reporting")
    p.add_argument("--paste", action="store_true",
                   help="with --catch: enable bracketed paste")
    p.add_argument("--mouse", action="store_true",
                   help="with --catch: enable mouse reporting")
    p.add_argument("--echo", metavar="FILE",
                   help="write one JSON line per key to FILE")
    p.add_argument("--drive", metavar="ADAPTER.json",
                   help="outside: start the terminal and run all checks")
    p.add_argument("--runs", type=int, default=3,
                   help="with --drive: number of runs (default 3)")
    p.add_argument("--out", metavar="FILE",
                   help="with --drive: write the merged result to FILE")
    p.add_argument("--only", metavar="LIST",
                   help="with --drive: comma list of inside,cells,facts,numbers")
    p.add_argument("--compare", nargs=2, metavar=("OLD.json", "NEW.json"),
                   help="what was won, what was lost")
    return p


def main(argv=None):
    args = _parser().parse_args(argv)
    try:
        if args.compare:
            return _compare(args.compare[0], args.compare[1])
        if args.drive:
            return _drive(args)
        if args.paint:
            return _paint()
        if args.catch:
            return _catch(args)
        if args.echo:
            return _echo(args.echo)
        return _run_inside(args)
    except KeyboardInterrupt:
        return 130
    except BrokenPipeError:
        return 0
    except Exception as e:
        print("termscore: %s" % e, file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
