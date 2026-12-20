#!/usr/bin/python3
"""Scripted test of the 0.2 features in an isolated HOME: ssh palette, badge, clusters, voice intents, themes mode.
usage: tour2.py OUTDIR [--mic]"""
import os, sys, tempfile, argparse, socket, threading, json, shutil
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__))); sys.path.insert(0, ROOT)
OUT = os.path.abspath(sys.argv[1]); os.makedirs(OUT, exist_ok=True); MIC = "--mic" in sys.argv
REAL_HOME = os.path.expanduser("~")
H = tempfile.mkdtemp(prefix="vaanam-t2-"); os.makedirs(H + "/.ssh"); os.makedirs(H + "/.config/vaanam"); os.makedirs(H + "/work")
open(H + "/.ssh/config", "w").write("Host orion\n  HostName orion.example.org\n  User ops\nHost atlas\n  HostName 10.20.30.40\n  User root\n  Port 2222\nHost vega\n  HostName vega.example.org\nHost lyra-gpu\n  HostName lyra.example.org\n  User ml\n")
open(H + "/.bashrc", "w").write("PS1='\\[\\e[1;38;5;121m\\]vaanam\\[\\e[0m\\] \\[\\e[38;5;111m\\]\\W\\[\\e[0m\\] \\$ '\nalias ls='ls --color=auto'\n")
srv = socket.socket(); srv.bind(("127.0.0.1", 0)); srv.listen(16); PORT = srv.getsockname()[1]
def acc():
    while True:
        try: srv.accept()[0].close()
        except Exception: return
threading.Thread(target=acc, daemon=True).start()
dead = socket.socket(); dead.bind(("127.0.0.1", 0)); DPORT = dead.getsockname()[1]; dead.close()
ai_url = ""
try: ai_url = json.load(open(REAL_HOME + "/.config/vaanam/config.json")).get("ai", {}).get("base_url", "")
except Exception: pass
json.dump({"clusters": [{"name": "alpha1", "host": "127.0.0.1", "port": PORT}, {"name": "alpha2", "host": "127.0.0.1", "port": PORT}, {"name": "beta", "host": "127.0.0.1", "port": DPORT}],
           "clusters_interval": 3, "notify_after": 1, "ssh": {"command": "echo SSH-WOULD-RUN"}, "ai": {"base_url": ai_url}, "voice": {"speak": False}},
          open(H + "/.config/vaanam/config.json", "w"))
os.environ.update(HOME=H, XDG_CONFIG_HOME=H + "/.config", HISTFILE="/dev/null"); os.chdir(H + "/work")
import gi
gi.require_version("Gtk", "3.0"); gi.require_version("Gdk", "3.0")
from gi.repository import Gtk, Gdk, Gio, GLib
from vaanam import config, hosts, themes
from vaanam.window import VaanamWindow
from vaanam import voice as voicemod
opts = argparse.Namespace(theme="aurora", working_directory=H + "/work", execute=None, screenshot=None, delay=3.0, demo=False)
app = Gtk.Application(application_id="net.hd.VaanamT2", flags=Gio.ApplicationFlags.NON_UNIQUE)
results = []; S = {}
def check(name, cond, extra=""):
    results.append((name, bool(cond))); print(("PASS " if cond else "FAIL ") + name + (("  :: " + str(extra)[:260]) if not cond else ""), flush=True)
def key(win, keyval, state=0):
    seat = Gdk.Display.get_default().get_default_seat(); kb = seat.get_keyboard()
    for t in (Gdk.EventType.KEY_PRESS, Gdk.EventType.KEY_RELEASE):
        ev = Gdk.Event.new(t); ev.window = win.get_window(); ev.keyval = keyval; ev.state = state; ev.time = Gtk.get_current_event_time()
        ev.set_device(kb)
        try:
            km = Gdk.Keymap.get_for_display(Gdk.Display.get_default()); okk, keys = km.get_entries_for_keyval(keyval)
            if okk and keys: ev.hardware_keycode = keys[0].keycode
        except Exception: pass
        Gtk.main_do_event(ev)
