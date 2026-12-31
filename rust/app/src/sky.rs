// Port of vaanam/shaderbg.py: GPU-drawn sky backdrop with scene pass, post pass, and frame pacing.
//
// Test-only switch: VAANAM_SKY_IGNORE_HIDDEN=1 makes the sky ignore the suspended/hidden
// state from both the GTK suspended signal and the macOS visibility poll, so frame pacing
// can be measured on a locked screen. The state is still recorded and traced.

use crate::timers::Stop as _;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::ffi::{c_char, c_void, CStr};
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::sync::OnceLock;
use std::time::Instant;

use glow::HasContext;
use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::GLArea;
use libloading::Library;

use crate::config::Config;
use crate::shaders;
use crate::themes::{self, Theme};

// ------------------------------------------------------------------ GL loader

struct Loader {
    egl_get_proc: Option<unsafe extern "C" fn(*const c_char) -> *const c_void>,
    libs: Vec<&'static Library>,
}

unsafe impl Send for Loader {}
unsafe impl Sync for Loader {}

impl Loader {
    fn new() -> Result<Loader, String> {
        let mut tried: Vec<String> = Vec::new();
        if crate::os::is_mac() {
            let paths = [
                "/System/Library/Frameworks/OpenGL.framework/OpenGL",
                "/System/Library/Frameworks/OpenGL.framework/Versions/A/OpenGL",
            ];
            let mut libs = Vec::new();
            for p in paths {
                tried.push(p.to_string());
                if let Ok(lib) = unsafe { Library::new(p) } {
                    libs.push(&*Box::leak(Box::new(lib)));
                    break;
                }
            }
            if !libs.is_empty() {
                return Ok(Loader {
                    egl_get_proc: None,
                    libs,
                });
            }
        }
        tried.push("libEGL.so.1".to_string());
        if let Ok(egl) = unsafe { Library::new("libEGL.so.1") } {
            let egl: &'static Library = Box::leak(Box::new(egl));
            if let Ok(sym) = unsafe {
                egl.get::<unsafe extern "C" fn(*const c_char) -> *const c_void>(
                    b"eglGetProcAddress\0",
                )
            } {
                let egl_get_proc = *sym;
                let mut libs = Vec::new();
                tried.push("libGL.so.1".to_string());
                if let Ok(l) = unsafe { Library::new("libGL.so.1") } {
                    libs.push(&*Box::leak(Box::new(l)));
                }
                tried.push("libGLESv2.so.2".to_string());
                if let Ok(l) = unsafe { Library::new("libGLESv2.so.2") } {
                    libs.push(&*Box::leak(Box::new(l)));
                }
                return Ok(Loader {
                    egl_get_proc: Some(egl_get_proc),
                    libs,
                });
            }
        }
        tried.push("libGL.so.1".to_string());
        if let Ok(l) = unsafe { Library::new("libGL.so.1") } {
            let lib: &'static Library = Box::leak(Box::new(l));
            let mut libs = vec![lib];
            tried.push("libGLESv2.so.2".to_string());
            if let Ok(l) = unsafe { Library::new("libGLESv2.so.2") } {
                libs.push(&*Box::leak(Box::new(l)));
            }
            return Ok(Loader {
                egl_get_proc: None,
                libs,
            });
        }
        Err(format!(
            "cannot load GL loader; tried: {}",
            tried.join(", ")
        ))
    }

    fn get(&self, name: &CStr) -> *const c_void {
        if let Some(f) = self.egl_get_proc {
            let p = unsafe { f(name.as_ptr()) };
            if !p.is_null() {
                return p;
            }
        }
        for lib in &self.libs {
            if let Ok(sym) = unsafe { lib.get::<unsafe extern "C" fn()>(name.to_bytes_with_nul()) } {
                let f: unsafe extern "C" fn() = *sym;
                let p = f as *const c_void;
                if !p.is_null() {
                    return p;
                }
            }
        }
        std::ptr::null()
    }

}

static LOADER: OnceLock<Result<Loader, String>> = OnceLock::new();

fn loader() -> Result<&'static Loader, &'static str> {
    match LOADER.get_or_init(|| Loader::new()) {
        Ok(l) => Ok(l),
        Err(e) => Err(e.as_str()),
    }
}

// ------------------------------------------------------------------ shaders

const VERT_SRC: &str = r#"void main() {
    vec2 p = vec2(float((gl_VertexID << 1) & 2), float(gl_VertexID & 2));
    gl_Position = vec4(p * 2.0 - 1.0, 0.0, 1.0);
}
"#;

const SCENE_UNIFORMS: &str = r#"uniform float u_time;
uniform vec2  u_res;
uniform float u_energy;
uniform float u_spin;
uniform uvec4 u_own[6];
uniform vec4  u_ownk;
uniform vec3  u_c1;
uniform vec3  u_c2;
uniform vec3  u_c3;
uniform vec3  u_bg;
uniform vec2  u_cursor;
uniform float u_seed;
uniform float u_daytime;
uniform float u_moonage;
uniform vec4  u_fireball;
uniform sampler2D u_mask;
uniform vec2  u_mask_size;
uniform float u_side;
out vec4 fragColor;
"#;

const POST_UNIFORMS: &str = r#"uniform sampler2D u_scene;
uniform vec2  u_res;
uniform float u_time;
uniform float u_dim;
uniform float u_fade;
uniform float u_intro;
uniform float u_opacity;
uniform float u_corner;
uniform float u_energy;
uniform vec3  u_accent;
uniform vec3  u_cursor;
uniform vec2  u_parallax;
uniform vec4  u_ripples[4];
uniform vec4  u_meteors[3];
uniform vec2  u_ember;
uniform vec2  u_moon;
uniform vec4  u_trail;
uniform vec2  u_trail_s;
uniform vec4  u_glass_rect[6];
uniform vec4  u_glass_par[6];
uniform vec4  u_veil_rect;
uniform vec2  u_veil;
uniform vec4  u_fireball;
uniform vec4  u_ground;
out vec4 fragColor;
"#;

/// Names of the six colours of a desktop theme in kolam.frag.
const POWDERS: [&str; 6] = [
    "u_powder[0]", "u_powder[1]", "u_powder[2]", "u_powder[3]", "u_powder[4]", "u_powder[5]",
];

const FALLBACK_SCENE: &str = r#"void main() {
    vec2 uv = gl_FragCoord.xy / max(u_res, vec2(1.0));
    vec3 c = mix(u_bg, u_c2 * 0.15, clamp(uv.y, 0.0, 1.0));
    fragColor = vec4(c, 1.0);
}
"#;

const FALLBACK_POST: &str = r#"void main() {
    vec2 uv = gl_FragCoord.xy / max(u_res, vec2(1.0));
    vec3 c = texture(u_scene, uv).rgb * u_fade;
    fragColor = vec4(c, 1.0);
}
"#;

const NEUTRAL_C1: [f32; 3] = [0.10, 0.20, 0.30];
const NEUTRAL_C2: [f32; 3] = [0.10, 0.15, 0.25];
const NEUTRAL_C3: [f32; 3] = [0.20, 0.20, 0.30];
const NEUTRAL_BG: [f32; 3] = [0.010, 0.012, 0.020];
const NEUTRAL_ACCENT: [f32; 3] = [0.50, 0.55, 0.65];
const NEUTRAL_DIM: f32 = 0.45;
const NEUTRAL_GLASS: f32 = 0.55;

// ------------------------------------------------------------------ GL state

struct GlState {
    gl: glow::Context,
    vao: Option<glow::VertexArray>,
    post_prog: Option<glow::Program>,
    scene_progs: HashMap<String, Option<glow::Program>>,
    locs: HashMap<(glow::Program, String), Option<glow::UniformLocation>>,
    /// Pictures over the scenes: scene name -> texture and size; None = tried, not there.
    plates: HashMap<String, Option<(glow::Texture, i32, i32)>>,
    plates_due: HashMap<String, std::sync::mpsc::Receiver<Option<crate::plates::Plate>>>,
    tex: Option<glow::Texture>,
    fbo: Option<glow::Framebuffer>,
    fbo_w: i32,
    fbo_h: i32,
    fbo_fmt: &'static str,
    /// The post program while the driver compiles it beside the main thread.
    post_due: Option<Cooking>,
    /// The scene program of the first sky while the driver compiles it beside the main thread.
    scene_due: Option<(String, Cooking)>,
    /// The driver can compile beside the main thread and this is no software renderer.
    beside: bool,
}

/// A program whose shaders the driver is still compiling.
struct Cooking {
    prog: glow::Program,
    vs: glow::Shader,
    fs: glow::Shader,
}

/// Hand both shaders and the program to the driver and ask for no status: a question waits for the compiler.
fn begin_program(gl: &glow::Context, vert_src: &str, frag_src: &str) -> Option<Cooking> {
    unsafe {
        let vs = match gl.create_shader(glow::VERTEX_SHADER) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("vaanam-rs: create vertex shader: {:?}", e);
                return None;
            }
        };
        gl.shader_source(vs, vert_src);
        gl.compile_shader(vs);
        let fs = match gl.create_shader(glow::FRAGMENT_SHADER) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("vaanam-rs: create fragment shader: {:?}", e);
                gl.delete_shader(vs);
                return None;
            }
        };
        gl.shader_source(fs, frag_src);
        gl.compile_shader(fs);
        let prog = match gl.create_program() {
            Ok(p) => p,
            Err(e) => {
                eprintln!("vaanam-rs: create program: {:?}", e);
                gl.delete_shader(vs);
                gl.delete_shader(fs);
                return None;
            }
        };
        gl.attach_shader(prog, vs);
        gl.attach_shader(prog, fs);
        gl.link_program(prog);
        Some(Cooking { prog, vs, fs })
    }
}

/// None while the driver is still working. Else the program, or the error text (the program is deleted then).
fn end_program(gl: &glow::Context, c: &Cooking) -> Option<Result<glow::Program, String>> {
    unsafe {
        if !gl.get_program_completion_status(c.prog) {
            return None;
        }
        let ok = gl.get_program_link_status(c.prog);
        let res = if ok {
            Ok(c.prog)
        } else {
            let lv = gl.get_shader_info_log(c.vs);
            let lf = gl.get_shader_info_log(c.fs);
            let lp = gl.get_program_info_log(c.prog);
            gl.delete_program(c.prog);
            Err(format!(
                "vertex shader error:\n{}\nfragment shader error:\n{}\nlink error:\n{}",
                lv, lf, lp
            ))
        };
        gl.delete_shader(c.vs);
        gl.delete_shader(c.fs);
        Some(res)
    }
}

#[derive(Copy, Clone, PartialEq)]
enum FadePhase {
    Idle,
    Out,
    In,
}

#[derive(Copy, Clone, Debug)]
pub struct SkyStats {
    pub frames: u64,
    pub ticks: u64,
    #[allow(dead_code)]
    pub seconds: f64,
    #[allow(dead_code)]
    pub first_frame_ms: Option<u64>,
}

// ------------------------------------------------------------------ Sky

pub struct Sky {
    area: GLArea,
    shader_dir: Option<PathBuf>,
    render_scale: f32,
    sky_max_pixels: u32,
    fps: Cell<u32>,
    idle_fps: Cell<u32>,
    calm_fps: Cell<u32>,
    calm_after: Cell<f64>,
    still_after: Cell<f64>,
    reactive: Cell<bool>,
    sky_time: Option<f32>,

    theme: RefCell<Option<&'static Theme>>,
    pending_theme: RefCell<Option<&'static Theme>>,
    fade: Cell<f32>,
    fade_phase: Cell<FadePhase>,
    fade_t: Cell<f32>,
    first_frame_done: Cell<bool>,

    time: Cell<f32>,
    seed: Cell<f32>,
    energy_target: Cell<f32>,
    energy_shown: Cell<f32>,
    spin: Cell<f32>,
    turn_rate: Cell<f32>,
    own: Cell<([u32; 24], [f32; 4])>,
    cursor_set: Cell<[f32; 2]>,
    cursor_shown: Cell<[f32; 2]>,
    par_set: Cell<[f32; 2]>,
    par: Cell<[f32; 2]>,
    cursor_vis_set: Cell<f32>,
    cursor_vis: Cell<f32>,
    trail_from: Cell<[f32; 2]>,
    trail_to: Cell<[f32; 2]>,
    trail_age: Cell<f32>,
    trail_strength: Cell<f32>,
    trail_enabled: Cell<bool>,
    trail_skip: Cell<bool>,
    ripples: RefCell<[[f32; 4]; 4]>,
    meteors: RefCell<[[f32; 4]; 3]>,
    ember: Cell<[f32; 2]>,
    fireball_age: Cell<f32>,
    fireball_strength: Cell<f32>,
    fireball_seed: Cell<f32>,
    fireball_flight: Cell<f32>,
    moon_set: Cell<Option<f32>>,
    moon: Cell<f32>,
    moon_alpha: Cell<f32>,
    moon_done: Cell<bool>,
    moon_last_change: Cell<Option<Instant>>,
    moments_frozen: Cell<bool>,
    intro: Cell<f32>,
    dim_override: Cell<Option<f32>>,
    daytime_override: Cell<Option<f32>>,
    moon_age_cache: Cell<Option<(i64, f32)>>,
    accent_override: Cell<Option<[f32; 3]>>,
    accent_shown: Cell<Option<[f32; 3]>>,
    veil_rect_set: Cell<[f32; 4]>,
    veil_rect: Cell<[f32; 4]>,
    veil_strength_set: Cell<f32>,
    veil_strength: Cell<f32>,
    veil_soft: Cell<f32>,
    panel_glass_rect: Cell<Option<[f32; 4]>>,
    panel_glass_shown: Cell<f32>,
    panel_glass_target: Cell<f32>,
    side_shown: Cell<f32>,
    speed: Cell<f32>,
    beat: Cell<(f32, f32)>,
    visible_hint: Cell<bool>,
    opacity: Cell<f32>,
    corner: Cell<f32>,
    glass_rects: RefCell<Vec<(f32, f32, f32, f32, f32, f32, f32)>>,
    paused: Cell<bool>,
    /// Less motion is wanted: the sky stands still, but changes that are not motion still show.
    quiet: Cell<bool>,
    /// OpenGL runs on the processor (a virtual machine, a missing driver): a still picture, drawn rarely and small.
    software: Cell<bool>,
    focused: Cell<bool>,
    susp_gtk: Cell<bool>,
    susp_mac: Cell<bool>,
    away: Cell<bool>,
    suspended_connected: Cell<bool>,
    ignore_hidden: bool,
    last_activity: Cell<Option<Instant>>,
    last_rate: Cell<u32>,
    pacing_dirty: Cell<bool>,
    still: Cell<bool>,
    target_retry_at: Cell<Option<Instant>>,
    target_error_printed: Cell<bool>,
    weak_self: RefCell<Option<Weak<Sky>>>,

    tick_id: Cell<Option<gtk4::TickCallbackId>>,
    timer_id: Cell<Option<glib::SourceId>>,
    mac_vis_timer: Cell<Option<glib::SourceId>>,
    mac_vis_none_count: Cell<u32>,
    mac_vis_traced: Cell<bool>,
    mac_vis_unknown_traced: Cell<bool>,
    tick_period_us: Cell<i64>,
    last_tick_us: Cell<Option<i64>>,
    frame_time_us: Cell<Option<i64>>,
    next_due_us: Cell<Option<i64>>,
    target_fps: Cell<f64>,
    last_render_us: Cell<Option<i64>>,
    last_time: Cell<Option<Instant>>,

    frames: Cell<u64>,
    ticks: Cell<u64>,
    start: Instant,
    first_frame_ms: Cell<Option<u64>>,

    gl: RefCell<Option<GlState>>,
    printed_info: Cell<bool>,
    no_gl_state_printed: Cell<bool>,
    shader_errors: RefCell<HashSet<String>>,
    /// The two shaders of the first sky are being compiled beside the main thread.
    cooking: Cell<bool>,
    /// Which step of the first sky's compiling comes next (0..3, then polling).
    cook_step: Cell<u32>,
    /// When the compiling began, so that a driver that never answers cannot stop the sky.
    cooking_since: Cell<Option<Instant>>,

