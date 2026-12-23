"""GPU-drawn sky backdrop: scene pass into an offscreen texture, post pass to the window."""

import collections
import ctypes
import math
import os
import random
import sys
import time

import gi
gi.require_version("Gtk", "3.0")
from gi.repository import GLib, Gtk

from . import cairoshim
from . import gl
from . import themes


_VERTEX_MAIN = (
    "void main() {\n"
    "    vec2 p = vec2(float((gl_VertexID << 1) & 2), float(gl_VertexID & 2));\n"
    "    gl_Position = vec4(p * 2.0 - 1.0, 0.0, 1.0);\n"
    "}\n"
)

_SCENE_UNIFORMS = """\
uniform float u_time;      // seconds, wraps never
uniform vec2  u_res;       // render target size in px
uniform float u_energy;    // 0..1 smoothed activity (typing/output)
uniform float u_spin;      // stays 0 here; the Rust window turns the kolam with it
uniform uvec4 u_own[6];
uniform vec4 u_ownk;       // stays 0 here: no own kolam
uniform vec3  u_c1;        // theme colors
uniform vec3  u_c2;
uniform vec3  u_c3;
uniform vec3  u_bg;        // deep background color
uniform vec2  u_cursor;    // text cursor, normalized, origin BOTTOM-left (GL convention)
uniform float u_seed;      // random per program start
uniform float u_daytime;   // local time of day as a fraction 0..1 (0 = midnight, 0.5 = noon)
uniform float u_moonage;   // age of the moon 0..1 (0 = new moon, 0.5 = full moon)
uniform sampler2D u_mask;   // picture over the scene (Rust window only)
uniform vec2 u_mask_size;    // its size, 0,0 = none
uniform float u_side;        // width of the side panel in picture heights (Rust window only)
uniform vec4  u_fireball;  // x = age s (negative = none), y = strength, z = seed, w = flight time
out vec4 fragColor;
"""

_POST_UNIFORMS = """\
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
uniform vec2  u_parallax;  // scene shift in uv units (follows the mouse pointer, smoothed)
uniform vec4  u_ripples[4];// xy normalized origin BOTTOM-left, z = age seconds (negative = unused), w = strength
uniform vec4  u_meteors[3];  // xy start (bottom-left origin), z = age s (negative = unused), w = strength
uniform vec2  u_ember;       // x = age s (negative = unused), y = strength
uniform vec2  u_moon;        // x = progress 0..1, y = alpha 0..1
uniform vec4  u_trail;       // xy = old cursor, zw = new cursor, normalized, origin BOTTOM-left
uniform vec2  u_trail_s;     // x = age seconds (negative = none), y = strength 0..1
uniform vec4  u_glass_rect[6];   // x, y, w, h in px, origin BOTTOM-left (y = bottom edge)
uniform vec4  u_glass_par[6];    // x = corner radius px, y = strength 0..1 (0 = unused), z = glass darkness 0..1, w = blur radius px
uniform vec4  u_veil_rect;       // x0, y0, x1, y1 normalized, origin BOTTOM-left
uniform vec2  u_veil;            // x = strength 0..1, y = edge softness (normalized height units)
uniform vec4  u_fireball;        // x = age s (negative = none), y = strength, z = seed, w = flight time
out vec4 fragColor;
"""

_FALLBACK_SCENE = """\
void main() {
    vec2 uv = gl_FragCoord.xy / max(u_res, vec2(1.0));
    vec3 c = mix(u_bg, u_c2 * 0.15, clamp(uv.y, 0.0, 1.0));
    fragColor = vec4(c, 1.0);
}
"""

_FALLBACK_POST = """\
void main() {
    vec2 uv = gl_FragCoord.xy / max(u_res, vec2(1.0));
    vec3 c = texture(u_scene, uv).rgb * u_fade;
    fragColor = vec4(c, 1.0);
}
"""

_NEUTRAL = {
    "c1": (0.10, 0.20, 0.30),
    "c2": (0.10, 0.15, 0.25),
    "c3": (0.20, 0.20, 0.30),
    "bg": (0.010, 0.012, 0.020),
    "accent": (0.50, 0.55, 0.65),
    "dim": 0.45,
    "glass": 0.55,
}

_MOON_REF = 947182440.0
_MOON_SYNODIC = 29.530588853


def moon_age(unix_seconds=None):
    """Age of the moon as a fraction 0..1 (0 = new moon, 0.5 = full moon)."""
    env = os.environ.get("VAANAM_MOON_AGE")
    if env:
        try:
            v = float(env)
            if math.isfinite(v):
                return v % 1.0
        except (TypeError, ValueError):
            pass
    if unix_seconds is None:
        unix_seconds = time.time()
    days = (float(unix_seconds) - _MOON_REF) / 86400.0
    return (days / _MOON_SYNODIC) % 1.0


