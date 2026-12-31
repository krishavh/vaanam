// Port of vaanam/config.py (read side + save_theme).

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::{Map, Value};

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

#[derive(Clone)]
pub struct Config {
    pub theme: String,
    pub font: String,
    pub font_scale: f64,
    pub fps: u32,
    pub idle_fps: u32,
    pub calm_fps: u32,
    pub calm_after: f64,
    pub still_after: f64,
    pub render_scale: f32,
    pub sky_max_pixels: u32,
    pub dim: Option<f32>,
    pub opacity: f32,
    pub reactive: bool,
    pub hud: bool,
    pub confirm_close: bool,
    /// Shells live on for ten minutes when the window dies (anchor.rs).
    pub keep_shells: bool,
    /// Ask GitHub once a day for the number of the newest version.
    pub update_check: bool,
    pub confirm_risky: bool,
    pub scrollback: i64,
    /// Program that shows the scrollback (empty: $PAGER, else less).
    pub scrollback_command: String,
    /// Write the text of each new tab into a private file.
    pub session_log: bool,
    /// Size of a session log in MB.
    pub session_log_mb: u32,
    /// Days until a session log is deleted.
    pub session_log_days: u32,
    pub shell: Option<String>,
    pub cursor_shape: String,
    pub cursor_blink: bool,
    pub width: i32,
    pub height: i32,
    pub sky_time: Option<f32>,
    pub focus: std::collections::HashMap<String, Value>,
    pub ai: AiConfig,
    pub ssh_command: String,
    pub restore_session: bool,
    pub restore_scrollback: bool,
    pub shell_integration: bool,
    pub mac_text_keys: bool,
    pub restore_lines: usize,
    pub coach: bool,
    pub voice: crate::voice::VoiceConfig,
    pub kolam_day: bool,
    pub my_kolam: String,
    pub sky_moments: bool,
    pub day_stars: bool,
    pub next_step: bool,
    pub fix_it: bool,
    pub one_bar: bool,
    pub badges: bool,
    pub paste_guard: bool,
    /// What scripts may do with this window over the private socket (`vaanam ctl`).
    pub control: String,
    /// Which panes a script may read.
    pub control_text: String,
    /// Let programs copy to the clipboard and send notes (new tabs).
    pub relay: bool,
    /// A program may put text on the clipboard (OSC 52).
    pub program_clipboard: bool,
    /// A program may show a short note or its progress (OSC 9, 777, 99).
    pub program_notes: bool,
    /// A program may ask for exact keys (the kitty keyboard protocol).
    pub program_keys: bool,
    /// A program may show pictures inside the text (sixel, kitty, iTerm2 inline).
    pub program_pictures: bool,
    /// A program may show its own title in the tab (OSC 0, 2).
    pub program_titles: bool,
    pub peek: bool,
    pub recap: bool,
    pub sky_stars: bool,
    pub titlebar: String,
    pub reading_light: bool,
    pub prompt: String,
    pub meteor_every: f64,
    pub sticky: bool,
    /// Panes without the keyboard are a little darker.
    pub dim_panes: bool,
    /// A new tab gets the colours, shell, text size and variables of the tab in front.
    pub tab_keeps_profile: bool,
    /// A line with folder and program above each pane, when there is more than one.
    pub pane_titles: bool,
    /// Key that shows and hides the quick window; empty is off.
    pub quick_key: String,
    /// The quick window hides when another window gets the keyboard.
    pub quick_hide: bool,
    /// Size of the quick window: "wide", "max" or "normal".
    pub quick_size: String,
    pub cursor_trail: bool,
    pub expected_time: bool,
    pub kolam_turn: f64,
    /// "always", or "tabs": the row at the top shows only while there is more than one tab.
    pub top_row: String,
    /// "auto", "on" or "off": less motion in the sky and cards.
    pub reduce_motion: String,
    /// "auto", "on" or "off": high contrast text colours.
    pub high_contrast: String,
    /// User key bindings as read from the file; userkeys::resolve names a wrong type.
    pub keys: Value,
    pub key_set: String,
    pub key_prefix: String,
    pub text: crate::textlook::TextLook,
    pub profiles: Vec<crate::profiles::Profile>,
    pub colour_rules: Vec<crate::profiles::Rule>,
}

#[derive(Clone)]
pub struct AiConfig {
    pub enabled: bool,
    pub base_url: String,
    pub model: String,
    pub api_key: String,
}

impl Default for AiConfig {
    fn default() -> Self {
        AiConfig {
            enabled: true,
            base_url: String::new(),
            model: String::new(),
            api_key: String::new(),
        }
    }
}

impl std::fmt::Debug for AiConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let key = if self.api_key.is_empty() {
            "<empty>"
        } else {
            "<set>"
        };
        f.debug_struct("AiConfig")
            .field("enabled", &self.enabled)
            .field("base_url", &self.base_url)
            .field("model", &self.model)
            .field("api_key", &key)
            .finish()
    }
}

impl Default for Config {
    fn default() -> Self {
        let mut c = Config::on_any_desktop();
        crate::omarchy::defaults(&mut c);
        c
    }
}

impl Config {
    fn on_any_desktop() -> Self {
        Config {
            theme: "kolam".to_string(),
            font: crate::os::default_font().to_string(),
            font_scale: 1.0,
            fps: 30,
            idle_fps: 15,
            calm_fps: 20,
            calm_after: 8.0,
            still_after: 180.0,
            // Full resolution: a frame costs 1 to 5 ms on a small GPU (1600x1000).
            render_scale: 1.0,
            sky_max_pixels: if crate::os::is_mac() { 1_600_000 } else { 2_000_000 },
            dim: None,
            opacity: 1.0,
            reactive: true,
            hud: true,
            confirm_close: true,
            keep_shells: true,
            update_check: true,
            confirm_risky: true,
            scrollback: 10000,
            scrollback_command: String::new(),
            session_log: false,
            session_log_mb: 20,
            session_log_days: 30,
            shell: None,
            cursor_shape: "ibeam".to_string(),
            cursor_blink: true,
            width: 1320,
            height: 820,
            sky_time: None,
            focus: std::collections::HashMap::new(),
            ai: AiConfig::default(),
            ssh_command: "ssh".to_string(),
            restore_session: true,
            restore_scrollback: true,
            shell_integration: true,
            mac_text_keys: true,
            restore_lines: 2000,
            coach: true,
            voice: crate::voice::VoiceConfig::defaults(crate::os::is_mac()),
            kolam_day: true,
            my_kolam: String::new(),
            sky_moments: true,
            day_stars: true,
            next_step: true,
            fix_it: true,
            one_bar: true,
            badges: true,
            paste_guard: true,
            control: "off".to_string(),
            control_text: "own".to_string(),
            // The relay was never tried on a real Mac: off there until it is.
            relay: !crate::os::is_mac(),
            program_clipboard: true,
            program_notes: true,
            program_keys: true,
            program_pictures: true,
            program_titles: true,
            peek: true,
            recap: true,
            sky_stars: true,
            titlebar: "sky".to_string(),
            reading_light: true,
            prompt: "own".to_string(),
            meteor_every: 0.0, // a big flash over the text is for who wants it
            sticky: true,
            dim_panes: true,
            tab_keeps_profile: false,
            pane_titles: true,
            quick_key: String::new(),
            quick_hide: true,
            quick_size: "wide".to_string(),
            cursor_trail: true,
            expected_time: true,
            kolam_turn: 1.0,
            top_row: "always".to_string(),
            reduce_motion: "auto".to_string(),
            high_contrast: "auto".to_string(),
            keys: Value::Null,
            key_set: "vaanam".to_string(),
            key_prefix: "Ctrl+B".to_string(),
            text: crate::textlook::TextLook::default(),
            profiles: Vec::new(),
            colour_rules: Vec::new(),
        }
    }
}