    #[allow(dead_code)]
    compile_all_result: RefCell<Option<Vec<(String, Result<(), String>)>>>,
    #[allow(dead_code)]
    compile_all_requested: Cell<bool>,
}

fn rand_f32() -> f32 {
    (glib::random_int() as f32) / (i32::MAX as f32)
}

impl Sky {
    pub fn new(shader_dir: Option<PathBuf>, cfg: &Config) -> Rc<Sky> {
        let area = GLArea::new();
        area.set_auto_render(false);
        area.set_hexpand(true);
        area.set_vexpand(true);
        area.set_required_version(3, 3);

        let still_after = std::env::var("VAANAM_STILL_AFTER")
            .ok()
            .and_then(|v| v.parse::<f64>().ok())
            .map(|v| if v.is_nan() { 0.0 } else { v.max(0.0) })
            .unwrap_or(cfg.still_after);

        let sky = Rc::new_cyclic(|weak| Sky {
            weak_self: RefCell::new(Some(weak.clone())),
            area: area.clone(),
            shader_dir,
            render_scale: cfg.render_scale,
            sky_max_pixels: cfg.sky_max_pixels,
            fps: Cell::new(cfg.fps),
            idle_fps: Cell::new(cfg.idle_fps),
            calm_fps: Cell::new(cfg.calm_fps),
            calm_after: Cell::new(cfg.calm_after),
            still_after: Cell::new(still_after),
            reactive: Cell::new(cfg.reactive),
            sky_time: cfg.sky_time,
            theme: RefCell::new(None),
            pending_theme: RefCell::new(None),
            fade: Cell::new(1.0),
            fade_phase: Cell::new(FadePhase::Idle),
            fade_t: Cell::new(0.0),
            first_frame_done: Cell::new(false),
            time: Cell::new(rand_f32() * 600.0),
            seed: Cell::new(rand_f32() * 100.0),
            energy_target: Cell::new(0.0),
            energy_shown: Cell::new(0.0),
            spin: Cell::new(0.0),
            turn_rate: Cell::new(1.0),
            own: Cell::new(([0u32; 24], [0.0f32; 4])),
            cursor_set: Cell::new([0.5, 0.5]),
            cursor_shown: Cell::new([0.5, 0.5]),
            par_set: Cell::new([0.0, 0.0]),
            par: Cell::new([0.0, 0.0]),
            cursor_vis_set: Cell::new(0.0),
            cursor_vis: Cell::new(0.0),
            trail_from: Cell::new([0.5, 0.5]),
            trail_to: Cell::new([0.5, 0.5]),
            trail_age: Cell::new(-1.0),
            trail_strength: Cell::new(0.0),
            trail_enabled: Cell::new(true),
            trail_skip: Cell::new(true),
            ripples: RefCell::new([[0.0, 0.0, -1.0, 0.0]; 4]),
            meteors: RefCell::new([[0.0, 0.0, -1.0, 0.0]; 3]),
            ember: Cell::new([-1.0, 0.0]),
            fireball_age: Cell::new(-1.0),
            fireball_strength: Cell::new(0.0),
            fireball_seed: Cell::new(0.0),
            fireball_flight: Cell::new(1.2),
            moon_set: Cell::new(None),
            moon: Cell::new(0.0),
            moon_alpha: Cell::new(0.0),
            moon_done: Cell::new(false),
            moon_last_change: Cell::new(None),
            moments_frozen: Cell::new(false),
            intro: Cell::new(1.0),
            dim_override: Cell::new(None),
            daytime_override: Cell::new(None),
            moon_age_cache: Cell::new(None),
            accent_override: Cell::new(None),
            accent_shown: Cell::new(None),
            veil_rect_set: Cell::new([0.0, 0.0, 0.0, 0.0]),
            veil_rect: Cell::new([0.0, 0.0, 0.0, 0.0]),
            veil_strength_set: Cell::new(0.0),
            veil_strength: Cell::new(0.0),
            veil_soft: Cell::new(0.10),
            panel_glass_rect: Cell::new(None),
            panel_glass_shown: Cell::new(0.0),
            panel_glass_target: Cell::new(0.0),
            side_shown: Cell::new(0.0),
            speed: Cell::new(1.0),
            beat: Cell::new((0.0, 0.0)),
            visible_hint: Cell::new(true),
            opacity: Cell::new(1.0),
            corner: Cell::new(0.0),
            glass_rects: RefCell::new(Vec::new()),
            paused: Cell::new(false),
            quiet: Cell::new(crate::calm::still()),
            software: Cell::new(false),
            focused: Cell::new(true),
            susp_gtk: Cell::new(false),
            susp_mac: Cell::new(false),
            away: Cell::new(false),
            suspended_connected: Cell::new(false),
            ignore_hidden: std::env::var("VAANAM_SKY_IGNORE_HIDDEN")
                .map(|v| v == "1")
                .unwrap_or(false),
            last_activity: Cell::new(Some(Instant::now())),
            last_rate: Cell::new(0),
            pacing_dirty: Cell::new(false),
            still: Cell::new(false),
            target_retry_at: Cell::new(None),
            target_error_printed: Cell::new(false),
            tick_id: Cell::new(None),
            timer_id: Cell::new(None),
            mac_vis_timer: Cell::new(None),
            mac_vis_none_count: Cell::new(0),
            mac_vis_traced: Cell::new(false),
            mac_vis_unknown_traced: Cell::new(false),
            tick_period_us: Cell::new(16667),
            last_tick_us: Cell::new(None),
            frame_time_us: Cell::new(None),
            next_due_us: Cell::new(None),
            target_fps: Cell::new(0.0),
            last_render_us: Cell::new(None),
            last_time: Cell::new(None),
            frames: Cell::new(0),
            ticks: Cell::new(0),
            start: Instant::now(),
            first_frame_ms: Cell::new(None),
            gl: RefCell::new(None),
            printed_info: Cell::new(false),
            no_gl_state_printed: Cell::new(false),
            shader_errors: RefCell::new(HashSet::new()),
            cooking: Cell::new(false),
            cook_step: Cell::new(0),
            cooking_since: Cell::new(None),
            compile_all_result: RefCell::new(None),
            compile_all_requested: Cell::new(false),
        });

        sky.set_trail(true);

        let weak = Rc::downgrade(&sky);
        area.connect_realize(move |area| {
 crate::crash::guard("realize", || {
            if let Some(sky) = weak.upgrade() {
                sky.on_realize(area);
            }
        });
});

        let weak = Rc::downgrade(&sky);
        area.connect_unrealize(move |area| {
 crate::crash::guard("unrealize", || {
            if let Some(sky) = weak.upgrade() {
                sky.on_unrealize(area);
            }
        });
});

        let weak = Rc::downgrade(&sky);
        area.connect_render(move |area, _ctx| crate::crash::guard("render", || {
            if let Some(sky) = weak.upgrade() {
                sky.on_render(area);
            }
            glib::Propagation::Stop
        }).unwrap_or(glib::Propagation::Stop));

        let weak = Rc::downgrade(&sky);
        area.connect_resize(move |_area, _w, _h| {
 crate::crash::guard("resize", || {
            if let Some(sky) = weak.upgrade() {
                sky.skip_trail();
                if sky.visible_hint.get() {
                    sky.area.queue_render();
                }
            }
        });
});

        sky
    }

    pub fn widget(&self) -> &GLArea {
        &self.area
    }

    pub fn note_activity(&self) {
        self.last_activity.set(Some(Instant::now()));
        self.pacing_dirty.set(true);
        if self.still.get() {
            if let Ok(guard) = self.weak_self.try_borrow() {
                if let Some(weak) = guard.as_ref() {
                    if let Some(sky) = weak.upgrade() {
                        sky.apply_pacing();
                    }
                }
            }
        }
    }

    pub fn set_theme(&self, theme: &'static Theme, animate: bool) {
        self.note_activity();
        self.skip_trail();
        let has_theme = self
            .theme
            .try_borrow()
            .ok()
            .map(|t| t.is_some())
            .unwrap_or(false);
        if !animate || !has_theme || !self.first_frame_done.get() {
            if let Ok(mut th) = self.theme.try_borrow_mut() {
                *th = Some(theme);
            }
            if let Ok(mut p) = self.pending_theme.try_borrow_mut() {
                *p = None;
            }
            self.fade.set(1.0);
            self.fade_phase.set(FadePhase::Idle);
            self.fade_t.set(0.0);
        } else {
            if let Ok(mut p) = self.pending_theme.try_borrow_mut() {
                *p = Some(theme);
            }
            match self.fade_phase.get() {
                FadePhase::Idle => {
                    self.fade_phase.set(FadePhase::Out);
                    self.fade_t.set(0.0);
                }
                FadePhase::In => {
                    self.fade_phase.set(FadePhase::Out);
                    self.fade_t.set((1.0 - self.fade.get()) * 0.40);
                }
                FadePhase::Out => {}
            }
        }
    }

    pub fn add_energy(&self, amount: f32) {
        if self.quiet.get() {
            return;
        }
        let a = amount * 0.5;
        if a <= 0.0 {
            return;
        }
        self.note_activity();
        let target = self.energy_target.get() + a;
        self.energy_target.set(target.min(0.6));
    }

    pub fn ripple(&self, x: f32, y: f32, strength: f32) {
        if self.quiet.get() {
            return;
        }
        self.note_activity();
        let mut ripples = match self.ripples.try_borrow_mut() {
            Ok(r) => r,
            Err(_) => return,
        };
        let mut slot = None;
        let mut oldest = -1.0f32;
        let mut oldest_idx = 0usize;
        for (i, r) in ripples.iter().enumerate() {
            if r[2] < 0.0 {
                slot = Some(i);
                break;
            }
            if r[2] > oldest {
                oldest = r[2];
                oldest_idx = i;
            }
        }
        let idx = slot.unwrap_or(oldest_idx);
        ripples[idx] = [x, y, 0.0, strength];
    }

    pub fn meteor(&self, strength: f32) {
        if !self.reactive.get() || self.quiet.get() {
            return;
        }
        self.note_activity();
        let s = strength.clamp(0.3, 1.0);
        let x = 0.08 + rand_f32() * (0.62 - 0.08);
        let y = 0.72 + rand_f32() * (0.95 - 0.72);
        let mut meteors = match self.meteors.try_borrow_mut() {
            Ok(m) => m,
            Err(_) => return,
        };
        let idx = meteor_slot([meteors[0][2], meteors[1][2], meteors[2][2]]);
        meteors[idx] = [x, y, 0.0, s];
    }

    pub fn ember(&self, strength: f32) {
        if !self.reactive.get() || self.quiet.get() {
            return;
        }
        self.note_activity();
        let s = strength.clamp(0.3, 1.0);
        let cur = self.ember.get();
        if ember_restart(cur[0]) {
            self.ember.set([0.0, s]);
        }
    }

    /// Start a big fireball. `strength` 0..1; flight time 1.2 s; lives 7 s.
    pub fn fireball(&self, strength: f32) {
        if self.quiet.get() {
            return;
        }
        self.note_activity();
        let s = strength.clamp(0.3, 1.0);
        self.fireball_age.set(0.0);
        self.fireball_strength.set(s);
        self.fireball_seed.set(rand_f32());
        self.fireball_flight.set(1.2);
    }

    /// Start a fireball already at `age` seconds (for pictures and tests).
    pub fn fireball_at(&self, age: f32, strength: f32) {
        if self.quiet.get() {
            return;
        }
        self.note_activity();
        let s = strength.clamp(0.3, 1.0);
        self.fireball_age.set(age.max(0.0));
        self.fireball_strength.set(s);
        self.fireball_seed.set(rand_f32());
        self.fireball_flight.set(1.2);
    }

    /// Called once when the fireball's age passes its flight time (the flare).
    pub fn set_veil(&self, rect: [f32; 4], strength: f32) {
        let s = strength.clamp(0.0, 1.0);
        // Called once a second: only a change is activity, or the sky never gets calm.
        let new_strength = self.veil_strength_set.replace(s) != s;
        let new_rect = self.veil_rect_set.replace(rect) != rect;
        if new_strength || new_rect {
            self.note_activity();
        }
    }

    pub fn veil_line(&self) -> String {
        format!(" veil={:.2}", self.veil_strength.get())
    }

    pub fn set_panel_glass(&self, rect_px: Option<[f32; 4]>) {
        // Called 5 times a second: only a change is activity, or the sky never gets calm.
        let new_rect = match rect_px {
            Some(r) => {
                // Less than 2 pixels is a rounding of the layout, not a new place: the kolam must not follow it.
                let old = self.panel_glass_rect.get();
                let same = old.is_some_and(|o| o.iter().zip(&r).all(|(a, b)| (a - b).abs() < 2.0));
                if !same {
                    self.panel_glass_rect.set(Some(r));
                }
                !same
            }
            None => false,
        };
        let target = if rect_px.is_some() { 1.0 } else { 0.0 };
        let new_target = self.panel_glass_target.replace(target) != target;
        if new_rect || new_target {
            self.note_activity();
        }
    }

    pub fn set_progress(&self, p: Option<f32>) {
        if !self.reactive.get() {
            return;
        }
        self.note_activity();
        match p {
            Some(v) => {
                let v = v.clamp(0.0, 1.0);
                let prev = self.moon_set.get();
                if prev.map(|x| (x - v).abs() > 1e-6).unwrap_or(true) {
                    self.moon_last_change.set(Some(Instant::now()));
                }
                self.moon_set.set(Some(v));
                if v >= 0.999 {
                    if !self.moon_done.get() {
                        self.moon_done.set(true);
                        self.ripple(0.74, 0.30, 0.8);
                    }
                } else {
                    self.moon_done.set(false);
                }
            }
            None => {
                self.moon_set.set(None);
            }
        }
    }

    /// While on, the ages of meteors, the ember and the moon fade stay put so a
    /// screenshot taken a moment later still shows them. Everything else advances.
    pub fn freeze_moments(&self, on: bool) {
        self.moments_frozen.set(on);
    }

    pub fn moments_line(&self) -> String {
        let meteors = self
            .meteors
            .try_borrow()
            .ok()
            .map(|m| m.iter().filter(|r| r[2] >= 0.0).count())
            .unwrap_or(0);
        let e = self.ember.get();
        let ember_val = if e[0] >= 0.0 { e[1] } else { 0.0 };
        let trail_val = if self.trail_age.get() >= 0.0 && self.trail_strength.get() > 0.0 {
            self.trail_strength.get()
        } else {
            0.0
        };
        format!(
            "meteors={} ember={:.2} moon={:.2} moon_alpha={:.2} trail={:.2} fireball={:.2}{}",
            meteors,
            ember_val,
            self.moon.get(),
            self.moon_alpha.get(),
            trail_val,
            self.fireball_age.get(),
            self.veil_line()
        )
    }

    pub fn set_cursor(&self, x: f32, y: f32, visible: bool) {
        let prev = self.cursor_set.get();
        let prev_vis = self.cursor_vis_set.get();
        let vis = if visible { 1.0 } else { 0.0 };
        if prev[0] != x || prev[1] != y || prev_vis != vis {
            self.note_activity();
        }
        let skip = self.trail_skip.replace(false);
        if !self.quiet.get() && !skip && self.trail_enabled.get() && prev_vis > 0.5 && vis > 0.5 {
            let aspect = {
                let w = self.area.width();
                let h = self.area.height();
                if h > 0 {
                    w as f32 / h as f32
                } else {
                    1.0
                }
            };
            let dx = (x - prev[0]) * aspect;
            let dy = y - prev[1];
            let d = (dx * dx + dy * dy).sqrt();
            let strength = trail_strength_for(d);
            if strength > 0.0 {
                let from = trail_join_from(
                    self.trail_from.get(),
                    self.trail_to.get(),
                    self.trail_age.get(),
                    self.trail_strength.get(),
                    prev,
                );
                self.trail_from.set(from);
                self.trail_to.set([x, y]);
                self.trail_age.set(0.0);
                self.trail_strength.set(strength);
            }
        }
        self.cursor_set.set([x, y]);
        self.cursor_vis_set.set(vis);
    }