def say(win, text):
    pcm, rate, width, ch = voicemod.wyoming_synthesize("127.0.0.1", 10200, text)
    if getattr(win, "voice", None) is None:
        from vaanam.voice import Voice
        win.toggle_voice(); win.voice.cancel()
        win.voice.connect("transcript", lambda _v, t: print("  heard: %r -> %s" % (t, __import__("vaanam.intents", fromlist=["x"]).parse(t, win.clusters.names(), [h.alias for h in hosts.load_hosts()], list(themes.ORDER))), flush=True))
        win.voice.connect("failed", lambda _v, m: print("  voice failed: %r" % m, flush=True))
    print("  say %r (state %s)" % (text, win.voice.state), flush=True)
    win.voice.transcribe_pcm(pcm, rate)
def activate(a):
    cfg = config.load(); win = VaanamWindow(app, cfg, opts); win.present(); S["win"] = win
    g = lambda: win._active_group(); pane = lambda: g().active
    if os.environ.get("ORBLOG"):
        import time as _t; t0 = _t.monotonic()
        for name in ("set_state", "set_text", "show_for", "hide", "show"):
            def mk(name=name, orig=getattr(win.orb, name)):
                def f(*a2):
                    print("    orb.%s%r at %.2f" % (name, a2, _t.monotonic() - t0), flush=True); return orig(*a2)
                return f
            setattr(win.orb, name, mk())
    shot = lambda n: (lambda: win.screenshot(OUT + "/" + n + ".png"))
    steps = []; step = lambda ms, fn: steps.append((ms, fn))
    def run(i=0):
        if i >= len(steps): app.quit(); return False
        ms, fn = steps[i]
        def go():
            try: fn()
            except Exception as exc:
                import traceback; traceback.print_exc(limit=4); check("step %d crashed: %s" % (i, exc), False)
            run(i + 1); return False
        GLib.timeout_add(ms, go); return False
    # --- ssh palette
    step(2500, lambda: pane().feed_text("ls -la ~ | head -4\n"))
    step(600, lambda: win.open_ssh())
    step(700, lambda: (check("ssh palette opens", win.palette.is_open() and getattr(win.palette, "_mode", "ssh") == "ssh", getattr(win.palette, "_mode", None)), win.screenshot(OUT + "/1-ssh.png")))
    step(200, lambda: [e.set_text("ori") for e in [win.get_focus()] if isinstance(e, Gtk.Entry)] or check("palette entry has focus", False, win.get_focus()))
    step(600, shot("2-ssh-filter"))
    step(100, lambda: key(win, Gdk.KEY_Return))
    step(1500, lambda: (check("ssh opens a new tab", win.topbar.count() == 2, win.topbar.count()),
                        check("ssh command typed in the new tab", "SSH-WOULD-RUN orion" in pane().get_recent_text(20), pane().get_recent_text(20)),
                        check("recent host remembered", hosts.recent_aliases()[:1] == ["orion"], hosts.recent_aliases()),
                        check("palette closed after connect", not win.palette.is_open())))
    # --- free target + split
    step(200, lambda: win._ssh_connect("atlas", "split"))
    step(1500, lambda: (check("ssh split makes a second pane", len(g().panes()) == 2, len(g().panes())),
                        check("ssh command typed in the split", any("SSH-WOULD-RUN atlas" in p.get_recent_text(20) for p in g().panes()), [p.get_recent_text(20)[-80:] for p in g().panes()]),
                        check("the new split pane is active", "SSH-WOULD-RUN atlas" in pane().get_recent_text(20), g().panes().index(pane()))))
    # --- remote badge (a process named ssh in the foreground)
    step(200, lambda: pane().feed_text("clear; (exec -a ssh perl -e 'sleep 7' ops@orion)\n"))
    step(2600, lambda: (check("badge shows the ssh target", "ops@orion" in "".join(l.get_text() for l in S_labels(pane()) if l.get_visible()), [l.get_text() for l in S_labels(pane())]),
                        win.screenshot(OUT + "/3-badge.png")))
    step(6500, lambda: check("badge hides when ssh ends", not any("orion" in l.get_text() and l.get_visible() for l in S_labels(pane())), [(l.get_text(), l.get_visible()) for l in S_labels(pane())]))
    # --- clusters
    step(200, lambda: win.ping_clusters())
    step(2200, lambda: (check("cluster snapshot", {s["name"]: s["ok"] for s in win.clusters.snapshot()} == {"alpha1": True, "alpha2": True, "beta": False}, win.clusters.snapshot()),
                        win.screenshot(OUT + "/4-clusters.png")))
    # --- voice intents through the real STT (piper speaks, whisper hears)
    step(1500, lambda: say(win, "ping alpha one"))
    step(1200, shot("5-voice-thinking"))
    step(1000, lambda: (check("voice transcript shown in the orb", win.orb.get_visible(), win.orb.get_visible()), win.screenshot(OUT + "/6-voice-ping.png")))
    step(2500, lambda: win.palette.close() if win.palette.is_open() else None)
    step(1500, lambda: say(win, "switch to the nebula theme"))
    step(4500, lambda: (check("voice: theme switched", win._theme.name == "nebula", win._theme.name), win.screenshot(OUT + "/7-voice-theme.png")))
    step(300, lambda: S.__setitem__("n", len(g().panes())) or say(win, "new tab"))
    step(4500, lambda: check("voice: new tab", win.topbar.count() == 3, win.topbar.count()))
    step(300, lambda: say(win, "connect to lyra gpu"))
    step(5000, lambda: check("voice: ssh to lyra-gpu", win.topbar.count() == 4 and "SSH-WOULD-RUN lyra-gpu" in pane().get_recent_text(20), (win.topbar.count(), pane().get_recent_text(20)[-200:])))
    if ai_url:
        step(300, lambda: say(win, "show the five largest files in this folder"))
        step(9000, lambda: (check("voice: free question opens the AI palette", win.palette.is_open(), win.palette.is_open()), win.screenshot(OUT + "/8-voice-ask.png")))
        step(200, lambda: win.palette.close())
    # --- 0.2 batch 2: cwd inherit, command-finished pulse, HUD click, sky theme
    def cwd_step():
        os.makedirs(H + "/work/deep/dir", exist_ok=True); pane().feed_text("cd " + H + "/work/deep/dir && clear\n")
    step(300, cwd_step)
    step(900, lambda: (S.__setitem__("tabs", win.topbar.count()), win.new_tab()))
    step(1200, lambda: check("new tab opens in the folder of the current pane", (pane().get_cwd() or "").endswith("/work/deep/dir"), pane().get_cwd()))
    pulses = []
    def bg_cmd():
        orig = win.topbar.pulse; win.topbar.pulse = lambda i: (pulses.append(i), orig(i))[1]
        pane().feed_text("sleep 2.5; echo finished-in-background\n"); S["bgtab"] = win.topbar.count() - 1
    step(300, bg_cmd)
    step(1300, lambda: win.topbar.emit("tab-selected", 0))
    step(4200, lambda: check("a command that ends in a background tab pulses its tab", S["bgtab"] in pulses, (pulses, S["bgtab"])))
    step(200, lambda: (S.__setitem__("tabs", win.topbar.count()), win.hud.emit("cluster-activated", "alpha2")))
    step(1500, lambda: check("HUD cluster click opens an ssh tab", win.topbar.count() == S["tabs"] + 1 and "SSH-WOULD-RUN alpha2" in pane().get_recent_text(20), (win.topbar.count(), pane().get_recent_text(20)[-120:])))
    step(300, lambda: win.run_intent({"intent": "theme", "target": "sky"}))
    step(1500, lambda: (check("sky theme applies", win._theme.name == "sky", win._theme.name), win.bg.set_daytime(0.76)))
    step(1200, shot("11-sky-sunset"))
    step(200, lambda: win.bg.set_daytime(0.02))
    step(1000, shot("12-sky-night"))
    step(200, lambda: (win.bg.set_daytime(None), win.run_intent({"intent": "theme", "target": "nebula"})))
    step(1200, lambda: None)
    # --- 0.2 batch 3: broadcast, cluster grid, smart titles, status
    step(300, lambda: (S.__setitem__("tabs", win.topbar.count()), win.open_all_clusters()))
    step(2200, lambda: (check("cluster grid: new tab with one pane per cluster", win.topbar.count() == S["tabs"] + 1 and len(g().panes()) == 3, (win.topbar.count(), len(g().panes()))),
                        check("cluster grid: every pane got its ssh line", sorted(n for n in ("alpha1", "alpha2", "beta") if any(("SSH-WOULD-RUN " + n) in p.get_recent_text(20) for p in g().panes())) == ["alpha1", "alpha2", "beta"], [p.get_recent_text(20)[-60:] for p in g().panes()])))
    step(300, lambda: win.toggle_broadcast())
    step(500, lambda: check("broadcast on", g().broadcast is True, g().broadcast))
    def bc_type():
        seat = Gdk.Display.get_default().get_default_seat(); g().active.focus()
        for ch in "echo bc-$((6*7))":
            key(win, Gdk.unicode_to_keyval(ord(ch)))
        key(win, Gdk.KEY_Return)
    step(500, bc_type)
    step(1500, lambda: (check("broadcast: typed once, ran in all panes", all("bc-42" in p.get_recent_text(20) for p in g().panes()), [p.get_recent_text(20)[-50:] for p in g().panes()]),
                        win.screenshot(OUT + "/13-broadcast.png")))
    step(300, lambda: win.toggle_broadcast())
    step(1500, lambda: check("broadcast off", g().broadcast is False))
    step(100, lambda: check("smart tab title shows panes", "3" in (win._tab_title(g()) or ""), win._tab_title(g())))
    step(300, lambda: win.run_intent({"intent": "action", "id": "status"}))
    step(1200, shot("14-status"))
    # --- actions palette: typed filter + Enter
    step(400, lambda: (S.__setitem__("np", len(g().panes())), win.open_palette("actions")))
    step(500, lambda: [e.set_text("split d") for e in [win.get_focus()] if isinstance(e, Gtk.Entry)] or check("actions palette entry has focus", False, win.get_focus()))
    step(500, lambda: print("  rows:", [l.get_text() for l in S_labels(win.palette) if l.get_visible() and l.get_text()][:8], flush=True))
    step(100, lambda: key(win, Gdk.KEY_Return))
    step(800, lambda: check("actions palette: 'split d' + Enter splits down", len(g().panes()) == S["np"] + 1 and not win.palette.is_open(), (len(g().panes()), S["np"], win.palette.is_open())))
    # --- themes mode with live preview
    step(500, lambda: win.run_intent({"intent": "action", "id": "themes"}))
    step(800, lambda: check("themes palette opens", win.palette.is_open()))
    step(200, lambda: (key(win, Gdk.KEY_Down), key(win, Gdk.KEY_Down)))
    step(1600, lambda: (S.__setitem__("prev", win._theme.name), win.screenshot(OUT + "/9-themes.png")))
    step(200, lambda: key(win, Gdk.KEY_Escape))
    step(1500, lambda: check("themes: Esc restores the theme", win._theme.name == "nebula" and not win.palette.is_open(), (win._theme.name, S.get("prev"))))
    # --- zen + topbar icons
    step(300, lambda: win.topbar.emit("action", "ssh"))
    step(700, lambda: (check("top bar ssh button opens the picker", win.palette.is_open()), win.palette.close()))
    if MIC:
        step(500, lambda: win.toggle_voice())
        step(1800, lambda: (check("mic: listening state", win.voice.state == "listening", win.voice.state), win.screenshot(OUT + "/10-mic.png")))
        step(200, lambda: (key(win, Gdk.KEY_Escape), None))
        step(700, lambda: check("mic: Esc cancels", win.voice.state == "idle", win.voice.state))
    # --- close guard (specs/close-guard.md)
    step(300, lambda: (S.__setitem__("tabs", win.topbar.count()), win.new_tab()))
    step(1500, lambda: (g().active.focus(), [key(win, Gdk.unicode_to_keyval(ord(ch))) for ch in "sleep 30"], key(win, Gdk.KEY_Return)))
    step(700, lambda: (win._close_pane(),
                       check("close guard: first press keeps the tab", win.topbar.count() == S["tabs"] + 1, win.topbar.count()),
                       check("close guard: toast asks to press again", "PRESS AGAIN TO CLOSE" in win.toast_label.get_text(), win.toast_label.get_text())))
    step(300, lambda: (win._close_pane(),
                       check("close guard: second press closes", win.topbar.count() == S["tabs"], win.topbar.count())))
    step(300, lambda: (S.__setitem__("tabs2", win.topbar.count()), win.new_tab()))
    step(1500, lambda: (win._close_pane(),
                        check("close guard: idle shell closes at once", win.topbar.count() == S["tabs2"], win.topbar.count())))
    step(800, lambda: None)
    run()
def S_labels(widget):
    out = []
    def walk(w):
        if isinstance(w, Gtk.Label): out.append(w)
        if isinstance(w, Gtk.Container): w.forall(walk)
    walk(widget); return out
app.connect("activate", activate); app.run([])
bad = [n for n, okk in results if not okk]
print("RESULT %d of %d passed" % (len(results) - len(bad), len(results)), bad)
shutil.rmtree(H, ignore_errors=True)
