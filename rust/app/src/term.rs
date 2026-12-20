// Port of vaanam/terminal.py: one VTE terminal with theme, signals and helpers.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use gtk4::glib;
use glib::object::ObjectType;
use gtk4::prelude::*;
use gtk4::{gdk, pango};
use vte4::prelude::*;

const PCRE2_MULTILINE: u32 = 0x00000400;
const PCRE2_CASELESS: u32 = 0x00000008;
const URL_PATTERN: &str = r#"(?:https?|file)://[^\s<>"'`]+"#;

use crate::config::Config;
use crate::decide::{self, Verdict};
use crate::ghost::Ghost;
use crate::suggest::SuggestEngine;
use crate::themes;

pub enum Activity {
    Key,
    Output,
    Bell,
}

pub struct Term {
    term: vte4::Terminal,
    overlay: gtk4::Overlay,
    ghost: Rc<Ghost>,
    shell: Option<String>,
    activity_cbs: Rc<RefCell<Vec<Box<dyn Fn(Activity)>>>>,
    exited_cbs: Rc<RefCell<Vec<Box<dyn Fn()>>>>,
    risk_cbs: Rc<RefCell<Vec<Box<dyn Fn(&str)>>>>,
    risk_pending: Rc<RefCell<Option<(String, Instant)>>>,
    risk_held: Rc<Cell<usize>>,
    risk_last: Rc<RefCell<String>>,
    confirm_risky: bool,
    base_font: RefCell<pango::FontDescription>,
    font_scale: Cell<f64>,
    #[allow(dead_code)]
    last_activity: Rc<Cell<f64>>,
    pid: Rc<Cell<i32>>,
    start_dir: RefCell<Option<String>>,
    #[allow(dead_code)]
    refresh_pending: Rc<Cell<bool>>,
    spawned: Rc<Cell<bool>>,
    key_buf: Rc<RefCell<Option<String>>>,
}

struct SpawnInfo {
    at: std::time::Instant,
    argv: String,
    failed: bool,
}

struct SpawnCtx {
    pid: Rc<Cell<i32>>,
    term: vte4::Terminal,
    key: usize,
}

thread_local! {
    static SPAWN_INFO: RefCell<std::collections::HashMap<usize, SpawnInfo>> =
        RefCell::new(std::collections::HashMap::new());
}

unsafe extern "C" fn spawn_cb(
    _terminal: *mut vte4::ffi::VteTerminal,
    pid: glib::ffi::GPid,
    error: *mut glib::ffi::GError,
    user_data: glib::ffi::gpointer,
) {
    use glib::translate::FromGlibPtrNone;
    if user_data.is_null() {
        return;
    }
    let ctx = Box::from_raw(user_data as *mut SpawnCtx);
    if !error.is_null() {
        let err = Option::<glib::Error>::from_glib_none(error);
        let msg = err
            .map(|e| e.message().to_string())
            .unwrap_or_else(|| "unknown error".to_string());
        eprintln!("vaanam-rs: spawn failed: {}", msg);
        SPAWN_INFO.with(|m| {
            if let Some(info) = m.borrow_mut().get_mut(&ctx.key) {
                info.failed = true;
            }
        });
        let text = format!("[vaanam] spawn failed: {}\r\n", msg);
        ctx.term.feed(text.as_bytes());
        return;
    }
    ctx.pid.set(pid as i32);
}

fn transparent() -> gdk::RGBA {
    gdk::RGBA::new(0.0, 0.0, 0.0, 0.0)
}

fn trim_link(s: &str) -> &str {
    s.trim_end_matches(|c| matches!(c, '.' | ',' | ')' | ';' | ':'))
}

fn open_uri(term: &vte4::Terminal, uri: &str) {
    if !(uri.starts_with("http://")
        || uri.starts_with("https://")
        || uri.starts_with("file://"))
    {
        return;
    }
    let window = term.root().and_downcast::<gtk4::Window>();
    let launcher = gtk4::UriLauncher::new(uri);
    launcher.launch(
        window.as_ref(),
        gtk4::gio::Cancellable::NONE,
        |_| {},
    );
}

/// Return the URLs found in a line of text, with trailing punctuation trimmed.
#[cfg(test)]
pub fn link_at_text(text: &str) -> Vec<String> {
    let re = match regex::Regex::new(URL_PATTERN) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("vaanam-rs: link regex: {}", e);
            return Vec::new();
        }
    };
    let mut out = Vec::new();
    for m in re.find_iter(text) {
        let s = trim_link(m.as_str());
        if !s.is_empty() {
            out.push(s.to_string());
        }
    }
    out
}

fn trim_link_end(s: &str) -> &str {
    s.trim_end_matches(|c| matches!(c, '.' | ',' | ')' | ']' | '\'' | '"'))
}