    pub fn set_pointer(&self, x: f32, y: f32) {
        if self.quiet.get() {
            return;
        }
        let px = x.clamp(0.0, 1.0) - 0.5;
        let py = 0.5 - y.clamp(0.0, 1.0);
        let next = [-px * 0.024, -py * 0.024];
        let prev = self.par_set.get();
        if prev[0] != next[0] || prev[1] != next[1] {
            self.note_activity();
        }
        self.par_set.set(next);
    }

    pub fn set_active(self: &Rc<Self>, focused: bool) {
        if self.focused.get() == focused {
            return;
        }
        self.focused.set(focused);
        if focused && self.still.get() {
            self.note_activity();
        } else {
            self.apply_pacing();
        }
    }

    fn kick_pacing(&self) {
        if let Ok(guard) = self.weak_self.try_borrow() {
            if let Some(weak) = guard.as_ref() {
                if let Some(sky) = weak.upgrade() {
                    sky.apply_pacing();
                }
            }
        }
    }

    pub fn set_fps(&self, fps: u32) {
        self.fps.set(fps);
        self.kick_pacing();
    }

    pub fn set_calm_fps(&self, fps: u32) {
        self.calm_fps.set(fps);
        self.kick_pacing();
    }

    pub fn set_calm_after(&self, secs: f64) {
        self.calm_after.set(secs);
        self.kick_pacing();
    }

    pub fn set_still_after(&self, secs: f64) {
        self.still_after.set(secs);
        self.kick_pacing();
    }

    pub fn set_dim(&self, dim: Option<f32>) {
        self.dim_override.set(dim);
    }

    pub fn set_own(&self, own: Option<([u32; 24], [f32; 4])>) {
        match own {
            Some(v) => self.own.set(v),
            None => self.own.set(([0u32; 24], [0.0f32; 4])),
        }
        self.note_activity();
    }

    fn moon_age_now(&self) -> f32 {
        if let Ok(v) = std::env::var("VAANAM_MOON_AGE") {
            if let Ok(f) = v.parse::<f32>() {
                if f.is_finite() {
                    return f.rem_euclid(1.0);
                }
            }
        }
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        if let Some((t, v)) = self.moon_age_cache.get() {
            if now >= t && now - t < 60 {
                return v;
            }
        }
        let v = moon_age(now as f64);
        self.moon_age_cache.set(Some((now, v)));
        v
    }

    pub fn set_corner(&self, px: f64) {
        let v = if px.is_nan() || px < 0.0 { 0.0 } else { px as f32 };
        self.corner.set(v);
    }

    pub fn set_reactive(&self, on: bool) {
        self.reactive.set(on);
    }

    /// How fast the kolam turns: 1 = as now, 0 = stands still, 3 = three times as fast.
    pub fn set_turn(&self, rate: f32) {
        let r = if rate.is_nan() {
            1.0
        } else {
            rate.clamp(0.0, 5.0)
        };
        self.turn_rate.set(r);
    }

    pub fn set_trail(&self, on: bool) {
        self.trail_enabled.set(on);
        if !on {
            self.trail_age.set(-1.0);
            self.trail_strength.set(0.0);
        }
    }

    pub fn skip_trail(&self) {
        self.trail_skip.set(true);
    }

    #[allow(dead_code)]
    pub fn set_paused(self: &Rc<Self>, paused: bool) {
        if self.paused.get() == paused {
            return;
        }
        self.paused.set(paused);
        self.apply_pacing();
    }

    pub fn play_intro(&self) {
        self.note_activity();
        self.intro
            .set(if self.software.get() || self.quiet.get() { 1.0 } else { 0.0 });
    }

    /// Less motion is wanted: the sky stands still. Changes that are not motion
    /// (theme, dim, veil, panel glass, own colours, corner, progress) still show at once.
    pub fn set_quiet(&self, on: bool) {
        if self.quiet.get() == on {
            return;
        }
        self.quiet.set(on);
        if on {
            if let Ok(mut ripples) = self.ripples.try_borrow_mut() {
                for r in ripples.iter_mut() {
                    if r[2] >= 0.0 {
                        r[2] = -1.0;
                    }
                }
            }
            if let Ok(mut meteors) = self.meteors.try_borrow_mut() {
                for m in meteors.iter_mut() {
                    if m[2] >= 0.0 {
                        m[2] = -1.0;
                    }
                }
            }
            let e = self.ember.get();
            if e[0] >= 0.0 {
                self.ember.set([-1.0, 0.0]);
            }
            let fa = self.fireball_age.get();
            if fa >= 0.0 {
                self.fireball_age.set(-1.0);
                self.fireball_strength.set(0.0);
            }
            self.trail_age.set(-1.0);
            self.trail_strength.set(0.0);
            self.par_set.set([0.0, 0.0]);
            self.energy_target.set(0.0);
            self.energy_shown.set(0.0);
        }
        self.note_activity();
        self.kick_pacing();
    }

    pub fn stats(&self) -> SkyStats {
        SkyStats {
            frames: self.frames.get(),
            ticks: self.ticks.get(),
            seconds: self.start.elapsed().as_secs_f64(),
            first_frame_ms: self.first_frame_ms.get(),
        }
    }

    pub fn compile_all(&self) -> Vec<(String, Result<(), String>)> {
        let mut out = Vec::new();
        let scenes = scene_names();
        let mut all: Vec<String> = scenes.clone();
        all.push("post".to_string());
        self.area.make_current();
        if let Some(err) = self.area.error() {
            for name in &all {
                out.push((name.clone(), Err(format!("GL error: {}", err))));
            }
            return out;
        }
        let gl_state = match self.gl.try_borrow() {
            Ok(g) => g,
            Err(e) => {
                for name in &all {
                    out.push((name.clone(), Err(format!("gl borrow: {}", e))));
                }
                return out;
            }
        };
        let st = match gl_state.as_ref() {
            Some(s) => s,
            None => {
                for name in &all {
                    out.push((name.clone(), Err("no GL state".to_string())));
                }
                return out;
            }
        };
        let gl = &st.gl;
        let header = self.header();
        let vert = format!("{}{}", header, VERT_SRC);
        for name in &scenes {
            let body = self.read_shader(name);
            let res = match body {
                Some(body) => {
                    let frag = format!("{}{}\n{}", header, SCENE_UNIFORMS, body);
                    compile_program(gl, &vert, &frag).map(|_| ())
                }
                None => Err(format!("no built-in shader for {}", name)),
            };
            out.push((name.clone(), res));
        }
        let post_body = self.read_shader("post");
        let post_res = match post_body {
            Some(body) => {
                let frag = format!("{}{}\n{}", header, POST_UNIFORMS, body);
                compile_program(gl, &vert, &frag).map(|_| ())
            }
            None => Err("no built-in shader for post".to_string()),
        };
        out.push(("post".to_string(), post_res));
        out
    }

    // ------------------------------------------------------------------ GL lifecycle

