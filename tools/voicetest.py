#!/usr/bin/python3
"""Voice pipeline check without a microphone: piper speaks a sentence, Voice.transcribe_pcm hears it."""
import os, sys, tempfile
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__))); sys.path.insert(0, ROOT)
os.environ["XDG_CONFIG_HOME"] = tempfile.mkdtemp(prefix="vaanam-vt-")
import gi
from gi.repository import GLib
from vaanam import config, voice, intents
cfg = config.load(); cfg.set("voice.speak", False)
v = voice.Voice(cfg); print("available:", v.available())
sentences = sys.argv[1:] or ["ping nova one", "connect to orion", "switch to the ember theme", "show me the disk usage of this folder"]
loop = GLib.MainLoop(); states = []; out = []; fails = 0
v.connect("state", lambda _v, s: states.append(s))
def nxt():
    if not sentences: loop.quit(); return False
    s = sentences.pop(0)
    pcm, rate, width, ch = voice.wyoming_synthesize("127.0.0.1", 10200, s)
    out.append(s); v.transcribe_pcm(pcm, rate); return False
def on_t(_v, text):
    it = intents.parse(text, ["nova1", "nova2"], ["orion", "atlas"], ["aurora", "nebula", "horizon", "abyss", "ember", "void"])
    print("%r -> %r -> %s" % (out[-1], text, it)); GLib.idle_add(nxt)
def on_f(_v, msg):
    global fails; fails += 1; print("FAILED %r: %s" % (out[-1], msg)); GLib.idle_add(nxt)
v.connect("transcript", on_t); v.connect("failed", on_f)
GLib.idle_add(nxt); GLib.timeout_add(60000, loop.quit); loop.run()
print("states seen:", sorted(set(states)), "final:", v.state, "failures:", fails)
v.cancel(); sys.exit(fails)