/// Return the last URL in a block of text, with trailing punctuation cut off.
pub fn last_link_in(text: &str) -> Option<String> {
    let re = match regex::Regex::new(URL_PATTERN) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("vaanam-rs: link regex: {}", e);
            return None;
        }
    };
    let mut last: Option<String> = None;
    for m in re.find_iter(text) {
        let s = trim_link_end(m.as_str());
        if !s.is_empty() {
            last = Some(s.to_string());
        }
    }
    last
}

fn rgba(hex: &str) -> gdk::RGBA {
    let c = themes::hex_rgb(hex);
    gdk::RGBA::new(c[0], c[1], c[2], 1.0)
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(h), Some(l)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push((h << 4) | l);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Convert a file:// URI (file://host/path, file:///path, file:/path) into a
/// percent-decoded absolute path. Anything else yields None.
pub fn uri_to_path(uri: &str) -> Option<String> {
    let rest = uri.strip_prefix("file:")?;
    let path = if let Some(after) = rest.strip_prefix("//") {
        // Authority (host) present: skip it up to the first '/'.
        let idx = after.find('/')?;
        &after[idx..]
    } else {
        rest
    };
    if !path.starts_with('/') {
        return None;
    }
    Some(percent_decode(path))
}

fn is_modifier_key(keyval: gdk::Key) -> bool {
    use gdk::Key;
    matches!(
        keyval,
        Key::Shift_L
            | Key::Shift_R
            | Key::Control_L
            | Key::Control_R
            | Key::Alt_L
            | Key::Alt_R
            | Key::Super_L
            | Key::Super_R
            | Key::Meta_L
            | Key::Meta_R
            | Key::Caps_Lock
            | Key::Shift_Lock
            | Key::ISO_Level3_Shift
            | Key::ISO_Level5_Shift
    )
}

/// Decide whether an Enter key should be held for confirmation.
/// `pending` is the last confirmed line and its age in seconds.
/// Returns true when the key must be held (not passed to the shell).
fn risk_gate(
    line: &str,
    level: u8,
    confirm: bool,
    pending: Option<(&str, f64)>,
) -> bool {
    if !confirm {
        return false;
    }
    if level < 2 {
        return false;
    }
    match pending {
        Some((prev, age)) if prev == line && age <= 6.0 => false,
        _ => true,
    }
}

fn shell_argv(shell: &str, exec: Option<&str>, mac: bool) -> Vec<String> {
    match (mac, exec) {
        (true, Some(cmd)) => vec![
            shell.to_string(),
            "-l".to_string(),
            "-c".to_string(),
            cmd.to_string(),
        ],
        (true, None) => vec![shell.to_string(), "-l".to_string()],
        (false, Some(cmd)) => vec![shell.to_string(), "-c".to_string(), cmd.to_string()],
        (false, None) => vec![shell.to_string()],
    }
}

impl Term {
    pub fn new(
        cfg: &Config,
        theme: &'static themes::Theme,
        engine: Rc<RefCell<SuggestEngine>>,
    ) -> Rc<Term> {
        let term = vte4::Terminal::new();
        term.set_hexpand(true);
        term.set_vexpand(true);

        // Transparent background, as in the spike.
        term.set_clear_background(false);
        term.set_color_background(&transparent());

        // Options that may not exist on older VTE are set through a helper.
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            term.set_scroll_on_keystroke(true);
        }));
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            term.set_scroll_on_output(false);
        }));
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            term.set_mouse_autohide(true);
        }));
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            term.set_allow_hyperlink(true);
        }));
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            term.set_audible_bell(false);
        }));
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            term.set_bold_is_bright(false);
        }));
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            term.set_cell_height_scale(1.12);
        }));
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            term.set_enable_bidi(false);
        }));

        match vte4::Regex::for_match(URL_PATTERN, PCRE2_MULTILINE) {
            Ok(re) => {
                let tag = term.match_add_regex(&re, 0);
                if tag >= 0 {
                    term.match_set_cursor_name(tag, "pointer");
                }
            }
            Err(e) => eprintln!("vaanam-rs: url regex: {}", e),
        }

        {
            let term_c = term.clone();
            let click = gtk4::GestureClick::new();
            click.set_button(1);
            click.set_propagation_phase(gtk4::PropagationPhase::Capture);
            click.connect_pressed(move |gesture, _n_press, x, y| {
                let state = gesture
                    .current_event()
                    .map(|e| e.modifier_state())
                    .unwrap_or(gdk::ModifierType::empty());
                let mac = crate::os::is_mac();
                let ctrl = state.contains(gdk::ModifierType::CONTROL_MASK);
                let cmd = state.contains(gdk::ModifierType::SUPER_MASK)
                    || state.contains(gdk::ModifierType::META_MASK);
                if !(ctrl || (mac && cmd)) {
                    return;
                }
                let mut uri: Option<String> = None;
                if let Some(h) = term_c.check_hyperlink_at(x, y) {
                    let s = h.to_string();
                    if !s.is_empty() {
                        uri = Some(s);
                    }
                }
                if uri.is_none() {
                    let (text, _tag) = term_c.check_match_at(x, y);
                    if let Some(text) = text {
                        let s = text.to_string();
                        let trimmed = trim_link(&s);
                        if !trimmed.is_empty() {
                            uri = Some(trimmed.to_string());
                        }
                    }
                }
                if let Some(u) = uri {
                    let u = trim_link(&u).to_string();
                    if u.starts_with("http://")
                        || u.starts_with("https://")
                        || u.starts_with("file://")
                    {
                        gesture.set_state(gtk4::EventSequenceState::Claimed);
                        open_uri(&term_c, &u);
                    }
                }
            });
            term.add_controller(click);
        }

        let base_font = pango::FontDescription::from_string(&cfg.font);
        let font_scale = cfg.font_scale;

        let activity_cbs: Rc<RefCell<Vec<Box<dyn Fn(Activity)>>>> =
            Rc::new(RefCell::new(Vec::new()));
        let exited_cbs: Rc<RefCell<Vec<Box<dyn Fn()>>>> = Rc::new(RefCell::new(Vec::new()));
        let risk_cbs: Rc<RefCell<Vec<Box<dyn Fn(&str)>>>> = Rc::new(RefCell::new(Vec::new()));
        let risk_pending: Rc<RefCell<Option<(String, Instant)>>> =
            Rc::new(RefCell::new(None));
        let risk_held: Rc<Cell<usize>> = Rc::new(Cell::new(0));
        let risk_last: Rc<RefCell<String>> = Rc::new(RefCell::new(String::new()));

        // Contents changed -> Output activity, throttled to 50 ms.
        let out_cbs = activity_cbs.clone();
        let last_activity = Rc::new(Cell::new(0.0f64));
        let last_activity_cb = last_activity.clone();
        term.connect_contents_changed(move |_t| {
            let now = glib::monotonic_time() as f64 / 1_000_000.0;
            if now - last_activity_cb.get() < 0.05 {
                return;
            }
            last_activity_cb.set(now);
            for cb in out_cbs.borrow().iter() {
                cb(Activity::Output);
            }
        });

        // Bell.
        let bell_cbs = activity_cbs.clone();
        term.connect_bell(move |_t| {
            for cb in bell_cbs.borrow().iter() {
                cb(Activity::Bell);
            }
        });

        // Child exited.
        let exit_cbs = exited_cbs.clone();
        term.connect_child_exited(move |t, status| {
            let key = t.as_ptr() as usize;
            let info = SPAWN_INFO.with(|m| m.borrow_mut().remove(&key));
            let force_close = std::env::var("VAANAM_CLOSE_ON_EXIT")
                .map(|v| v == "1")
                .unwrap_or(false);
            if !force_close {
                if let Some(info) = info {
                    let elapsed = info.at.elapsed().as_millis();
                    if info.failed || elapsed < 1500 {
                        eprintln!(
                            "vaanam-rs: child exited after {} ms, status {}",
                            elapsed, status
                        );
                        let text = format!(
                            "[vaanam] the shell ended at once (status {}). Command: {}\r\n[vaanam] close this tab with Ctrl+Shift+W\r\n",
                            status, info.argv
                        );
                        t.feed(text.as_bytes());
                        return;
                    }
                }
            }
            for cb in exit_cbs.borrow().iter() {
                cb();
            }
        });

        // Title changes are not needed for stage 1 beyond title() polling.

        let pid = Rc::new(Cell::new(0));
        let ghost = Ghost::new(&term, engine, pid.clone());

        // Key presses: capture phase controller on the terminal.
        let key_cbs = activity_cbs.clone();
        let key_ctl = gtk4::EventControllerKey::new();
        key_ctl.set_propagation_phase(gtk4::PropagationPhase::Capture);
        let key_buf: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(Some(String::new())));
        {
            let ghost_key = ghost.clone();
            let buf_key = key_buf.clone();
            let pending_key = risk_pending.clone();
            key_ctl.connect_key_pressed(move |_ctl, keyval, _keycode, state| {
                for cb in key_cbs.borrow().iter() {
                    cb(Activity::Key);
                }
                if keyval == gdk::Key::Return || keyval == gdk::Key::KP_Enter {
                    *buf_key.borrow_mut() = Some(String::new());
                    return glib::Propagation::Proceed;
                }
                *pending_key.borrow_mut() = None;
                if is_modifier_key(keyval) {
                    return glib::Propagation::Proceed;
                }
                let ctrl = state.contains(gdk::ModifierType::CONTROL_MASK);
                let alt = state.contains(gdk::ModifierType::ALT_MASK);
                let cmd = state.contains(gdk::ModifierType::SUPER_MASK)
                    || state.contains(gdk::ModifierType::META_MASK);
                let printable = !ctrl && !alt && !cmd;
                if printable {
                    if let Some(ch) = keyval.to_unicode() {
                        if !ch.is_control() {
                            let mut b = buf_key.borrow_mut();
                            match b.as_mut() {
                                Some(s) => s.push(ch),
                                None => {
                                    ghost_key.note_edit();
                                    return glib::Propagation::Proceed;
                                }
                            }
                            let full = b.clone().unwrap_or_default();
                            drop(b);
                            ghost_key.note_text(&full);
                            return glib::Propagation::Proceed;
                        }
                    }
                }
                *buf_key.borrow_mut() = None;
                ghost_key.note_edit();
                glib::Propagation::Proceed
            });
        }
        term.add_controller(key_ctl);

        let overlay = gtk4::Overlay::new();
        overlay.set_hexpand(true);
        overlay.set_vexpand(true);
        overlay.set_child(Some(&term));
        overlay.add_overlay(ghost.label());

        let refresh_pending = Rc::new(Cell::new(false));
        {
            let ghost_c = ghost.clone();
            let pending = refresh_pending.clone();
            term.connect_contents_changed(move |_t| {
                if pending.get() {
                    return;
                }
                pending.set(true);
                let g = ghost_c.clone();
                let p = pending.clone();
                glib::timeout_add_local_once(Duration::from_millis(14), move || {
                    p.set(false);
                    g.on_change();
                });
            });
        }
        {
            let ghost_c = ghost.clone();
            let pending = refresh_pending.clone();
            term.connect_cursor_moved(move |_t| {
                if pending.get() {
                    return;
                }
                pending.set(true);
                let g = ghost_c.clone();
                let p = pending.clone();
                glib::timeout_add_local_once(Duration::from_millis(14), move || {
                    p.set(false);
                    g.on_change();
                });
            });
        }

        let t = Rc::new(Term {
            term,
            overlay,
            ghost,
            shell: cfg.shell.clone(),
            activity_cbs,
            exited_cbs,
            risk_cbs,
            risk_pending,
            risk_held,
            risk_last,
            confirm_risky: cfg.confirm_risky,
            base_font: RefCell::new(base_font),
            font_scale: Cell::new(font_scale),
            last_activity,
            pid,
            start_dir: RefCell::new(None),
            refresh_pending,
            spawned: Rc::new(Cell::new(false)),
            key_buf,
        });

        t.apply_config(cfg);
        t.apply_theme(theme);
        t
    }

    pub fn apply_config(&self, cfg: &Config) {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.term.set_scrollback_lines(cfg.scrollback);
        }));
        let shape = cfg.cursor_shape.to_lowercase();
        let cursor_shape = match shape.as_str() {
            "block" => vte4::CursorShape::Block,
            "underline" => vte4::CursorShape::Underline,
            _ => vte4::CursorShape::Ibeam,
        };
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.term.set_cursor_shape(cursor_shape);
        }));
        let blink = if cfg.cursor_blink {
            vte4::CursorBlinkMode::On
        } else {
            vte4::CursorBlinkMode::Off
        };
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.term.set_cursor_blink_mode(blink);
        }));
        let base = pango::FontDescription::from_string(&cfg.font);
        *self.base_font.borrow_mut() = base;
        self.font_scale.set(cfg.font_scale);
        let scaled = Self::scaled_font(&self.base_font.borrow(), cfg.font_scale);
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.term.set_font(Some(&scaled));
        }));
    }

    fn scaled_font(base: &pango::FontDescription, scale: f64) -> pango::FontDescription {
        let mut fd = base.clone();
        let size = fd.size();
        if size > 0 {
            fd.set_size(((size as f64) * scale).max(1.0) as i32);
        }
        fd
    }

    pub fn widget(&self) -> &vte4::Terminal {
        &self.term
    }

    pub fn root(&self) -> &gtk4::Overlay {
        &self.overlay
    }

    pub fn ghost(&self) -> &Rc<Ghost> {
        &self.ghost
    }

    pub fn pid(&self) -> i32 {
        self.pid.get()
    }

    pub fn feed_raw(&self, bytes: &[u8]) {
        let disabled = !self.term.is_input_enabled();
        if disabled {
            self.term.set_input_enabled(true);
        }
        self.term.feed_child(bytes);
        if disabled {
            self.term.set_input_enabled(false);
        }
    }

    pub fn feed_text(&self, text: &str) {
        if text == "\n" || text == "\r" || text == "\r\n" {
            *self.key_buf.borrow_mut() = Some(String::new());
        } else if text.chars().any(|c| (c as u32) < 32 || (c as u32) == 127) {
            *self.key_buf.borrow_mut() = None;
            self.ghost.note_edit();
        } else {
            let mut b = self.key_buf.borrow_mut();
            match b.as_mut() {
                Some(s) => s.push_str(text),
                None => {
                    drop(b);
                    self.ghost.note_edit();
                    let disabled = !self.term.is_input_enabled();
                    if disabled {
                        self.term.set_input_enabled(true);
                    }
                    self.term.feed_child(text.as_bytes());
                    if disabled {
                        self.term.set_input_enabled(false);
                    }
                    return;
                }
            }
            let full = b.clone().unwrap_or_default();
            drop(b);
            self.ghost.note_text(&full);
        }
        let disabled = !self.term.is_input_enabled();
        if disabled {
            self.term.set_input_enabled(true);
        }
        self.term.feed_child(text.as_bytes());
        if disabled {
            self.term.set_input_enabled(false);
        }
    }

    pub fn spawn(&self, cwd: Option<&str>, exec: Option<&str>) {
        let mac = crate::os::is_mac();
        let shell = self
            .shell
            .clone()
            .or_else(|| {
                std::env::var("SHELL")
                    .ok()
                    .filter(|s| !s.is_empty() && std::path::Path::new(s).is_file())
            })
            .unwrap_or_else(|| {
                let candidates: &[&str] = if mac {
                    &["/bin/zsh", "/bin/bash", "/bin/sh"]
                } else {
                    &["/bin/bash", "/bin/sh"]
                };
                for cand in candidates {
                    if std::path::Path::new(cand).is_file() {
                        return (*cand).to_string();
                    }
                }
                "/bin/sh".to_string()
            });

        let argv = shell_argv(&shell, exec, mac);

        let workdir = cwd
            .filter(|d| !d.is_empty() && std::path::Path::new(d).is_dir())
            .map(|s| s.to_string())
            .unwrap_or_else(|| {
                std::env::var("HOME").unwrap_or_else(|_| "/".to_string())
            });

        let mut envv: Vec<String> = Vec::new();
        let mut has_lang = false;
        for (k, v) in std::env::vars() {
            if k.is_empty() || k.contains('=') || k.contains('\0') || v.contains('\0') {
                continue;
            }
            if matches!(k.as_str(), "TERM" | "COLORTERM" | "VAANAM" | "TERM_PROGRAM") {
                continue;
            }
            if k == "LANG" && !v.is_empty() {
                has_lang = true;
            }
            envv.push(format!("{}={}", k, v));
        }
        envv.push("TERM=xterm-256color".to_string());
        envv.push("COLORTERM=truecolor".to_string());
        envv.push("VAANAM=1".to_string());
        envv.push("TERM_PROGRAM=vaanam".to_string());
        if mac && !has_lang {
            envv.push("LANG=en_US.UTF-8".to_string());
        }

        *self.start_dir.borrow_mut() = Some(workdir.clone());

        let argv_owned = argv.clone();
        let envv_owned = envv.clone();
        let workdir_owned = workdir.clone();
        let spawned = self.spawned.clone();
        let term = self.term.clone();
        let pid = self.pid.clone();

        let do_spawn = move || {
            if spawned.get() {
                return;
            }
            spawned.set(true);
            let argv_refs: Vec<&str> = argv_owned.iter().map(|s| s.as_str()).collect();
            let env_refs: Vec<&str> = envv_owned.iter().map(|s| s.as_str()).collect();
            let key = term.as_ptr() as usize;
            SPAWN_INFO.with(|m| {
                m.borrow_mut().insert(
                    key,
                    SpawnInfo {
                        at: std::time::Instant::now(),
                        argv: argv_owned.join(" "),
                        failed: false,
                    },
                );
            });
            let ctx = Box::new(SpawnCtx {
                pid: pid.clone(),
                term: term.clone(),
                key,
            });
            use glib::translate::{IntoGlib, ToGlibPtr};
            let wd_opt: Option<&str> = Some(workdir_owned.as_str());
            let wd_stash = wd_opt.to_glib_none();
            let argv_stash = argv_refs.as_slice().to_glib_none();
            let env_stash = env_refs.as_slice().to_glib_none();
            let term_ptr = term.as_ptr();
            let pty_flags = vte4::PtyFlags::DEFAULT.into_glib();
            let spawn_flags = glib::SpawnFlags::DEFAULT.into_glib();
            let user_data = Box::into_raw(ctx) as glib::ffi::gpointer;
            // SAFETY: all pointers are valid for the duration of the call; the
            // argv/envv/working_directory stashes stay alive until it returns,
            // child_setup is NULL (no forked-child callback), and user_data is
            // reclaimed exactly once by spawn_cb.
            unsafe {
                vte4::ffi::vte_terminal_spawn_async(
                    term_ptr,
                    pty_flags,
                    wd_stash.0,
                    argv_stash.0,
                    env_stash.0,
                    spawn_flags,
                    None,
                    std::ptr::null_mut(),
                    None,
                    -1,
                    std::ptr::null_mut(),
                    Some(spawn_cb),
                    user_data,
                );
            }
        };

        if self.term.width() > 1 && self.term.is_mapped() {
            do_spawn();
            return;
        }

        let do_spawn_map = do_spawn.clone();
        let term_map = self.term.clone();
        let spawned_map = self.spawned.clone();
        let map_id = term_map.connect_map(move |_t| {
            if spawned_map.get() {
                return;
            }
            let d = do_spawn_map.clone();
            glib::idle_add_local_once(move || {
                d();
            });
        });
        let do_spawn_timeout = do_spawn.clone();
        let spawned_timeout = self.spawned.clone();
        let term_timeout = self.term.clone();
        glib::timeout_add_local_once(Duration::from_millis(300), move || {
            if spawned_timeout.get() {
                return;
            }
            let _ = term_timeout.disconnect(map_id);
            do_spawn_timeout();
        });
    }

    pub fn apply_theme(&self, theme: &'static themes::Theme) {
        let fg = rgba(theme.fg);
        let bg = transparent();
        let palette_owned: Vec<gdk::RGBA> = theme
            .palette
            .iter()
            .map(|h| rgba(h))
            .collect();
        let palette: Vec<&gdk::RGBA> = palette_owned.iter().collect();
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.term.set_colors(Some(&fg), Some(&bg), &palette);
        }));
        let cursor = rgba(theme.cursor);
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.term.set_color_cursor(Some(&cursor));
        }));
        let cursor_fg = rgba("#05060a");
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.term.set_color_cursor_foreground(Some(&cursor_fg));
        }));
        let accent = rgba(theme.accent);
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.term.set_color_highlight(Some(&accent));
        }));
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.term.set_color_highlight_foreground(None);
        }));
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.term.set_color_bold(None);
        }));
        self.ghost.set_fg(theme.fg);
        self.ghost.set_accent(theme.accent);
    }

    pub fn title(&self) -> String {
        if let Some(t) = self.term.window_title() {
            let s = t.to_string();
            if !s.is_empty() {
                return s;
            }
        }
        if let Some(cwd) = self.cwd() {
            if let Ok(home) = std::env::var("HOME") {
                if !home.is_empty() && cwd == home {
                    return "~".to_string();
                }
            }
            let base = std::path::Path::new(&cwd)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("");
            if !base.is_empty() {
                return base.to_string();
            }
        }
        let shell = self
            .shell
            .clone()
            .or_else(|| std::env::var("SHELL").ok())
            .unwrap_or_default();
        let base = std::path::Path::new(&shell)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("");
        if !base.is_empty() {
            return base.to_string();
        }
        "shell".to_string()
    }

    pub fn cwd(&self) -> Option<String> {
        if let Some(uri) = self.term.current_directory_uri() {
            let s = uri.to_string();
            if let Some(path) = uri_to_path(&s) {
                if std::path::Path::new(&path).is_dir() {
                    return Some(path);
                }
            }
        }
        let pid = self.pid.get();
        if pid > 0 {
            if let Some(s) = crate::os::pid_cwd(pid) {
                if !s.is_empty() {
                    return Some(s);
                }
            }
        }
        self.start_dir.borrow().clone()
    }

    pub fn cursor_norm(&self) -> Option<(f32, f32)> {
        let w = self.term.width();
        let h = self.term.height();
        if w <= 0 || h <= 0 {
            return None;
        }
        let (col, row) = self.term.cursor_position();
        let cw = self.term.char_width() as f32;
        let ch = self.term.char_height() as f32;
        if cw <= 0.0 || ch <= 0.0 {
            return None;
        }
        let top = self
            .term
            .vadjustment()
            .map(|a| a.value())
            .unwrap_or(0.0) as f32;
        let x = ((col as f32) + 0.5) * cw;
        let y = ((row as f32) - top + 0.5) * ch;
        let nx = (x / (w as f32)).clamp(0.0, 1.0);
        let ny = (y / (h as f32)).clamp(0.0, 1.0);
        Some((nx, ny))
    }

    pub fn connect_activity<F: Fn(Activity) + 'static>(&self, f: F) {
        self.activity_cbs.borrow_mut().push(Box::new(f));
    }

    pub fn connect_exited<F: Fn() + 'static>(&self, f: F) {
        self.exited_cbs.borrow_mut().push(Box::new(f));
    }

    pub fn connect_intent<F: Fn(&str, &str) + 'static>(&self, f: F) {
        self.ghost.connect_intent(f);
    }

    pub fn connect_risk<F: Fn(&str) + 'static>(&self, f: F) {
        self.risk_cbs.borrow_mut().push(Box::new(f));
    }

    /// Clear the remembered confirmed line (any other key does this).
    pub fn clear_risk(&self) {
        *self.risk_pending.borrow_mut() = None;
    }

    /// Check a typed line before Enter reaches the shell. Returns true when
    /// the key must be held (the user has to press Enter again).
    pub fn check_risk(&self, line: &str) -> bool {
        if !self.confirm_risky || line.is_empty() {
            return false;
        }
        let cwd = self.cwd().unwrap_or_default();
        let home = std::env::var("HOME").unwrap_or_default();
        let d = decide::decide_run(line, &cwd, &home, false);
        if d.verdict != Verdict::Confirm || d.level < 2 {
            return false;
        }
        let now = Instant::now();
        let pending = self.risk_pending.borrow().clone();
        let age = pending
            .as_ref()
            .map(|(_, at)| now.duration_since(*at).as_secs_f64());
        let prev = pending.as_ref().map(|(l, _)| l.as_str());
        let held = risk_gate(
            line,
            d.level,
            self.confirm_risky,
            prev.map(|l| (l, age.unwrap_or(0.0))),
        );
        if held {
            *self.risk_pending.borrow_mut() = Some((line.to_string(), now));
            self.risk_held.set(self.risk_held.get() + 1);
            *self.risk_last.borrow_mut() = d.rule.to_string();
            let text = decide::confirm_text(&d);
            for cb in self.risk_cbs.borrow().iter() {
                cb(&text);
            }
            true
        } else {
            *self.risk_pending.borrow_mut() = None;
            false
        }
    }

    /// (held count, last rule) for the `risk?` script step.
    pub fn risk_debug(&self) -> (usize, String) {
        (self.risk_held.get(), self.risk_last.borrow().clone())
    }

    pub fn copy(&self) {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.term.copy_clipboard_format(vte4::Format::Text);
        }));
    }

    pub fn paste(&self) {
        let disabled = !self.term.is_input_enabled();
        if disabled {
            self.term.set_input_enabled(true);
        }
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.term.paste_clipboard();
        }));
        if disabled {
            let term = self.term.clone();
            glib::timeout_add_local_once(Duration::from_millis(200), move || {
                term.set_input_enabled(false);
            });
        }
    }

    pub fn select_all(&self) {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.term.select_all();
        }));
    }

    pub fn zoom(&self, delta: f64) {
        let scale = (self.font_scale.get() + delta).clamp(0.5, 3.0);
        self.font_scale.set(scale);
        let base = self.base_font.borrow();
        let fd = Self::scaled_font(&base, scale);
        self.term.set_font(Some(&fd));
    }

    pub fn zoom_reset(&self) {
        self.font_scale.set(1.0);
        let base = self.base_font.borrow();
        let fd = Self::scaled_font(&base, 1.0);
        self.term.set_font(Some(&fd));
    }

    pub fn set_input_enabled(&self, on: bool) {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.term.set_input_enabled(on);
        }));
    }

    pub fn search_set(&self, text: &str) -> bool {
        if text.is_empty() {
            self.search_clear();
            return true;
        }
        let mut flags = PCRE2_MULTILINE;
        if !text.chars().any(|c| c.is_uppercase()) {
            flags |= PCRE2_CASELESS;
        }
        let pattern = regex::escape(text);
        match vte4::Regex::for_search(&pattern, flags) {
            Ok(re) => {
                self.term.search_set_regex(Some(&re), 0);
                self.term.search_set_wrap_around(true);
                true
            }
            Err(e) => {
                eprintln!("vaanam-rs: search regex: {}", e);
                false
            }
        }
    }

    pub fn search_prev(&self) -> bool {
        self.term.search_find_previous()
    }

    pub fn search_next(&self) -> bool {
        self.term.search_find_next()
    }

    pub fn search_clear(&self) {
        self.term.search_set_regex(None, 0);
        self.term.unselect_all();
    }

    pub fn selection_text(&self) -> Option<String> {
        self.term
            .text_selected(vte4::Format::Text)
            .map(|s| s.to_string())
    }

    pub fn recent_text(&self, lines: usize) -> String {
        if lines == 0 {
            return String::new();
        }
        let cols = self.term.column_count();
        if cols <= 0 {
            return String::new();
        }
        let (_col, cursor_row) = self.term.cursor_position();
        if cursor_row < 0 {
            return String::new();
        }
        let start_row = (cursor_row - lines as i64 + 1).max(0);
        let end_row = cursor_row;
        let (text, _len) = self.term.text_range_format(
            vte4::Format::Text,
            start_row,
            0,
            end_row,
            cols,
        );
        text.map(|s| s.to_string()).unwrap_or_default()
    }

    /// Text of the scroll-back and the screen up to the cursor row, at most
    /// the last `max_lines` rows. Empty when nothing was printed. (VTE 0.10
    /// has no alternate-screen query, so the alternate screen is not tested.)
    pub fn history_text(&self, max_lines: usize) -> String {
        if max_lines == 0 {
            return String::new();
        }
        let cols = self.term.column_count();
        if cols <= 0 {
            return String::new();
        }
        let (_col, cursor_row) = self.term.cursor_position();
        if cursor_row < 0 {
            return String::new();
        }
        let start_row = (cursor_row - max_lines as i64 + 1).max(0);
        let end_row = cursor_row;
        let (text, _len) = self.term.text_range_format(
            vte4::Format::Text,
            start_row,
            0,
            end_row,
            cols,
        );
        text.map(|s| s.to_string()).unwrap_or_default()
    }

    /// Write restored screen text in a dim colour, then a banner line, then
    /// reset attributes and start a new line. Call before `spawn`.
    pub fn feed_restored(&self, text: &str, banner: &str) {
        let mut clean = String::with_capacity(text.len());
        for ch in text.chars() {
            if ch == '\n' || ch == '\t' {
                clean.push(ch);
            } else if (ch as u32) < 0x20 || (ch as u32) == 0x7f {
                continue;
            } else {
                clean.push(ch);
            }
        }
        let mut payload = String::new();
        payload.push_str("\x1b[2m");
        for ch in clean.chars() {
            if ch == '\n' {
                payload.push_str("\r\n");
            } else {
                payload.push(ch);
            }
        }
        if !payload.ends_with("\r\n") && !clean.is_empty() {
            payload.push_str("\r\n");
        }
        payload.push_str("\u{2500}\u{2500} ");
        payload.push_str(banner);
        payload.push_str(" \u{2500}\u{2500}");
        payload.push_str("\x1b[0m\r\n");
        self.term.feed(payload.as_bytes());
    }

    pub fn last_link(&self) -> Option<String> {
        let text = self.recent_text(40);
        last_link_in(&text)
    }

    pub fn set_prompt_text(&self, text: &str) {
        self.feed_text("\x15");
        *self.key_buf.borrow_mut() = Some(String::new());
        self.feed_text(text);
    }
}