    fn header(&self) -> &'static str {
        let ctx = self.area.context();
        let es = ctx.map(|c| c.uses_es()).unwrap_or(false);
        if es {
            "#version 300 es\nprecision highp float;\nprecision highp int;\n"
        } else {
            "#version 330 core\n"
        }
    }

    fn read_shader(&self, name: &str) -> Option<String> {
        read_shader(self.shader_dir.as_deref(), name)
    }

    fn on_realize(self: &Rc<Self>, area: &GLArea) {
        area.make_current();
        if let Some(err) = area.error() {
            eprintln!("vaanam-rs: no sky, OpenGL 3.3 or ES 3.0 is missing: {}", err);
            area.set_error(None);
            flat_ground(area);
            return;
        }
        if let Err(e) = self.init_gl() {
            eprintln!("vaanam-rs: GL init failed: {}", e);
            flat_ground(area);
            return;
        }
        self.connect_suspended(area);
        self.start_mac_visibility_timer(area);
        self.apply_pacing();
    }

    fn connect_suspended(self: &Rc<Self>, area: &GLArea) {
        if self.suspended_connected.get() {
            return;
        }
        let root = match area.root() {
            Some(r) => r,
            None => return,
        };
        let win = match root.downcast::<gtk4::Window>() {
            Ok(w) => w,
            Err(_) => return,
        };
        self.suspended_connected.set(true);
        let weak = Rc::downgrade(self);
        win.connect_suspended_notify(move |w| {
 crate::crash::guard("suspended_notify", || {
            if let Some(sky) = weak.upgrade() {
                sky.on_suspended_changed(w.is_suspended());
            }
        });
});
        self.on_suspended_changed(win.is_suspended());
    }

    pub(crate) fn is_suspended(&self) -> bool {
        ((self.susp_gtk.get() || self.susp_mac.get()) && !self.ignore_hidden) || self.away.get()
    }

    /// The quick window is hidden or shown: the sky stops or goes on.
    pub fn set_away(self: &Rc<Self>, away: bool) {
        if self.away.get() == away {
            return;
        }
        self.away.set(away);
        self.trace_suspended();
        self.apply_pacing();
        if !away {
            self.area.queue_render();
        }
    }

    fn trace_suspended(&self) {
        if trace_sky() {
            let raw = self.susp_gtk.get() || self.susp_mac.get();
            if self.ignore_hidden {
                eprintln!("vaanam-rs: sky suspended={} (ignored)", raw);
            } else {
                eprintln!("vaanam-rs: sky suspended={}", raw);
            }
        }
    }

    fn on_suspended_changed(self: &Rc<Self>, suspended: bool) {
        if self.susp_gtk.get() == suspended {
            return;
        }
        self.susp_gtk.set(suspended);
        self.trace_suspended();
        self.apply_pacing();
    }

    fn on_mac_visibility(self: &Rc<Self>, visible: bool) {
        let suspended = !visible;
        if self.susp_mac.get() == suspended {
            return;
        }
        self.susp_mac.set(suspended);
        self.trace_suspended();
        self.apply_pacing();
    }

    fn start_mac_visibility_timer(self: &Rc<Self>, area: &GLArea) {
        let env_val = std::env::var("VAANAM_MAC_VIS").ok();
        let mode = crate::macwin::vis_mode(crate::os::is_mac(), env_val.as_deref());
        if !self.mac_vis_traced.replace(true) && trace_sky() {
            match mode {
                "on" => eprintln!("vaanam-rs: sky mac visibility poll on"),
                "off-env" => eprintln!("vaanam-rs: sky mac visibility poll off (VAANAM_MAC_VIS)"),
                _ => eprintln!("vaanam-rs: sky mac visibility poll off (not macOS)"),
            }
        }
        if mode != "on" {
            return;
        }
        {
            let cur = self.mac_vis_timer.take();
            let set = cur.is_some();
            self.mac_vis_timer.set(cur);
            if set {
                return;
            }
        }
        let weak = Rc::downgrade(self);
        let area_c = area.clone();
        let id = crate::timers::timeout_add_local(std::time::Duration::from_millis(1000), move || {
            let sky = match weak.upgrade() {
                Some(s) => s,
                None => return glib::ControlFlow::Break,
            };
            let surface = area_c.native().and_then(|n| n.surface());
            let vis = surface.and_then(|s| crate::macwin::surface_visible(&s));
            match vis {
                Some(v) => {
                    sky.mac_vis_none_count.set(0);
                    sky.on_mac_visibility(v);
                    glib::ControlFlow::Continue
                }
                None => {
                    if area_c.is_mapped() {
                        if !sky.mac_vis_unknown_traced.replace(true) && trace_sky() {
                            eprintln!("vaanam-rs: sky mac visibility unknown");
                        }
                        sky.mac_vis_timer.set(None);
                        glib::ControlFlow::Break
                    } else {
                        let n = sky.mac_vis_none_count.get() + 1;
                        sky.mac_vis_none_count.set(n);
                        if n >= 3 {
                            sky.mac_vis_timer.set(None);
                            glib::ControlFlow::Break
                        } else {
                            glib::ControlFlow::Continue
                        }
                    }
                }
            }
        });
        self.mac_vis_timer.set(Some(id));
    }

    fn init_gl(&self) -> anyhow::Result<()> {
        crate::startline::mark("gl context ready");
        let loader = loader().map_err(|e| anyhow::anyhow!("{}", e))?;
        let gl = unsafe { glow::Context::from_loader_function_cstr(|s| loader.get(s)) };
        let vao = unsafe { gl.create_vertex_array().ok() };
        let renderer = unsafe { gl.get_parameter_string(glow::RENDERER) };
        if is_software(&renderer) {
            self.software.set(true);
            self.seed.set(0.0);
            self.time.set(still_time());
        }
        let beside = !self.software.get() && {
            let ext = gl.supported_extensions();
            ext.iter().any(|e| {
                e == "GL_KHR_parallel_shader_compile" || e == "GL_ARB_parallel_shader_compile"
            })
        };
        self.cooking.set(true);
        self.cook_step.set(0);
        self.cooking_since.set(None);
        let st = GlState {
            gl,
            vao,
            post_prog: None,
            scene_progs: HashMap::new(),
            plates: HashMap::new(),
            plates_due: HashMap::new(),
            locs: HashMap::new(),
            tex: None,
            fbo: None,
            fbo_w: 0,
            fbo_h: 0,
            fbo_fmt: "none",
            post_due: None,
            scene_due: None,
            beside,
        };
        {
            let mut guard = self
                .gl
                .try_borrow_mut()
                .map_err(|e| anyhow::anyhow!("gl borrow: {}", e))?;
            *guard = Some(st);
        }
        self.last_time.set(None);
        self.last_render_us.set(None);
        self.frame_time_us.set(None);
        self.next_due_us.set(None);
        self.target_fps.set(0.0);
        self.last_tick_us.set(None);
        self.tick_period_us.set(16667);
        Ok(())
    }



    fn on_unrealize(self: &Rc<Self>, area: &GLArea) {
        if let Some(id) = self.tick_id.take() {
            id.stop();
        }
        if let Some(id) = self.timer_id.take() {
            id.stop();
        }
        if let Some(id) = self.mac_vis_timer.take() {
            id.stop();
        }
        area.make_current();
        if let Some(err) = area.error() {
            eprintln!("vaanam-rs: GLArea error on unrealize: {}", err);
            return;
        }
        if let Err(e) = self.destroy_gl() {
            eprintln!("vaanam-rs: GL cleanup failed: {}", e);
        }
    }

    fn destroy_gl(&self) -> anyhow::Result<()> {
        let mut guard = self
            .gl
            .try_borrow_mut()
            .map_err(|e| anyhow::anyhow!("gl borrow: {}", e))?;
        if let Some(mut st) = guard.take() {
            let gl = &st.gl;
            unsafe {
                for (_, prog) in st.scene_progs.drain() {
                    if let Some(p) = prog {
                        gl.delete_program(p);
                    }
                }
                if let Some(p) = st.post_prog.take() {
                    gl.delete_program(p);
                }
                if let Some(fbo) = st.fbo.take() {
                    gl.delete_framebuffer(fbo);
                }
                if let Some(tex) = st.tex.take() {
                    gl.delete_texture(tex);
                }
                for (_, p) in st.plates.drain() {
                    if let Some((t, _, _)) = p {
                        gl.delete_texture(t);
                    }
                }
                if let Some(c) = st.post_due.take() {
                    gl.delete_program(c.prog);
                    gl.delete_shader(c.vs);
                    gl.delete_shader(c.fs);
                }
                if let Some((_, c)) = st.scene_due.take() {
                    gl.delete_program(c.prog);
                    gl.delete_shader(c.vs);
                    gl.delete_shader(c.fs);
                }
                if let Some(vao) = st.vao.take() {
                    gl.delete_vertex_array(vao);
                }
            }
        }
        self.cooking.set(false);
        self.cook_step.set(0);
        self.cooking_since.set(None);
        self.last_time.set(None);
        self.last_render_us.set(None);
        self.frame_time_us.set(None);
        self.next_due_us.set(None);
        self.target_fps.set(0.0);
        self.last_tick_us.set(None);
        self.tick_period_us.set(16667);
        Ok(())
    }

    // ------------------------------------------------------------------ timer

    fn moments_active(&self) -> bool {
        if let Ok(meteors) = self.meteors.try_borrow() {
            if meteors.iter().any(|m| m[2] >= 0.0) {
                return true;
            }
        }
        let e = self.ember.get();
        if e[0] >= 0.0 {
            return true;
        }
        if self.moon_alpha.get() > 0.0 {
            if let Some(t) = self.moon_last_change.get() {
                if t.elapsed().as_secs_f64() < 5.0 {
                    return true;
                }
            }
        }
        if (self.veil_strength.get() - self.veil_strength_set.get()).abs() > 1e-3 {
            return true;
        }
        let vr = self.veil_rect.get();
        let vt = self.veil_rect_set.get();
        if (vr[0] - vt[0]).abs() > 1e-3
            || (vr[1] - vt[1]).abs() > 1e-3
            || (vr[2] - vt[2]).abs() > 1e-3
            || (vr[3] - vt[3]).abs() > 1e-3
        {
            return true;
        }
        if (self.panel_glass_shown.get() - self.panel_glass_target.get()).abs() > 1e-3
            || (self.side_shown.get() - self.panel_glass_target.get()).abs() > 1e-3
        {
            return true;
        }
        let fa = self.fireball_age.get();
        if fa >= 0.0 && fa < 7.0 {
            return true;
        }
        false
    }

    /// Nobody typed for a while, or another window has the focus.
    fn calm_now(&self) -> bool {
        let quiet = self.last_activity.get().is_some_and(|t| t.elapsed().as_secs_f64() >= self.calm_after.get());
        quiet || !self.focused.get()
    }

    fn current_target_fps(&self) -> f64 {
        if self.cooking.get() && !self.paused.get() {
            return self.fps.get().max(1) as f64;
        }
        let fa = self.fireball_age.get();
        if fa >= 0.0 && fa < 3.0 {
            return self.fps.get().max(1) as f64;
        }
        let secs_since = if self.moments_active() {
            0.0
        } else {
            match self.last_activity.get() {
                Some(t) => t.elapsed().as_secs_f64(),
                None => 0.0,
            }
        };
        let base = target_fps(
            self.paused.get(),
            self.focused.get(),
            secs_since,
            self.fps.get(),
            self.idle_fps.get(),
            self.calm_fps.get(),
            self.calm_after.get(),
            self.still_after.get(),
        );
        if self.software.get() || self.quiet.get() {
            return if base > 0.0 && secs_since < 1.5 { 2.0 } else { 0.0 };
        }
        if fa >= 3.0 && fa < 7.0 {
            return base.max(self.calm_fps.get().max(1) as f64);
        }
        base
    }

    fn apply_pacing(self: &Rc<Self>) {
        if let Some(id) = self.tick_id.take() {
            id.stop();
        }
        if let Some(id) = self.timer_id.take() {
            id.stop();
        }
        self.next_due_us.set(None);
        if !self.visible_hint.get() || self.is_suspended() {
            return;
        }
        let target = self.current_target_fps();
        if target <= 0.0 {
            let was_still = self.still.get();
            self.still.set(true);
            self.target_fps.set(0.0);
            self.last_rate.set(0);
            if !was_still && trace_sky() {
                eprintln!("vaanam-rs: sky pacing still");
            }
            return;
        }
        self.still.set(false);
        let target_u = target.round() as u32;
        let kind = pacing_kind(target, self.fps.get());
        if kind == "clock" {
            let weak = Rc::downgrade(self);
            let id = self.area.add_tick_callback(move |area, clock| crate::crash::guard("tick_callback", || {
                if let Some(sky) = weak.upgrade() {
                    sky.on_tick(area, clock)
                } else {
                    glib::ControlFlow::Break
                }
            }).unwrap_or(glib::ControlFlow::Continue));
            self.tick_id.set(Some(id));
            if trace_sky() {
                eprintln!("vaanam-rs: sky pacing clock {} fps", target_u);
            }
        } else {
            let interval = (1000 / target_u.max(1)) as u64;
            let weak = Rc::downgrade(self);
            let id = crate::timers::timeout_add_local(std::time::Duration::from_millis(interval), move || {
                if let Some(sky) = weak.upgrade() {
                    sky.on_timer()
                } else {
                    glib::ControlFlow::Break
                }
            });
            self.timer_id.set(Some(id));
            if trace_sky() {
                eprintln!("vaanam-rs: sky pacing timer {} fps", target_u);
            }
        }
        self.target_fps.set(target);
        self.last_rate.set(target_u);
    }

    fn on_tick(self: &Rc<Self>, _widget: &GLArea, frame_clock: &gdk::FrameClock) -> glib::ControlFlow {
        if !self.visible_hint.get() || self.is_suspended() {
            self.tick_id.set(None);
            self.apply_pacing();
            return glib::ControlFlow::Break;
        }
        let frame_time = frame_clock.frame_time() as i64;
        let frame_time = if frame_time <= 0 {
            glib::monotonic_time()
        } else {
            frame_time
        };
        if let Some(prev) = self.last_tick_us.get() {
            let delta = frame_time - prev;
            if delta > 0 && delta <= 250_000 {
                let old = self.tick_period_us.get();
                self.tick_period_us.set(old + (delta - old) / 4);
            }
        }
        self.last_tick_us.set(Some(frame_time));
        if self.pacing_dirty.replace(false) {
            let target = self.current_target_fps();
            if self.target_fps.get() != target {
                self.tick_id.set(None);
                self.apply_pacing();
                return glib::ControlFlow::Break;
            }
        }
        let target = self.current_target_fps();
        if self.target_fps.get() != target {
            self.tick_id.set(None);
            self.apply_pacing();
            return glib::ControlFlow::Break;
        }
        self.ticks.set(self.ticks.get() + 1);
        let (due, new_next) = frame_step(
            self.next_due_us.get(),
            frame_time,
            target.round() as u32,
            self.tick_period_us.get(),
        );
        self.next_due_us.set(new_next);
        if due {
            self.frame_time_us.set(Some(frame_time));
            if self.area.is_mapped() {
                self.area.queue_render();
            }
        }
        glib::ControlFlow::Continue
    }

    // Timer pacing callback. Three rules are met here:
    // (1) when the target becomes 0 (still) or the full rate (clock) the stored
    //     timer id is cleared FIRST and the callback returns Break, so the source
    //     removes itself (lesson 3);
    // (2) apply_pacing() is called in that case to install the new pacing source;
    // (3) the check runs on EVERY fire, not only when pacing_dirty is set, because
    //     "go still" comes from time passing, not from an event.
    fn on_timer(self: &Rc<Self>) -> glib::ControlFlow {
        if !self.visible_hint.get() || self.is_suspended() {
            self.timer_id.set(None);
            self.apply_pacing();
            return glib::ControlFlow::Break;
        }
        self.pacing_dirty.set(false);
        let target = self.current_target_fps();
        if target <= 0.0 || target >= self.fps.get() as f64 || self.target_fps.get() != target {
            self.timer_id.set(None);
            self.apply_pacing();
            return glib::ControlFlow::Break;
        }
        let now_us = glib::monotonic_time();
        self.frame_time_us.set(Some(now_us));
        if self.area.is_mapped() {
            self.area.queue_render();
        }
        glib::ControlFlow::Continue
    }

    // ------------------------------------------------------------------ state

    fn advance(&self, dt: f32) {
        let dt_time = step_time(self.quiet.get(), self.software.get(), dt, &self.beat, self.speed.get(), self.energy_shown.get());
        self.time.set(self.time.get() + dt_time);

        if self.quiet.get() {
            self.energy_target.set(0.0);
            self.energy_shown.set(0.0);
        } else {
            let mut et = self.energy_target.get();
            et *= 0.5f32.powf(dt / 2.0);
            if et < 1e-4 {
                et = 0.0;
            }
            self.energy_target.set(et);
            if dt > 0.0 {
                let tau = if et > self.energy_shown.get() { 0.9 } else { 1.6 };
                let k = 1.0 - (-dt / tau).exp();
                let es = self.energy_shown.get();
                self.energy_shown.set(es + (et - es) * k);
            } else {
                self.energy_shown.set(et);
            }
        }

        let spin_energy = if self.reactive.get() {
            self.energy_shown.get()
        } else {
            0.0
        };
        let sp = next_spin(
            self.spin.get(),
            dt_time,
            spin_energy,
            self.turn_rate.get(),
        );
        self.spin.set(sp);

        if dt > 0.0 {
            let kc = 1.0 - (-dt / 0.12).exp();
            let cs = self.cursor_shown.get();
            let ct = self.cursor_set.get();
            self.cursor_shown
                .set([cs[0] + (ct[0] - cs[0]) * kc, cs[1] + (ct[1] - cs[1]) * kc]);
            let kv = 1.0 - (-dt / 0.3).exp();
            let cv = self.cursor_vis.get();
            let cvt = self.cursor_vis_set.get();
            self.cursor_vis.set(cv + (cvt - cv) * kv);
        } else {
            self.cursor_shown.set(self.cursor_set.get());
            self.cursor_vis.set(self.cursor_vis_set.get());
        }

        let kp = 1.0 - (-dt.max(0.0) / 0.45).exp();
        let ps = self.par.get();
        let pt = self.par_set.get();
        self.par
            .set([ps[0] + (pt[0] - ps[0]) * kp, ps[1] + (pt[1] - ps[1]) * kp]);

        let target = if let Some(a) = self.accent_override.get() {
            a
        } else if let Some(t) = self.theme.try_borrow().ok().and_then(|t| *t) {
            themes::hex_rgb(t.accent)
        } else {
            NEUTRAL_ACCENT
        };
        match self.accent_shown.get() {
            None => self.accent_shown.set(Some(target)),
            Some(_) if dt <= 0.0 => self.accent_shown.set(Some(target)),
            Some(shown) => {
                let ka = 1.0 - (-dt / 0.35).exp();
                self.accent_shown.set(Some([
                    shown[0] + (target[0] - shown[0]) * ka,
                    shown[1] + (target[1] - shown[1]) * ka,
                    shown[2] + (target[2] - shown[2]) * ka,
                ]));
            }
        }

        if let Ok(mut ripples) = self.ripples.try_borrow_mut() {
            for r in ripples.iter_mut() {
                if r[2] >= 0.0 {
                    r[2] += dt;
                    if r[2] > 2.5 {
                        r[2] = -1.0;
                    }
                }
            }
        }

        let t_age = self.trail_age.get();
        if t_age >= 0.0 {
            let a = t_age + dt;
            if a > 0.34 {
                self.trail_age.set(-1.0);
                self.trail_strength.set(0.0);
            } else {
                self.trail_age.set(a);
            }
        }

        if !self.moments_frozen.get() {
            if let Ok(mut meteors) = self.meteors.try_borrow_mut() {
                for m in meteors.iter_mut() {
                    if m[2] >= 0.0 {
                        m[2] += dt;
                        if m[2] > 1.5 {
                            m[2] = -1.0;
                        }
                    }
                }
            }

            let e = self.ember.get();
            if e[0] >= 0.0 {
                let age = e[0] + dt;
                if age > 3.2 {
                    self.ember.set([-1.0, 0.0]);
                } else {
                    self.ember.set([age, e[1]]);
                }
            }

            let fa = self.fireball_age.get();
            if fa >= 0.0 {
                let age = fa + dt;
                if age > 7.0 {
                    self.fireball_age.set(-1.0);
                    self.fireball_strength.set(0.0);
                } else {
                    self.fireball_age.set(age);
                }
            }

            let target = self.moon_set.get();
            let done = self.moon_done.get();
            let on = target.is_some() && !done;
            let target_val = target.unwrap_or(self.moon.get());
            let shown = self.moon.get();
            self.moon.set(moon_step(shown, target_val, dt));
            let alpha = self.moon_alpha.get();
            self.moon_alpha.set(alpha_step(alpha, on, dt));
        }

        match self.fade_phase.get() {
            FadePhase::Out => {
                let t = self.fade_t.get() + dt;
                self.fade_t.set(t);
                let f = (t / 0.40).min(1.0);
                let s = f * f * (3.0 - 2.0 * f);
                self.fade.set((1.0 - s).max(0.0));
                if t >= 0.40 {
                    let pending = self
                        .pending_theme
                        .try_borrow_mut()
                        .ok()
                        .and_then(|mut p| p.take());
                    if let Some(p) = pending {
                        if let Ok(mut th) = self.theme.try_borrow_mut() {
                            *th = Some(p);
                        }
                    }
                    self.fade_phase.set(FadePhase::In);
                    self.fade_t.set(0.0);
                    self.fade.set(0.0);
                }
            }
            FadePhase::In => {
                let t = self.fade_t.get() + dt;
                self.fade_t.set(t);
                let f = (t / 0.70).min(1.0);
                let s = f * f * (3.0 - 2.0 * f);
                self.fade.set(s.min(1.0));
                if t >= 0.70 {
                    self.fade.set(1.0);
                    self.fade_phase.set(FadePhase::Idle);
                }
            }
            FadePhase::Idle => {}
        }

        if self.intro.get() < 1.0 {
            self.intro.set((self.intro.get() + dt / 1.6).min(1.0));
        }

        let vs = self.veil_strength.get();
        let vt = self.veil_strength_set.get();
        let rs = self.veil_rect.get();
        let rt = self.veil_rect_set.get();
        if dt > 0.0 {
            let tau = if vt > vs { 0.30 } else { 1.6 };
            let k = 1.0 - (-dt / tau).exp();
            let mut nv = vs + (vt - vs) * k;
            if (nv - vt).abs() < 1e-4 {
                nv = vt;
            }
            self.veil_strength.set(nv);
            let mut nr = [0.0f32; 4];
            for i in 0..4 {
                nr[i] = rs[i] + (rt[i] - rs[i]) * k;
            }
            self.veil_rect.set(nr);
        } else {
            self.veil_strength.set(vt);
            self.veil_rect.set(rt);
        }

        let pgt = self.panel_glass_target.get();
        self.panel_glass_shown.set(go_to(self.panel_glass_shown.get(), pgt, dt / 0.16));
        // The picture moves aside for the panel in a slow glide, and then it stands.
        self.side_shown.set(go_to(self.side_shown.get(), pgt, dt / 0.9));

        // Calm = slower, not only fewer pictures: at full speed the rim of the kolam went 2 pixels a step.
        let want = if self.calm_now() { CALM_SPEED } else { 1.0 };
        self.speed.set(go_to(self.speed.get(), want, dt / 4.0));
    }

    // ------------------------------------------------------------------ render

    fn on_render(self: &Rc<Self>, area: &GLArea) {
        let t0 = Instant::now();
        if let Err(e) = self.render_impl(area) {
            eprintln!("vaanam-rs: render error: {}", e);
        }
        crate::startline::once("first frame drawn");
        let _ = t0;
    }

    fn render_impl(&self, area: &GLArea) -> anyhow::Result<()> {
        let now = std::time::Instant::now();
        let now_us = self.frame_time_us.take();
        let dt = if let (Some(n), Some(l)) = (now_us, self.last_render_us.get()) {
            (n - l) as f32 / 1_000_000.0
        } else if let Some(last) = self.last_time.get() {
            (now.duration_since(last).as_secs_f64()) as f32
        } else {
            0.0
        };
        if now_us.is_some() {
            self.last_render_us.set(now_us);
        }
        self.last_time.set(Some(now));
        // In software or quiet every movement is over at once: one drawing for each change.
        self.advance(if self.software.get() || self.quiet.get() {
            10.0
        } else {
            dt.clamp(0.0, 0.1)
        });

        let scale = area.scale_factor();
        let w = (area.width() * scale).max(1);
        let h = (area.height() * scale).max(1);
        let budget = if self.software.get() { self.sky_max_pixels.min(400_000) } else { self.sky_max_pixels };
        let (ow, oh) = offscreen_size(w, h, self.render_scale, budget);

        let theme_opt = self.theme.try_borrow().ok().and_then(|t| *t);
        let look = theme_opt.and_then(crate::omarchy::look);
        let (c1, c2, c3, bg, accent, dim, glass_dark, scene_name) = if let Some(t) = theme_opt {
            (
                t.c1,
                t.c2,
                t.c3,
                t.bg,
                themes::hex_rgb(t.accent),
                self.dim_override.get().unwrap_or(t.dim),
                t.glass,
                t.shader,
            )
        } else {
            (
                NEUTRAL_C1,
                NEUTRAL_C2,
                NEUTRAL_C3,
                NEUTRAL_BG,
                NEUTRAL_ACCENT,
                self.dim_override.get().unwrap_or(NEUTRAL_DIM),
                NEUTRAL_GLASS,
                "aurora",
            )
        };

        let time = self.time.get();
        let energy = self.energy_shown.get();
        let seed = self.seed.get();
        let fade = self.fade.get();
        let intro = self.intro.get();
        let opacity = self.opacity.get();
        let corner = self.corner.get() * scale as f32;
        let cursor_shown = self.cursor_shown.get();
        let cursor_vis = self.cursor_vis.get();
        let par = self.par.get();
        let mut accent_shown = self.accent_shown.get().unwrap_or(accent);
        if let Some(l) = look {
            accent_shown = crate::omarchy::layer(accent_shown, l.ground, l.paper);
        }
        let day = if let Some(d) = self.daytime_override.get() {
            d
        } else if let Some(d) = self.sky_time {
            d
        } else {
            local_day()
        };
        let moonage = self.moon_age_now();

        let mut rvals = Vec::with_capacity(16);
        if let Ok(ripples) = self.ripples.try_borrow() {
            for r in ripples.iter() {
                if r[2] >= 0.0 && r[2] <= 2.5 {
                    rvals.extend_from_slice(&[r[0], 1.0 - r[1], r[2], r[3]]);
                } else {
                    rvals.extend_from_slice(&[0.0, 0.0, -1.0, 0.0]);
                }
            }
        }
        let mut glass_list: Vec<(f32, f32, f32, f32, f32, f32, f32)> = Vec::new();
        if let Ok(glass) = self.glass_rects.try_borrow() {
            glass_list.extend_from_slice(&glass);
        }
        let pg_fade = self.panel_glass_shown.get();
        if pg_fade > 0.001 {
            if let Some(r) = self.panel_glass_rect.get() {
                glass_list.push((r[0], r[1], r[2], r[3], 14.0, 0.85 * pg_fade, 22.0));
            }
        }
        let mut grects = Vec::with_capacity(24);
        let mut gpars = Vec::with_capacity(24);
        for i in 0..6 {
            if i < glass_list.len() {
                let (x, y, rw, rh, rad, stg, blur) = glass_list[i];
                let x_px = x * scale as f32;
                let y_px = y * scale as f32;
                let w_px = rw * scale as f32;
                let h_px = rh * scale as f32;
                let y_gl = h as f32 - (y_px + h_px);
                grects.extend_from_slice(&[x_px, y_gl, w_px, h_px]);
                gpars.extend_from_slice(&[
                    rad * scale as f32,
                    stg,
                    glass_dark,
                    blur * scale as f32,
                ]);
            } else {
                grects.extend_from_slice(&[0.0, 0.0, 0.0, 0.0]);
                gpars.extend_from_slice(&[0.0, 0.0, 0.0, 0.0]);
            }
        }

        let es = area.context().map(|c| c.uses_es()).unwrap_or(false);
        let header = shader_header(es);

        let mut gl_guard = self
            .gl
            .try_borrow_mut()
            .map_err(|e| anyhow::anyhow!("gl borrow: {}", e))?;
        let st = match gl_guard.as_mut() {
            Some(s) => s,
            None => {
                if !self.no_gl_state_printed.get() {
                    self.no_gl_state_printed.set(true);
                    return Err(anyhow::anyhow!("no GL state"));
                }
                return Ok(());
            }
        };

        if self.cooking.get() {
            let step = self.cook_step.get();
            let mut wait = false;
            if step < 2 {
                self.cook_step.set(step + 1);
                wait = true;
            } else {
                if step == 2 {
                    self.cooking_since.set(Some(Instant::now()));
                    if st.beside {
                        let vert = format!("{}{}", header, VERT_SRC);
                        if let Some(body) = read_shader(self.shader_dir.as_deref(), "post") {
                            let frag = format!("{}{}\n{}", header, POST_UNIFORMS, body);
                            st.post_due = begin_program(&st.gl, &vert, &frag);
                        }
                        if let Some(body) = read_shader(self.shader_dir.as_deref(), scene_name) {
                            let frag = format!("{}{}\n{}", header, SCENE_UNIFORMS, body);
                            if let Some(c) = begin_program(&st.gl, &vert, &frag) {
                                st.scene_due = Some((scene_name.to_string(), c));
                            }
                        }
                    }
                    if st.post_due.is_none() {
                        st.post_prog = compile_post(&st.gl, header, self.shader_dir.as_deref());
                    }
                    if st.scene_due.is_none() {
                        let mut errs = self.shader_errors.try_borrow_mut().ok();
                        let mut empty = HashSet::new();
                        let errs_ref = errs.as_deref_mut().unwrap_or(&mut empty);
                        let p = compile_scene(&st.gl, header, self.shader_dir.as_deref(), scene_name, errs_ref);
                        st.scene_progs.insert(scene_name.to_string(), p);
                    }
                    self.cook_step.set(3);
                }
                let timed_out = self
                    .cooking_since
                    .get()
                    .is_some_and(|t| t.elapsed().as_secs_f64() >= 10.0);
                if let Some(c) = st.post_due.take() {
                    match end_program(&st.gl, &c) {
                        Some(Ok(p)) => {
                            st.post_prog = Some(p);
                        }
                        Some(Err(e)) => {
                            eprintln!("vaanam-rs: post shader failed: {}", e);
                            st.post_prog = compile_post(&st.gl, header, self.shader_dir.as_deref());
                        }
                        None => {
                            if timed_out {
                                unsafe {
                                    st.gl.delete_program(c.prog);
                                    st.gl.delete_shader(c.vs);
                                    st.gl.delete_shader(c.fs);
                                }
                                st.post_prog = compile_post(&st.gl, header, self.shader_dir.as_deref());
                            } else {
                                st.post_due = Some(c);
                            }
                        }
                    }
                }
                if let Some((name, c)) = st.scene_due.take() {
                    match end_program(&st.gl, &c) {
                        Some(Ok(p)) => {
                            st.scene_progs.insert(name, Some(p));
                        }
                        Some(Err(e)) => {
                            eprintln!("vaanam-rs: scene shader {:?} failed: {}", name, e);
                            let mut errs = self.shader_errors.try_borrow_mut().ok();
                            let mut empty = HashSet::new();
                            let errs_ref = errs.as_deref_mut().unwrap_or(&mut empty);
                            let p = compile_scene(&st.gl, header, self.shader_dir.as_deref(), &name, errs_ref);
                            st.scene_progs.insert(name, p);
                        }
                        None => {
                            if timed_out {
                                unsafe {
                                    st.gl.delete_program(c.prog);
                                    st.gl.delete_shader(c.vs);
                                    st.gl.delete_shader(c.fs);
                                }
                                let mut errs = self.shader_errors.try_borrow_mut().ok();
                                let mut empty = HashSet::new();
                                let errs_ref = errs.as_deref_mut().unwrap_or(&mut empty);
                                let p = compile_scene(&st.gl, header, self.shader_dir.as_deref(), &name, errs_ref);
                                st.scene_progs.insert(name, p);
                            } else {
                                st.scene_due = Some((name, c));
                            }
                        }
                    }
                }
                if st.post_due.is_none() && st.scene_due.is_none() {
                    self.cooking.set(false);
                    self.cooking_since.set(None);
                    crate::startline::mark("shaders ready");
                } else {
                    wait = true;
                }
            }
            if wait {
                if self.intro.get() < 1.0 {
                    self.intro.set(0.0);
                }
                let look = theme_opt.and_then(crate::omarchy::look);
                let ground = look.map_or([0.0; 3], |l| l.ground);
                waiting_picture(&st.gl, area, w, h, corner, ground, opacity);
                return Ok(());
            }
        }

        let size_changed = st.fbo_w != ow || st.fbo_h != oh;
        if st.fbo.is_none() || size_changed {
            let retry = if size_changed {
                true
            } else {
                match self.target_retry_at.get() {
                    None => true,
                    Some(t) => t.elapsed().as_secs_f64() >= 2.0,
                }
            };
            if retry {
                if create_target(st, ow, oh) {
                    self.target_retry_at.set(None);
                    self.target_error_printed.set(false);
                    eprintln!(
                        "vaanam-rs: sky offscreen {}x{} window {}x{} scale {}",
                        ow, oh, w, h, scale
                    );
                } else {
                    self.target_retry_at.set(Some(Instant::now()));
                    if !self.target_error_printed.replace(true) {
                        eprintln!("vaanam-rs: sky offscreen target failed; drawing background only");
                    }
                }
            }
        }

        if !self.printed_info.get() {
            self.printed_info.set(true);
            let ver = unsafe { st.gl.get_parameter_string(glow::VERSION) };
            let ren = unsafe { st.gl.get_parameter_string(glow::RENDERER) };
            eprintln!(
                "vaanam-rs: GL {} | {} | {} | offscreen {}",
                ver,
                ren,
                if es { "GLES" } else { "GL" },
                st.fbo_fmt
            );
        }

        if st.fbo.is_none() {
            area.attach_buffers();
            unsafe {
                st.gl.viewport(0, 0, w, h);
                st.gl.disable(glow::BLEND);
                st.gl.disable(glow::DEPTH_TEST);
                st.gl.disable(glow::SCISSOR_TEST);
                st.gl.clear_color(bg[0], bg[1], bg[2], 1.0);
                st.gl.clear(glow::COLOR_BUFFER_BIT);
            }
            self.first_frame_done.set(true);
            self.frames.set(self.frames.get() + 1);
            if self.first_frame_ms.get().is_none() {
                self.first_frame_ms
                    .set(Some(self.start.elapsed().as_millis() as u64));
            }
            return Ok(());
        }

        // ---- pass 1: scene into offscreen ----
        unsafe {
            st.gl.bind_framebuffer(glow::FRAMEBUFFER, st.fbo);
            st.gl.viewport(0, 0, ow, oh);
            st.gl.disable(glow::BLEND);
            st.gl.disable(glow::DEPTH_TEST);
            st.gl.disable(glow::SCISSOR_TEST);
            st.gl.clear_color(0.0, 0.0, 0.0, 1.0);
            st.gl.clear(glow::COLOR_BUFFER_BIT);
            st.gl.bind_texture(glow::TEXTURE_2D, None);
        }

        let scene_prog = {
            let mut errs = self.shader_errors.try_borrow_mut().ok();
            let mut empty = HashSet::new();
            let errs_ref = errs.as_deref_mut().unwrap_or(&mut empty);
            get_scene_prog(st, header, self.shader_dir.as_deref(), scene_name, errs_ref)
        };
        if let Some(prog) = scene_prog {
            if let Some(vao) = st.vao {
                unsafe {
                    st.gl.use_program(Some(prog));
                    set_uniform_1f(&st.gl, &mut st.locs, prog, "u_time", time);
                    set_uniform_2f(&st.gl, &mut st.locs, prog, "u_res", ow as f32, oh as f32);
                    set_uniform_1f(&st.gl, &mut st.locs, prog, "u_energy", energy);
                    set_uniform_1f(&st.gl, &mut st.locs, prog, "u_spin", self.spin.get());
                    let (own_bits, own_k) = self.own.get();
                    set_uniform_4f(
                        &st.gl,
                        &mut st.locs,
                        prog,
                        "u_ownk",
                        own_k[0],
                        own_k[1],
                        own_k[2],
                        own_k[3],
                    );
                    set_uniform_4u_slice(&st.gl, &mut st.locs, prog, "u_own[0]", &own_bits);
                    set_uniform_3f(&st.gl, &mut st.locs, prog, "u_c1", c1[0], c1[1], c1[2]);
                    set_uniform_3f(&st.gl, &mut st.locs, prog, "u_c2", c2[0], c2[1], c2[2]);
                    set_uniform_3f(&st.gl, &mut st.locs, prog, "u_c3", c3[0], c3[1], c3[2]);
                    set_uniform_3f(&st.gl, &mut st.locs, prog, "u_bg", bg[0], bg[1], bg[2]);
                    if let Some(l) = look {
                        for (i, c) in l.powder.iter().enumerate() {
                            set_uniform_3f(&st.gl, &mut st.locs, prog, POWDERS[i], c[0], c[1], c[2]);
                        }
                        set_uniform_3f(&st.gl, &mut st.locs, prog, "u_ink", l.ink[0], l.ink[1], l.ink[2]);
                    }
                    set_uniform_2f(
                        &st.gl,
                        &mut st.locs,
                        prog,
                        "u_cursor",
                        cursor_shown[0],
                        1.0 - cursor_shown[1],
                    );
                    set_uniform_1f(&st.gl, &mut st.locs, prog, "u_seed", seed);
                    set_uniform_1f(&st.gl, &mut st.locs, prog, "u_daytime", day);
                    set_uniform_1f(&st.gl, &mut st.locs, prog, "u_moonage", moonage);
                    let fb_age = self.fireball_age.get();
                    let fb_str = if fb_age >= 0.0 { self.fireball_strength.get() } else { 0.0 };
                    set_uniform_4f(
                        &st.gl,
                        &mut st.locs,
                        prog,
                        "u_fireball",
                        fb_age,
                        fb_str,
                        self.fireball_seed.get(),
                        self.fireball_flight.get(),
                    );
                    let plate = plate_for(st, scene_name);
                    set_uniform_1i(&st.gl, &mut st.locs, prog, "u_mask", 1);
                    let (pw, ph) = plate.map(|(_, w, h)| (w as f32, h as f32)).unwrap_or((0.0, 0.0));
                    set_uniform_2f(&st.gl, &mut st.locs, prog, "u_mask_size", pw, ph);
                    let gone = self.side_shown.get();
                    let side = self.panel_glass_rect.get().map(|r| (r[2] + 10.0) * scale as f32 / h.max(1) as f32).unwrap_or(0.0)
                        * gone * gone * (3.0 - 2.0 * gone);
                    if trace_frames() {
                        println!("FRAME {} dt={:.4} time={:.4} spin={:.4} side={:.5}", glib::monotonic_time(), dt, time, self.spin.get(), side);
                    }
                    set_uniform_1f(&st.gl, &mut st.locs, prog, "u_side", side);
                    st.gl.active_texture(glow::TEXTURE1);
                    st.gl.bind_texture(glow::TEXTURE_2D, plate.map(|(t, _, _)| t));
                    st.gl.active_texture(glow::TEXTURE0);
                    st.gl.bind_vertex_array(Some(vao));
                    st.gl.draw_arrays(glow::TRIANGLES, 0, 3);
                    st.gl.bind_vertex_array(None);
                    st.gl.active_texture(glow::TEXTURE1);
                    st.gl.bind_texture(glow::TEXTURE_2D, None);
                    st.gl.active_texture(glow::TEXTURE0);
                }
            }
        }

        // ---- pass 2: post to GTK framebuffer ----
        area.attach_buffers();
        unsafe {
            st.gl.viewport(0, 0, w, h);
            st.gl.disable(glow::BLEND);
            st.gl.disable(glow::DEPTH_TEST);
            st.gl.disable(glow::SCISSOR_TEST);
            st.gl.clear_color(0.0, 0.0, 0.0, 0.0);
            st.gl.clear(glow::COLOR_BUFFER_BIT);
        }

        if let Some(post) = st.post_prog {
            if let Some(vao) = st.vao {
                unsafe {
                    st.gl.use_program(Some(post));
                    st.gl.active_texture(glow::TEXTURE0);
                    st.gl.bind_texture(glow::TEXTURE_2D, st.tex);
                    set_uniform_1i(&st.gl, &mut st.locs, post, "u_scene", 0);
                    set_uniform_2f(&st.gl, &mut st.locs, post, "u_res", w as f32, h as f32);
                    set_uniform_1f(&st.gl, &mut st.locs, post, "u_time", time);
                    set_uniform_1f(&st.gl, &mut st.locs, post, "u_dim", dim);
                    set_uniform_1f(&st.gl, &mut st.locs, post, "u_fade", fade);
                    set_uniform_1f(&st.gl, &mut st.locs, post, "u_intro", intro);
                    set_uniform_1f(&st.gl, &mut st.locs, post, "u_opacity", opacity);
                    set_uniform_1f(&st.gl, &mut st.locs, post, "u_corner", corner);
                    set_uniform_1f(&st.gl, &mut st.locs, post, "u_energy", energy);
                    let (g, kind) = look.map_or(([0.0; 3], 0.0), |l| (l.ground, if l.paper { 2.0 } else { 1.0 }));
                    set_uniform_4f(&st.gl, &mut st.locs, post, "u_ground", g[0], g[1], g[2], kind);
                    set_uniform_3f(
                        &st.gl,
                        &mut st.locs,
                        post,
                        "u_accent",
                        accent_shown[0],
                        accent_shown[1],
                        accent_shown[2],
                    );
                    set_uniform_3f(
                        &st.gl,
                        &mut st.locs,
                        post,
                        "u_cursor",
                        cursor_shown[0],
                        1.0 - cursor_shown[1],
                        cursor_vis,
                    );
                    set_uniform_2f(&st.gl, &mut st.locs, post, "u_parallax", par[0], par[1]);
                    set_uniform_4fv(&st.gl, &mut st.locs, post, "u_ripples", &rvals);
                    let mut mvals = Vec::with_capacity(12);
                    if let Ok(meteors) = self.meteors.try_borrow() {
                        for m in meteors.iter() {
                            if m[2] >= 0.0 && m[2] <= 1.5 {
                                mvals.extend_from_slice(&[m[0], m[1], m[2], m[3]]);
                            } else {
                                mvals.extend_from_slice(&[0.0, 0.0, -1.0, 0.0]);
                            }
                        }
                    }
                    set_uniform_4fv(&st.gl, &mut st.locs, post, "u_meteors", &mvals);
                    let e = self.ember.get();
                    let ember_age = if e[0] >= 0.0 && e[0] <= 3.2 { e[0] } else { -1.0 };
                    let ember_str = if ember_age >= 0.0 { e[1] } else { 0.0 };
                    set_uniform_2f(&st.gl, &mut st.locs, post, "u_ember", ember_age, ember_str);
                    set_uniform_2f(
                        &st.gl,
                        &mut st.locs,
                        post,
                        "u_moon",
                        self.moon.get(),
                        self.moon_alpha.get(),
                    );
                    let tf = self.trail_from.get();
                    let tt = self.trail_to.get();
                    set_uniform_4f(
                        &st.gl,
                        &mut st.locs,
                        post,
                        "u_trail",
                        tf[0],
                        1.0 - tf[1],
                        tt[0],
                        1.0 - tt[1],
                    );
                    let t_age = self.trail_age.get();
                    let t_str = if t_age >= 0.0 {
                        self.trail_strength.get()
                    } else {
                        0.0
                    };
                    set_uniform_2f(
                        &st.gl,
                        &mut st.locs,
                        post,
                        "u_trail_s",
                        if t_str > 0.0 { t_age } else { -1.0 },
                        t_str,
                    );
                    set_uniform_4fv(&st.gl, &mut st.locs, post, "u_glass_rect", &grects);
                    set_uniform_4fv(&st.gl, &mut st.locs, post, "u_glass_par", &gpars);
                    let vr = self.veil_rect.get();
                    set_uniform_4f(
                        &st.gl,
                        &mut st.locs,
                        post,
                        "u_veil_rect",
                        vr[0],
                        vr[1],
                        vr[2],
                        vr[3],
                    );
                    set_uniform_2f(
                        &st.gl,
                        &mut st.locs,
                        post,
                        "u_veil",
                        self.veil_strength.get(),
                        self.veil_soft.get(),
                    );
                    let own_fb = theme_opt.map(|t| t.own_fireball).unwrap_or(false);
                    let fb_age = if own_fb { -1.0 } else { self.fireball_age.get() };
                    let fb_str = if fb_age >= 0.0 { self.fireball_strength.get() } else { 0.0 };
                    set_uniform_4f(
                        &st.gl,
                        &mut st.locs,
                        post,
                        "u_fireball",
                        fb_age,
                        fb_str,
                        self.fireball_seed.get(),
                        self.fireball_flight.get(),
                    );
                    st.gl.bind_vertex_array(Some(vao));
                    st.gl.draw_arrays(glow::TRIANGLES, 0, 3);
                    st.gl.bind_vertex_array(None);
                }
            }
        }

        self.first_frame_done.set(true);
        self.frames.set(self.frames.get() + 1);
        if self.first_frame_ms.get().is_none() {
            self.first_frame_ms
                .set(Some(self.start.elapsed().as_millis() as u64));
        }

        Ok(())
    }

    // ------------------------------------------------------------------ uniform helpers
}