class ShaderBackground(Gtk.GLArea):
    """Animated shader backdrop with frosted-glass panels and rounded corners."""

    def __init__(self, shader_dir: str):
        super().__init__()
        self._shader_dir = shader_dir
        self.frame_ms = 0.0

        self.set_has_alpha(True)
        self.set_auto_render(False)
        self.set_required_version(3, 3)
        self.set_hexpand(True)
        self.set_vexpand(True)

        # theme / fade state
        self._theme = None
        self._pending_theme = None
        self._fade = 1.0
        self._fade_phase = "idle"
        self._fade_t = 0.0
        self._first_frame_done = False

        # animation state
        self._time = random.uniform(0.0, 600.0)
        self._seed = random.uniform(0.0, 100.0)
        self._energy_target = 0.0
        self._energy_shown = 0.0
        self._cursor_set = [0.5, 0.5]
        self._cursor_shown = [0.5, 0.5]
        self._par_set = [0.0, 0.0]
        self._par = [0.0, 0.0]
        self._cursor_vis_set = 0.0
        self._cursor_vis = 0.0
        self._ripples = [[0.0, 0.0, -1.0, 0.0] for _ in range(4)]
        self._intro = 1.0
        self._dim_override = None
        self._daytime_override = None
        self._moon_age_cache = (0.0, 0.0)
        self._accent_override = None
        self._accent_shown = None
        self._visible_hint = True
        self._opacity = 1.0
        self._corner = 0.0
        self._glass_rects = []
        self._render_scale = 0.5
        self._fps = 30
        self._paused = False
        self._tick_id = 0
        self._tick_count = 0
        self._frame_time_us = None
        self._last_frame_us = None
        self._last_render_us = None
        self._last_time = None
        self.frame_log = collections.deque(maxlen=900)

        # trace counters (VAANAM_TRACE=sky)
        self._trace = "sky" in (os.environ.get("VAANAM_TRACE") or "").lower().split()
        self._trace_t0 = time.monotonic()
        self._trace_last = self._trace_t0
        self._trace_px = None
        self.ticks = 0
        self.queued = 0
        self.draws = 0
        self.renders = 0
        self.resizes = 0

        # GL resources
        self._vao = 0
        self._post_prog = 0
        self._scene_progs = {}
        self._locs = {}
        self._tex = 0
        self._fbo = 0
        self._fbo_w = 0
        self._fbo_h = 0
        self._fbo_fmt = "none"
        self._printed_info = False

        self.connect("realize", self._on_realize)
        self.connect("unrealize", self._on_unrealize)
        self.connect("render", self._on_render)
        self.connect("resize", self._on_resize)
        if self._trace:
            try:
                cairoshim.connect_draw(self, self._on_trace_draw)
            except Exception as exc:
                print("vaanam: trace draw connect: %s" % exc, file=sys.stderr)

    # ------------------------------------------------------------------ public

    def set_theme(self, theme, animate: bool = True) -> None:
        """Switch to `theme`; with animate=True fade through black."""
        if theme is None:
            return
        if not animate or self._theme is None or not self._first_frame_done:
            self._theme = theme
            self._pending_theme = None
            self._fade = 1.0
            self._fade_phase = "idle"
            self._fade_t = 0.0
        else:
            self._pending_theme = theme
            if self._fade_phase == "idle":
                self._fade_phase = "out"
                self._fade_t = 0.0
            elif self._fade_phase == "in":
                self._fade_phase = "out"
                self._fade_t = (1.0 - self._fade) * 0.40

    def add_energy(self, amount: float) -> None:
        """Add an activity impulse (0..1); decays by itself."""
        try:
            a = float(amount)
        except (TypeError, ValueError):
            return
        a *= 0.5
        if a <= 0.0:
            return
        self._energy_target = min(0.6, self._energy_target + a)

    def ripple(self, x: float, y: float, strength: float = 1.0) -> None:
        """Spawn a ripple at normalized (x, y), origin TOP-left."""
        slot = None
        oldest = -1.0
        oldest_idx = 0
        for i, r in enumerate(self._ripples):
            if r[2] < 0.0:
                slot = i
                break
            if r[2] > oldest:
                oldest = r[2]
                oldest_idx = i
        if slot is None:
            slot = oldest_idx
        self._ripples[slot] = [float(x), float(y), 0.0, float(strength)]

    def set_cursor(self, x: float, y: float, visible: bool = True) -> None:
        """Set the text cursor position (normalized, origin TOP-left)."""
        self._cursor_set[0] = float(x)
        self._cursor_set[1] = float(y)
        self._cursor_vis_set = 1.0 if visible else 0.0

    def set_pointer(self, x: float, y: float) -> None:
        """Mouse pointer (normalized, origin TOP-left): the scene shifts a little against it (parallax)."""
        px = max(0.0, min(1.0, float(x))) - 0.5
        py = 0.5 - max(0.0, min(1.0, float(y)))
        self._par_set[0] = -px * 0.024
        self._par_set[1] = -py * 0.024

    def set_glass_rects(self, rects) -> None:
        """Set up to six frosted-glass rectangles (x, y, w, h, radius, strength[, blur_px]) in widget px."""
        out = []
        try:
            for r in rects:
                if len(r) < 6:
                    continue
                blur = float(r[6]) if len(r) > 6 else 11.0     # optional 7th item: blur radius in px
                out.append((float(r[0]), float(r[1]), float(r[2]),
                            float(r[3]), float(r[4]), float(r[5]), blur))
                if len(out) >= 6:
                    break
        except Exception as exc:
            print("vaanam: bad glass rects: %s" % exc, file=sys.stderr)
        self._glass_rects = out

    def set_corner_radius(self, px: float) -> None:
        """Set the window corner radius in widget px (0 when maximized)."""
        try:
            self._corner = max(0.0, float(px))
        except (TypeError, ValueError):
            self._corner = 0.0

    def set_opacity(self, alpha: float) -> None:
        """Set the backdrop alpha (0.3..1)."""
        try:
            a = float(alpha)
        except (TypeError, ValueError):
            return
        self._opacity = max(0.3, min(1.0, a))

    def set_dim(self, dim) -> None:
        """Set the dim override; None uses the theme value."""
        if dim is None:
            self._dim_override = None
            return
        try:
            self._dim_override = max(0.0, min(1.0, float(dim)))
        except (TypeError, ValueError):
            self._dim_override = None

    def set_daytime(self, frac) -> None:
        """Override the local time of day (0..1, 0 = midnight, 0.5 = noon); None uses the real clock."""
        if frac is None:
            self._daytime_override = None
            return
        try:
            self._daytime_override = float(frac) % 1.0
        except (TypeError, ValueError):
            self._daytime_override = None

    def _moon_age_now(self):
        env = os.environ.get("VAANAM_MOON_AGE")
        if env:
            try:
                v = float(env)
                if math.isfinite(v):
                    return v % 1.0
            except (TypeError, ValueError):
                pass
        now = time.time()
        last_t, last_v = self._moon_age_cache
        if now >= last_t and now - last_t < 60.0:
            return last_v
        v = moon_age(now)
        self._moon_age_cache = (now, v)
        return v

    def set_accent_override(self, rgb) -> None:
        """Override the accent color used for cursor glow and ripples; None restores the theme accent."""
        if rgb is None:
            self._accent_override = None
            return
        try:
            r, g, b = rgb
            self._accent_override = (
                max(0.0, min(1.0, float(r))),
                max(0.0, min(1.0, float(g))),
                max(0.0, min(1.0, float(b))),
            )
        except Exception as exc:
            print("vaanam: bad accent override: %s" % exc, file=sys.stderr)
            self._accent_override = None

    def set_visible_hint(self, visible: bool) -> None:
        """Tell the backdrop whether the window is visible; hidden windows schedule no frames."""
        v = bool(visible)
        if v == self._visible_hint:
            return
        self._visible_hint = v
        if not v:
            if self._tick_id:
                try:
                    self.remove_tick_callback(self._tick_id)
                except Exception:
                    pass
                self._tick_id = 0
        else:
            if self.get_realized() and not self._tick_id:
                self._restart_timer()

    def set_fps(self, fps: int) -> None:
        """Set the target frame rate (clamped 5..60)."""
        try:
            f = int(fps)
        except (TypeError, ValueError):
            return
        self._fps = max(5, min(120, f))
        if self._tick_id:
            self._restart_timer()

    def set_render_scale(self, scale: float) -> None:
        """Set the scene render scale (0.25..1)."""
        try:
            s = float(scale)
        except (TypeError, ValueError):
            return
        self._render_scale = max(0.25, min(1.0, s))

    def set_paused(self, paused: bool) -> None:
        """Pause animation (2 fps) or resume."""
        self._paused = bool(paused)
        if self._tick_id:
            self._restart_timer()

    def play_intro(self) -> None:
        """Start the 1.6 s opening animation."""
        self._intro = 0.0

    # ------------------------------------------------------------------ shaders

    def _header(self) -> str:
        ctx = self.get_context()
        es = bool(ctx is not None and ctx.get_use_es())
        if es:
            return "#version 300 es\nprecision highp float;\nprecision highp int;\n"
        return "#version 330 core\n"

    def _read_shader(self, filename: str):
        path = os.path.join(self._shader_dir, filename)
        try:
            with open(path, "r", encoding="utf-8") as f:
                return f.read()
        except OSError as exc:
            print("vaanam: cannot read shader %s: %s" % (path, exc), file=sys.stderr)
            return None

    def _loc(self, prog: int, name: str) -> int:
        key = (prog, name)
        loc = self._locs.get(key)
        if loc is None:
            loc = gl.glGetUniformLocation(prog, name)
            if loc == -1 and "[" not in name:
                loc = gl.glGetUniformLocation(prog, name + "[0]")
            self._locs[key] = loc
        return loc

    def _compile_scene(self, name: str) -> int:
        header = self._header()
        vert = header + _VERTEX_MAIN
        body = self._read_shader(name + ".frag")
        if body is not None:
            frag = header + _SCENE_UNIFORMS + "\n" + body
            try:
                return gl.compile_program(vert, frag)
            except gl.GLError as exc:
                print("vaanam: scene shader %r failed: %s" % (name, exc), file=sys.stderr)
        fb = self._scene_progs.get("__fallback__")
        if fb is not None:
            return fb
        frag = header + _SCENE_UNIFORMS + "\n" + _FALLBACK_SCENE
        try:
            fb = gl.compile_program(vert, frag)
        except gl.GLError as exc:
            print("vaanam: fallback scene shader failed: %s" % exc, file=sys.stderr)
            fb = 0
        self._scene_progs["__fallback__"] = fb
        return fb

    def _get_scene_prog(self, name: str) -> int:
        prog = self._scene_progs.get(name)
        if prog is not None:
            return prog
        prog = self._compile_scene(name)
        self._scene_progs[name] = prog
        return prog

    def _compile_post(self) -> int:
        header = self._header()
        vert = header + _VERTEX_MAIN
        body = self._read_shader("post.frag")
        if body is not None:
            frag = header + _POST_UNIFORMS + "\n" + body
            try:
                return gl.compile_program(vert, frag)
            except gl.GLError as exc:
                print("vaanam: post shader failed: %s" % exc, file=sys.stderr)
        frag = header + _POST_UNIFORMS + "\n" + _FALLBACK_POST
        try:
            return gl.compile_program(vert, frag)
        except gl.GLError as exc:
            print("vaanam: fallback post shader failed: %s" % exc, file=sys.stderr)
            return 0

    # ------------------------------------------------------------------ targets

    def _destroy_target(self) -> None:
        if self._fbo:
            gl.glDeleteFramebuffers(self._fbo)
            self._fbo = 0
        if self._tex:
            gl.glDeleteTextures(self._tex)
            self._tex = 0
        self._fbo_w = 0
        self._fbo_h = 0

    def _create_target(self, w: int, h: int) -> None:
        self._destroy_target()
        tex = gl.glGenTextures()
        gl.glBindTexture(gl.GL_TEXTURE_2D, tex)
        gl.glTexParameteri(gl.GL_TEXTURE_2D, gl.GL_TEXTURE_MIN_FILTER, gl.GL_LINEAR)
        gl.glTexParameteri(gl.GL_TEXTURE_2D, gl.GL_TEXTURE_MAG_FILTER, gl.GL_LINEAR)
        gl.glTexParameteri(gl.GL_TEXTURE_2D, gl.GL_TEXTURE_WRAP_S, gl.GL_CLAMP_TO_EDGE)
        gl.glTexParameteri(gl.GL_TEXTURE_2D, gl.GL_TEXTURE_WRAP_T, gl.GL_CLAMP_TO_EDGE)
        gl.glTexImage2D(gl.GL_TEXTURE_2D, 0, gl.GL_RGBA16F, w, h, 0,
                        gl.GL_RGBA, gl.GL_HALF_FLOAT, None)
        fbo = gl.glGenFramebuffers()
        gl.glBindFramebuffer(gl.GL_FRAMEBUFFER, fbo)
        gl.glFramebufferTexture2D(gl.GL_FRAMEBUFFER, gl.GL_COLOR_ATTACHMENT0,
                                  gl.GL_TEXTURE_2D, tex, 0)
        status = gl.glCheckFramebufferStatus(gl.GL_FRAMEBUFFER)
        fmt = "RGBA16F"
        if status != gl.GL_FRAMEBUFFER_COMPLETE:
            gl.glBindTexture(gl.GL_TEXTURE_2D, tex)
            gl.glTexImage2D(gl.GL_TEXTURE_2D, 0, gl.GL_RGBA8, w, h, 0,
                            gl.GL_RGBA, gl.GL_UNSIGNED_BYTE, None)
            status = gl.glCheckFramebufferStatus(gl.GL_FRAMEBUFFER)
            fmt = "RGBA8"
        gl.glBindFramebuffer(gl.GL_FRAMEBUFFER, 0)
        gl.glBindTexture(gl.GL_TEXTURE_2D, 0)
        self._tex = tex
        self._fbo = fbo
        self._fbo_w = w
        self._fbo_h = h
        self._fbo_fmt = fmt
        if status != gl.GL_FRAMEBUFFER_COMPLETE:
            print("vaanam: offscreen framebuffer incomplete (0x%x)" % status,
                  file=sys.stderr)

    # ------------------------------------------------------------------ signals

    def _on_trace_draw(self, widget, cr):
        if self._trace:
            self.draws += 1
        return False

    def _trace_line(self):
        try:
            t = time.monotonic() - self._trace_t0
            px = "none"
            if self._trace_px is not None:
                px = "%d,%d,%d,%d" % self._trace_px
            print(
                "vaanam: trace sky t=%.1f ticks=%d queued=%d draws=%d renders=%d resizes=%d "
                "mapped=%d visible=%d hint=%d realized=%d alloc=%dx%d scale=%d intro=%.2f fps=%d px=%s"
                % (t, self.ticks, self.queued, self.draws, self.renders, self.resizes,
                   int(self.get_mapped()), int(self.get_visible()), int(self._visible_hint),
                   int(self.get_realized()), self.get_allocated_width(), self.get_allocated_height(),
                   self.get_scale_factor(), self._intro, self._fps, px),
                file=sys.stderr)
        except Exception:
            pass

    def _trace_maybe_print(self):
        if not self._trace:
            return
        try:
            now = time.monotonic()
            if now - self._trace_last >= 2.0:
                self._trace_last = now
                self._trace_line()
        except Exception:
            pass

    def _on_realize(self, area) -> None:
        try:
            self.make_current()
        except Exception as exc:
            print("vaanam: make_current failed: %s" % exc, file=sys.stderr)
            if self._trace:
                self._trace_line()
            return
        err = self.get_error()
        if err is not None:
            msg = err.message if hasattr(err, "message") else str(err)
            print("vaanam: GLArea error: %s" % msg, file=sys.stderr)
            if self._trace:
                self._trace_line()
            return
        try:
            self._init_gl()
        except Exception as exc:
            print("vaanam: GL init failed: %s" % exc, file=sys.stderr)
            if self._trace:
                self._trace_line()
            return
        self._restart_timer()
        if self._trace:
            self._trace_line()

    def _init_gl(self) -> None:
        self._vao = gl.glGenVertexArrays()
        self._post_prog = self._compile_post()
        self._last_time = None
        self._last_render_us = None
        self._frame_time_us = None
        self._last_frame_us = None
        self._tick_count = 0

    def _on_unrealize(self, area) -> None:
        if self._tick_id:
            try:
                self.remove_tick_callback(self._tick_id)
            except Exception:
                pass
            self._tick_id = 0
        try:
            self.make_current()
        except Exception as exc:
            print("vaanam: make_current failed on unrealize: %s" % exc, file=sys.stderr)
            return
        try:
            self._destroy_gl()
        except Exception as exc:
            print("vaanam: GL cleanup failed: %s" % exc, file=sys.stderr)
        if self._trace:
            self._trace_line()

    def _destroy_gl(self) -> None:
        seen = set()
        for prog in list(self._scene_progs.values()):
            if prog and prog not in seen:
                seen.add(prog)
                gl.glDeleteProgram(prog)
        self._scene_progs.clear()
        if self._post_prog:
            gl.glDeleteProgram(self._post_prog)
            self._post_prog = 0
        self._destroy_target()
        if self._vao:
            gl.glDeleteVertexArrays(self._vao)
            self._vao = 0
        self._locs.clear()
        self._last_time = None
        self._last_render_us = None
        self._frame_time_us = None
        self._last_frame_us = None
        self._tick_count = 0

    def _on_resize(self, area, w, h) -> None:
        if self._trace:
            self.resizes += 1
        if self._visible_hint:
            self.queue_render()

    def _on_render(self, area, ctx) -> bool:
        if self._trace:
            self.renders += 1
        t0 = time.perf_counter()
        try:
            self._render_impl()
        except Exception as exc:
            print("vaanam: render error: %s" % exc, file=sys.stderr)
        self.frame_ms = (time.perf_counter() - t0) * 1000.0
        return True

    # ------------------------------------------------------------------ timer

    def _restart_timer(self) -> None:
        if self._tick_id:
            try:
                self.remove_tick_callback(self._tick_id)
            except Exception:
                pass
            self._tick_id = 0
        if not self._visible_hint:
            return
        try:
            self._tick_id = self.add_tick_callback(self._on_tick)
        except Exception as exc:
            print("vaanam: tick callback: %s" % exc, file=sys.stderr)
            self._tick_id = 0

    def _on_tick(self, widget, frame_clock) -> bool:
        """Frame-clock tick: render every n-th display refresh so the cadence stays even."""
        if self._trace:
            self.ticks += 1
        if not self._visible_hint:
            self._tick_id = 0
            return False
        try:
            frame_time = int(frame_clock.get_frame_time())
        except Exception:
            frame_time = 0
        if frame_time <= 0:
            frame_time = int(time.monotonic() * 1000000.0)
        refresh = 0
        try:
            info = frame_clock.get_refresh_info(frame_time)
            if info is not None:
                refresh = int(info.refresh_interval)
        except Exception:
            refresh = 0
        if refresh <= 0:
            refresh = 16667
        target = 2 if self._paused else self._fps
        if target < 1:
            target = 1
        refresh_fps = 1000000.0 / float(refresh)
        n = max(1, int(round(refresh_fps / float(target))))
        self._tick_count += 1
        due = False
        if self._last_frame_us is None:
            due = True
        elif (frame_time - self._last_frame_us) > n * refresh * 1.6:
            due = True
        elif self._tick_count >= n:
            due = True
        if due:
            self._tick_count = 0
            self._last_frame_us = frame_time
            self._frame_time_us = frame_time
            if self.get_mapped():
                if self._trace:
                    self.queued += 1
                self.queue_render()
        self._trace_maybe_print()
        return True

    # ------------------------------------------------------------------ state

    def _advance(self, dt: float) -> None:
        self._time += dt * (1.0 + 0.08 * self._energy_shown)

        self._energy_target *= 0.5 ** (dt / 2.0)
        if self._energy_target < 1e-4:
            self._energy_target = 0.0
        if dt > 0.0:
            tau = 0.9 if self._energy_target > self._energy_shown else 1.6
            k = 1.0 - math.exp(-dt / tau)
            self._energy_shown += (self._energy_target - self._energy_shown) * k
        else:
            self._energy_shown = self._energy_target

        if dt > 0.0:
            kc = 1.0 - math.exp(-dt / 0.12)
            self._cursor_shown[0] += (self._cursor_set[0] - self._cursor_shown[0]) * kc
            self._cursor_shown[1] += (self._cursor_set[1] - self._cursor_shown[1]) * kc
            kv = 1.0 - math.exp(-dt / 0.3)
            self._cursor_vis += (self._cursor_vis_set - self._cursor_vis) * kv
        else:
            self._cursor_shown[0] = self._cursor_set[0]
            self._cursor_shown[1] = self._cursor_set[1]
            self._cursor_vis = self._cursor_vis_set

        kp = 1.0 - math.exp(-max(dt, 0.0) / 0.45)        # slow, floaty follow
        self._par[0] += (self._par_set[0] - self._par[0]) * kp
        self._par[1] += (self._par_set[1] - self._par[1]) * kp

        if self._accent_override is not None:
            target = self._accent_override
        elif self._theme is not None:
            target = themes.hex_to_rgb(self._theme.accent)
        else:
            target = _NEUTRAL["accent"]
        if self._accent_shown is None or dt <= 0.0:
            self._accent_shown = [target[0], target[1], target[2]]
        else:
            ka = 1.0 - math.exp(-dt / 0.35)
            self._accent_shown[0] += (target[0] - self._accent_shown[0]) * ka
            self._accent_shown[1] += (target[1] - self._accent_shown[1]) * ka
            self._accent_shown[2] += (target[2] - self._accent_shown[2]) * ka

        for r in self._ripples:
            if r[2] >= 0.0:
                r[2] += dt
                if r[2] > 2.5:
                    r[2] = -1.0

        if self._fade_phase == "out":
            self._fade_t += dt
            f = min(1.0, self._fade_t / 0.40)
            s = f * f * (3.0 - 2.0 * f)
            self._fade = max(0.0, 1.0 - s)
            if self._fade_t >= 0.40:
                if self._pending_theme is not None:
                    self._theme = self._pending_theme
                    self._pending_theme = None
                self._fade_phase = "in"
                self._fade_t = 0.0
                self._fade = 0.0
        elif self._fade_phase == "in":
            self._fade_t += dt
            f = min(1.0, self._fade_t / 0.70)
            s = f * f * (3.0 - 2.0 * f)
            self._fade = min(1.0, s)
            if self._fade_t >= 0.70:
                self._fade = 1.0
                self._fade_phase = "idle"

        if self._intro < 1.0:
            self._intro = min(1.0, self._intro + dt / 1.6)

    # ------------------------------------------------------------------ render

    def _render_impl(self) -> None:
        gtk_fbo = gl.glGetIntegerv(gl.GL_DRAW_FRAMEBUFFER_BINDING)

        now = time.monotonic()
        now_us = self._frame_time_us
        self._frame_time_us = None
        if now_us is not None and self._last_render_us is not None:
            dt = (now_us - self._last_render_us) / 1000000.0
        elif self._last_time is None:
            dt = 0.0
        else:
            dt = now - self._last_time
        if now_us is not None:
            self._last_render_us = now_us
        self._last_time = now
        if dt < 0.0:
            dt = 0.0
        elif dt > 0.25:
            dt = 0.25
        self._advance(dt)
        try:
            self.frame_log.append((now, self._time, self._energy_shown))
        except Exception:
            pass

        scale = self.get_scale_factor()
        if scale < 1:
            scale = 1
        w = max(1, self.get_allocated_width() * scale)
        h = max(1, self.get_allocated_height() * scale)

        ow = max(16, int(w * self._render_scale))
        oh = max(16, int(h * self._render_scale))
        if self._fbo == 0 or self._fbo_w != ow or self._fbo_h != oh:
            self._create_target(ow, oh)

        if not self._printed_info:
            self._printed_info = True
            try:
                ver = gl.glGetString(gl.GL_VERSION)
                ren = gl.glGetString(gl.GL_RENDERER)
            except Exception:
                ver = "?"
                ren = "?"
            c = self.get_context()
            es = bool(c is not None and c.get_use_es())
            print("vaanam: GL %s | %s | %s | offscreen %s"
                  % (ver, ren, "GLES" if es else "GL", self._fbo_fmt),
                  file=sys.stderr)

        theme = self._theme
        if theme is not None:
            c1 = theme.c1
            c2 = theme.c2
            c3 = theme.c3
            bg = theme.bg
            accent = themes.hex_to_rgb(theme.accent)
            dim = theme.dim if self._dim_override is None else self._dim_override
            glass_dark = theme.glass
            scene_name = theme.shader
        else:
            c1 = _NEUTRAL["c1"]
            c2 = _NEUTRAL["c2"]
            c3 = _NEUTRAL["c3"]
            bg = _NEUTRAL["bg"]
            accent = _NEUTRAL["accent"]
            dim = _NEUTRAL["dim"] if self._dim_override is None else self._dim_override
            glass_dark = _NEUTRAL["glass"]
            scene_name = "aurora"

        # ---- pass 1: scene into offscreen ----
        gl.glBindFramebuffer(gl.GL_FRAMEBUFFER, self._fbo)
        gl.glViewport(0, 0, ow, oh)
        gl.glDisable(gl.GL_BLEND)
        gl.glDisable(gl.GL_DEPTH_TEST)
        gl.glDisable(gl.GL_SCISSOR_TEST)
        gl.glClearColor(0.0, 0.0, 0.0, 1.0)
        gl.glClear(gl.GL_COLOR_BUFFER_BIT)
        gl.glBindTexture(gl.GL_TEXTURE_2D, 0)

        scene_prog = self._get_scene_prog(scene_name)
        if scene_prog and self._vao:
            gl.glUseProgram(scene_prog)
            loc = self._loc(scene_prog, "u_time")
            if loc != -1:
                gl.glUniform1f(loc, self._time)
            loc = self._loc(scene_prog, "u_res")
            if loc != -1:
                gl.glUniform2f(loc, float(ow), float(oh))
            loc = self._loc(scene_prog, "u_energy")
            if loc != -1:
                gl.glUniform1f(loc, self._energy_shown)
            loc = self._loc(scene_prog, "u_c1")
            if loc != -1:
                gl.glUniform3f(loc, c1[0], c1[1], c1[2])
            loc = self._loc(scene_prog, "u_c2")
            if loc != -1:
                gl.glUniform3f(loc, c2[0], c2[1], c2[2])
            loc = self._loc(scene_prog, "u_c3")
            if loc != -1:
                gl.glUniform3f(loc, c3[0], c3[1], c3[2])
            loc = self._loc(scene_prog, "u_bg")
            if loc != -1:
                gl.glUniform3f(loc, bg[0], bg[1], bg[2])
            loc = self._loc(scene_prog, "u_cursor")
            if loc != -1:
                gl.glUniform2f(loc, self._cursor_shown[0],
                               1.0 - self._cursor_shown[1])
            loc = self._loc(scene_prog, "u_seed")
            if loc != -1:
                gl.glUniform1f(loc, self._seed)
            loc = self._loc(scene_prog, "u_daytime")
            if loc != -1:
                if self._daytime_override is not None:
                    day_frac = self._daytime_override
                else:
                    lt = time.localtime()
                    day_frac = (lt.tm_hour * 3600 + lt.tm_min * 60 + lt.tm_sec) / 86400.0
                gl.glUniform1f(loc, day_frac)
            loc = self._loc(scene_prog, "u_moonage")
            if loc != -1:
                gl.glUniform1f(loc, self._moon_age_now())
            gl.glBindVertexArray(self._vao)
            gl.glDrawArrays(gl.GL_TRIANGLES, 0, 3)
            gl.glBindVertexArray(0)

        # ---- pass 2: post to GTK framebuffer ----
        gl.glBindFramebuffer(gl.GL_FRAMEBUFFER, gtk_fbo)
        gl.glViewport(0, 0, w, h)
        gl.glDisable(gl.GL_BLEND)
        gl.glDisable(gl.GL_DEPTH_TEST)
        gl.glDisable(gl.GL_SCISSOR_TEST)
        gl.glClearColor(0.0, 0.0, 0.0, 0.0)
        gl.glClear(gl.GL_COLOR_BUFFER_BIT)

        post = self._post_prog
        if post and self._vao:
            gl.glUseProgram(post)
            gl.glActiveTexture(gl.GL_TEXTURE0)
            gl.glBindTexture(gl.GL_TEXTURE_2D, self._tex)
            loc = self._loc(post, "u_scene")
            if loc != -1:
                gl.glUniform1i(loc, 0)
            loc = self._loc(post, "u_res")
            if loc != -1:
                gl.glUniform2f(loc, float(w), float(h))
            loc = self._loc(post, "u_time")
            if loc != -1:
                gl.glUniform1f(loc, self._time)
            loc = self._loc(post, "u_dim")
            if loc != -1:
                gl.glUniform1f(loc, dim)
            loc = self._loc(post, "u_fade")
            if loc != -1:
                gl.glUniform1f(loc, self._fade)
            loc = self._loc(post, "u_intro")
            if loc != -1:
                gl.glUniform1f(loc, self._intro)
            loc = self._loc(post, "u_opacity")
            if loc != -1:
                gl.glUniform1f(loc, self._opacity)
            loc = self._loc(post, "u_corner")
            if loc != -1:
                gl.glUniform1f(loc, self._corner * scale)
            loc = self._loc(post, "u_energy")
            if loc != -1:
                gl.glUniform1f(loc, self._energy_shown)
            loc = self._loc(post, "u_accent")
            if loc != -1:
                shown = self._accent_shown if self._accent_shown is not None else accent
                gl.glUniform3f(loc, shown[0], shown[1], shown[2])
            loc = self._loc(post, "u_cursor")
            if loc != -1:
                gl.glUniform3f(loc, self._cursor_shown[0],
                               1.0 - self._cursor_shown[1], self._cursor_vis)
            loc = self._loc(post, "u_parallax")
            if loc != -1:
                gl.glUniform2f(loc, self._par[0], self._par[1])
            loc = self._loc(post, "u_trail")
            if loc != -1:
                gl.glUniform4fv(loc, 1, [0.0, 0.0, 0.0, 0.0])
            loc = self._loc(post, "u_trail_s")
            if loc != -1:
                gl.glUniform2f(loc, -1.0, 0.0)
            loc = self._loc(post, "u_ripples")
            if loc != -1:
                vals = []
                for r in self._ripples:
                    if 0.0 <= r[2] <= 2.5:
                        vals.extend([r[0], 1.0 - r[1], r[2], r[3]])
                    else:
                        vals.extend([0.0, 0.0, -1.0, 0.0])
                gl.glUniform4fv(loc, 4, vals)
            loc = self._loc(post, "u_glass_rect")
            if loc != -1:
                vals = []
                for i in range(6):
                    if i < len(self._glass_rects):
                        x, y, rw, rh, rad, st, blur = self._glass_rects[i]
                        x_px = x * scale
                        y_px = y * scale
                        w_px = rw * scale
                        h_px = rh * scale
                        y_gl = h - (y_px + h_px)
                        vals.extend([x_px, y_gl, w_px, h_px])
                    else:
                        vals.extend([0.0, 0.0, 0.0, 0.0])
                gl.glUniform4fv(loc, 6, vals)
            loc = self._loc(post, "u_glass_par")
            if loc != -1:
                vals = []
                for i in range(6):
                    if i < len(self._glass_rects):
                        x, y, rw, rh, rad, st, blur = self._glass_rects[i]
                        vals.extend([rad * scale, st, glass_dark, blur * scale])
                    else:
                        vals.extend([0.0, 0.0, 0.0, 0.0])
                gl.glUniform4fv(loc, 6, vals)
            loc = self._loc(post, "u_veil_rect")
            if loc != -1:
                gl.glUniform4f(loc, 0.0, 0.0, 0.0, 0.0)
            loc = self._loc(post, "u_veil")
            if loc != -1:
                gl.glUniform2f(loc, 0.0, 0.10)
            loc = self._loc(post, "u_fireball")
            if loc != -1:
                fb_age = -1.0
                env = os.environ.get("VAANAM_FIREBALL")
                if env:
                    try:
                        fb_age = float(env)
                    except (TypeError, ValueError):
                        fb_age = -1.0
                if fb_age >= 0.0:
                    gl.glUniform4f(loc, fb_age, 1.0, 0.45, 1.2)
                else:
                    gl.glUniform4f(loc, -1.0, 0.0, 0.0, 1.2)
            gl.glBindVertexArray(self._vao)
            gl.glDrawArrays(gl.GL_TRIANGLES, 0, 3)
            gl.glBindVertexArray(0)

        if self._trace:
            try:
                buf = ctypes.create_string_buffer(4)
                gl.glReadPixels(w // 2, h // 2, 1, 1, gl.GL_RGBA, gl.GL_UNSIGNED_BYTE, buf)
                b = buf.raw
                self._trace_px = (b[0], b[1], b[2], b[3])
            except Exception:
                pass

        self._first_frame_done = True