#[cfg(test)]
mod tests {
    use super::{shell_argv, uri_to_path};
    use crate::decide::{self, Verdict};

    #[test]
    fn risk_gate_rules() {
        assert!(super::risk_gate("rm -rf /", 3, true, None));
        assert!(!super::risk_gate("rm -rf /", 3, true, Some(("rm -rf /", 2.0))));
        assert!(super::risk_gate("rm -rf /", 3, true, Some(("rm -rf /", 7.0))));
        assert!(super::risk_gate("rm -rf /", 3, true, Some(("ls", 1.0))));
        assert!(!super::risk_gate("rm -rf /", 1, true, None));
        assert!(!super::risk_gate("rm -rf /", 0, true, None));
        assert!(!super::risk_gate("rm -rf /", 3, false, None));
        let d = decide::decide_run("ls", "/home/u", "/home/u", false);
        assert_eq!(d.verdict, Verdict::Allow);
        assert!(!super::risk_gate("ls", d.level, true, None));
    }

    #[test]
    fn argv_mac_login() {
        assert_eq!(shell_argv("/bin/zsh", None, true), vec!["/bin/zsh", "-l"]);
    }

    #[test]
    fn argv_mac_exec() {
        assert_eq!(
            shell_argv("/bin/zsh", Some("ls"), true),
            vec!["/bin/zsh", "-l", "-c", "ls"]
        );
    }