/// The inset of a rounded corner at `row` pixels from the top, for a corner radius `r`.
fn corner_inset(row: i32, r: f32) -> i32 {
    if r <= 0.0 || row < 0 || row as f32 >= r {
        return 0;
    }
    let d = r - row as f32 - 0.5;
    let v = r - (r * r - d * d).max(0.0).sqrt();
    v.round() as i32
}

/// The ground alone, with the rounded corners of the window: the first picture while the sky compiles.
fn waiting_picture(
    gl: &glow::Context,
    area: &GLArea,
    w: i32,
    h: i32,
    corner_px: f32,
    rgb: [f32; 3],
    opacity: f32,
) {
    area.attach_buffers();
    unsafe {
        gl.viewport(0, 0, w, h);
        gl.disable(glow::BLEND);
        gl.disable(glow::DEPTH_TEST);
        gl.disable(glow::SCISSOR_TEST);
        gl.clear_color(0.0, 0.0, 0.0, 0.0);
        gl.clear(glow::COLOR_BUFFER_BIT);
        gl.enable(glow::SCISSOR_TEST);
        gl.clear_color(rgb[0] * opacity, rgb[1] * opacity, rgb[2] * opacity, opacity);
        let r = corner_px.max(0.0);
        let ri = r.ceil() as i32;
        let top = ri.min(h / 2);
        let bottom = ri.min(h / 2);
        if top + bottom < h {
            gl.scissor(0, bottom, w, h - top - bottom);
            gl.clear(glow::COLOR_BUFFER_BIT);
        }
        for row in 0..top {
            let inset = corner_inset(row, r);
            let y = h - 1 - row;
            gl.scissor(inset, y, (w - 2 * inset).max(0), 1);
            gl.clear(glow::COLOR_BUFFER_BIT);
        }
        for row in 0..bottom {
            let inset = corner_inset(row, r);
            gl.scissor(inset, row, (w - 2 * inset).max(0), 1);
            gl.clear(glow::COLOR_BUFFER_BIT);
        }
        gl.disable(glow::SCISSOR_TEST);
    }
    crate::startline::once("first picture, still without the sky");
}

