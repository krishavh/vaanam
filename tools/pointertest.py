#!/usr/bin/python3
# Real pointer/keyboard test for vaanam-rs against a private headless Wayland screen.
import os, subprocess, sys, tempfile, time

if len(sys.argv) >= 3 and sys.argv[1] == '--read':
    # Helper mode: read the primary selection into a file and exit.
    import gi
    gi.require_version('Gtk', '4.0')
    from gi.repository import Gtk, Gdk, GLib
    Gtk.init()
    w = Gtk.Window()
    w.set_default_size(300, 200)
    w.present()
    c = GLib.MainContext.default()
    def spin(s):
        e = time.time() + s
        while time.time() < e:
            while c.pending():
                c.iteration(False)
            time.sleep(.01)
    spin(2)
    out = []
    def cb(o, r):
        try:
            out.append(o.read_text_finish(r))
        except Exception as e:
            out.append('ERR ' + str(e))
    Gdk.Display.get_default().get_primary_clipboard().read_text_async(None, cb)
    e = time.time() + 4
    while not out and time.time() < e:
        spin(.05)
    open(sys.argv[2], 'w').write(out[0] if out else 'NOTHING')
    sys.exit(0)

if len(sys.argv) != 2:
    print('usage: /usr/bin/python3 tools/pointertest.py PATH_OF_vaanam-rs', flush=True)
    sys.exit(2)
if not os.environ.get('WAYLAND_DISPLAY', '').startswith('vaanam-test'):
    print('refusing: WAYLAND_DISPLAY must start with vaanam-test', flush=True)
    sys.exit(2)

import gi
gi.require_version('Gio', '2.0')
from gi.repository import Gio, GLib

B = sys.argv[1]
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), 'termscore'))
import ts_pipe
ts_pipe.need()
bus = Gio.bus_get_sync(Gio.BusType.SESSION, None)
RD = 'org.gnome.Mutter.RemoteDesktop'
SC = 'org.gnome.Mutter.ScreenCast'

def call(n, p, i, m, a=None, r=None):
    return bus.call_sync(n, p, i, m, a, GLib.VariantType.new(r) if r else None, 0, -1, None)

ses = call(RD, '/org/gnome/Mutter/RemoteDesktop', RD, 'CreateSession', None, '(o)').unpack()[0]
sid = call(RD, ses, 'org.freedesktop.DBus.Properties', 'Get',
           GLib.Variant('(ss)', (RD + '.Session', 'SessionId')), '(v)').unpack()[0]
sc = call(SC, '/org/gnome/Mutter/ScreenCast', SC, 'CreateSession',
          GLib.Variant('(a{sv})', ({'remote-desktop-session-id': GLib.Variant('s', sid)},)), '(o)').unpack()[0]
stream = call(SC, sc, SC + '.Session', 'RecordMonitor',
              GLib.Variant('(sa{sv})', ('Meta-0', {})), '(o)').unpack()[0]
call(RD, ses, RD + '.Session', 'Start')

def k(sym, down):
    call(RD, ses, RD + '.Session', 'NotifyKeyboardKeysym', GLib.Variant('(ub)', (sym, down)))
    time.sleep(.012)

C, S, A = 0xffe3, 0xffe1, 0xffe9

def tap(sym, *mods):
    for m in mods:
        k(m, True)
    k(sym, True)
    k(sym, False)
    for m in reversed(mods):
        k(m, False)
    time.sleep(.03)

def typ(t):
    for ch in t:
        tap(0xff0d if ch == '\n' else 0xff1b if ch == '\x1b' else ord(ch))

def move(x, y):
    call(RD, ses, RD + '.Session', 'NotifyPointerMotionAbsolute',
         GLib.Variant('(sdd)', (stream, float(x), float(y))))
    time.sleep(.03)

def btn(d):
    call(RD, ses, RD + '.Session', 'NotifyPointerButton', GLib.Variant('(ib)', (272, d)))
    time.sleep(.03)

def btn2(d, b=274):
    call(RD, ses, RD + '.Session', 'NotifyPointerButton', GLib.Variant('(ib)', (b, d)))
    time.sleep(.03)

def at(row, col):
    return (int(os.environ.get('X0', '25')) + col * 10 + 5,
            int(os.environ.get('Y0', '83')) + row * 23)

tap(0xff1b)
tap(0xff1b)
time.sleep(.5)

T = tempfile.mkdtemp()
p = None
okc = 0
failc = 0

def ok(n, c, d=''):
    global okc, failc
    if c:
        okc += 1
    else:
        failc += 1
    print('REAL', n, 'ok' if c else 'FAIL', d, flush=True)

def rd(n):
    try:
        return open(T + '/' + n).read()
    except Exception as e:
        return repr(e)