    #[test]
    fn argv_linux_login() {
        assert_eq!(shell_argv("/bin/bash", None, false), vec!["/bin/bash"]);
    }

    #[test]
    fn argv_linux_exec() {
        assert_eq!(
            shell_argv("/bin/bash", Some("ls"), false),
            vec!["/bin/bash", "-c", "ls"]
        );
    }

    #[test]
    fn uri_with_host() {
        assert_eq!(uri_to_path("file://myhost/usr/share").as_deref(), Some("/usr/share"));
    }

    #[test]
    fn uri_percent_decoded() {
        assert_eq!(uri_to_path("file:///tmp/a%20b").as_deref(), Some("/tmp/a b"));
    }

    #[test]
    fn uri_host_root() {
        assert_eq!(uri_to_path("file://myhost/").as_deref(), Some("/"));
    }

    #[test]
    fn uri_other_scheme() {
        assert_eq!(uri_to_path("http://x/y"), None);
    }

    #[test]
    fn uri_empty() {
        assert_eq!(uri_to_path(""), None);
    }

    #[test]
    fn link_in_sentence_with_full_stop() {
        let got = super::link_at_text("see https://example.com.");
        assert_eq!(got, vec!["https://example.com"]);
    }

    #[test]
    fn link_two_urls() {
        let got = super::link_at_text("a http://one.test b https://two.test/x");
        assert_eq!(got, vec!["http://one.test", "https://two.test/x"]);
    }

    #[test]
    fn link_file_url() {
        let got = super::link_at_text("file:///tmp/a%20b");
        assert_eq!(got, vec!["file:///tmp/a%20b"]);
    }

    #[test]
    fn link_ftp_ignored() {
        let got = super::link_at_text("ftp://x/y");
        assert!(got.is_empty());
    }

    #[test]
    fn last_link_none() {
        assert_eq!(super::last_link_in("no links here"), None);
    }

    #[test]
    fn last_link_two() {
        let got = super::last_link_in("a http://one.test b https://two.test/x");
        assert_eq!(got.as_deref(), Some("https://two.test/x"));
    }

    #[test]
    fn last_link_punct() {
        let got = super::last_link_in("see https://example.com/a?b=1, ok");
        assert_eq!(got.as_deref(), Some("https://example.com/a?b=1"));
    }

    #[test]
    fn last_link_bracket() {
        let got = super::last_link_in("(https://example.com/x)");
        assert_eq!(got.as_deref(), Some("https://example.com/x"));
    }
}