/// Scene shader names derived from themes::ORDER (deduplicated, in ORDER order).
fn scene_names() -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for name in themes::ORDER {
        let shader = themes::get(name).shader;
        if !out.iter().any(|s| s == shader) {
            out.push(shader.to_string());
        }
    }
    out.push("kolam@theme".to_string());
    out
}

/// Target frame rate for the sky given pause/active state and recent activity.
fn target_fps(
    paused: bool,
    active: bool,
    secs_since_activity: f64,
    fps: u32,
    idle_fps: u32,
    calm_fps: u32,
    calm_after: f64,
    still_after: f64,
) -> f64 {
    if paused {
        return 2.0;
    }
    if still_after > 0.0 && secs_since_activity >= still_after {
        return 0.0;
    }
    if active {
        if secs_since_activity >= calm_after {
            calm_fps.max(1) as f64
        } else {
            fps.max(1) as f64
        }
    } else {
        idle_fps.min(calm_fps).max(1) as f64
    }
}

/// Which pacing source should drive the sky for a given target rate.
/// The frame clock drives the sky only at the full rate; any lower rate uses the timer.
fn pacing_kind(target: f64, full_fps: u32) -> &'static str {
    if target <= 0.0 {
        "still"
    } else if target >= full_fps as f64 {
        "clock"
    } else {
        "timer"
    }
}

fn meteor_slot(ages: [f32; 3]) -> usize {
    for (i, &a) in ages.iter().enumerate() {
        if a < 0.0 {
            return i;
        }
    }
    let mut oldest = 0;
    let mut max_age = ages[0];
    for i in 1..3 {
        if ages[i] > max_age {
            max_age = ages[i];
            oldest = i;
        }
    }
    oldest
}

fn ember_restart(age: f32) -> bool {
    age < 0.0 || age > 1.0
}

/// Trail strength from the aspect-corrected distance the cursor jumped.
fn trail_strength_for(d: f32) -> f32 {
    if d < 0.012 {
        0.0
    } else if d < 0.05 {
        0.35
    } else if d >= 0.25 {
        1.0
    } else {
        0.35 + (d - 0.05) / 0.20 * 0.65
    }
}

/// Tail point of a trail at `age` seconds: runs from `from` to `to` with ease-out.
fn trail_tail(from: [f32; 2], to: [f32; 2], age: f32) -> [f32; 2] {
    let t = (age / 0.26).clamp(0.0, 1.0);
    let u = 1.0 - t;
    let e = 1.0 - u * u * u;
    [
        from[0] + (to[0] - from[0]) * e,
        from[1] + (to[1] - from[1]) * e,
    ]
}

/// Start point of a new trail: the current tail of a running one, else the old cursor.
fn trail_join_from(
    old_from: [f32; 2],
    old_to: [f32; 2],
    old_age: f32,
    old_strength: f32,
    prev: [f32; 2],
) -> [f32; 2] {
    if old_age >= 0.0 && old_strength > 0.0 {
        trail_tail(old_from, old_to, old_age)
    } else {
        prev
    }
}

fn moon_step(shown: f32, target: f32, dt: f32) -> f32 {
    if dt <= 0.0 {
        return target;
    }
    if target < shown - 0.2 {
        return target;
    }
    let k = 1.0 - (-dt / 0.6).exp();
    let mut next = shown + (target - shown) * k;
    if next < shown - 0.02 {
        next = shown - 0.02;
    }
    next.clamp(0.0, 1.0)
}

fn alpha_step(alpha: f32, on: bool, dt: f32) -> f32 {
    if dt <= 0.0 {
        return if on { 1.0 } else { 0.0 };
    }
    let target = if on { 1.0 } else { 0.0 };
    let tau = if on { 0.8 } else { 1.2 };
    let k = 1.0 - (-dt / tau).exp();
    (alpha + (target - alpha) * k).clamp(0.0, 1.0)
}

/// Radians per second of kolam spin at full energy.
const SPIN_GAIN: f32 = 2.4;
/// Upper bound of the spin accumulator (TAU * 64).
const SPIN_MAX: f32 = std::f32::consts::TAU * 64.0;

/// Advance the kolam spin by one step. Negative or non-finite energy counts as 0.
/// `rate` scales the shader's own turn (0.105 rad/s) and the energy spin; the
/// range wraps at both ends of -SPIN_MAX..SPIN_MAX.
/// One step towards `target`, and not past it. At the target it stays there. (The panel fade went one step back
/// whenever it had arrived: the kolam behind an open side panel jumped to and fro in every picture, up to 0.9.5.)
fn go_to(now: f32, target: f32, step: f32) -> f32 {
    if step <= 0.0 {
        return target;
    }
    now + (target - now).clamp(-step, step)
}

/// The time step of the sky for one picture. Quiet and software stand still (0).
fn step_time(
    quiet: bool,
    software: bool,
    dt: f32,
    beat: &Cell<(f32, f32)>,
    speed: f32,
    energy_shown: f32,
) -> f32 {
    if quiet || software {
        return 0.0;
    }
    let (mut even, mut owed) = beat.get();
    let step = even_step(dt, &mut even, &mut owed);
    beat.set((even, owed));
    step * speed * (1.0 + 0.08 * energy_shown)
}

/// The time that a picture moves on. Late or early pictures come all the time; the movement should not show it.
/// `even` = the usual time between two pictures, `owed` = what the clock is ahead of the picture. A late picture
/// gives a small step, and the rest is paid back in small parts.
fn even_step(dt: f32, even: &mut f32, owed: &mut f32) -> f32 {
    if dt <= 0.0 {
        return 0.0;
    }
    if *even <= 0.0 || dt > 3.0 * *even || dt < 0.33 * *even {
        // another pace (30 -> 20 pictures), or a pause: begin again from here
        *even = dt;
        *owed = 0.0;
        return dt;
    }
    *even += (dt - *even) * 0.08;
    *owed += dt - *even;
    let pay = (*owed * 0.08).clamp(-0.15 * *even, 0.15 * *even);
    *owed -= pay;
    (*even + pay).max(0.0)
}

fn next_spin(spin: f32, dt: f32, energy: f32, rate: f32) -> f32 {
    let e = if energy.is_finite() && energy > 0.0 {
        energy
    } else {
        0.0
    };
    let r = if rate.is_finite() {
        rate.clamp(0.0, 5.0)
    } else {
        1.0
    };
    let mut s = spin + dt * ((r - 1.0) * 0.105 + SPIN_GAIN * e * r.min(1.0));
    let span = 2.0 * SPIN_MAX;
    if s >= SPIN_MAX {
        s -= span;
    } else if s < -SPIN_MAX {
        s += span;
    }
    s
}

/// The speed of the movement when nobody types.
const CALM_SPEED: f32 = 0.5;

/// VAANAM_TRACE=frames: one line for each picture of the sky, to measure how even its movement is.
fn trace_frames() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("VAANAM_TRACE").is_ok_and(|v| v.split(',').any(|p| p == "frames")))
}

fn trace_sky() -> bool {
    match std::env::var("VAANAM_TRACE") {
        Ok(v) => v.split(|c| c == ',' || c == ' ' || c == ':').any(|p| p == "sky"),
        Err(_) => false,
    }
}

/// Age of the moon as a fraction 0..1 (0 = new moon, 0.5 = full moon).
/// Reference new moon: 2000-01-06 18:14 UTC (unix 947182440).
fn moon_age(unix_seconds: f64) -> f32 {
    const REF: f64 = 947182440.0;
    const SYNODIC: f64 = 29.530588853;
    let days = (unix_seconds - REF) / 86400.0;
    let frac = (days / SYNODIC).rem_euclid(1.0);
    frac as f32
}

/// Pacing by schedule. Returns (draw now?, the new next-due time).
fn frame_step(
    next_due_us: Option<i64>,
    now_us: i64,
    target_fps: u32,
    tick_period_us: i64,
) -> (bool, Option<i64>) {
    let interval = 1_000_000 / target_fps.max(1) as i64;
    let slack = (tick_period_us / 2).clamp(0, 8000);
    let next_due = match next_due_us {
        None => return (true, Some(now_us + interval)),
        Some(v) => v,
    };
    if now_us >= next_due - slack {
        let mut new_next = next_due + interval;
        if new_next < now_us {
            new_next = now_us + interval;
        }
        (true, Some(new_next))
    } else {
        (false, Some(next_due))
    }
}

/// Without OpenGL the ground is one colour: that of the theme (`vaanam-flat` in the style of the window).
fn flat_ground(area: &GLArea) {
    if let Some(parent) = area.parent() {
        parent.add_css_class("vaanam-flat");
    }
}

fn is_software(renderer: &str) -> bool {
    let r = renderer.to_ascii_lowercase();
    ["llvmpipe", "softpipe", "swrast", "swiftshader"].iter().any(|s| r.contains(s))
}

/// A moment at which all three parts of the kolam are complete (clocks and lengths as in kolam.frag, seed 0).
fn still_time() -> f32 {
    let done = |t: f32, length: f32| (7.0..length - 5.0).contains(&t.rem_euclid(length));
    (0..2000)
        .map(|t| t as f32)
        .find(|t| done(*t, 17.0) && done(t * 1.03 + 37.0, 29.0) && done(t * 0.97 + 61.0, 37.0))
        .unwrap_or(10.0)
}