fn config_dir() -> PathBuf {
    if let Ok(v) = std::env::var("VAANAM_CONFIG_DIR") {
        if !v.is_empty() {
            return PathBuf::from(v);
        }
    }
    if let Ok(v) = std::env::var("XDG_CONFIG_HOME") {
        if !v.is_empty() {
            return PathBuf::from(v).join("vaanam");
        }
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| "/".to_string());
    PathBuf::from(home).join(".config").join("vaanam")
}

fn read_json(path: &Path) -> Option<Map<String, Value>> {
    let text = fs::read_to_string(path).ok()?;
    let v: Value = serde_json::from_str(&text).ok()?;
    match v {
        Value::Object(m) => Some(m),
        _ => None,
    }
}

fn get_str(m: &Map<String, Value>, key: &str) -> Option<String> {
    m.get(key).and_then(|v| v.as_str()).map(|s| s.to_string())
}

fn get_f64(m: &Map<String, Value>, key: &str) -> Option<f64> {
    m.get(key).and_then(|v| {
        if let Some(f) = v.as_f64() {
            Some(f)
        } else if let Some(i) = v.as_i64() {
            Some(i as f64)
        } else {
            None
        }
    })
}

fn get_int(m: &Map<String, Value>, key: &str) -> Option<i64> {
    m.get(key).and_then(|v| {
        if let Some(i) = v.as_i64() {
            Some(i)
        } else if let Some(f) = v.as_f64() {
            Some(f as i64)
        } else {
            None
        }
    })
}

fn get_bool(m: &Map<String, Value>, key: &str) -> Option<bool> {
    m.get(key).and_then(|v| v.as_bool())
}

fn get_obj<'a>(m: &'a Map<String, Value>, key: &str) -> Option<&'a Map<String, Value>> {
    m.get(key).and_then(|v| v.as_object())
}

fn clamp_f32(v: f32, lo: f32, hi: f32) -> f32 {
    if v.is_nan() {
        return lo;
    }
    v.max(lo).min(hi)
}

