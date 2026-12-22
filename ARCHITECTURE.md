# Vaanam: architecture contract

Vaanam ("sky" in Tamil) is a terminal emulator for Linux whose whole window is a living, GPU-drawn sky.
A real VTE terminal sits on frosted glass above an animated shader. The backdrop reacts to typing, output
and the bell. A HUD shows the machine and the local AI cluster. A command palette asks the local model
for shell commands. The look must be premium: dark, deep, calm, cinematic. Nothing may look like a stock
GTK app.

## Platform (fixed, do not change)
- Run with `/usr/bin/python3 -m vaanam` (Python 3.14). PyGObject. `gi.require_version`: Gtk 3.0, Gdk 3.0,
  Vte 2.91, Pango 1.0, GdkPixbuf 2.0. cairo (pycairo). NO PangoCairo. NO pip packages, NO PyOpenGL, NO psutil.
- GTK 3.24 on Wayland (GNOME). VTE 0.84. GPU: Intel Iris Xe (keep shaders cheap). Screen 1920x1080, scale 1.
- OpenGL only through `vaanam/gl.py` (ctypes over libepoxy.so.0).
- IMPORTANT: `python3-gi-cairo` is NOT installed. So: NEVER `widget.connect("draw", ...)`, NEVER import or use
  `PangoCairo`, NEVER call `widget.draw(cr)` or any gi function that takes or returns a cairo context or surface
  (`Gdk.cairo_*`, `Gtk.render_*`, `Gdk.cairo_set_source_rgba`, `Gdk.cairo_set_source_pixbuf`). Use
  `vaanam/cairoshim.py` instead (it exists already):
  ```python
  from . import cairoshim
  cairoshim.connect_draw(widget, handler)   # handler(widget, cr) -> bool ; cr is a normal pycairo cairo.Context
  cairoshim.show_layout(cr, layout)         # draws a Pango layout at the current point (cr.move_to first)
  cairoshim.update_layout(cr, layout)
  cairoshim.draw_widget(widget, cr)         # draws a widget tree into a pycairo context (screenshots)
  ```
  Create Pango layouts WITHOUT cairo: `layout = widget.create_pango_layout(text)`, then
  `layout.set_font_description(Pango.FontDescription.from_string("Ubuntu Sans 10"))`, `layout.get_pixel_size()`,
  `layout.set_width(px * Pango.SCALE)`, `layout.set_ellipsize(Pango.EllipsizeMode.END)`. Set colors with plain
  pycairo: `cr.set_source_rgba(r, g, b, a)`. All pycairo drawing calls (arc, curve_to, gradients, fill, stroke)
  work normally.
- PyGObject gotcha: `widget.translate_coordinates(dest, x, y)` returns `(dest_x, dest_y)` or `None` (the
  boolean is stripped), NOT a 3-tuple. `Gtk.Widget.get_allocation()` gives x, y, width, height relative to
  the parent window.
- Files are ASCII. 4-space indent. Every module starts with a short docstring.

## Layout
```
vaanam/__init__.py     __version__ = "0.1.0"
vaanam/__main__.py     from .app import main; raise SystemExit(main())
vaanam/app.py          Gtk.Application, CLI
vaanam/config.py       JSON config
vaanam/themes.py       themes (colors + shader)
vaanam/gl.py           ctypes OpenGL via libepoxy
vaanam/cairoshim.py    GTK <-> pycairo bridge (exists; see Platform)
vaanam/shaderbg.py     ShaderBackground(Gtk.GLArea)
vaanam/shaders/        post.frag + one scene file per backdrop: aurora, nebula, horizon, abyss, ember, void
vaanam/terminal.py     TerminalPane (one VTE terminal)
vaanam/panes.py        PaneGroup (split tree of TerminalPane; one per tab)
vaanam/topbar.py       TopBar (tabs + window buttons, custom drawn)
vaanam/sysmon.py       SysMon (/proc sampler), SparksMon (cluster /health poller)
vaanam/hud.py          Hud (cairo-drawn side panel)
vaanam/ai.py           AIClient (OpenAI-compatible streaming, threads)
vaanam/palette.py      CommandPalette (actions + AI command + explain)
vaanam/window.py       VaanamWindow (puts it all together)
vaanam/style.css       GTK CSS
```

## Window structure
`VaanamWindow(Gtk.ApplicationWindow)`: RGBA visual, app-paintable, a hidden empty titlebar widget
(`set_titlebar(Gtk.Box())`, so the window keeps client-side shadows and resize edges but ALL pixels are ours).
Child = `Gtk.Overlay`:
- base child: `ShaderBackground` (fills the window; it also draws the frosted glass, rounded window corners)
- overlay 1: `Gtk.Box` vertical: `TopBar` (height 44), then a horizontal box: `Gtk.Stack` of `PaneGroup`
  (one per tab, hexpand) + `Gtk.Revealer` holding `Hud` (width 264). Margins 10 px around the content, 10 px gaps.