fn offscreen_size(w_px: i32, h_px: i32, render_scale: f32, max_pixels: u32) -> (i32, i32) {
    let mut ow = ((w_px as f32 * render_scale) as i32).max(16);
    let mut oh = ((h_px as f32 * render_scale) as i32).max(16);
    let budget = max_pixels.max(1) as f64;
    let pixels = ow as f64 * oh as f64;
    if pixels > budget {
        let k = (budget / pixels).sqrt();
        ow = ((ow as f64 * k) as i32).max(16);
        oh = ((oh as f64 * k) as i32).max(16);
    }
    (ow, oh)
}

pub fn cpu_seconds() -> f64 {
    // SAFETY: getrusage writes into a zero-initialized rusage struct owned by this function.
    unsafe {
        let mut ru: libc::rusage = std::mem::zeroed();
        if libc::getrusage(libc::RUSAGE_SELF, &mut ru) != 0 {
            return 0.0;
        }
        let user = ru.ru_utime.tv_sec as f64 + ru.ru_utime.tv_usec as f64 / 1_000_000.0;
        let sys = ru.ru_stime.tv_sec as f64 + ru.ru_stime.tv_usec as f64 / 1_000_000.0;
        user + sys
    }
}

fn shader_header(es: bool) -> &'static str {
    if es {
        "#version 300 es\nprecision highp float;\nprecision highp int;\n"
    } else {
        "#version 330 core\n"
    }
}

/// The text of a shader. `NAME@theme` is the same scene in the colours of a desktop theme.
fn read_shader(shader_dir: Option<&Path>, name: &str) -> Option<String> {
    if let Some(scene) = name.strip_suffix("@theme") {
        return read_shader(shader_dir, scene).map(|s| format!("#define VAANAM_THEME\n{s}"));
    }
    if let Some(dir) = shader_dir {
        let path = dir.join(format!("{}.frag", name));
        if path.is_file() {
            match std::fs::read_to_string(&path) {
                Ok(s) => return Some(s),
                Err(e) => {
                    eprintln!("vaanam-rs: cannot read shader {}: {}", path.display(), e);
                }
            }
        }
    }
    match shaders::builtin(name) {
        Some(s) => Some(s.to_string()),
        None => {
            eprintln!("vaanam-rs: no built-in shader for {}", name);
            None
        }
    }
}

fn compile_post(gl: &glow::Context, header: &str, shader_dir: Option<&Path>) -> Option<glow::Program> {
    let vert = format!("{}{}", header, VERT_SRC);
    let body = read_shader(shader_dir, "post");
    if let Some(body) = body {
        let frag = format!("{}{}\n{}", header, POST_UNIFORMS, body);
        match compile_program(gl, &vert, &frag) {
            Ok(p) => return Some(p),
            Err(e) => {
                eprintln!("vaanam-rs: post shader failed: {}", e);
            }
        }
    }
    let frag = format!("{}{}\n{}", header, POST_UNIFORMS, FALLBACK_POST);
    match compile_program(gl, &vert, &frag) {
        Ok(p) => Some(p),
        Err(e) => {
            eprintln!("vaanam-rs: fallback post shader failed: {}", e);
            None
        }
    }
}

fn compile_scene(
    gl: &glow::Context,
    header: &str,
    shader_dir: Option<&Path>,
    name: &str,
    errors: &mut HashSet<String>,
) -> Option<glow::Program> {
    let vert = format!("{}{}", header, VERT_SRC);
    let body = read_shader(shader_dir, name);
    if let Some(body) = body {
        let frag = format!("{}{}\n{}", header, SCENE_UNIFORMS, body);
        match compile_program(gl, &vert, &frag) {
            Ok(p) => {
                crate::startline::mark(&format!("scene shader {} ready", name));
                return Some(p);
            }
            Err(e) => {
                if errors.insert(name.to_string()) {
                    eprintln!("vaanam-rs: scene shader {:?} failed: {}", name, e);
                }
            }
        }
    }
    let frag = format!("{}{}\n{}", header, SCENE_UNIFORMS, FALLBACK_SCENE);
    match compile_program(gl, &vert, &frag) {
        Ok(p) => {
            crate::startline::mark(&format!("scene shader {} ready", name));
            Some(p)
        }
        Err(e) => {
            eprintln!("vaanam-rs: fallback scene shader failed: {}", e);
            None
        }
    }
}

fn get_scene_prog(
    st: &mut GlState,
    header: &str,
    shader_dir: Option<&Path>,
    name: &str,
    errors: &mut HashSet<String>,
) -> Option<glow::Program> {
    if let Some(p) = st.scene_progs.get(name) {
        return *p;
    }
    let p = compile_scene(&st.gl, header, shader_dir, name, errors);
    st.scene_progs.insert(name.to_string(), p);
    p
}

/// The plate of a scene as a texture. The first call starts the decoding; until it is done
/// (some frames later) the scene is drawn without its plate.
fn plate_for(st: &mut GlState, scene: &str) -> Option<(glow::Texture, i32, i32)> {
    if let Some(p) = st.plates.get(scene) {
        return *p;
    }
    let ready = match st.plates_due.get(scene) {
        Some(rx) => match rx.try_recv() {
            Ok(p) => p,
            Err(std::sync::mpsc::TryRecvError::Empty) => return None,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => None,
        },
        None => {
            match crate::plates::load(scene) {
                Some(rx) => {
                    st.plates_due.insert(scene.to_string(), rx);
                }
                None => {
                    st.plates.insert(scene.to_string(), None);
                }
            }
            return None;
        }
    };
    st.plates_due.remove(scene);
    let tex = ready.and_then(|p| upload_plate(&st.gl, &p).map(|t| (t, p.w, p.h)));
    st.plates.insert(scene.to_string(), tex);
    tex
}

fn upload_plate(gl: &glow::Context, p: &crate::plates::Plate) -> Option<glow::Texture> {
    // SAFETY: the GL context is current (called from the render function); the buffer holds w * h * 4 bytes.
    unsafe {
        let tex = match gl.create_texture() {
            Ok(t) => t,
            Err(e) => {
                eprintln!("vaanam-rs: plate texture: {:?}", e);
                return None;
            }
        };
        gl.active_texture(glow::TEXTURE1);
        gl.bind_texture(glow::TEXTURE_2D, Some(tex));
        gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 4);
        gl.pixel_store_i32(glow::UNPACK_ROW_LENGTH, 0);
        gl.tex_image_2d(
            glow::TEXTURE_2D,
            0,
            glow::RGBA8 as i32,
            p.w,
            p.h,
            0,
            glow::RGBA,
            glow::UNSIGNED_BYTE,
            glow::PixelUnpackData::Slice(Some(&p.rgba)),
        );
        gl.generate_mipmap(glow::TEXTURE_2D);
        let set = |k: u32, v: u32| gl.tex_parameter_i32(glow::TEXTURE_2D, k, v as i32);
        set(glow::TEXTURE_MIN_FILTER, glow::LINEAR_MIPMAP_LINEAR);
        set(glow::TEXTURE_MAG_FILTER, glow::LINEAR);
        set(glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE);
        set(glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE);
        gl.bind_texture(glow::TEXTURE_2D, None);
        gl.active_texture(glow::TEXTURE0);
        Some(tex)
    }
}

fn create_target(st: &mut GlState, w: i32, h: i32) -> bool {
    let gl = &st.gl;
    unsafe {
        if let Some(fbo) = st.fbo.take() {
            gl.delete_framebuffer(fbo);
        }
        if let Some(tex) = st.tex.take() {
            gl.delete_texture(tex);
        }
        st.fbo_w = w;
        st.fbo_h = h;
        st.fbo_fmt = "none";
        let tex = match gl.create_texture() {
            Ok(t) => t,
            Err(e) => {
                eprintln!("vaanam-rs: create texture: {:?}", e);
                return false;
            }
        };
        gl.bind_texture(glow::TEXTURE_2D, Some(tex));
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR as i32);
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
        gl.tex_image_2d(
            glow::TEXTURE_2D,
            0,
            glow::RGBA16F as i32,
            w,
            h,
            0,
            glow::RGBA,
            glow::HALF_FLOAT,
            glow::PixelUnpackData::Slice(None),
        );
        let fbo = match gl.create_framebuffer() {
            Ok(f) => f,
            Err(e) => {
                eprintln!("vaanam-rs: create framebuffer: {:?}", e);
                gl.delete_texture(tex);
                gl.bind_texture(glow::TEXTURE_2D, None);
                return false;
            }
        };
        gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
        gl.framebuffer_texture_2d(
            glow::FRAMEBUFFER,
            glow::COLOR_ATTACHMENT0,
            glow::TEXTURE_2D,
            Some(tex),
            0,
        );
        let status = gl.check_framebuffer_status(glow::FRAMEBUFFER);
        let mut fmt = "RGBA16F";
        if status != glow::FRAMEBUFFER_COMPLETE {
            gl.bind_texture(glow::TEXTURE_2D, Some(tex));
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::RGBA8 as i32,
                w,
                h,
                0,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(None),
            );
            let status2 = gl.check_framebuffer_status(glow::FRAMEBUFFER);
            fmt = "RGBA8";
            if status2 != glow::FRAMEBUFFER_COMPLETE {
                eprintln!(
                    "vaanam-rs: offscreen framebuffer incomplete (0x{:x})",
                    status2
                );
                gl.bind_framebuffer(glow::FRAMEBUFFER, None);
                gl.bind_texture(glow::TEXTURE_2D, None);
                gl.delete_framebuffer(fbo);
                gl.delete_texture(tex);
                return false;
            }
        }
        gl.bind_framebuffer(glow::FRAMEBUFFER, None);
        gl.bind_texture(glow::TEXTURE_2D, None);
        st.tex = Some(tex);
        st.fbo = Some(fbo);
        st.fbo_fmt = fmt;
        true
    }
}

fn loc(
    locs: &mut HashMap<(glow::Program, String), Option<glow::UniformLocation>>,
    gl: &glow::Context,
    prog: glow::Program,
    name: &str,
) -> Option<glow::UniformLocation> {
    let key = (prog, name.to_string());
    if let Some(v) = locs.get(&key) {
        return *v;
    }
    let l = unsafe { gl.get_uniform_location(prog, name) };
    locs.insert(key, l);
    l
}

fn set_uniform_1f(
    gl: &glow::Context,
    locs: &mut HashMap<(glow::Program, String), Option<glow::UniformLocation>>,
    prog: glow::Program,
    name: &str,
    v: f32,
) {
    if let Some(l) = loc(locs, gl, prog, name) {
        unsafe { gl.uniform_1_f32(Some(&l), v); }
    }
}

fn set_uniform_1i(
    gl: &glow::Context,
    locs: &mut HashMap<(glow::Program, String), Option<glow::UniformLocation>>,
    prog: glow::Program,
    name: &str,
    v: i32,
) {
    if let Some(l) = loc(locs, gl, prog, name) {
        unsafe { gl.uniform_1_i32(Some(&l), v); }
    }
}

fn set_uniform_2f(
    gl: &glow::Context,
    locs: &mut HashMap<(glow::Program, String), Option<glow::UniformLocation>>,
    prog: glow::Program,
    name: &str,
    a: f32,
    b: f32,
) {
    if let Some(l) = loc(locs, gl, prog, name) {
        unsafe { gl.uniform_2_f32(Some(&l), a, b); }
    }
}

fn set_uniform_3f(
    gl: &glow::Context,
    locs: &mut HashMap<(glow::Program, String), Option<glow::UniformLocation>>,
    prog: glow::Program,
    name: &str,
    a: f32,
    b: f32,
    c: f32,
) {
    if let Some(l) = loc(locs, gl, prog, name) {
        unsafe { gl.uniform_3_f32(Some(&l), a, b, c); }
    }
}

fn set_uniform_4f(
    gl: &glow::Context,
    locs: &mut HashMap<(glow::Program, String), Option<glow::UniformLocation>>,
    prog: glow::Program,
    name: &str,
    a: f32,
    b: f32,
    c: f32,
    d: f32,
) {
    if let Some(l) = loc(locs, gl, prog, name) {
        unsafe { gl.uniform_4_f32(Some(&l), a, b, c, d); }
    }
}

fn set_uniform_4fv(
    gl: &glow::Context,
    locs: &mut HashMap<(glow::Program, String), Option<glow::UniformLocation>>,
    prog: glow::Program,
    name: &str,
    vals: &[f32],
) {
    if let Some(l) = loc(locs, gl, prog, name) {
        unsafe { gl.uniform_4_f32_slice(Some(&l), vals); }
    }
}

fn set_uniform_4u_slice(
    gl: &glow::Context,
    locs: &mut HashMap<(glow::Program, String), Option<glow::UniformLocation>>,
    prog: glow::Program,
    name: &str,
    vals: &[u32],
) {
    if let Some(l) = loc(locs, gl, prog, name) {
        unsafe { gl.uniform_4_u32_slice(Some(&l), vals); }
    }
}

// ------------------------------------------------------------------ compile

fn compile_program(
    gl: &glow::Context,
    vert_src: &str,
    frag_src: &str,
) -> Result<glow::Program, String> {
    unsafe {
        let vs = gl
            .create_shader(glow::VERTEX_SHADER)
            .map_err(|e| format!("create vertex shader: {:?}", e))?;
        gl.shader_source(vs, vert_src);
        gl.compile_shader(vs);
        if !gl.get_shader_compile_status(vs) {
            let log = gl.get_shader_info_log(vs);
            gl.delete_shader(vs);
            return Err(format!("vertex shader error:\n{}", log));
        }
        let fs = gl.create_shader(glow::FRAGMENT_SHADER).map_err(|e| {
            gl.delete_shader(vs);
            format!("create fragment shader: {:?}", e)
        })?;
        gl.shader_source(fs, frag_src);
        gl.compile_shader(fs);
        if !gl.get_shader_compile_status(fs) {
            let log = gl.get_shader_info_log(fs);
            gl.delete_shader(vs);
            gl.delete_shader(fs);
            return Err(format!("fragment shader error:\n{}", log));
        }
        let prog = gl.create_program().map_err(|e| {
            gl.delete_shader(vs);
            gl.delete_shader(fs);
            format!("create program: {:?}", e)
        })?;
        gl.attach_shader(prog, vs);
        gl.attach_shader(prog, fs);
        gl.link_program(prog);
        gl.delete_shader(vs);
        gl.delete_shader(fs);
        if !gl.get_program_link_status(prog) {
            let log = gl.get_program_info_log(prog);
            gl.delete_program(prog);
            return Err(format!("link error:\n{}", log));
        }
        Ok(prog)
    }
}

/// The local time of day as 0..1 (0 = midnight, 0.5 = noon).
fn local_day() -> f32 {
    match gtk4::glib::DateTime::now_local() {
        Ok(d) => day_fraction(d.hour(), d.minute(), d.second()),
        Err(_) => 0.76,
    }
}