fn apply_layer(cfg: &mut Config, m: &Map<String, Value>) {
    if let Some(v) = get_str(m, "theme") {
        if !v.is_empty() {
            cfg.theme = v;
        }
    }
    if let Some(v) = get_str(m, "font") {
        if !v.is_empty() {
            cfg.font = v;
        }
    }
    if let Some(v) = get_f64(m, "font_scale") {
        cfg.font_scale = v.max(0.5).min(3.0);
    }
    if let Some(v) = get_int(m, "fps") {
        cfg.fps = v.max(1).min(240) as u32;
    }
    if let Some(v) = get_int(m, "idle_fps") {
        cfg.idle_fps = v.max(1).min(240) as u32;
    }
    if let Some(v) = get_int(m, "calm_fps") {
        cfg.calm_fps = v.max(1).min(240) as u32;
    }
    if let Some(v) = get_f64(m, "calm_after") {
        cfg.calm_after = v.max(1.0).min(3600.0);
    }
    if let Some(v) = get_f64(m, "still_after") {
        cfg.still_after = if v <= 0.0 {
            0.0
        } else {
            v.max(20.0).min(86400.0)
        };
    }
    if let Some(v) = get_f64(m, "render_scale") {
        cfg.render_scale = clamp_f32(v as f32, 0.25, 1.0);
    }
    if let Some(v) = get_int(m, "sky_max_pixels") {
        cfg.sky_max_pixels = v.max(60_000).min(4_000_000) as u32;
    }
    if let Some(v) = m.get("dim") {
        if v.is_null() {
            cfg.dim = None;
        } else if let Some(f) = v.as_f64() {
            cfg.dim = Some(clamp_f32(f as f32, 0.0, 1.0));
        }
    }
    if let Some(v) = get_f64(m, "opacity") {
        cfg.opacity = clamp_f32(v as f32, 0.3, 1.0);
    }
    if let Some(v) = get_bool(m, "reactive") {
        cfg.reactive = v;
    }
    if let Some(v) = get_bool(m, "hud") {
        cfg.hud = v;
    }
    if let Some(v) = get_bool(m, "confirm_close") {
        cfg.confirm_close = v;
    }
    if let Some(v) = get_bool(m, "keep_shells") {
        cfg.keep_shells = v;
    }
    if let Some(v) = get_bool(m, "update_check") {
        cfg.update_check = v;
    }
    if let Some(v) = get_bool(m, "confirm_risky") {
        cfg.confirm_risky = v;
    }
    if let Some(v) = m.get("scrollback") {
        cfg.scrollback = crate::scrollval::parse(v).unwrap_or(crate::scrollval::DEFAULT);
    }
    if let Some(v) = get_str(m, "scrollback_command") {
        let t = v.trim();
        let bad = t.chars().count() > 300 || t.chars().any(|c| c.is_control());
        cfg.scrollback_command = if bad { String::new() } else { t.to_string() };
    }
    if let Some(v) = get_bool(m, "session_log") {
        cfg.session_log = v;
    }
    if let Some(v) = m.get("session_log_mb") {
        let n = v
            .as_i64()
            .or_else(|| v.as_f64().filter(|f| f.fract() == 0.0).map(|f| f as i64));
        cfg.session_log_mb = match n {
            Some(n) if (1..=2000).contains(&n) => n as u32,
            _ => 20,
        };
    }
    if let Some(v) = m.get("session_log_days") {
        let n = v
            .as_i64()
            .or_else(|| v.as_f64().filter(|f| f.fract() == 0.0).map(|f| f as i64));
        cfg.session_log_days = match n {
            Some(n) if (1..=3650).contains(&n) => n as u32,
            _ => 30,
        };
    }
    if let Some(v) = m.get("shell") {
        if v.is_null() {
            cfg.shell = None;
        } else if let Some(s) = v.as_str() {
            if s.is_empty() {
                cfg.shell = None;
            } else {
                cfg.shell = Some(s.to_string());
            }
        }
    }
    if let Some(v) = get_str(m, "cursor_shape") {
        match v.as_str() {
            "block" | "ibeam" | "underline" => cfg.cursor_shape = v,
            _ => {}
        }
    }
    if let Some(v) = get_bool(m, "cursor_blink") {
        cfg.cursor_blink = v;
    }
    if let Some(w) = get_obj(m, "window") {
        if let Some(v) = get_int(w, "width") {
            cfg.width = v.max(400).min(10000) as i32;
        }
        if let Some(v) = get_int(w, "height") {
            cfg.height = v.max(300).min(10000) as i32;
        }
    }
    if let Some(v) = m.get("sky_time") {
        if v.is_null() {
            cfg.sky_time = None;
        } else if let Some(f) = v.as_f64() {
            cfg.sky_time = Some(clamp_f32(f as f32, 0.0, 1.0));
        }
    }
    if let Some(f) = get_obj(m, "focus") {
        for (k, v) in f {
            let keep = matches!(
                v,
                Value::Number(_) | Value::Bool(_) | Value::String(_)
            );
            if keep {
                cfg.focus.insert(format!("focus.{}", k), v.clone());
            }
        }
    }
    if let Some(a) = get_obj(m, "ai") {
        if let Some(v) = get_bool(a, "enabled") {
            cfg.ai.enabled = v;
        }
        if let Some(v) = get_str(a, "base_url") {
            cfg.ai.base_url = v;
        }
        if let Some(v) = get_str(a, "model") {
            cfg.ai.model = v;
        }
        if let Some(v) = get_str(a, "api_key") {
            cfg.ai.api_key = v;
        }
    }
    if let Some(s) = get_obj(m, "ssh") {
        if let Some(v) = get_str(s, "command") {
            if !v.is_empty() {
                cfg.ssh_command = v;
            }
        }
    }
    if let Some(v) = get_bool(m, "restore_session") {
        cfg.restore_session = v;
    }
    if let Some(v) = get_bool(m, "restore_scrollback") {
        cfg.restore_scrollback = v;
    }
    if let Some(v) = get_bool(m, "shell_integration") {
        cfg.shell_integration = v;
    }
    if let Some(v) = get_bool(m, "mac_text_keys") {
        cfg.mac_text_keys = v;
    }
    if let Some(v) = get_int(m, "restore_lines") {
        cfg.restore_lines = v.max(0).min(20000) as usize;
    }
    if let Some(v) = get_bool(m, "coach") {
        cfg.coach = v;
    }
    if let Some(v) = m.get("voice") {
        cfg.voice = crate::voice::VoiceConfig::from_json(v, crate::os::is_mac());
    }
    if let Some(v) = get_bool(m, "kolam_day") {
        cfg.kolam_day = v;
    }
    if let Some(v) = get_str(m, "my_kolam") {
        let t = v.trim();
        cfg.my_kolam = if t.chars().count() > 200 {
            String::new()
        } else {
            t.to_string()
        };
    }
    if let Some(v) = get_bool(m, "sky_moments") {
        cfg.sky_moments = v;
    }
    if let Some(v) = get_bool(m, "day_stars") {
        cfg.day_stars = v;
    }
    if let Some(v) = get_bool(m, "next_step") {
        cfg.next_step = v;
    }
    if let Some(v) = get_bool(m, "fix_it") {
        cfg.fix_it = v;
    }
    if let Some(v) = get_bool(m, "one_bar") {
        cfg.one_bar = v;
    }
    if let Some(v) = get_bool(m, "badges") {
        cfg.badges = v;
    }
    if let Some(v) = get_bool(m, "paste_guard") {
        cfg.paste_guard = v;
    }
    if let Some(v) = get_str(m, "control") {
        cfg.control = match v.as_str() {
            "look" => "look".to_string(),
            "write" => "write".to_string(),
            "run" => "run".to_string(),
            _ => "off".to_string(),
        };
    }
    if let Some(v) = get_str(m, "control_text") {
        cfg.control_text = match v.as_str() {
            "all" => "all".to_string(),
            _ => "own".to_string(),
        };
    }
    if let Some(v) = get_bool(m, "relay") {
        cfg.relay = v;
    }
    if let Some(v) = get_bool(m, "program_clipboard") {
        cfg.program_clipboard = v;
    }
    if let Some(v) = get_bool(m, "program_notes") {
        cfg.program_notes = v;
    }
    if let Some(v) = get_bool(m, "program_keys") {
        cfg.program_keys = v;
    }
    if let Some(v) = get_bool(m, "program_pictures") {
        cfg.program_pictures = v;
    }
    if let Some(v) = get_bool(m, "program_titles") {
        cfg.program_titles = v;
    }
    if let Some(v) = get_bool(m, "peek") {
        cfg.peek = v;
    }
    if let Some(v) = get_bool(m, "recap") {
        cfg.recap = v;
    }
    if let Some(v) = get_bool(m, "sky_stars") {
        cfg.sky_stars = v;
    }
    if let Some(v) = get_str(m, "titlebar") {
        cfg.titlebar = match v.as_str() {
            "system" => "system".to_string(),
            _ => "sky".to_string(),
        };
    }
    if let Some(v) = get_str(m, "top_row") {
        cfg.top_row = if v == "tabs" { v } else { "always".to_string() };
    }
    if let Some(v) = get_str(m, "reduce_motion") {
        cfg.reduce_motion = match v.as_str() {
            "auto" => "auto".to_string(),
            "on" => "on".to_string(),
            "off" => "off".to_string(),
            _ => "auto".to_string(),
        };
    }
    if let Some(v) = get_str(m, "high_contrast") {
        cfg.high_contrast = match v.as_str() {
            "auto" => "auto".to_string(),
            "on" => "on".to_string(),
            "off" => "off".to_string(),
            _ => "auto".to_string(),
        };
    }
    if let Some(v) = get_bool(m, "reading_light") {
        cfg.reading_light = v;
    }
    if let Some(v) = get_str(m, "prompt") {
        cfg.prompt = match v.as_str() {
            "vaanam" => "vaanam".to_string(),
            _ => "own".to_string(),
        };
    }
    if let Some(v) = get_f64(m, "meteor_every") {
        cfg.meteor_every = v.max(0.0).min(120.0);
    }
    if let Some(v) = get_bool(m, "sticky") {
        cfg.sticky = v;
    }
    if let Some(v) = get_bool(m, "dim_panes") {
        cfg.dim_panes = v;
    }
    if let Some(v) = get_bool(m, "tab_keeps_profile") {
        cfg.tab_keeps_profile = v;
    }
    if let Some(v) = get_bool(m, "pane_titles") {
        cfg.pane_titles = v;
    }
    if let Some(v) = get_str(m, "quick_key") {
        let t = v.trim();
        cfg.quick_key = if t.is_empty() {
            String::new()
        } else if crate::quick::trigger(t).is_some() {
            t.to_string()
        } else {
            String::new()
        };
    }
    if let Some(v) = get_bool(m, "quick_hide") {
        cfg.quick_hide = v;
    }
    if let Some(v) = get_str(m, "quick_size") {
        let t = v.trim().to_ascii_lowercase();
        cfg.quick_size = match t.as_str() {
            "max" => "max".to_string(),
            "normal" => "normal".to_string(),
            _ => "wide".to_string(),
        };
    }
    if let Some(v) = get_bool(m, "cursor_trail") {
        cfg.cursor_trail = v;
    }
    if let Some(v) = get_bool(m, "expected_time") {
        cfg.expected_time = v;
    }
    if let Some(v) = get_f64(m, "kolam_turn") {
        cfg.kolam_turn = v.max(0.0).min(5.0);
    }
    if let Some(v) = m.get("keys") {
        if !v.is_null() {
            if let Some(obj) = v.as_object() {
                if let Some(cur) = cfg.keys.as_object_mut() {
                    for (k, val) in obj {
                        cur.insert(k.clone(), val.clone());
                    }
                } else {
                    cfg.keys = v.clone();
                }
            } else {
                cfg.keys = v.clone();
            }
        }
    }
    if let Some(v) = get_str(m, "key_set") {
        let t = v.trim();
        cfg.key_set = if t.is_empty() {
            "vaanam".to_string()
        } else {
            t.to_string()
        };
    }
    if let Some(v) = get_str(m, "key_prefix") {
        let t = v.trim();
        if !t.is_empty() {
            cfg.key_prefix = t.to_string();
        }
    }
    cfg.text.read(m);
    if m.contains_key("profiles") {
        cfg.profiles = crate::profiles::parse_profiles(m.get("profiles"));
    }
    if m.contains_key("colour_rules") {
        cfg.colour_rules = crate::profiles::parse_rules(m.get("colour_rules"));
    }
}