- overlay 2: `CommandPalette` (halign CENTER, valign START, margin-top 90, width 680)
- overlay 3: a small toast label (theme name etc.), bottom center
All GTK widget backgrounds are transparent: the glass look comes from the shader, which gets the widget
rectangles through `ShaderBackground.set_glass_rects`.

## vaanam/config.py
```python
DEFAULTS: dict   # see keys below
class Config:
    path: str                      # ~/.config/vaanam/config.json
    data: dict
    def get(self, key: str, default=None)   # dotted keys: "ai.base_url"
    def set(self, key: str, value) -> None  # dotted keys; does not save
    def save(self) -> None                  # atomic write, never raises
def load() -> Config                        # defaults deep-merged with the file; a bad file is ignored
```
Keys and defaults: `theme` "aurora"; `font` "Ubuntu Mono 13"; `font_scale` 1.0; `fps` 30; `render_scale` 0.5;
`dim` None (None = the theme's value); `opacity` 1.0; `hud` True; `reactive` True; `scrollback` 20000;
`shell` None (None = $SHELL or /bin/bash); `cursor_shape` "ibeam" (block|ibeam|underline); `cursor_blink` True;
`window.width` 1320; `window.height` 820; `ai.enabled` True; `ai.base_url` "";
`ai.model` "" ("" = first id from GET {base_url}/models); `ai.api_key` ""; `ai.health_url` "";
`ai.monitor` True. (The old `sparks.*` keys are still read and mapped to `ai.*`.)

## vaanam/themes.py
```python
@dataclass(frozen=True)
class Theme:
    name: str            # key, e.g. "aurora"
    label: str           # shown to the user, e.g. "Aurora"
    shader: str          # scene file stem in vaanam/shaders, e.g. "aurora"
    c1: tuple; c2: tuple; c3: tuple; bg: tuple   # shader colors, each (r, g, b) floats 0..1
    fg: str; cursor: str; accent: str            # "#rrggbb"
    palette: tuple       # 16 "#rrggbb" strings (ANSI 0-15)
    dim: float           # 0..1 how much the backdrop is darkened under everything (bigger = darker)
    glass: float         # 0..1 darkness of frosted glass panels
THEMES: dict[str, Theme]; ORDER: list[str]       # ORDER = ["aurora", "nebula", "horizon", "abyss", "ember", "void"]
def get(name: str) -> Theme                      # unknown name -> THEMES["aurora"]
def next_name(name: str, delta: int = 1) -> str
def hex_to_rgb(h: str) -> tuple                  # "#rrggbb" -> (r, g, b) floats 0..1
def rgba(h: str, alpha: float = 1.0)             # -> Gdk.RGBA
```

## vaanam/gl.py
Minimal OpenGL 3.3 core / GLES 3.0 binding. libepoxy exports every GL function as a global function-POINTER
variable named `epoxy_<name>` (for example `epoxy_glCreateShader`). Load like this, lazily, on first call
(the GL context must be current first):
```python
_lib = ctypes.CDLL("libepoxy.so.0")
addr = ctypes.c_void_p.in_dll(_lib, "epoxy_glCreateShader").value
fn = ctypes.CFUNCTYPE(ctypes.c_uint, ctypes.c_uint)(addr)
```
Public API (module-level functions with the plain GL names and Pythonic helpers; constants as module ints):
`glCreateShader glShaderSource(shader, source_str) glCompileShader glGetShaderiv(shader, pname)->int
glGetShaderInfoLog(shader)->str glCreateProgram glAttachShader glLinkProgram glGetProgramiv(program, pname)->int
glGetProgramInfoLog(program)->str glUseProgram glDeleteShader glDeleteProgram glGetUniformLocation(program, name_str)->int
glUniform1f glUniform2f glUniform3f glUniform4f glUniform1i glUniform4fv(loc, count, flat_float_list)
glGenVertexArrays()->int glBindVertexArray glDeleteVertexArrays(id) glDrawArrays glViewport glClearColor glClear
glGenFramebuffers()->int glBindFramebuffer glDeleteFramebuffers(id) glCheckFramebufferStatus glFramebufferTexture2D
glGenTextures()->int glBindTexture glDeleteTextures(id) glTexImage2D(target, level, internalformat, w, h, border, format, type, None)
glTexParameteri glActiveTexture glGetIntegerv(pname)->int glEnable glDisable glBlendFunc glGetError()->int
glGetString(name)->str`
Helpers: `compile_program(vertex_src: str, fragment_src: str) -> int` (raises `GLError(str)` with the info log),
`class GLError(Exception)`. Constants needed: GL_VERTEX_SHADER, GL_FRAGMENT_SHADER, GL_COMPILE_STATUS,
GL_LINK_STATUS, GL_TRIANGLES, GL_COLOR_BUFFER_BIT, GL_FRAMEBUFFER, GL_DRAW_FRAMEBUFFER, GL_READ_FRAMEBUFFER,
GL_FRAMEBUFFER_BINDING, GL_DRAW_FRAMEBUFFER_BINDING, GL_COLOR_ATTACHMENT0, GL_FRAMEBUFFER_COMPLETE, GL_TEXTURE_2D,
GL_TEXTURE0, GL_RGBA, GL_RGBA8, GL_RGBA16F, GL_UNSIGNED_BYTE, GL_FLOAT, GL_HALF_FLOAT, GL_LINEAR, GL_NEAREST,
GL_CLAMP_TO_EDGE, GL_TEXTURE_MIN_FILTER, GL_TEXTURE_MAG_FILTER, GL_TEXTURE_WRAP_S, GL_TEXTURE_WRAP_T, GL_BLEND,
GL_DEPTH_TEST, GL_SCISSOR_TEST, GL_VERSION, GL_RENDERER, GL_SHADING_LANGUAGE_VERSION, GL_NO_ERROR, GL_VIEWPORT.

## vaanam/shaderbg.py
```python
class ShaderBackground(Gtk.GLArea):
    frame_ms: float                                   # last render time, for diagnostics
    def __init__(self, shader_dir: str)
    def set_theme(self, theme, animate: bool = True)  # scene + colors + dim + glass; 0.5 s fade through black when animate
    def add_energy(self, amount: float)               # 0..1 impulses; decays by itself (half-life about 1.2 s)
    def ripple(self, x: float, y: float, strength: float = 1.0)   # normalized 0..1, origin TOP-left
    def set_cursor(self, x: float, y: float, visible: bool = True) # normalized, origin TOP-left; smoothed inside
    def set_glass_rects(self, rects)                  # list of (x, y, w, h, radius, strength) in widget px, origin TOP-left, at most 6
    def set_corner_radius(self, px: float)            # window corner rounding (0 when maximized/fullscreen)
    def set_opacity(self, alpha: float)               # window backdrop alpha 0.3..1
    def set_dim(self, dim)                            # None = theme value
    def set_fps(self, fps: int)
    def set_render_scale(self, scale: float)          # 0.25..1; scene is drawn to an offscreen texture at this scale
    def set_paused(self, paused: bool)                # paused = 2 fps
    def play_intro(self)                              # 1.6 s opening animation
```
Two passes. Pass 1 "scene": the theme's scene shader draws into an offscreen RGBA16F (fallback RGBA8) texture of
size `widget_px * render_scale`. Pass 2 "post" (`shaders/post.frag`) draws to the GLArea's framebuffer at full
size: upscales the scene, applies dim, frosted-glass rectangles (blur of the scene + dark tint + thin light edge),
the cursor glow, ripples, vignette, film grain / dither, intro and fade, rounded window corners with alpha.
The GLArea has `set_has_alpha(True)`. IMPORTANT: GTK binds its own framebuffer before the `render` signal;
read it with `glGetIntegerv(GL_DRAW_FRAMEBUFFER_BINDING)` at the start of `render` and bind it again for pass 2.
Output of pass 2 is PREMULTIPLIED alpha.

### Shader file format
Scene and post files hold GLSL WITHOUT a `#version` line and WITHOUT uniform declarations. `shaderbg.py` builds
the final source as: header + uniform block + file text. Header: desktop GL `#version 330 core`; GLES
(`self.get_context().get_use_es()`) `#version 300 es` + `precision highp float; precision highp int;`.
Every fragment file writes `out vec4 fragColor;` itself? NO: the uniform block declares `out vec4 fragColor;`.
Vertex shader: one full-screen triangle from `gl_VertexID` (no vertex buffers; a VAO must still be bound).

Uniform block for SCENE files (declared by shaderbg.py, do not redeclare):
```glsl
uniform float u_time;      // seconds, wraps never
uniform vec2  u_res;       // render target size in px
uniform float u_energy;    // 0..1 smoothed activity (typing/output)
uniform vec3  u_c1;        // theme colors
uniform vec3  u_c2;
uniform vec3  u_c3;
uniform vec3  u_bg;        // deep background color
uniform vec2  u_cursor;    // text cursor, normalized, origin BOTTOM-left (GL convention)
uniform float u_seed;      // random per program start
out vec4 fragColor;
```
A scene file defines `void main()` and writes `fragColor = vec4(color, 1.0)` in linear-ish display colors
(no tone mapping later, keep values 0..1, the scene should already be dark and rich: average luminance under 0.25).

Uniform block for post.frag:
```glsl
uniform sampler2D u_scene; // pass 1 result
uniform vec2  u_res;       // full framebuffer size in px
uniform float u_time;
uniform float u_dim;       // 0..1
uniform float u_fade;      // 1 = normal, 0 = black (theme switch)
uniform float u_intro;     // 0..1 progress of the opening animation (1 = done)
uniform float u_opacity;   // backdrop alpha
uniform float u_corner;    // window corner radius px
uniform float u_energy;
uniform vec3  u_accent;    // theme accent color
uniform vec3  u_cursor;    // xy normalized origin BOTTOM-left, z = visibility 0..1
uniform vec4  u_ripples[4];// xy normalized origin BOTTOM-left, z = age seconds (negative = unused), w = strength
uniform vec4  u_glass_rect[6];   // x, y, w, h in px, origin BOTTOM-left (y = bottom edge)
uniform vec4  u_glass_par[6];    // x = corner radius px, y = strength 0..1 (0 = unused), z = glass darkness 0..1, w unused
out vec4 fragColor;
```

## vaanam/terminal.py
```python
class TerminalPane(Gtk.Box):
    # GObject signals: "activity"(float), "typed"(), "bell"(), "title-changed"(str), "exited"(int), "focused"()
    term: Vte.Terminal
    pid: int
    def __init__(self, config, theme, cwd: str | None = None, command: list | None = None)
    def apply_theme(self, theme)
    def set_font_scale(self, scale: float)
    def get_cwd(self) -> str | None          # /proc/<pid>/cwd of the shell, fallback OSC 7
    def get_title(self) -> str
    def copy(self); def paste(self); def select_all(self)
    def feed_text(self, text: str)           # send to the shell as if typed (no newline added)
    def get_selection(self) -> str | None
    def get_recent_text(self, max_lines: int = 60) -> str
    def cursor_pos_in(self, widget) -> tuple | None   # (x, y) px of the cursor cell center in `widget` coordinates
    def focus(self)                          # grab keyboard focus
```
The VTE terminal is transparent (`set_clear_background(False)`, background RGBA alpha 0).

## vaanam/panes.py
```python
class PaneGroup(Gtk.Box):
    # GObject signals: "empty"(), "title-changed"(str), "activity"(float), "typed"(), "bell"(), "active-changed"()
    active: TerminalPane
    def __init__(self, config, theme, cwd: str | None = None, command: list | None = None)
    def panes(self) -> list
    def split(self, orientation)             # Gtk.Orientation.HORIZONTAL = new pane to the right; VERTICAL = below
    def close_active(self)
    def focus_next(self, delta: int = 1)
    def apply_theme(self, theme); def set_font_scale(self, scale: float)
    def get_title(self) -> str
    def pane_rects_in(self, widget) -> list  # [(x, y, w, h)] px of every pane in `widget` coordinates
```

## vaanam/topbar.py
```python
class TopBar(Gtk.Box):
    # GObject signals: "tab-selected"(int), "tab-closed"(int), "new-tab"(), "action"(str)
    #   "action" ids: "palette", "hud", "theme", "minimize", "maximize", "close"
    def __init__(self, theme)
    def set_theme(self, theme)
    def add_tab(self, title: str) -> int
    def remove_tab(self, index: int)
    def set_title(self, index: int, title: str)
    def set_active(self, index: int)
    def pulse(self, index: int)              # short glow on a background tab that got output
    def count(self) -> int
```

## vaanam/sysmon.py
```python
class SysMon:
    def sample(self) -> dict   # cpu (0..1), cores [0..1], mem_used, mem_total (bytes), net_rx, net_tx (bytes/s),
                               # load1, temp_c (float|None), disk_used, disk_total (bytes, /), uptime_s, battery (0..1|None)
class SparksMon:               # background thread, polls the cluster /health JSON every 3 s
    def __init__(self, url: str)
    def start(self); def stop(self)
    latest: dict | None        # {"ok": bool, "model": str, "decode_tps": float, "prefill_tps": float,
                               #  "connections": int, "waiting": int, "vision": str, "ts": float}; None = never reached
```
`/health` returns e.g. `{"status":"ok","model":"NAME","max_batch_size":4,"vision":"ok","warming":false,
"live":{"connections":0,"waiting":0,"decode_tokens_per_second":0.0,"prefill_tokens_per_second":0.0}}`.

## vaanam/hud.py
```python
class Hud(Gtk.DrawingArea):
    def __init__(self, config, theme)
    def set_theme(self, theme)
    def set_context(self, cwd: str | None, branch: str | None)
    def stop(self)
```

## vaanam/ai.py
```python
class AIRequest:  def cancel(self)
class AIClient:
    def __init__(self, config)
    def enabled(self) -> bool
    def stream(self, messages: list, on_delta, on_done, on_error, max_tokens: int = 500, temperature: float = 0.2) -> AIRequest
        # on_delta(text), on_done(full_text), on_error(message) are called on the GTK main loop (GLib.idle_add)
    def suggest_command(self, query: str, context: dict, on_delta, on_done, on_error) -> AIRequest
    def explain(self, text: str, context: dict, on_delta, on_done, on_error) -> AIRequest
```
`context` = {"cwd": str|None, "shell": str, "recent": str}. Requests send `"reasoning_effort": "none"`.

## vaanam/palette.py
```python
Action = collections.namedtuple("Action", "id label hint callback")   # hint = shortcut text
class CommandPalette(Gtk.Box):
    # GObject signals: "closed"()
    def __init__(self, ai, theme)
    def set_theme(self, theme)
    def set_actions(self, actions: list)
    def open(self, mode: str = "actions", context: dict | None = None)   # modes: "actions", "ai", "explain"
        # context adds: "insert": callable(text) (types text into the active terminal), "selection": str|None
    def close(self)
    def is_open(self) -> bool
```

## vaanam/window.py
```python
class VaanamWindow(Gtk.ApplicationWindow):
    def __init__(self, app, config, opts)    # opts: argparse.Namespace from app.py
    def new_tab(self, cwd=None, command=None)
    def screenshot(self, path: str) -> bool  # draw the whole window into a cairo ImageSurface and save a PNG
```

## vaanam/app.py
CLI: `vaanam [--theme NAME] [--working-directory DIR] [-e CMD ...] [--screenshot PNG] [--delay SECONDS]
[--demo] [--version]`. `Gtk.Application` with `Gio.ApplicationFlags.NON_UNIQUE`, application id `net.hd.Vaanam`.
`--screenshot` saves a PNG after `--delay` seconds (default 3) and quits. `--demo` types a few harmless
commands into the first terminal and opens the HUD, for screenshots.

## Design language
- Glass panels: radius 14 px (window corners 16 px), hairline light edge, deep tint. Text: theme `fg`.
- Accent glow from the theme's `accent`. Motion is slow and smooth; nothing blinks hard.
- UI font: "Ubuntu Sans" / "Ubuntu" (installed) for chrome and HUD, the configured mono font for the terminal.
- Small caps style section labels in the HUD: letter-spaced, 9 px, 55 % alpha.

## Added after the first build (2026-12-18)
- `searchbar.py`: `SearchBar` (Gtk.Box, signal "closed"): `open(pane)`, `close()`, `is_open()`. Ctrl+Shift+F.
- `window.py`: `open_search()`, `toggle_zen()` (Ctrl+Shift+Z: top bar and HUD hidden), `_pointer_tick()`.
- `shaderbg.py`: `set_pointer(x, y)` (parallax, uniform `u_parallax` in post.frag); glass rects take an optional
  7th item = blur radius in px (`u_glass_par[i].w`). Terminal panes use config `glass_blur` (5), bars use 11.
- `-e CMD ...` runs CMD in the first tab; the window closes when it ends.

## Version 0.2 (2026-12-18): SSH, clusters, voice, smaller footprint
New rule for a PUBLIC release: no private address in the code. Defaults that name a server are empty strings;
a feature without its setting stays hidden or says what to set.

### Config keys added or changed
`ai.base_url` default "" (then: env `VAANAM_AI_URL`, then env `OPENAI_BASE_URL`, else AI is off);
`ai.health_url` default "" (HUD AI section hidden when empty); `ai.label` "LOCAL AI"; `ai.monitor` True;
`clusters` default `[]`: list of `{"name": str, "host": str, "port": int (22), "health_url": str (optional),
"ssh": str (optional ssh alias)}`; `clusters_interval` 10 (seconds); `ssh.command` "ssh";
`voice.enabled` True; `voice.stt_url` "tcp://127.0.0.1:10300" (Wyoming faster-whisper; an `http(s)://` URL means
OpenAI-style `POST {url}/audio/transcriptions`); `voice.tts_url` "tcp://127.0.0.1:10200" (Wyoming piper; "" = no
speech); `voice.speak` True; `voice.language` "en"; `voice.max_seconds` 12; `scrollback` default 10000;
`idle_fps` 15.

### vaanam/hosts.py (no GTK imports; pure Python)
```python
Host = collections.namedtuple("Host", "alias hostname user port source")  # source: "config" | "recent" | "cluster"
def load_hosts(path: str | None = None) -> list      # parse ~/.ssh/config (+ Include files); order of the file
def recent_aliases() -> list                         # ~/.config/vaanam/recent_hosts.json, newest first (max 20)
def remember(alias: str) -> None                     # move alias to the front of that file; never raises
def sorted_hosts(hosts: list) -> list                # recent first (in recent order), then the others in file order
def ssh_argv(alias: str, config=None) -> list        # shlex.split(config "ssh.command" or "ssh") + [alias]
def host_color(alias: str) -> str                    # stable "#rrggbb" from the name (bright, saturated)
def foreground_argv(shell_pid: int) -> list | None   # argv of the tty's foreground process group leader
def ssh_target(argv: list | None) -> str | None      # "user@host" or "host" when argv is an ssh/mosh/sftp call
```

### vaanam/clusters.py (no GTK imports except GLib for callbacks)
```python
class ClusterMon:
    def __init__(self, config)
    def names(self) -> list
    def start(self); def stop(self)                  # daemon thread; checks all every `clusters_interval` s
    def snapshot(self) -> list                       # copies: [{"name","host","port","ok": bool|None,"ms": float|None,
                                                     #   "detail": str, "ts": float, "history": [ms|None, ...] (max 40)}]
    def ping_now(self, name: str | None, on_done) -> None   # check one (or all when None) NOW in a thread;
                                                     #   on_done(list_of_result_dicts) on the GTK main loop
    def find(self, spoken: str) -> str | None        # fuzzy name match ("nova one" -> "nova1")
def check(entry: dict, timeout: float = 1.5) -> dict # one TCP connect (time in ms) + optional health GET
```

### vaanam/intents.py (pure Python, no imports from the project)
```python
def normalize(text: str) -> str                      # lower, strip punctuation, number words -> digits
def best_match(spoken: str, names: list, cutoff: float = 0.6) -> str | None
def parse(text: str, clusters: list, hosts: list, themes: list) -> dict
    # {"intent": "ping", "target": name | "all"} | {"intent": "ssh", "target": alias}
    # | {"intent": "theme", "target": name | "next"} | {"intent": "action", "id": action_id}
    # | {"intent": "ask", "text": cleaned_text} | {"intent": "none"}
```
Action ids used by "action": new-tab, close-pane, split-right, split-down, next-tab, prev-tab, zen, toggle-hud,
fullscreen, explain, find, palette, zoom-in, zoom-out, copy, paste, clear.

### vaanam/voice.py
```python
def wyoming_transcribe(host, port, pcm: bytes, rate=16000, width=2, channels=1, language="en", timeout=20) -> str
def wyoming_synthesize(host, port, text: str, timeout=20) -> tuple   # (pcm, rate, width, channels)
class Voice(GObject.Object):
    # signals: "state"(str): idle | listening | thinking | speaking | error ; "level"(float 0..1, about 20 per second)
    #          "transcript"(str) ; "failed"(str)
    state: str
    def __init__(self, config)
    def available(self) -> tuple          # (bool, reason_text)
    def start(self) -> bool               # begin recording from the default microphone
    def stop(self)                        # stop recording and transcribe what was heard
    def cancel(self)                      # stop and drop everything
    def toggle(self)                      # idle -> start ; listening -> stop ; else cancel
    def speak(self, text: str)            # TTS, non-blocking; no-op when voice.speak is false or no tts_url
    def transcribe_pcm(self, pcm: bytes, rate: int = 16000)   # skip recording (tests): state thinking -> "transcript"
```

### vaanam/voiceorb.py
`VoiceOrb(Gtk.DrawingArea)`: a floating pill (bottom center) that shows the microphone state: `set_theme(theme)`,
`set_state(state: str)`, `push_level(level: float)`, `set_text(text: str)`, `show_for(seconds: float)`.

### Changed APIs
- `palette.py`: new mode "ssh": `open("ssh", context)`; context adds `"hosts": list[Host]` and
  `"connect": callable(alias: str, where: str)` with where = "tab" | "split" | "here".
- `terminal.py`: `TerminalPane.set_badge(text: str | None, color: str | None)` (a small pill, top right corner).
- `shaderbg.py`: `set_accent_override(rgb: tuple | None)` (cursor glow and ripples take this color, smoothed).
- `hud.py`: `Hud.set_clusters(snapshot: list)`; `Hud.set_remote(host: str | None)`.
- `window.py`: `open_ssh()` (Ctrl+Shift+S), `toggle_voice()` (Ctrl+Shift+M), `ping_clusters(name=None, speak=False)`,
  `run_intent(intent: dict)`.

## Version 0.2, second half (2026-12-18): sky, broadcast, restore, doctor
- Default `theme` is "sky" (`shaders/sky.frag`): one landscape that follows the local time. `ShaderBackground.set_daytime(t)`
  with t in 0..1 (0 = midnight, 0.5 = noon) feeds `u_daytime`; config `sky_time` (None = clock, or a fixed 0..1 value).
- More config keys: `notify_after` 10 (seconds; a longer command in a tab that is not in view gives a tab pulse, a toast
  and a desktop notification; 0 = every command), `restore_session` True (`session.json` in the config folder keeps the
  tabs and their folders), `idle_fps` 15. `Config.save()` writes only the keys that differ from the defaults.
- Frame rate tiers (window.py): 30 active, `idle_fps` after 8 s with no input, 8 when the window is not focused,
  6 on battery saver, 0 when hidden. While the palette is open the scene runs at 15.
- `panes.py`: `PaneGroup.set_broadcast(on)`, `.broadcast` (property), signal "broadcast-changed", `make_grid(n)`,
  `panes()` in reading order. `terminal.py`: signal "input" (text typed by the user), `feed_input(text)`,
  `set_flag(text | None)` (small pill, bottom right; "ALL" while broadcast is on).
- `window.py`: `toggle_broadcast()` (Ctrl+Shift+B), `open_all_clusters()` (one tab, one pane per cluster, each
  connected over ssh), `_tab_title(pane)` (ssh target, else the running program, else the folder name).
- `doctor.py`: `run(config) -> int` prints one line per optional feature ("ok" / "!!") for `vaanam --doctor`.
- `app.py` options: `--ssh HOST`, `--clusters`, `--ssh-picker`, `--doctor`, `--theme`, `--working-directory`, `-e`.
- Overlay order (bottom to top): scene, content, scrim, search bar, palette, toast, voice orb. The scrim is a
  window-less EventBox that paints its own color: GTK draws widgets that own a GdkWindow after their window-less
  siblings, so a windowed scrim would cover the palette.
- Thread results reach the main loop with `GLib.idle_add(..., priority=GLib.PRIORITY_DEFAULT)`; the default idle
  priority starves while the scene redraws.
- Tests: `tools/checkall.sh` (unit, voice, tours, keys, session), `tools/monkey.py` (random actions, leak check).
  Film: `tools/makefilm.sh` records the 50 s demo from the real widgets (`tools/film.py`, `tools/film_audio.py`).
- `config.py`: `<config dir>/local.json` is a read-only overlay (defaults < config.json < local.json). The app never
  writes it; `Config.save()` writes only what belongs to config.json. `Config.local_path`, `Config.has_local`.

## Version 0.3 (2026-12-19): smooth backdrop, ghost text, plain English

### Frame-clock pacing (shaderbg.py)
Frames are scheduled from the display's frame clock (`Gdk.FrameClock` / `add_tick_callback`), so frame
spacing is even. The frame rate no longer changes with typing: focused = `fps`, not focused = `idle_fps`,
minimized = 0. Shader clocks use plain `u_time` (seconds) and do not depend on typing energy; energy and
ripples are smoothed. `tools/pacing.py` measures frame jitter, late frames and clock jumps.

### vaanam/suggest.py (pure logic, no GTK)
```python
class Suggestion:  text, suffix, source, hint
class SuggestEngine:
    def load(self); def load_async(self)
    def remember(self, line, cwd=None); def set_hosts(self, names)
    def is_command(self, word) -> bool; def describe(self, word) -> str
    def next_word(self, suffix) -> str
    def suggest(self, typed, cwd=None, remote=False) -> Suggestion | None
```
Rules in order: session, history, command (PATH + builtins + aliases + table), ssh host, sub command/flag,
file path. Reads `~/.bash_history` / `~/.zsh_history` and PATH; never runs a program.

### vaanam/cmdtable.py
`COMMANDS: dict[str, dict]` - about 200 commands with `desc`, `subs`, `flags`.

### vaanam/ghost.py
```python
class GhostController:
    def __init__(self, pane, term, overlay, config)
    def set_colors(self, fg_hex, accent_hex); def destroy(self)
    def note_external_input(self)
    def on_key(self, term, event) -> bool
```
Draws the suggestion as a `Gtk.Label` overlay after the cursor. The line is read from the screen
(`get_text_range_format`), never from key strokes, so passwords are never seen. Right/End accept,
Ctrl+Right accepts one word, Esc hides, Ctrl+Enter resolves plain English.

### vaanam/nl.py (pure logic, no GTK)
```python
class Answer:  command, title, note, source, confident, alternatives
class Router:
    def quick(self, line) -> Answer | None      # patterns + recipe book, no model
    def resolve(self, line) -> Answer | None    # quick + apt-cache / snap lookups
    def looks_like_request(self, line, is_command=None) -> bool
```
Tier 1 is a decision layer without a model; tier 2 is the user's AI endpoint.

### vaanam/recipes.py
`RECIPES: dict[str, dict]` (install/uninstall/update methods, check, desc) and `PATTERNS: list[dict]`
(regex + command template).

### Focus mode (vaanam/focus.py, focusbar.py, focussound.py)
`focus.py` is the pure-logic state machine (no GTK): `FocusSession(config, clock, wall, data_dir)`
with `start/stop/pause/resume/take_break/skip_break/extend/set_goal/set_steps/steps/check_next/
current_step/jot/parking/note_input/note_command/note_window/where_was_i/tick/snapshot/save`.
`tick()` returns events: `sprint-start`, `halfway`, `sprint-ending`, `sprint-done`, `break-start`,
`break-ending`, `break-done`, `away`, `welcome-back`, `hyperfocus`.
`focusbar.py` draws the calm time bar, goal, step and break card; `focussound.py` plays optional
brown noise through `pw-play` / `paplay` / `aplay` (never a subprocess shell).
Window methods: `focus_start(goal, minutes)`, `focus_stop()`, `focus_break()`, `focus_jot(text)`,
`focus_where()`, `focus_next_step()`. `run_intent` accepts
`{"intent": "focus", "op": <start|stop|break|skip|where|jot|next>, "text": str}`.
Keys: Ctrl+Shift+G focus / goal, Ctrl+Shift+J park a thought, Ctrl+Shift+K break now / back to work.

### Tests
- `tools/ghosttest.py OUTDIR` - scripted ghost text and plain-English test in the real app.
- `tools/pacing.py --idle N --typing N --after N` - frame pacing measurement.

## Version 0.4 (2026-12-19): on-device router model

Plain English is resolved in three tiers: rules and recipes (`nl.py`, `recipes.py`) first, then the
on-device router model, then the user's AI model if one is configured. Nothing is ever run without
the user pressing Enter.

### Schema
The router model is FunctionGemma 270M (Gemma 3 270M tuned for function calls, Gemma licence),
fine-tuned on 57 request types. A request maps to exactly one function call: a function name from a
fixed list plus named slots. Slot values are whole words copied from the request (ports are digits,
themes are theme names). The model never writes a command.

### Data pipeline (`router/gen_data.py`)
4,949 request templates written by the local big model are filled by program into 17,250 training
rows and 1,784 held-out rows (different templates, different slot values). The split is kept stable
in `router/split.json`, so a rerun never moves a template between train and held-out.

### Training (`router/train.py`)
Full fine-tune with frozen token embedding, on the CPU. Round 1 = 13,248 rows, 828 steps in 88
minutes; round 2 = 17,250 rows (4,949 templates), 1,079 steps in 105 minutes, started from round 1
at half the learning rate. The final model is round 2, stored as 16-bit floats (511 MB file).
Stock model before tuning: 23.1 % exact on a hand-made check set of 169 requests. Final model with
the grammar-locked decoder in `vaanam-router`: 95.6 % exact on the final exam (135 hand-made
requests, written before round 2, never used for training or for tuning the decoder, run once);
95.3 % on 1,784 held-out generated rows (templates and slot values not in the training data);
94.1 % and 95.9 % on two earlier hand-made sets (153 and 169 requests) that were used to tune the
decoder rules, so they are not clean. 13 of the 135 exam requests are short phrases that also occur
word for word in the generated training data (for example `wifi scan`); without them the score is
95.1 % on 122. Of the 6 exam misses, 3 fall back to `ask`, 2 lose a value (a focus goal, a cluster
name) and 1 reads a typed shell command as a request.

### Check sets (`router/human/`)
Hand-made request sets: `human.jsonl` (169 requests), `human2.jsonl` (153 requests) and
`human3.jsonl` (135 requests, the final exam, written before round 2). They are scored by the Rust
helper (`vaanam-router --bench FILE`) and are never used for training. Rule: never quote check-set
lines to the model that writes the training data; the first set leaked that way.

### Rust decoder (`rust/router`, crate `vaanam-router`)
candle, pure CPU. Load 1.0 s, median 0.16 s per request, 90 % under 0.37 s; about 520 MB of memory
after load, up to about 660 MB in use (the tokenizer alone is 244 MB). The helper stops after 10
idle minutes and frees it.
The decoder is grammar-locked: a trie over the function heads, then whole-word scoring for each
slot, so only a valid function name and values that appear as whole words in the request can be
emitted. Embedding rows are read lazily from the mapped safetensors file instead of being copied
into memory.

### Pipe protocol (`vaanam-router --serve`)
Line-delimited JSON on stdin and stdout, one request per line. Request: `{"text": "..."}`. Reply:
`{"name": "<function>", "args": {...}}` on a match, `{"name": null}` when the grammar has no valid
call. The helper exits after 10 idle minutes; the next request starts it again.

### `vaanam/routermodel.py`
Starts `vaanam-router --serve` (from `$DATA/bin/vaanam-router`, model files in
`$DATA/models/router/`), writes one request line, reads one reply line on a thread, and hands the
result to the GTK main loop. `suggest.model: "off"` disables it; a missing binary or model is not an
error, the tier is skipped.

### `vaanam/routermap.py`
Turns `{"name", "args"}` into a shell command from a reviewed table and the recipes. No command text
comes from the model.

## Rust window modules (2026-12-21 and 2026-12-22)

- `shellint.rs` - bash and zsh hooks: command, result and time.
- `vteprops.rs` - reads and listens to VTE properties.
- `cmdlog.rs` - command log: records, prompt rows, day store.
- `flow.rs` - window reactions to shell events: sky moments, day stars, offers, alerts.
- `fixit.rs` - rules for a repaired command after a failure.
- `oracle.rs` - learns the likely next command from past commands.
- `starmap.rs` - layout of the day's commands as stars and constellations.
- `starview.rs` - the star map view.
- `omni.rs` - one bar: search over actions, commands, hosts, folders and skies.
- `omniview.rs` - the one bar view.
- `calc.rs` - calculator for the one bar.
- `badges.rs` - exit code and long time signs at the right edge.
- `peek.rs` - card that shows a file name under the pointer.
- `dropin.rs` - dropped files and paste guard.
- `appmenu.rs` - macOS menu bar from the key table.
- `progress.rs` - reads progress from program output.
- `recap.rs` - "where was I" and the day summary.
- `views.rs` - wires the star map and the one bar into the window.