def mid(n):
    subprocess.run(['/usr/bin/python3', os.path.abspath(__file__), '--read', T + '/' + n],
                   env=dict(os.environ, HOME=T), timeout=20)
    time.sleep(1)

def cdrag(r1, c1, r2, c2, mods):
    x, y = at(r1, c1)
    x2, y2 = at(r2, c2)
    for m in mods:
        k(m, True)
    time.sleep(.4)
    move(x - 4, y)
    btn(True)
    move(x + 3, y + 8)
    move((x + x2) / 2, (y + y2) / 2)
    move(x2, y2)
    move(x2 + 4, y2)
    time.sleep(.1)
    btn(False)
    time.sleep(.1)
    for m in reversed(mods):
        k(m, False)
    time.sleep(.3)

try:
    os.makedirs(T + '/a')
    open(T + '/.bashrc', 'w').write('PS1="$ "\n')
    open(T + '/show', 'w').write(
        'see https://a.example/c?x=1&y=2, end\n'
        'in /usr/share/doc/base-files, here\n'
        'ab12\ncd34\nef56\n')
    env = dict(os.environ, HOME=T, VAANAM_CONFIG_DIR=T, XDG_DATA_HOME=T + '/data',
               VAANAM_ANCHOR_DIR=T + '/a', SHELL='/bin/bash')
    p = subprocess.Popen([B, '--theme', 'aurora'], env=env, cwd=T,
                         stdout=open(T + '/log', 'w'), stderr=subprocess.STDOUT)
    time.sleep(6)
    tap(0xffc8)
    time.sleep(3)
    move(500, 500)
    btn(True)
    move(520, 520)
    btn(False)
    time.sleep(.5)

    base = 1
    typ('clear\n')
    time.sleep(.4)
    typ('cat show\n')
    time.sleep(.8)
    cdrag(base + 2, 2, base + 4, 3, [])  # harmless first drag
    mid('m0')
    m0 = rd('m0')
    ok('plain-primary', 'cd34' in m0.split('\n'), repr(m0))

    typ('clear\n')
    time.sleep(.4)
    typ('cat show\n')
    time.sleep(.6)
    cdrag(base + 2, 2, base + 4, 3, [C])
    mid('m1')
    m1 = rd('m1')
    ok('block-primary', m1.rstrip('\n') == '12\n34\n56', repr(m1))

    typ('clear\n')
    time.sleep(.3)
    open(T + '/mouse.py', 'w').write(
        "import sys,os,tty,termios,select\n"
        "old=termios.tcgetattr(0)\n"
        "tty.setraw(0)\n"
        "sys.stdout.write('\\x1b[?1003h\\x1b[?1006hREADY\\r\\n'); sys.stdout.flush()\n"
        "b=b''\n"
        "while b'q' not in b:\n"
        "    b+=os.read(0,999)\n"
        "    open('ev','wb').write(b)\n"
        "sys.stdout.write('\\x1b[?1003l\\x1b[?1006l'); sys.stdout.flush()\n"
        "termios.tcsetattr(0,0,old)\n")
    typ('/usr/bin/python3 mouse.py\n')
    time.sleep(1)
    move(*at(5, 5))
    btn(True)
    btn(False)
    time.sleep(.3)
    n1 = len(rd('ev'))
    ok('mouse-outside', n1 > 5, str(n1))

    tap(ord('c'), C, A)
    time.sleep(.5)
    move(*at(6, 9))
    btn(True)
    move(*at(7, 12))
    btn(False)
    time.sleep(.1)
    btn2(True)
    btn2(False)
    btn2(True, 273)
    btn2(False, 273)
    for q in range(3):
        call(RD, ses, RD + '.Session', 'NotifyPointerAxisDiscrete', GLib.Variant('(ui)', (0, -1)))
        time.sleep(.1)
    time.sleep(.3)
    n2 = len(rd('ev'))
    ok('mouse-in-copy', n2 == n1, f'{n1} {n2} ' + repr(rd('ev')[n1:n1 + 80]))

    typ('\x1b')
    time.sleep(.3)
    move(*at(8, 9))
    btn(True)
    btn(False)
    time.sleep(.3)
    n3 = len(rd('ev'))
    ok('mouse-after', n3 > n2, f'{n3}')
    typ('q')
    time.sleep(.3)
finally:
    if p is not None:
        try:
            p.terminate()
            p.wait(5)
        except Exception as e:
            print('cleanup:', e, file=sys.stderr, flush=True)
    import shutil
    shutil.rmtree(T, ignore_errors=True)

print('RESULT ok=%d failed=%d' % (okc, failc), flush=True)
sys.exit(1 if failc else 0)