pub fn load() -> Config {
    load_from(&config_dir())
}

pub fn load_from(dir: &Path) -> Config {
    let mut cfg = Config::default();
    if let Some(m) = read_json(&dir.join("config.json")) {
        apply_layer(&mut cfg, &m);
    }
    if let Some(m) = read_json(&dir.join("local.json")) {
        apply_layer(&mut cfg, &m);
    }
    cfg
}

pub fn write_private(path: &Path, text: &str) -> std::io::Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    // Write through a link: many people keep their settings in a dotfiles folder.
    let real = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let path = real.as_path();
    let dir = match path.parent() {
        Some(d) if !d.as_os_str().is_empty() => d,
        _ => Path::new("."),
    };
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "config.json".to_string());
    let seq = TMP_SEQ.fetch_add(1, Ordering::SeqCst);
    let tmp = dir.join(format!(".{}-{}-{}.tmp", name, std::process::id(), seq));
    let write_result = (|| -> std::io::Result<()> {
        let mut f = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&tmp)?;
        f.write_all(text.as_bytes())?;
        f.sync_all()?;
        Ok(())
    })();
    if let Err(e) = write_result {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    if let Err(e) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(())
}

pub(crate) fn read_json_or_empty(path: &Path) -> Result<Map<String, Value>, String> {
    let text = match fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Map::new()),
        Err(e) => return Err(format!("cannot read {}: {}", path.display(), e)),
    };
    if text.trim().is_empty() {
        return Ok(Map::new());
    }
    let v: Value = serde_json::from_str(&text)
        .map_err(|e| format!("{} is not valid JSON: {}", path.display(), e))?;
    match v {
        Value::Object(m) => Ok(m),
        _ => Err(format!("{} is not a JSON object", path.display())),
    }
}

pub fn save_theme(name: &str) {
    save_theme_in(&config_dir(), name);
}