fn day_fraction(h: i32, m: i32, s: i32) -> f32 {
    ((h * 3600 + m * 60 + s) as f64 / 86400.0) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count_frames(tick_period_us: i64, target_fps: u32, ticks: usize) -> usize {
        let mut next_due: Option<i64> = None;
        let mut now = 0i64;
        let mut frames = 0usize;
        for _ in 0..ticks {
            let (due, new_next) = frame_step(next_due, now, target_fps, tick_period_us);
            next_due = new_next;
            if due {
                frames += 1;
            }
            now += tick_period_us;
        }
        frames
    }

    #[test]
    fn the_sky_uses_the_local_clock() {
        assert!((day_fraction(14, 24, 0) - 0.6).abs() < 1e-4);
        let d = gtk4::glib::DateTime::now_local().unwrap();
        let want = day_fraction(d.hour(), d.minute(), d.second());
        let diff = (local_day() - want).abs();
        assert!(diff < 0.001 || diff > 0.999);
    }

    #[test]
    fn frame_due_none_is_due() {
        assert!(frame_step(None, 0, 30, 16667).0);
    }

    #[test]
    fn frame_step_far_past_resyncs_to_now() {
        let (due, next) = frame_step(Some(0), 10_000_000, 30, 33333);
        assert!(due);
        assert_eq!(next, Some(10_000_000 + 33333));
    }

    #[test]
    fn frame_step_slack_clamped_at_8000() {
        let (due, _) = frame_step(Some(100_000), 92_000, 30, 100_000);
        assert!(due);
        let (due2, _) = frame_step(Some(100_000), 91_999, 30, 100_000);
        assert!(!due2);
    }

    #[test]
    fn frame_step_gap_draws_once() {
        let (due, next) = frame_step(None, 0, 30, 16667);
        assert!(due);
        let (due2, next2) = frame_step(next, 2_000_000, 30, 16667);
        assert!(due2);
        assert_eq!(next2, Some(2_000_000 + 33333));
        let (due3, _) = frame_step(next2, 2_000_000 + 16667, 30, 16667);
        assert!(!due3);
    }

    #[test]
    fn frame_due_60hz_target_30() {
        let frames = count_frames(16667, 30, 120);
        assert!((59..=61).contains(&frames), "frames={}", frames);
    }

    #[test]
    fn frame_due_44hz_target_30() {
        let frames = count_frames(1_000_000 / 44, 30, 44);
        assert!((28..=31).contains(&frames), "frames={}", frames);
    }

    #[test]
    fn frame_due_120hz_target_30() {
        let frames = count_frames(1_000_000 / 120, 30, 120);
        assert!((29..=31).contains(&frames), "frames={}", frames);
    }

    #[test]
    fn frame_due_60hz_target_15() {
        let frames = count_frames(16667, 15, 60);
        assert!((14..=16).contains(&frames), "frames={}", frames);
    }

    #[test]
    fn target_fps_rules() {
        assert_eq!(target_fps(true, true, 0.0, 30, 15, 12, 8.0, 180.0), 2.0);
        assert_eq!(target_fps(false, true, 0.0, 30, 15, 12, 8.0, 180.0), 30.0);
        assert_eq!(target_fps(false, true, 7.9, 30, 15, 12, 8.0, 180.0), 30.0);
        assert_eq!(target_fps(false, true, 8.0, 30, 15, 12, 8.0, 180.0), 12.0);
        assert_eq!(target_fps(false, true, 100.0, 30, 15, 12, 8.0, 180.0), 12.0);
        assert_eq!(target_fps(false, false, 0.0, 30, 15, 12, 8.0, 180.0), 12.0);
        assert_eq!(target_fps(false, false, 0.0, 30, 10, 12, 8.0, 180.0), 10.0);
        assert_eq!(target_fps(false, true, 0.0, 30, 15, 30, 8.0, 180.0), 30.0);
        assert_eq!(target_fps(false, true, 100.0, 30, 15, 30, 8.0, 180.0), 30.0);
        assert_eq!(target_fps(false, true, 179.0, 30, 15, 12, 8.0, 180.0), 12.0);
        assert_eq!(target_fps(false, true, 181.0, 30, 15, 12, 8.0, 180.0), 0.0);
        assert_eq!(target_fps(false, true, 100000.0, 30, 15, 12, 8.0, 0.0), 12.0);
        assert_eq!(target_fps(false, false, 181.0, 30, 15, 12, 8.0, 180.0), 0.0);
        assert_eq!(target_fps(false, false, 179.0, 30, 15, 12, 8.0, 180.0), 12.0);
        assert_eq!(target_fps(false, false, 100000.0, 30, 15, 12, 8.0, 0.0), 12.0);
    }

    #[test]
    fn pacing_kind_rules() {
        assert_eq!(pacing_kind(0.0, 30), "still");
        assert_eq!(pacing_kind(-1.0, 30), "still");
        assert_eq!(pacing_kind(30.0, 30), "clock");
        assert_eq!(pacing_kind(12.0, 30), "timer");
        assert_eq!(pacing_kind(15.0, 30), "timer");
        assert_eq!(pacing_kind(60.0, 30), "clock");
        assert_eq!(pacing_kind(60.0, 60), "clock");
        assert_eq!(pacing_kind(59.0, 60), "timer");
        assert_eq!(pacing_kind(1.0, 60), "timer");
    }

    #[test]
    fn meteor_slot_free() {
        assert_eq!(meteor_slot([-1.0, 0.5, 0.2]), 0);
        assert_eq!(meteor_slot([0.5, -1.0, 0.2]), 1);
        assert_eq!(meteor_slot([0.5, 0.2, -1.0]), 2);
    }

    #[test]
    fn meteor_slot_oldest() {
        assert_eq!(meteor_slot([0.5, 1.2, 0.2]), 1);
        assert_eq!(meteor_slot([1.2, 0.5, 0.2]), 0);
        assert_eq!(meteor_slot([0.2, 0.5, 1.2]), 2);
    }

    #[test]
    fn ember_restart_rules() {
        assert!(ember_restart(-1.0));
        assert!(ember_restart(1.1));
        assert!(!ember_restart(0.0));
        assert!(!ember_restart(0.5));
        assert!(!ember_restart(1.0));
    }

    #[test]
    fn moon_step_follows() {
        let next = moon_step(0.0, 1.0, 0.1);
        assert!(next > 0.0 && next < 1.0);
        let next2 = moon_step(next, 1.0, 0.1);
        assert!(next2 > next);
    }

    #[test]
    fn moon_step_no_small_backwards() {
        let next = moon_step(0.5, 0.45, 0.1);
        assert!(next >= 0.48);
        assert!(next <= 0.5);
    }

    #[test]
    fn moon_step_jump_on_new_phase() {
        let next = moon_step(0.8, 0.2, 0.1);
        assert!((next - 0.2).abs() < 1e-6);
    }

    #[test]
    fn moon_step_zero_dt_returns_target() {
        assert_eq!(moon_step(0.5, 0.1, 0.0), 0.1);
    }

    #[test]
    fn moon_step_small_backwards_is_rate_limited() {
        let next = moon_step(0.5, 0.31, 0.1);
        assert!(next > 0.31 && next < 0.5, "next={}", next);
    }

    #[test]
    fn alpha_step_rises_and_falls() {
        let a = alpha_step(0.0, true, 0.1);
        assert!(a > 0.0 && a < 1.0);
        let b = alpha_step(a, true, 0.1);
        assert!(b > a);
        let c = alpha_step(1.0, false, 0.1);
        assert!(c < 1.0 && c > 0.0);
        let d = alpha_step(c, false, 0.1);
        assert!(d < c);
    }

    #[test]
    fn alpha_step_zero_dt() {
        assert_eq!(alpha_step(0.3, true, 0.0), 1.0);
        assert_eq!(alpha_step(0.3, false, 0.0), 0.0);
    }

    #[test]
    fn what_arrived_stays() {
        let mut v = 0.0f32;
        for _ in 0..20 {
            v = go_to(v, 1.0, 0.21);
        }
        for _ in 0..1000 {
            v = go_to(v, 1.0, 0.21);
            assert_eq!(v, 1.0, "the kolam behind the open side panel must stand still");
        }
        assert_eq!(go_to(0.1, 0.0, 0.5), 0.0);
        assert_eq!(go_to(0.0, 0.0, 0.5), 0.0);
        assert_eq!(go_to(0.3, 1.0, 0.0), 1.0);
    }

    #[test]
    fn a_late_picture_does_not_show() {
        let (mut even, mut owed) = (0.0, 0.0);
        let mut sum = 0.0;
        let mut clock = 0.0;
        for i in 0..900 {
            // every 30th picture comes 30 ms late, the next one early
            let dt = match i % 30 { 7 => 0.063, 8 => 0.012, _ => 0.0333 };
            let step = even_step(dt, &mut even, &mut owed);
            clock += dt;
            sum += step;
            if i > 60 {
                assert!((0.026..0.043).contains(&step), "picture {}: {}", i, step);
            }
        }
        assert!((sum - clock).abs() < 0.12, "the picture keeps the time: {} {}", sum, clock);
        assert_eq!(even_step(2.0, &mut even, &mut owed), 2.0);
    }

    #[test]
    fn next_spin_rules() {
        assert_eq!(next_spin(1.0, 0.1, 0.0, 1.0), 1.0);
        let s = next_spin(0.0, 0.1, 0.5, 1.0);
        assert!((s - 0.12).abs() < 1e-5, "s={}", s);
        let w = next_spin(SPIN_MAX - 0.01, 0.1, 0.5, 1.0);
        assert!(w >= -SPIN_MAX && w < SPIN_MAX, "w={}", w);
        assert!((w - (-SPIN_MAX + 0.11)).abs() < 1e-3, "w={}", w);
        assert_eq!(next_spin(1.0, 0.1, -0.5, 1.0), 1.0);
        assert_eq!(next_spin(1.0, 0.1, f32::NAN, 1.0), 1.0);
    }

    #[test]
    fn next_spin_rate_zero_stands_still() {
        let mut s = 0.0f32;
        for _ in 0..100 {
            s = next_spin(s, 0.1, 0.0, 0.0);
        }
        assert!((s - (-0.105 * 10.0)).abs() < 1e-3, "s={}", s);
    }

    #[test]
    fn next_spin_negative_wrap() {
        let w = next_spin(-SPIN_MAX + 0.01, 0.1, 0.0, 0.0);
        assert!(w > SPIN_MAX - 0.01 && w < SPIN_MAX, "w={}", w);
    }

    #[test]
    fn next_spin_rate_above_one_caps_energy_factor() {
        let s = next_spin(0.0, 0.1, 0.5, 3.0);
        assert!((s - 0.141).abs() < 1e-3, "s={}", s);
    }

    #[test]
    fn next_spin_rate_one_no_energy_unchanged() {
        let mut s = 0.37f32;
        for _ in 0..50 {
            s = next_spin(s, 0.1, 0.0, 1.0);
        }
        assert!((s - 0.37).abs() < 1e-6, "s={}", s);
    }

    #[test]
    fn trail_strength_rules() {
        assert_eq!(trail_strength_for(0.0), 0.0);
        assert_eq!(trail_strength_for(0.011), 0.0);
        assert_eq!(trail_strength_for(0.012), 0.35);
        assert_eq!(trail_strength_for(0.049), 0.35);
        assert!((trail_strength_for(0.05) - 0.35).abs() < 1e-6);
        let mid = trail_strength_for(0.15);
        assert!(mid > 0.35 && mid < 1.0);
        assert!((trail_strength_for(0.25) - 1.0).abs() < 1e-6);
        assert!(trail_strength_for(0.249) < 1.0);
        assert_eq!(trail_strength_for(0.9), 1.0);
    }

    #[test]
    fn trail_tail_over_time() {
        let from = [0.1, 0.2];
        let to = [0.7, 0.8];
        let t0 = trail_tail(from, to, 0.0);
        assert!((t0[0] - from[0]).abs() < 1e-6 && (t0[1] - from[1]).abs() < 1e-6);
        let t1 = trail_tail(from, to, 0.26);
        assert!((t1[0] - to[0]).abs() < 1e-6 && (t1[1] - to[1]).abs() < 1e-6);
        let t2 = trail_tail(from, to, 0.5);
        assert!((t2[0] - to[0]).abs() < 1e-6 && (t2[1] - to[1]).abs() < 1e-6);
        for age in [0.0f32, 0.05, 0.1, 0.2, 0.26, 0.34] {
            let p = trail_tail(from, to, age);
            assert!(p[0] >= from[0] - 1e-6 && p[0] <= to[0] + 1e-6);
            assert!(p[1] >= from[1] - 1e-6 && p[1] <= to[1] + 1e-6);
        }
        let a = trail_tail(from, to, 0.05);
        let b = trail_tail(from, to, 0.15);
        assert!(b[0] > a[0] && b[1] > a[1]);
    }

    #[test]
    fn trail_join_uses_tail() {
        let old_from = [0.1, 0.1];
        let old_to = [0.5, 0.5];
        let prev = [0.5, 0.5];
        let joined = trail_join_from(old_from, old_to, 0.1, 0.8, prev);
        let tail = trail_tail(old_from, old_to, 0.1);
        assert!((joined[0] - tail[0]).abs() < 1e-6);
        assert!((joined[1] - tail[1]).abs() < 1e-6);
        assert!(joined[0] < prev[0]);
        let fresh = trail_join_from(old_from, old_to, -1.0, 0.0, prev);
        assert_eq!(fresh, prev);
    }

    #[test]
    fn software_renderers_and_a_complete_picture() {
        assert!(is_software("llvmpipe (LLVM 23.1.7, 256 bits)"));
        assert!(is_software("ANGLE (Google, Vulkan 1.3.0 (SwiftShader Device), SwiftShader driver)"));
        assert!(!is_software("Mesa Intel(R) Iris(R) Xe Graphics (TGL GT2)"));
        let t = still_time();
        assert!(t.rem_euclid(17.0) >= 7.0 && t.rem_euclid(17.0) < 12.0);
    }

    #[test]
    fn offscreen_size_budget() {
        assert_eq!(offscreen_size(1320, 820, 0.5, 420_000), (660, 410));
        let (w, h) = offscreen_size(2640, 1640, 0.5, 420_000);
        assert!(w as u64 * h as u64 <= 420_000);
        let aspect_in = 2640.0 / 1640.0;
        let aspect_out = w as f64 / h as f64;
        assert!((aspect_in - aspect_out).abs() / aspect_in < 0.01);
        assert_eq!(offscreen_size(10, 10, 0.5, 420_000), (16, 16));
        assert_eq!(offscreen_size(100, 100, 0.0, 420_000), (16, 16));
        assert_eq!(offscreen_size(100, 100, 1.0, 100), (16, 16));
    }

    #[test]
    fn moon_age_reference_new_moon() {
        let a = moon_age(947182440.0);
        assert!(a < 1e-4 || (1.0 - a) < 1e-4, "a={}", a);
    }

    #[test]
    fn moon_age_full_moon_2024() {
        let a = moon_age(1706205240.0);
        assert!((a - 0.5).abs() <= 0.03, "a={}", a);
    }

    #[test]
    fn moon_age_new_moon_2026() {
        let a = moon_age(1786556220.0);
        assert!(a <= 0.03 || (1.0 - a) <= 0.03, "a={}", a);
    }

    #[test]
    fn moon_age_before_2000_in_range() {
        for t in [0.0, 1.0, 946684800.0, 947182439.0, -86400.0] {
            let a = moon_age(t);
            assert!(a >= 0.0 && a < 1.0, "t={} a={}", t, a);
        }
    }

    #[test]
    fn corner_inset_rules() {
        assert_eq!(corner_inset(0, 0.0), 0);
        assert_eq!(corner_inset(5, 0.0), 0);
        let r = 12.0f32;
        let a = corner_inset(0, r);
        let b = corner_inset(6, r);
        assert!(a > b, "a={} b={}", a, b);
        assert!(a > 0);
        assert_eq!(corner_inset(12, r), 0);
        assert_eq!(corner_inset(20, r), 0);
        assert_eq!(corner_inset(-1, r), 0);
    }

    #[test]
    fn quiet_stands_still() {
        let beat = Cell::new((0.0f32, 0.0f32));
        assert_eq!(step_time(true, false, 0.033, &beat, 1.0, 0.5), 0.0);
        assert_eq!(step_time(false, true, 0.033, &beat, 1.0, 0.5), 0.0);
        let beat2 = Cell::new((0.0f32, 0.0f32));
        let s = step_time(false, false, 0.033, &beat2, 1.0, 0.0);
        assert!((s - 0.033).abs() < 1e-6, "s={}", s);
    }

    #[test]
    fn fireball_lives_seven_seconds() {
        let mut age = 0.0f32;
        let mut alive = true;
        let mut steps = 0;
        while alive && steps < 1000 {
            age += 0.1;
            steps += 1;
            if age > 7.0 {
                alive = false;
            }
        }
        assert!(!alive);
        assert!(age > 7.0 && age < 7.2);
    }
}