pub fn save_theme_in(dir: &Path, name: &str) {
    let path = dir.join("config.json");
    let mut map = match read_json_or_empty(&path) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("vaanam: config.json not saved: {}", e);
            return;
        }
    };
    map.insert("theme".to_string(), Value::String(name.to_string()));
    if fs::create_dir_all(&dir).is_err() {
        return;
    }
    let payload = Value::Object(map);
    let text = match serde_json::to_string_pretty(&payload) {
        Ok(t) => t,
        Err(_) => return,
    };
    let text = format!("{}\n", text);
    let _ = write_private(&path, &text);
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::time::{SystemTime, UNIX_EPOCH};

    fn tmp_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let p = std::env::temp_dir().join(format!("vaanam-cfg-{}-{}-{}", tag, std::process::id(), nanos));
        let _ = fs::create_dir_all(&p);
        p
    }

    #[test]
    fn defaults_when_empty() {
        let d = tmp_dir("empty");
        let c = load_from(&d);
        assert_eq!(c.theme, "kolam");
        assert_eq!(c.fps, 30);
        assert_eq!(c.idle_fps, 15);
        assert_eq!(c.calm_fps, 20);
        assert!((c.calm_after - 8.0).abs() < 1e-6);
        assert!((c.still_after - 180.0).abs() < 1e-6);
        assert!((c.render_scale - 1.0).abs() < 1e-6);
        assert!(c.sky_max_pixels >= 1_600_000);
        assert!(c.dim.is_none());
        assert!((c.opacity - 1.0).abs() < 1e-6);
        assert!(c.reactive);
        assert!(c.confirm_close);
        assert_eq!(c.scrollback, 10000);
        assert!(c.shell.is_none());
        assert_eq!(c.cursor_shape, "ibeam");
        assert!(c.cursor_blink);
        assert_eq!(c.width, 1320);
        assert_eq!(c.height, 820);
        assert!(c.sky_time.is_none());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn merge_order_local_wins() {
        let d = tmp_dir("merge");
        let _ = fs::write(d.join("config.json"), r#"{"theme":"aurora","fps":60}"#);
        let _ = fs::write(d.join("local.json"), r#"{"theme":"ember"}"#);
        let c = load_from(&d);
        assert_eq!(c.theme, "ember");
        assert_eq!(c.fps, 60);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn bad_json_falls_back() {
        let d = tmp_dir("badjson");
        let _ = fs::write(d.join("config.json"), "{not json");
        let c = load_from(&d);
        assert_eq!(c.theme, "kolam");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn bad_types_fall_back() {
        let d = tmp_dir("badtypes");
        let _ = fs::write(
            d.join("config.json"),
            r#"{"theme":123,"fps":"fast","reactive":"yes","window":{"width":"wide"}}"#,
        );
        let c = load_from(&d);
        assert_eq!(c.theme, "kolam");
        assert_eq!(c.fps, 30);
        assert!(c.reactive);
        assert_eq!(c.width, 1320);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn confirm_close_parse() {
        let d = tmp_dir("confirm");
        let c = load_from(&d);
        assert!(c.confirm_close);
        let _ = fs::write(d.join("config.json"), r#"{"confirm_close":false}"#);
        let c = load_from(&d);
        assert!(!c.confirm_close);
        let _ = fs::write(d.join("config.json"), r#"{"confirm_close":"no"}"#);
        let c = load_from(&d);
        assert!(c.confirm_close);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn confirm_risky_parse() {
        let d = tmp_dir("risky");
        let c = load_from(&d);
        assert!(c.confirm_risky);
        let _ = fs::write(d.join("config.json"), r#"{"confirm_risky":false}"#);
        let c = load_from(&d);
        assert!(!c.confirm_risky);
        let _ = fs::write(d.join("config.json"), r#"{"confirm_risky":"no"}"#);
        let c = load_from(&d);
        assert!(c.confirm_risky);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn clamping() {
        let d = tmp_dir("clamp");
        let _ = fs::write(
            d.join("config.json"),
            r#"{"fps":9999,"render_scale":5.0,"opacity":0.0,"dim":2.0,"sky_time":-1.0}"#,
        );
        let c = load_from(&d);
        assert_eq!(c.fps, 240);
        assert!((c.render_scale - 1.0).abs() < 1e-6);
        assert!(c.sky_max_pixels >= 1_600_000);
        assert!((c.opacity - 0.3).abs() < 1e-6);
        assert_eq!(c.dim, Some(1.0));
        assert_eq!(c.sky_time, Some(0.0));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn calm_defaults_and_parse() {
        let d = tmp_dir("calm");
        let c = load_from(&d);
        assert_eq!(c.calm_fps, 20);
        assert!((c.calm_after - 8.0).abs() < 1e-6);
        let _ = fs::write(
            d.join("config.json"),
            r#"{"calm_fps":20,"calm_after":30.0}"#,
        );
        let c = load_from(&d);
        assert_eq!(c.calm_fps, 20);
        assert!((c.calm_after - 30.0).abs() < 1e-6);
        let _ = fs::write(
            d.join("config.json"),
            r#"{"calm_fps":0,"calm_after":0.0}"#,
        );
        let c = load_from(&d);
        assert_eq!(c.calm_fps, 1);
        assert!((c.calm_after - 1.0).abs() < 1e-6);
        let _ = fs::write(
            d.join("config.json"),
            r#"{"calm_fps":9999,"calm_after":99999.0}"#,
        );
        let c = load_from(&d);
        assert_eq!(c.calm_fps, 240);
        assert!((c.calm_after - 3600.0).abs() < 1e-6);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn still_after_default_and_parse() {
        let d = tmp_dir("still");
        let c = load_from(&d);
        assert!((c.still_after - 180.0).abs() < 1e-6);
        let _ = fs::write(d.join("config.json"), r#"{"still_after":0}"#);
        let c = load_from(&d);
        assert_eq!(c.still_after, 0.0);
        let _ = fs::write(d.join("config.json"), r#"{"still_after":-5}"#);
        let c = load_from(&d);
        assert_eq!(c.still_after, 0.0);
        let _ = fs::write(d.join("config.json"), r#"{"still_after":5}"#);
        let c = load_from(&d);
        assert!((c.still_after - 20.0).abs() < 1e-6);
        let _ = fs::write(d.join("config.json"), r#"{"still_after":999999}"#);
        let c = load_from(&d);
        assert!((c.still_after - 86400.0).abs() < 1e-6);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn save_theme_keeps_other_keys() {
        let d = tmp_dir("save");
        let _ = fs::write(
            d.join("config.json"),
            r#"{"theme":"sky","fps":60,"custom":{"a":1}}"#,
        );
        save_theme_in(&d, "nebula");
        let text = fs::read_to_string(d.join("config.json")).unwrap_or_default();
        let v: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        assert_eq!(v.get("theme").and_then(|x| x.as_str()), Some("nebula"));
        assert_eq!(v.get("fps").and_then(|x| x.as_i64()), Some(60));
        assert_eq!(
            v.get("custom").and_then(|x| x.get("a")).and_then(|x| x.as_i64()),
            Some(1)
        );
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn focus_map_dotted_and_filtered() {
        let d = tmp_dir("focusmap");
        let _ = fs::write(
            d.join("config.json"),
            r#"{"focus":{"sprint_minutes":25,"time_scale":120,"calm":false,"speak":"yes","bad":[1,2],"obj":{"a":1},"nil":null}}"#,
        );
        let c = load_from(&d);
        assert_eq!(
            c.focus.get("focus.sprint_minutes").and_then(|v| v.as_i64()),
            Some(25)
        );
        assert_eq!(
            c.focus.get("focus.time_scale").and_then(|v| v.as_i64()),
            Some(120)
        );
        assert_eq!(
            c.focus.get("focus.calm").and_then(|v| v.as_bool()),
            Some(false)
        );
        assert_eq!(
            c.focus.get("focus.speak").and_then(|v| v.as_str()),
            Some("yes")
        );
        assert!(!c.focus.contains_key("focus.bad"));
        assert!(!c.focus.contains_key("focus.obj"));
        assert!(!c.focus.contains_key("focus.nil"));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn focus_map_missing_is_empty() {
        let d = tmp_dir("focusempty");
        let c = load_from(&d);
        assert!(c.focus.is_empty());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn ai_defaults_and_parse() {
        let d = tmp_dir("ai");
        let c = load_from(&d);
        assert!(c.ai.enabled);
        assert!(c.ai.base_url.is_empty());
        assert!(c.ai.model.is_empty());
        assert!(c.ai.api_key.is_empty());
        let _ = fs::write(
            d.join("config.json"),
            r#"{"ai":{"enabled":false,"base_url":"http://x/v1","model":"m","api_key":"secret"}}"#,
        );
        let c = load_from(&d);
        assert!(!c.ai.enabled);
        assert_eq!(c.ai.base_url, "http://x/v1");
        assert_eq!(c.ai.model, "m");
        assert_eq!(c.ai.api_key, "secret");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn ai_debug_hides_key() {
        let a = AiConfig {
            enabled: true,
            base_url: "http://x/v1".to_string(),
            model: "m".to_string(),
            api_key: "secret".to_string(),
        };
        let s = format!("{:?}", a);
        assert!(s.contains("api_key: \"<set>\""));
        assert!(!s.contains("secret"));
        let b = AiConfig::default();
        let s2 = format!("{:?}", b);
        assert!(s2.contains("api_key: \"<empty>\""));
    }

    #[test]
    fn restore_session_default_and_parse() {
        let d = tmp_dir("restore");
        let c = load_from(&d);
        assert!(c.restore_session);
        let _ = fs::write(d.join("config.json"), r#"{"restore_session":false}"#);
        let c = load_from(&d);
        assert!(!c.restore_session);
        let _ = fs::write(d.join("config.json"), r#"{"restore_session":"no"}"#);
        let c = load_from(&d);
        assert!(c.restore_session);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn mac_text_keys_default_and_parse() {
        let d = tmp_dir("mactextkeys");
        let c = load_from(&d);
        assert!(c.mac_text_keys);
        let _ = fs::write(d.join("config.json"), r#"{"mac_text_keys":false}"#);
        let c = load_from(&d);
        assert!(!c.mac_text_keys);
        let _ = fs::write(d.join("config.json"), r#"{"mac_text_keys":"no"}"#);
        let c = load_from(&d);
        assert!(c.mac_text_keys);
        let _ = fs::write(d.join("config.json"), r#"{"mac_text_keys":0}"#);
        let c = load_from(&d);
        assert!(c.mac_text_keys);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn coach_default_and_parse() {
        let d = tmp_dir("coach");
        let c = load_from(&d);
        assert!(c.coach);
        let _ = fs::write(d.join("config.json"), r#"{"coach":false}"#);
        let c = load_from(&d);
        assert!(!c.coach);
        let _ = fs::write(d.join("config.json"), r#"{"coach":"no"}"#);
        let c = load_from(&d);
        assert!(c.coach);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn my_kolam_parse_and_trim() {
        let d = tmp_dir("mykolam");
        let c = load_from(&d);
        assert_eq!(c.my_kolam, "");
        let _ = fs::write(d.join("config.json"), r#"{"my_kolam":"  d3:1a90438c4  "}"#);
        let c = load_from(&d);
        assert_eq!(c.my_kolam, "d3:1a90438c4");
        let long = "a".repeat(201);
        let _ = fs::write(
            d.join("config.json"),
            serde_json::json!({"my_kolam": long}).to_string(),
        );
        let c = load_from(&d);
        assert_eq!(c.my_kolam, "");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn flow_keys_default_and_parse() {
        let d = tmp_dir("flowkeys");
        let c = load_from(&d);
        assert!(c.sky_moments);
        assert!(c.day_stars);
        assert!(c.next_step);
        assert!(c.fix_it);
        let _ = fs::write(
            d.join("config.json"),
            r#"{"sky_moments":false,"day_stars":false,"next_step":false,"fix_it":false}"#,
        );
        let c = load_from(&d);
        assert!(!c.sky_moments);
        assert!(!c.day_stars);
        assert!(!c.next_step);
        assert!(!c.fix_it);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn voice_default_and_parse() {
        let d = tmp_dir("voice");
        let c = load_from(&d);
        assert!(c.voice.enabled);
        assert!(c.voice.speak);
        let _ = fs::write(
            d.join("config.json"),
            r#"{"voice":{"enabled":false,"speak":false,"language":"de","max_seconds":5}}"#,
        );
        let c = load_from(&d);
        assert!(!c.voice.enabled);
        assert!(!c.voice.speak);
        assert_eq!(c.voice.language, "de");
        assert_eq!(c.voice.max_seconds, 5);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn ssh_command_default_and_parse() {
        let d = tmp_dir("sshcmd");
        let c = load_from(&d);
        assert_eq!(c.ssh_command, "ssh");
        let _ = fs::write(
            d.join("config.json"),
            r#"{"ssh":{"command":"echo SSH-WOULD-RUN"}}"#,
        );
        let c = load_from(&d);
        assert_eq!(c.ssh_command, "echo SSH-WOULD-RUN");
        let _ = fs::write(d.join("config.json"), r#"{"ssh":{"command":""}}"#);
        let c = load_from(&d);
        assert_eq!(c.ssh_command, "ssh");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn save_theme_refuses_invalid_json() {
        let d = tmp_dir("savebad");
        let original = "{not json";
        let _ = fs::write(d.join("config.json"), original);
        save_theme_in(&d, "nebula");
        let text = fs::read_to_string(d.join("config.json")).unwrap_or_default();
        assert_eq!(text, original);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn save_theme_refuses_non_object_json() {
        let d = tmp_dir("savearr");
        let original = "[1,2,3]";
        let _ = fs::write(d.join("config.json"), original);
        save_theme_in(&d, "nebula");
        let text = fs::read_to_string(d.join("config.json")).unwrap_or_default();
        assert_eq!(text, original);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn save_theme_empty_file_counts_as_missing() {
        let d = tmp_dir("saveempty");
        let _ = fs::write(d.join("config.json"), "   \n");
        save_theme_in(&d, "nebula");
        let text = fs::read_to_string(d.join("config.json")).unwrap_or_default();
        let v: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        assert_eq!(v.get("theme").and_then(|x| x.as_str()), Some("nebula"));
        let _ = fs::remove_dir_all(&d);
    }

    // save_theme wipes a config file it cannot parse
    #[test]
    fn save_theme_keeps_file_with_trailing_comma() {
        let d = tmp_dir("savetrail");
        let original = r#"{"theme":"sky","fps":60,"ai":{"api_key":"secret"},}"#;
        let _ = fs::write(d.join("config.json"), original);
        save_theme_in(&d, "nebula");
        let text = fs::read_to_string(d.join("config.json")).unwrap_or_default();
        assert_eq!(text, original);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn meteor_defaults_and_parse() {
        let d = tmp_dir("meteor");
        let c = load_from(&d);
        assert_eq!(c.meteor_every, 0.0, "no big meteor unless the person asks for it");
        // An old file with the removed key still loads.
        let _ = fs::write(d.join("config.json"), r#"{"meteor_every":6,"meteor_shake":true}"#);
        assert!((load_from(&d).meteor_every - 6.0).abs() < 1e-6);
        let _ = fs::write(d.join("config.json"), r#"{"meteor_every":999}"#);
        let c = load_from(&d);
        assert!((c.meteor_every - 120.0).abs() < 1e-6);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn dim_panes_and_pane_titles_parse() {
        let d = tmp_dir("panes");
        let c = load_from(&d);
        assert!(c.dim_panes);
        assert!(c.pane_titles);
        let _ = fs::write(d.join("config.json"), r#"{"dim_panes":false,"pane_titles":false}"#);
        let c = load_from(&d);
        assert!(!c.dim_panes);
        assert!(!c.pane_titles);
        let _ = fs::write(d.join("config.json"), r#"{"dim_panes":"no","pane_titles":"no"}"#);
        let c = load_from(&d);
        assert!(c.dim_panes);
        assert!(c.pane_titles);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn tab_keeps_profile_parse() {
        let d = tmp_dir("tabprofile");
        let c = load_from(&d);
        assert!(!c.tab_keeps_profile);
        let _ = fs::write(d.join("config.json"), r#"{"tab_keeps_profile":true}"#);
        let c = load_from(&d);
        assert!(c.tab_keeps_profile);
        let _ = fs::write(d.join("config.json"), r#"{"tab_keeps_profile":"yes"}"#);
        let c = load_from(&d);
        assert!(!c.tab_keeps_profile);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn quick_settings_parse() {
        let d = tmp_dir("quick");
        let c = load_from(&d);
        assert_eq!(c.quick_key, "");
        assert!(c.quick_hide);
        assert_eq!(c.quick_size, "wide");
        let _ = fs::write(
            d.join("config.json"),
            r#"{"quick_key":"  Ctrl+Alt+Space  ","quick_hide":false,"quick_size":"MAX"}"#,
        );
        let c = load_from(&d);
        assert_eq!(c.quick_key, "Ctrl+Alt+Space");
        assert!(!c.quick_hide);
        assert_eq!(c.quick_size, "max");
        let _ = fs::write(
            d.join("config.json"),
            r#"{"quick_key":"Ctrl+Alt+","quick_hide":"no","quick_size":"huge"}"#,
        );
        let c = load_from(&d);
        assert_eq!(c.quick_key, "");
        assert!(c.quick_hide);
        assert_eq!(c.quick_size, "wide");
        let _ = fs::write(
            d.join("config.json"),
            r#"{"quick_key":5,"quick_hide":1,"quick_size":true}"#,
        );
        let c = load_from(&d);
        assert_eq!(c.quick_key, "");
        assert!(c.quick_hide);
        assert_eq!(c.quick_size, "wide");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn prompt_default_and_parse() {
        let d = tmp_dir("prompt");
        let c = load_from(&d);
        assert_eq!(c.prompt, "own");
        let _ = fs::write(d.join("config.json"), r#"{"prompt":"vaanam"}"#);
        let c = load_from(&d);
        assert_eq!(c.prompt, "vaanam");
        let _ = fs::write(d.join("config.json"), r#"{"prompt":"auto"}"#);
        let c = load_from(&d);
        assert_eq!(c.prompt, "own");
        let _ = fs::write(d.join("config.json"), r#"{"prompt":123}"#);
        let c = load_from(&d);
        assert_eq!(c.prompt, "own");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn kolam_turn_default_and_clamp() {
        let d = tmp_dir("kolamturn");
        let c = load_from(&d);
        assert!((c.kolam_turn - 1.0).abs() < 1e-6);
        let _ = fs::write(d.join("config.json"), r#"{"kolam_turn":-1}"#);
        let c = load_from(&d);
        assert_eq!(c.kolam_turn, 0.0);
        let _ = fs::write(d.join("config.json"), r#"{"kolam_turn":9}"#);
        let c = load_from(&d);
        assert_eq!(c.kolam_turn, 5.0);
        let _ = fs::write(d.join("config.json"), r#"{"kolam_turn":2.5}"#);
        let c = load_from(&d);
        assert!((c.kolam_turn - 2.5).abs() < 1e-6);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn write_private_sets_mode_600() {
        use std::os::unix::fs::PermissionsExt;
        let d = tmp_dir("priv");
        let path = d.join("config.json");
        write_private(&path, "{}\n").unwrap();
        let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        write_private(&path, "{\"a\":1}\n").unwrap();
        let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        write_private(&path, "{\"b\":2}\n").unwrap();
        let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn text_look_and_profiles_parse() {
        let d = tmp_dir("textlook");
        let _ = fs::write(
            d.join("config.json"),
            r##"{"colours":"nord","colours_light":"solarized","text_ground":"half","min_contrast":4.5,"font_fallback":"Noto, DejaVu","font_weight":"bold","line_height":1.2,"cell_width":1.1,"bold_bright":true,"text_blink":false,"cursor_colour":"#ff0000","profiles":[{"name":"work","shell":"/bin/zsh"}],"colour_rules":[{"host":"*.example.com","colours":"nord"}]}"##,
        );
        let c = load_from(&d);
        assert_eq!(c.text.colours, "nord");
        assert_eq!(c.text.colours_light, "solarized");
        assert!((c.text.min_contrast - 4.5).abs() < 1e-6);
        assert!((c.text.line_height - 1.2).abs() < 1e-6);
        assert!((c.text.cell_width - 1.1).abs() < 1e-6);
        assert!(c.text.bold_bright);
        assert!(!c.text.text_blink);
        assert_eq!(c.text.cursor_colour, "#ff0000");
        assert_eq!(c.profiles.len(), 1);
        assert_eq!(c.profiles[0].name, "work");
        assert_eq!(c.colour_rules.len(), 1);
        assert_eq!(c.colour_rules[0].colours, "nord");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn text_look_and_profiles_wrong_types() {
        let d = tmp_dir("textlookbad");
        let _ = fs::write(
            d.join("config.json"),
            r#"{"colours":123,"colours_light":false,"text_ground":5,"min_contrast":"high","font_fallback":[],"font_weight":7,"line_height":"tall","cell_width":true,"bold_bright":"yes","text_blink":1,"cursor_colour":42,"profiles":"nope","colour_rules":5}"#,
        );
        let c = load_from(&d);
        assert!(c.text.colours.is_empty());
        assert!(c.text.colours_light.is_empty());
        assert!(c.text.cursor_colour.is_empty());
        assert!(c.profiles.is_empty());
        assert!(c.colour_rules.is_empty());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn program_keys_default_and_parse() {
        let d = tmp_dir("programs");
        let c = load_from(&d);
        assert_eq!(c.relay, !crate::os::is_mac());
        assert!(c.program_clipboard);
        assert!(c.program_notes);
        assert!(c.program_keys);
        assert!(c.program_pictures);
        assert!(c.program_titles);
        let _ = fs::write(
            d.join("config.json"),
            r#"{"relay":false,"program_clipboard":false,"program_notes":false,"program_keys":false,"program_pictures":false,"program_titles":false}"#,
        );
        let c = load_from(&d);
        assert!(!c.relay);
        assert!(!c.program_clipboard);
        assert!(!c.program_notes);
        assert!(!c.program_keys);
        assert!(!c.program_pictures);
        assert!(!c.program_titles);
        let _ = fs::write(
            d.join("config.json"),
            r#"{"relay":"yes","program_clipboard":1,"program_notes":"no","program_keys":"no","program_pictures":"no","program_titles":"no"}"#,
        );
        let c = load_from(&d);
        assert!(c.relay);
        assert!(c.program_clipboard);
        assert!(c.program_notes);
        assert!(c.program_keys);
        assert!(c.program_pictures);
        assert!(c.program_titles);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn a_linked_settings_file_stays_a_link() {
        let d = std::env::temp_dir().join(format!("vaanam-link-{}", std::process::id()));
        std::fs::create_dir_all(d.join("dotfiles")).unwrap();
        let (real, link) = (d.join("dotfiles/config.json"), d.join("config.json"));
        std::fs::write(&real, "{}").unwrap();
        let _ = std::os::unix::fs::symlink(&real, &link);
        write_private(&link, "{\"theme\": \"ember\"}").unwrap();
        assert!(std::fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
        assert_eq!(std::fs::read_to_string(&real).unwrap(), "{\"theme\": \"ember\"}");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn keys_defaults() {
        let d = tmp_dir("keysdef");
        let c = load_from(&d);
        assert!(c.keys.is_null());
        assert_eq!(c.key_set, "vaanam");
        assert_eq!(c.key_prefix, "Ctrl+B");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn keys_two_layers_merge() {
        let d = tmp_dir("keysmerge");
        let _ = fs::write(d.join("config.json"), r#"{"keys":{"a":"x","b":"y"}}"#);
        let _ = fs::write(d.join("local.json"), r#"{"keys":{"b":"z","c":"w"}}"#);
        let c = load_from(&d);
        let obj = c.keys.as_object().expect("keys is an object");
        assert_eq!(obj.get("a").and_then(|v| v.as_str()), Some("x"));
        assert_eq!(obj.get("b").and_then(|v| v.as_str()), Some("z"));
        assert_eq!(obj.get("c").and_then(|v| v.as_str()), Some("w"));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn key_set_and_prefix_wrong_types_fall_back() {
        let d = tmp_dir("keysbad");
        let _ = fs::write(
            d.join("config.json"),
            r#"{"key_set":5,"key_prefix":["Ctrl+B"]}"#,
        );
        let c = load_from(&d);
        assert_eq!(c.key_set, "vaanam");
        assert_eq!(c.key_prefix, "Ctrl+B");
        let _ = fs::write(
            d.join("config.json"),
            r#"{"key_set":"tmux","key_prefix":"  Alt+X  "}"#,
        );
        let c = load_from(&d);
        assert_eq!(c.key_set, "tmux");
        assert_eq!(c.key_prefix, "Alt+X");
        let _ = fs::write(
            d.join("config.json"),
            r#"{"key_set":"other","key_prefix":"   "}"#,
        );
        let c = load_from(&d);
        assert_eq!(c.key_set, "other");
        assert_eq!(c.key_prefix, "Ctrl+B");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn keys_number_is_kept() {
        let d = tmp_dir("keysnum");
        let _ = fs::write(d.join("config.json"), r#"{"keys":5}"#);
        let c = load_from(&d);
        assert_eq!(c.keys, serde_json::json!(5));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn scrollback_parse_and_unlimited() {
        let d = tmp_dir("scrollback");
        let cases: &[(&str, i64)] = &[
            (r#"{"scrollback":-1}"#, -1),
            (r#"{"scrollback":"unlimited"}"#, -1),
            (r#"{"scrollback":-5}"#, 10000),
            (r#"{"scrollback":"x"}"#, 10000),
            (r#"{"scrollback":5000000}"#, 5000000),
            (r#"{"scrollback":0}"#, 0),
        ];
        for (raw, want) in cases {
            let _ = fs::write(d.join("config.json"), raw);
            assert_eq!(load_from(&d).scrollback, *want, "scrollback={}", raw);
        }
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn scrollback_command_parse() {
        let d = tmp_dir("sbcmd");
        assert_eq!(load_from(&d).scrollback_command, "");
        let _ = fs::write(d.join("config.json"), r#"{"scrollback_command":"  nvim -R  "}"#);
        assert_eq!(load_from(&d).scrollback_command, "nvim -R");
        let _ = fs::write(d.join("config.json"), r#"{"scrollback_command":123}"#);
        assert_eq!(load_from(&d).scrollback_command, "");
        let long = "a".repeat(301);
        let _ = fs::write(
            d.join("config.json"),
            serde_json::json!({"scrollback_command": long}).to_string(),
        );
        assert_eq!(load_from(&d).scrollback_command, "");
        let _ = fs::write(d.join("config.json"), r#"{"scrollback_command":"less\nmore"}"#);
        assert_eq!(load_from(&d).scrollback_command, "");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn session_log_parse() {
        let d = tmp_dir("sessionlog");
        let c = load_from(&d);
        assert!(!c.session_log);
        assert_eq!(c.session_log_mb, 20);
        assert_eq!(c.session_log_days, 30);
        let _ = fs::write(
            d.join("config.json"),
            r#"{"session_log":true,"session_log_mb":50,"session_log_days":7}"#,
        );
        let c = load_from(&d);
        assert!(c.session_log);
        assert_eq!(c.session_log_mb, 50);
        assert_eq!(c.session_log_days, 7);
        let _ = fs::write(
            d.join("config.json"),
            r#"{"session_log":"yes","session_log_mb":0,"session_log_days":0}"#,
        );
        let c = load_from(&d);
        assert!(!c.session_log);
        assert_eq!(c.session_log_mb, 20);
        assert_eq!(c.session_log_days, 30);
        let _ = fs::write(
            d.join("config.json"),
            r#"{"session_log_mb":9999,"session_log_days":99999}"#,
        );
        let c = load_from(&d);
        assert_eq!(c.session_log_mb, 20);
        assert_eq!(c.session_log_days, 30);
        let _ = fs::write(
            d.join("config.json"),
            r#"{"session_log_mb":2000,"session_log_days":3650}"#,
        );
        let c = load_from(&d);
        assert_eq!(c.session_log_mb, 2000);
        assert_eq!(c.session_log_days, 3650);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn control_default_and_parse() {
        let d = tmp_dir("control");
        let c = load_from(&d);
        assert_eq!(c.control, "off");
        assert_eq!(c.control_text, "own");
        for (raw, want) in [
            ("off", "off"),
            ("look", "look"),
            ("write", "write"),
            ("run", "run"),
            ("Run", "off"),
            ("RUN", "off"),
            ("", "off"),
        ] {
            let _ = fs::write(
                d.join("config.json"),
                serde_json::json!({"control": raw}).to_string(),
            );
            assert_eq!(load_from(&d).control, want, "control={:?}", raw);
        }
        for raw in [serde_json::json!(true), serde_json::json!(1), Value::Null] {
            let _ = fs::write(
                d.join("config.json"),
                serde_json::json!({"control": raw}).to_string(),
            );
            assert_eq!(load_from(&d).control, "off");
        }
        for (raw, want) in [
            ("own", "own"),
            ("all", "all"),
            ("All", "own"),
            ("ALL", "own"),
            ("", "own"),
        ] {
            let _ = fs::write(
                d.join("config.json"),
                serde_json::json!({"control_text": raw}).to_string(),
            );
            assert_eq!(load_from(&d).control_text, want, "control_text={:?}", raw);
        }
        for raw in [serde_json::json!(true), serde_json::json!(1), Value::Null] {
            let _ = fs::write(
                d.join("config.json"),
                serde_json::json!({"control_text": raw}).to_string(),
            );
            assert_eq!(load_from(&d).control_text, "own");
        }
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn no_test_changes_the_environment() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let set_var = concat!("set_", "var(");
        let remove_var = concat!("remove_", "var(");
        let mut hits: Vec<String> = Vec::new();
        let entries = fs::read_dir(&dir).expect("cannot read src folder");
        let mut modules_searched = 0usize;
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|s| s.to_str()) != Some("rs") {
                continue;
            }
            let name = path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_string();
            let text = match fs::read_to_string(&path) {
                Ok(t) => t,
                Err(_) => continue,
            };
            let lines: Vec<&str> = text.lines().collect();
            let whole = name == "window_tests.rs" || name == "fuzz_tests.rs";
            if whole {
                modules_searched += 1;
                for (i, line) in lines.iter().enumerate() {
                    if line.contains(set_var) || line.contains(remove_var) {
                        hits.push(format!("{}:{}", name, i + 1));
                    }
                }
                continue;
            }
            let mut i = 0;
            while i < lines.len() {
                if lines[i].trim() == "#[cfg(test)]" {
                    if i + 1 < lines.len() {
                        let next = lines[i + 1].trim_start();
                        if next.starts_with("mod ") && next.ends_with('{') {
                            modules_searched += 1;
                            let mut j = i + 2;
                            while j < lines.len() && lines[j] != "}" {
                                if lines[j].contains(set_var) || lines[j].contains(remove_var) {
                                    hits.push(format!("{}:{}", name, j + 1));
                                }
                                j += 1;
                            }
                            i = j + 1;
                            continue;
                        }
                    }
                }
                i += 1;
            }
        }
        assert!(
            modules_searched >= 50,
            "only {} test modules searched",
            modules_searched
        );
        assert!(hits.is_empty(), "tests change the environment: {:?}", hits);
    }
}
