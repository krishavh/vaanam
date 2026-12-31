// Port of vaanam/terminal.py: one VTE terminal with theme, signals and helpers.

use crate::timers::Stop as _;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use gtk4::glib;
use glib::object::ObjectType;
use gtk4::prelude::*;
use gtk4::{gdk, pango};
use vte4::prelude::*;

const PCRE2_MULTILINE: u32 = 0x00000400;
const URL_PATTERN: &str = r#"(?:https?|file)://[^\s<>"'`]+"#;

use crate::badges::Badges;
use crate::cmdlog;
use crate::config::Config;
use crate::decide::{self, Verdict};
use crate::dropin;
use crate::ghost::Ghost;
use crate::place;
use crate::shellint;
use crate::suggest::SuggestEngine;
use crate::themes;
use crate::vteprops;

pub enum Activity {
    Key,
    Output,
    Bell,
}

#[derive(Clone)]
pub enum ShellEv {
    Prompt,
    Start(cmdlog::Rec),
    End(cmdlog::Rec),
}

impl std::fmt::Debug for ShellEv {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ShellEv::Prompt => f.write_str("Prompt"),
            ShellEv::Start(r) => f.debug_tuple("Start").field(r).finish(),
            ShellEv::End(r) => f.debug_tuple("End").field(r).finish(),
        }
    }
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
    start_dir: Rc<RefCell<Option<String>>>,
    track: Rc<RefCell<crate::place::Track>>,
    far_pid: Rc<Cell<i32>>,
    #[allow(dead_code)]
    refresh_pending: Rc<Cell<bool>>,
    spawned: Rc<Cell<bool>>,
    closed: Rc<Cell<bool>>,
    /// The pty of a shell that was lent to another window.
    lent: RefCell<Option<vte4::Pty>>,
    /// The real pty of a shell that was lent while the relay was on.
    lent_real: RefCell<Option<std::os::fd::OwnedFd>>,
    /// What the relay still held when the shell was lent.
    lent_carry: RefCell<crate::carry::Carry>,
    key_buf: Rc<RefCell<Option<String>>>,
    log: Rc<RefCell<cmdlog::Log>>,
    shell_cbs: Rc<RefCell<Vec<Box<dyn Fn(&ShellEv)>>>>,
    shell_integration: bool,
    prompt: String,
    typed_at_enter: Rc<RefCell<Option<String>>>,
    badges: Rc<Badges>,
    badges_enabled: Cell<bool>,
    jump_row: Rc<Cell<Option<i64>>>,
    mark_source: Rc<Cell<Option<glib::SourceId>>>,
    paste_guard: Rc<RefCell<dropin::PasteGuard>>,
    paste_guard_enabled: Cell<bool>,
    hooked: Rc<Cell<bool>>,
    taught: Rc<Cell<bool>>,
    jump_gen: Rc<Cell<u64>>,
    jump_tick: Rc<RefCell<Option<gtk4::TickCallbackId>>>,
    dress: crate::textlook::Dress,
    lines: Cell<i64>,
    spare_on: Cell<[bool; 2]>,
    wire: Rc<crate::proglue::Wire>,
    /// The spawn that waits for the window to be mapped, so that the shell can start before that.
    start_now: RefCell<Option<Rc<dyn Fn()>>>,
    titles: Rc<RefCell<crate::progtitle::Titles>>,
    titles_on: Cell<bool>,
    own_program: Rc<Cell<bool>>,
    _alive: crate::timers::Alive,
}

#[derive(Clone)]
struct Restart {
    argv: Vec<String>,
    env: Vec<String>,
    dir: String,
}

struct SpawnInfo {
    at: std::time::Instant,
    argv: String,
    failed: bool,
    hooked: bool,
    restart: Option<Restart>,
}

struct SpawnCtx {
    pid: Rc<Cell<i32>>,
    closed: Rc<Cell<bool>>,
    term: vte4::Terminal,
    key: usize,
    wire: Rc<crate::proglue::Wire>,
}

static HOOKS_FAILED: AtomicBool = AtomicBool::new(false);
static NO_EVENTS_WARNED: AtomicBool = AtomicBool::new(false);

/// Decide whether a shell that just ended must be started again without hooks.
fn restart_without_hooks(hooked: bool, elapsed_ms: u128, status: i32, already: bool) -> bool {
    hooked && !already && elapsed_ms <= 2000 && status != 0
}

/// Call `vte_terminal_spawn_async` for one shell. Records the spawn info and
/// the pid cell so that a restart can reuse the same terminal.
fn spawn_async(
    term: &vte4::Terminal,
    pid: &Rc<Cell<i32>>,
    closed: &Rc<Cell<bool>>,
    argv: &[String],
    env: &[String],
    dir: &str,
    hooked: bool,
    restart: Option<Restart>,
    wire: &Rc<crate::proglue::Wire>,
) {
    crate::startline::once("shell process asked for");
    let key = term.as_ptr() as usize;
    SPAWN_INFO.with(|m| {
        m.borrow_mut().insert(
            key,
            SpawnInfo {
                at: std::time::Instant::now(),
                argv: argv.join(" "),
                failed: false,
                hooked,
                restart,
            },
        );
    });
    let ctx = Box::new(SpawnCtx {
        pid: pid.clone(),
        closed: closed.clone(),
        term: term.clone(),
        key,
        wire: wire.clone(),
    });
    use glib::translate::{IntoGlib, ToGlibPtr};
    let argv_refs: Vec<&str> = argv.iter().map(|s| s.as_str()).collect();
    let env_refs: Vec<&str> = env.iter().map(|s| s.as_str()).collect();
    let wd_opt: Option<&str> = Some(dir);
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
        let argv = SPAWN_INFO
            .with(|m| m.borrow_mut().remove(&ctx.key))
            .map(|info| info.argv)
            .unwrap_or_default();
        let text = format!(
            "[vaanam] the shell could not start: {}. Command: {}\r\n{}",
            msg, argv, close_hint()
        );
        ctx.wire.feed_first(&ctx.term);
        ctx.term.feed(text.as_bytes());
        return;
    }
    if ctx.closed.get() {
        hang_up(pid as i32); // closed while the shell was starting
        return;
    }
    ctx.pid.set(pid as i32);
    crate::startline::once("shell process runs");
    if let Some(pty) = ctx.term.pty() {
        crate::anchor::hold(pid as i32, pty.fd());
        ctx.wire.engage(&ctx.term, pty.fd());
    } else {
        ctx.wire.feed_first(&ctx.term);
    }
}

/// Tell a shell and its programs that their terminal is gone, as the kernel does when a terminal closes.
/// `nohup` and `tmux` go on. The shell is the leader of its session and of its process group.
fn hang_up(pid: i32) {
    if pid > 1 {
        // SAFETY: plain kill(2) calls; a pid that is gone gives an error that we ignore.
        unsafe {
            let front = crate::os::foreground_pid(pid).filter(|p| *p > 1 && *p != pid);
            if let Some(p) = front {
                libc::kill(-p, libc::SIGHUP);
                libc::kill(-p, libc::SIGCONT);
            }
            libc::kill(-pid, libc::SIGHUP);
            libc::kill(-pid, libc::SIGCONT);
        }
    }
}

/// The place of a pane: local folder or a far host, from the process tree and the terminal's folder.
fn place_now(
    term: &vte4::Terminal,
    pid: i32,
    track: &RefCell<place::Track>,
    far_pid: &Cell<i32>,
    start_dir: Option<String>,
    typed: Option<&str>,
) -> place::Place {
    let scan = place::scan(pid, typed);
    far_pid.set(scan.front.as_ref().map_or(0, |f| f.pid));
    let uri = term.current_directory_uri().map(|u| u.to_string());
    let shell_dir = crate::os::pid_cwd(pid);
    let inner_dir = crate::os::pid_cwd(scan.inner).filter(|s| !s.is_empty());
    let names = [glib::host_name().to_string()];
    let is_dir = |p: &str| crate::disk::is_dir(p);
    let real = |p: &str| {
        crate::disk::ask(p, |q| {
            std::fs::canonicalize(q)
                .ok()
                .and_then(|p| p.to_str().map(str::to_string))
        })
        .flatten()
    };
    let facts = place::Facts {
        scan: &scan,
        uri: uri.as_deref(),
        shell_dir,
        inner_dir,
        start_dir,
        names: &names[..],
        is_dir: &is_dir,
        real: &real,
    };
    track.borrow_mut().place(&facts)
}

/// True when the pane shows a full-screen program: the second screen, or a program
/// that draws the screen itself (raw mode, one page of scrollback, a command runs).
fn away(term: &vte4::Terminal, wire: &crate::proglue::Wire, log: &RefCell<cmdlog::Log>) -> bool {
    if wire.second_screen() {
        return true;
    }
    if wire.has_relay() {
        return false;
    }
    if log.borrow().at_prompt() {
        return false;
    }
    if !wire.raw(term) {
        return false;
    }
    let (lo, upper) = rows_total(term);
    let page = page_rows(term);
    upper - lo <= page + 0.5
}

/// The line that tells how to close the tab, or nothing when the action has no key.
fn close_hint() -> String {
    let mac = crate::os::is_mac();
    let close_key = crate::keymap::pretty(&crate::keymap::first_key("close-pane", mac), mac);
    if close_key.is_empty() {
        String::new()
    } else {
        format!("[vaanam] close this tab with {}\r\n", close_key)
    }
}

fn transparent() -> gdk::RGBA {
    gdk::RGBA::new(0.0, 0.0, 0.0, 0.0)
}

/// True when VTE counts the vadjustment in pixels (scroll-unit-is-pixels).
fn pixel_mode(t: &vte4::Terminal) -> bool {
    t.find_property("scroll-unit-is-pixels").is_some()
}

fn row_height(t: &vte4::Terminal) -> f64 {
    let ch = t.char_height() as f64;
    if ch > 0.0 {
        ch
    } else {
        1.0
    }
}

/// The adjustment's (value, lower, upper) in rows, counted from the first line VTE still has.
fn adj_rows(t: &vte4::Terminal) -> Option<(f64, f64, f64)> {
    let a = t.vadjustment()?;
    let ch = if pixel_mode(t) { row_height(t) } else { 1.0 };
    Some((a.value() / ch, a.lower() / ch, a.upper() / ch))
}

/// What the row offset depends on, and the offset found for it.
#[derive(Clone, Copy, PartialEq)]
struct BaseKey {
    cursor: (i64, i64),
    value: i64,
    upper: i64,
    size: (i64, i64),
}

thread_local! {
    static BASES: RefCell<std::collections::HashMap<usize, (BaseKey, i64)>> = RefCell::new(std::collections::HashMap::new());
}

/// The rows to try for the first line VTE still has. The cursor is on one of the last `rows`
/// rows, so there are only `rows` answers. The old answer comes first, then the cursor at the
/// bottom (new lines came in), then upwards.
fn base_candidates(cursor_row: i64, scrolled: i64, rows: i64, old: Option<i64>) -> Vec<i64> {
    let ok = |b: i64| b >= 0 && (0..rows).contains(&(cursor_row - scrolled - b));
    let mut out: Vec<i64> = old.into_iter().filter(|b| ok(*b)).collect();
    for s in (0..rows).rev() {
        let b = cursor_row - scrolled - s;
        if ok(b) && Some(b) != old {
            out.push(b);
        }
    }
    out
}

/// The absolute row of the first line VTE still has. Rows from the cursor and from text ranges
/// count from the start of the session; the adjustment starts at 0 again when old lines go
/// (`clear`, or more lines than the scrollback). VTE does not tell the difference, so find the
/// row where the text on the screen starts.
fn base_row(t: &vte4::Terminal) -> i64 {
    let (value, _, upper) = match adj_rows(t) {
        Some(v) => v,
        None => return 0,
    };
    let (rows, cols) = (t.row_count() as i64, t.column_count() as i64);
    if rows <= 0 || cols <= 0 {
        return 0;
    }
    let (col, cur) = t.cursor_position();
    let top = value.floor() as i64;
    let key = BaseKey {
        cursor: (col as i64, cur as i64),
        value: top,
        upper: upper.round() as i64,
        size: (rows, cols),
    };
    let id = t.as_ptr() as usize;
    let old = BASES.with(|b| b.borrow().get(&id).copied());
    if let Some((k, base)) = old {
        if k == key {
            return base;
        }
    }
    let scrolled = (key.upper - rows).max(0);
    let list = base_candidates(cur as i64, scrolled, rows, Some(old.map_or(0, |o| o.1)));
    let shown = t.text_format(vte4::Format::Text).map(|s| s.trim_end().to_string()).unwrap_or_default();
    let same = |base: &&i64| {
        let first = **base + top;
        // Scrolled to a part of a row: one more row shows at the bottom.
        let more = i64::from(value - value.floor() > 0.01);
        let (text, _) = t.text_range_format(vte4::Format::Text, first as _, 0, (first + rows - 1 + more) as _, cols as _);
        text.map(|s| s.trim_end() == shown).unwrap_or(false)
    };
    let base = list.iter().find(same).or(list.first()).copied().unwrap_or(0);
    BASES.with(|b| {
        let mut b = b.borrow_mut();
        if b.len() > 64 {
            b.clear();
        }
        b.insert(id, (key, base));
    });
    base
}

/// First row that is still in the scrollback, in the same count as the cursor row.
pub fn first_row(t: &vte4::Terminal) -> i64 {
    base_row(t)
}

/// First visible row as a fraction, in the same count as the cursor row.
pub fn top_row(t: &vte4::Terminal) -> f64 {
    adj_rows(t).map_or(0.0, |(v, _, _)| v + base_row(t) as f64)
}

/// Set the first visible row (fractional). Works in pixel and row mode.
pub fn set_top_row(t: &vte4::Terminal, row: f64) {
    let adj = match t.vadjustment() {
        Some(a) => a,
        None => return,
    };
    let ch = if pixel_mode(t) { row_height(t) } else { 1.0 };
    adj.set_value((row - base_row(t) as f64).max(0.0) * ch);
}

/// (first, end) of the lines VTE still has, in the same count as the cursor row.
pub fn rows_total(t: &vte4::Terminal) -> (f64, f64) {
    adj_rows(t).map_or((0.0, 0.0), |(_, l, u)| {
        let base = base_row(t) as f64;
        (l + base, u + base)
    })
}

/// Page size of the vadjustment in rows.
pub fn page_rows(t: &vte4::Terminal) -> f64 {
    let adj = match t.vadjustment() {
        Some(a) => a,
        None => return 0.0,
    };
    let p = adj.page_size();
    if pixel_mode(t) {
        p / row_height(t)
    } else {
        p
    }
}

/// First row of a line that VTE wrapped: go up while the row above flows into this one.
fn line_start(term: &vte4::Terminal, row: i64) -> i64 {
    let cols = term.column_count();
    if cols <= 0 {
        return row;
    }
    let floor = rows_total(term).0 as i64;
    let mut r = row;
    let mut steps = 0;
    while r > floor && steps < 60 {
        let (text, _len) = term.text_range_format(vte4::Format::Text, r - 1, 0, r, 1);
        let s = text.map(|t| t.to_string()).unwrap_or_default();
        if s.contains('\n') {
            break;
        }
        r -= 1;
        steps += 1;
    }
    r
}

/// The width changed and VTE wrapped the text anew: look for the prompts again in the last rows.
fn find_prompts_again(term: &vte4::Terminal, log: &Rc<RefCell<cmdlog::Log>>) {
    const LOOK_BACK: i64 = 600;
    let cols = term.column_count();
    let last = term.cursor_position().1;
    let first = (rows_total(term).0 as i64).max(last - LOOK_BACK);
    let rows: Vec<(i64, String)> = (first..=last)
        .map(|r| (r, term.text_range_format(vte4::Format::Text, r, 0, r, cols).0.map(|t| t.to_string()).unwrap_or_default()))
        .collect();
    log.borrow_mut().find_rows(&rows);
}

/// Recompute the badge list and the mark of the last command.
/// The rows of the prompts that got a command, and if the command failed.
fn band_rows(lg: &cmdlog::Log) -> Vec<(i64, bool)> {
    let failed = |r: &cmdlog::Rec| r.exit.is_some_and(|e| !matches!(e, 0 | 130 | 143 | -1));
    let mut b: Vec<(i64, bool)> =
        lg.recs().iter().filter(|r| !r.line.is_empty()).filter_map(|r| r.prompt_row.map(|p| (p, failed(r)))).collect();
    b.sort_unstable();
    b.dedup_by_key(|x| x.0);
    b
}

fn refresh_badges_now(
    term: &vte4::Terminal,
    log: &Rc<RefCell<cmdlog::Log>>,
    badges: &Rc<Badges>,
) {
    let cols = term.column_count();
    let prompt_cols = {
        if cols <= 0 {
            0
        } else {
            let (_c, row) = term.cursor_position();
            if row < 0 {
                0
            } else {
                let (text, _len) = term.text_range_format(
                    vte4::Format::Text,
                    row,
                    0,
                    row,
                    cols,
                );
                let s = text.map(|t| t.to_string()).unwrap_or_default();
                let trimmed = s.trim_end();
                let mut n = 0i64;
                for c in trimmed.chars() {
                    n += if (c as u32) >= 0x1100 { 2 } else { 1 };
                }
                n
            }
        }
    };
    let (list, mark) = {
        let lg = log.borrow();
        let list = lg.badges(5000);
        let mark = match lg.last() {
            Some(rec) => match lg.output_rows(rec.n, cols, prompt_cols) {
                Some((first, last)) => {
                    let failed = match rec.exit {
                        Some(e) => !matches!(e, 0 | 130 | 143 | -1),
                        None => false,
                    };
                    Some((first, last, failed))
                }
                None => None,
            },
            None => None,
        };
        (list, mark)
    };
    let bands = band_rows(&log.borrow());
    badges.set_bands(bands);
    badges.set(list, mark);
}

/// Cut trailing punctuation from a link. A closing bracket stays when the
/// link itself contains the matching opening bracket, as in Wikipedia links.
pub(crate) fn trim_link(s: &str) -> &str {
    let mut end = s.len();
    loop {
        let rest = &s[..end];
        let c = match rest.chars().next_back() {
            Some(c) => c,
            None => break,
        };
        let cut = match c {
            '.' | ',' | ';' | ':' | '\'' | '"' => true,
            ')' => rest.matches(')').count() > rest.matches('(').count(),
            ']' => rest.matches(']').count() > rest.matches('[').count(),
            _ => false,
        };
        if !cut {
            break;
        }
        end -= c.len_utf8();
    }
    &s[..end]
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
        let s = trim_link(m.as_str());
        if !s.is_empty() {
            last = Some(s.to_string());
        }
    }
    last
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

/// The stricter of two decisions: Block beats Confirm beats Allow, and a
/// higher level wins inside one verdict.
fn stricter(a: decide::Decision, b: decide::Decision) -> decide::Decision {
    let rank = |d: &decide::Decision| match d.verdict {
        Verdict::Block => 2,
        Verdict::Confirm => 1,
        Verdict::Allow => 0,
    };
    let (ra, rb) = (rank(&a), rank(&b));
    if ra != rb {
        return if ra > rb { a } else { b };
    }
    if a.level >= b.level {
        a
    } else {
        b
    }
}

/// The label and folder of a far place for the log: host with `>hop`, or
/// "this computer" for a local place (root shell after `sudo -s`).
fn far_label_folder(place: &place::Place) -> (String, Option<String>) {
    match place {
        place::Place::Far(f) => {
            let mut label = f.host.clone();
            if let Some(hop) = &f.hop {
                label.push('>');
                label.push_str(hop);
            }
            (label, f.path.clone())
        }
        place::Place::Local(p) => ("this computer".to_string(), p.clone()),
    }
}

/// Pick the prompt row to jump to.
///
/// `prompts` are the prompt rows of the finished commands, `top` is the first
/// visible row, `last_jump` is the row of the previous jump (None when the
/// view was moved by hand since). Without a recent jump the start is `top`:
/// up goes to the largest prompt row < top, down to the smallest prompt row
/// > top. When no prompt lies above the view, up goes to the last prompt row
/// so that at least its mark shows. After a jump the start is the row that
/// was jumped to, and that row itself is skipped.
fn jump_target(
    prompts: &[i64],
    top: i64,
    last_jump: Option<i64>,
    dir: i32,
) -> Option<i64> {
    if dir != -1 && dir != 1 {
        return None;
    }
    let start = match last_jump {
        Some(r) => r,
        None => top,
    };
    if dir < 0 {
        let mut best: Option<i64> = None;
        for &p in prompts {
            if p < start && best.map(|b| p > b).unwrap_or(true) {
                best = Some(p);
            }
        }
        if best.is_some() {
            return best;
        }
        if last_jump.is_none() {
            let mut last: Option<i64> = None;
            for &p in prompts {
                if last.map(|l| p > l).unwrap_or(true) {
                    last = Some(p);
                }
            }
            return last;
        }
        None
    } else {
        let mut best: Option<i64> = None;
        for &p in prompts {
            if p > start && best.map(|b| p < b).unwrap_or(true) {
                best = Some(p);
            }
        }
        best
    }
}

fn shell_dir() -> String {
    let base = match std::env::var("XDG_DATA_HOME") {
        Ok(v) if !v.is_empty() => std::path::PathBuf::from(v),
        _ => {
            let home = std::env::var("HOME").unwrap_or_else(|_| "/".to_string());
            std::path::PathBuf::from(home).join(".local").join("share")
        }
    };
    base.join("vaanam")
        .join("shell")
        .to_string_lossy()
        .to_string()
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
        // `-e PROGRAM`: quoted for a POSIX shell, so not for a login shell of another kind.
        (false, Some(cmd)) if cmd.starts_with("exec '") => vec!["/bin/sh".to_string(), "-c".to_string(), cmd.to_string()],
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
        let alive = crate::timers::one("vte");
        term.add_weak_ref_notify_local(move || drop(alive));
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
            term.set_enable_bidi(false);
        }));
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            term.set_word_char_exceptions(crate::textglue::WORD_CHARS);
        }));
        if term.find_property("scroll-unit-is-pixels").is_some() {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                term.set_scroll_unit_is_pixels(true);
            }));
        }
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            term.set_enable_fallback_scrolling(true);
        }));

        let wire = crate::proglue::Wire::new(cfg);
        wire.attach_keys(&term);

        let pid = Rc::new(Cell::new(0));
        let track: Rc<RefCell<place::Track>> = Rc::new(RefCell::new(place::Track::default()));
        let far_pid: Rc<Cell<i32>> = Rc::new(Cell::new(0));
        let start_dir: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));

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
            let term_w = term.downgrade();
            let pid_c = pid.clone();
            let track_c = track.clone();
            let far_pid_c = far_pid.clone();
            let start_dir_c = start_dir.clone();
            let click = gtk4::GestureClick::new();
            click.set_button(1);
            click.set_propagation_phase(gtk4::PropagationPhase::Capture);
            click.connect_pressed(move |gesture, n_press, x, y| {
 crate::crash::guard("pressed", || {
                let Some(term_c) = term_w.upgrade() else { return; };
                let state = gesture
                    .current_event()
                    .map(|e| e.modifier_state())
                    .unwrap_or(gdk::ModifierType::empty());
                let ctrl = state.contains(gdk::ModifierType::CONTROL_MASK);
                let cmd = state.contains(gdk::ModifierType::SUPER_MASK)
                    || state.contains(gdk::ModifierType::META_MASK);
                let shift = state.contains(gdk::ModifierType::SHIFT_MASK);
                let alt = state.contains(gdk::ModifierType::ALT_MASK);
                let open = crate::userkeysglue::opens_link(ctrl, shift, alt, cmd);
                if !open {
                    let shift = state.contains(gdk::ModifierType::SHIFT_MASK);
                    if !ctrl && !shift && !cmd {
                        crate::textglue::before_word_click(&term_c, n_press, x, y);
                    }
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
                let place = place_now(
                    &term_c,
                    pid_c.get(),
                    &track_c,
                    &far_pid_c,
                    start_dir_c.borrow().clone(),
                    None,
                );
                let is_far = place.far().is_some();
                if let Some(u) = uri {
                    let u = trim_link(&u).to_string();
                    let is_http = u.starts_with("http://") || u.starts_with("https://");
                    let is_file = u.starts_with("file://");
                    if is_http || (is_file && !is_far) {
                        gesture.set_state(gtk4::EventSequenceState::Claimed);
                        open_uri(&term_c, &u);
                        return;
                    }
                }
                if is_far {
                    return;
                }
                // No link under the pointer: try a file name.
                let cols = term_c.column_count();
                if cols <= 0 {
                    return;
                }
                let cw = term_c.char_width() as f64;
                let ch = term_c.char_height() as f64;
                if cw <= 0.0 || ch <= 0.0 {
                    return;
                }
                let top = top_row(&term_c);
                let col = (x / cw).floor() as i64;
                let row = top.floor() as i64 + (y / ch).floor() as i64;
                if row < 0 || col < 0 {
                    return;
                }
                let (text, _len) = term_c.text_range_format(
                    vte4::Format::Text,
                    row,
                    0,
                    row,
                    cols,
                );
                let line = text.map(|s| s.to_string()).unwrap_or_default();
                let bcol = crate::views::byte_col(&line, col as usize);
                let cands = crate::peek::candidates(&line, bcol);
                if cands.is_empty() {
                    return;
                }
                let cwd = place.local().unwrap_or("").to_string();
                let home = std::env::var("HOME").unwrap_or_default();
                let path = match crate::peek::resolve(&cands, &cwd, &home) {
                    Some(p) => p,
                    None => return,
                };
                gesture.set_state(gtk4::EventSequenceState::Claimed);
                if path.is_dir() {
                    let prompt_empty = term_c
                        .current_directory_uri()
                        .is_some()
                        && {
                            let (_c, r) = term_c.cursor_position();
                            if r < 0 {
                                false
                            } else {
                                let (t, _l) = term_c.text_range_format(
                                    vte4::Format::Text,
                                    r,
                                    0,
                                    r,
                                    cols,
                                );
                                let s = t.map(|v| v.to_string()).unwrap_or_default();
                                s.trim().is_empty()
                            }
                        };
                    if prompt_empty {
                        let cmd = format!("cd {}", crate::views::quote(&path.to_string_lossy()));
                        let disabled = !term_c.is_input_enabled();
                        if disabled {
                            term_c.set_input_enabled(true);
                        }
                        term_c.feed_child(cmd.as_bytes());
                        if disabled {
                            term_c.set_input_enabled(false);
                        }
                    }
                } else {
                    let link = crate::links::Link {
                        start: 0,
                        end: 0,
                        kind: crate::links::Kind::File,
                        target: path.to_string_lossy().to_string(),
                        line: None,
                        col: None,
                    };
                    let argv = crate::links::open_argv(
                        &link,
                        &cwd,
                        &home,
                        None,
                        crate::os::is_mac(),
                    );
                    if !argv.is_empty() {
                        let mut cmd = std::process::Command::new(&argv[0]);
                        cmd.args(&argv[1..]);
                        if let Err(e) = cmd.spawn() {
                            eprintln!("vaanam-rs: open file: {}", e);
                        }
                    }
                }
            });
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
        let out_cbs = Rc::downgrade(&activity_cbs);
        let last_activity = Rc::new(Cell::new(0.0f64));
        let last_activity_cb = last_activity.clone();
        term.connect_contents_changed(move |_t| {
 crate::crash::guard("contents_changed", || {
            let Some(out_cbs) = out_cbs.upgrade() else { return; };
            let now = glib::monotonic_time() as f64 / 1_000_000.0;
            if now - last_activity_cb.get() < 0.05 {
                return;
            }
            last_activity_cb.set(now);
            for cb in out_cbs.borrow().iter() {
                cb(Activity::Output);
            }
        });
});

        // Bell.
        let bell_cbs = Rc::downgrade(&activity_cbs);
        term.connect_bell(move |_t| {
 crate::crash::guard("bell", || {
            let Some(bell_cbs) = bell_cbs.upgrade() else { return; };
            for cb in bell_cbs.borrow().iter() {
                cb(Activity::Bell);
            }
        });
});

        let titles = Rc::new(RefCell::new(crate::progtitle::Titles::default()));
        let own_program = Rc::new(Cell::new(false));

        // Child exited.
        let exit_cbs = Rc::downgrade(&exited_cbs);
        let pid_c = pid.clone();
        let closed = Rc::new(Cell::new(false));
        let closed_c = closed.clone();
        let wire_exit = Rc::downgrade(&wire);
        term.connect_child_exited(move |t, status| {
 crate::crash::guard("child_exited", || {
            let key = t.as_ptr() as usize;
            let info = SPAWN_INFO.with(|m| m.borrow_mut().remove(&key));
            crate::anchor::release(pid_c.get());
            pid_c.set(0); // never signal a number that another program may get
            if closed_c.get() {
                return;
            }
            let force_close = std::env::var("VAANAM_CLOSE_ON_EXIT")
                .map(|v| v == "1")
                .unwrap_or(false);
            if !force_close {
                if let Some(info) = info {
                    let elapsed = info.at.elapsed().as_millis();
                    let already = info.restart.is_none();
                    if restart_without_hooks(info.hooked, elapsed, status, already) {
                        if let Some(r) = info.restart {
                            if let Some(wire_exit) = wire_exit.upgrade() {
                                eprintln!(
                                    "vaanam-rs: shell hooks failed (status {}), started without them",
                                    status
                                );
                                HOOKS_FAILED.store(true, Ordering::Relaxed);
                                spawn_async(t, &pid_c, &closed_c, &r.argv, &r.env, &r.dir, false, None, &wire_exit);
                                return;
                            }
                        }
                    }
                    // A program of `-e` may be short; then the window closes, unless it did not start (126, 127).
                    let short_program = info.argv.starts_with("/bin/sh -c exec '") && !matches!(status >> 8, 126 | 127);
                    if (info.failed || elapsed < 1500) && !short_program {
                        eprintln!(
                            "vaanam-rs: child exited after {} ms, status {}",
                            elapsed, status
                        );
                        let text = format!(
                            "[vaanam] the shell ended at once (status {}). Command: {}\r\n{}",
                            status, info.argv, close_hint()
                        );
                        t.feed(text.as_bytes());
                        return;
                    }
                }
            }
            if let Some(exit_cbs) = exit_cbs.upgrade() {
                for cb in exit_cbs.borrow().iter() {
                    cb();
                }
            }
        });
});

        {
            let titles_c = titles.clone();
            let own_c = own_program.clone();
            let pid_c = pid.clone();
            term.connect_window_title_changed(move |t| {
                crate::crash::guard("window_title", || {
                    let raw = t.window_title().map(|s| s.to_string()).unwrap_or_default();
                    let pid = pid_c.get();
                    let by_shell = !own_c.get()
                        && (pid <= 0 || crate::os::foreground_pid(pid) == Some(pid));
                    titles_c.borrow_mut().changed(&raw, by_shell);
                });
            });
        }

        let ghost = Ghost::new(&term, engine, pid.clone());

        let log = Rc::new(RefCell::new(cmdlog::Log::new()));
        let shell_cbs: Rc<RefCell<Vec<Box<dyn Fn(&ShellEv)>>>> =
            Rc::new(RefCell::new(Vec::new()));
        let typed_at_enter: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
        let last_cols = Rc::new(Cell::new(term.column_count()));

        // Key presses: capture phase controller on the terminal.
        let key_cbs = activity_cbs.clone();
        let key_ctl = gtk4::EventControllerKey::new();
        key_ctl.set_propagation_phase(gtk4::PropagationPhase::Capture);
        let key_buf: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(Some(String::new())));
        {
            let ghost_key = Rc::downgrade(&ghost);
            let buf_key = key_buf.clone();
            let pending_key = risk_pending.clone();
            let typed_key = typed_at_enter.clone();
            let key_cbs = Rc::downgrade(&key_cbs);
            key_ctl.connect_key_pressed(move |_ctl, keyval, _keycode, state| crate::crash::guard("key_pressed", || {
                let Some(ghost_key) = ghost_key.upgrade() else { return glib::Propagation::Proceed; };
                let Some(key_cbs) = key_cbs.upgrade() else { return glib::Propagation::Proceed; };
                for cb in key_cbs.borrow().iter() {
                    cb(Activity::Key);
                }
                if keyval == gdk::Key::Return || keyval == gdk::Key::KP_Enter {
                    let typed = ghost_key
                        .typed()
                        .or_else(|| (*buf_key.borrow()).clone());
                    *typed_key.borrow_mut() = typed;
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
            }).unwrap_or(glib::Propagation::Proceed));
        }
        term.add_controller(key_ctl);

        let badges = Badges::new(&term);
        badges.set_enabled(cfg.badges);
        badges.set_colors(theme.fg, theme.accent);
        {
            let term_w = term.downgrade();
            let wire_w = Rc::downgrade(&wire);
            let log_w = Rc::downgrade(&log);
            badges.set_away(move || {
                let term = match term_w.upgrade() {
                    Some(t) => t,
                    None => return false,
                };
                let wire = match wire_w.upgrade() {
                    Some(w) => w,
                    None => return false,
                };
                let log = match log_w.upgrade() {
                    Some(l) => l,
                    None => return false,
                };
                away(&term, &wire, &log)
            });
        }
        {
            let badges_w = Rc::downgrade(&badges);
            wire.connect_screen(move || {
                if let Some(b) = badges_w.upgrade() {
                    b.place_soon();
                }
            });
        }

        let hooked: Rc<Cell<bool>> = Rc::new(Cell::new(false));
        let taught: Rc<Cell<bool>> = Rc::new(Cell::new(false));
        let prompt_seen: Rc<Cell<bool>> = Rc::new(Cell::new(false));
        let no_events_started: Rc<Cell<bool>> = Rc::new(Cell::new(false));
        {
            let hooked_c = hooked.clone();
            let prompt_c = prompt_seen.clone();
            let started_c = no_events_started.clone();
            let ghost_c = Rc::downgrade(&ghost);
            term.connect_contents_changed(move |_t| {
 crate::crash::guard("contents_changed", || {
                let Some(ghost_c) = ghost_c.upgrade() else { return; };
                if !hooked_c.get() || started_c.get() {
                    return;
                }
                started_c.set(true);
                let prompt_c2 = prompt_c.clone();
                let ghost_c2 = ghost_c.clone();
                crate::timers::timeout_add_local_once(Duration::from_secs(8), move || {
                    if prompt_c2.get() {
                        return;
                    }
                    if ghost_c2.prompt_text().is_some() {
                        if !NO_EVENTS_WARNED.swap(true, Ordering::Relaxed) {
                            eprintln!("vaanam-rs: shell hooks: no events");
                        }
                    }
                });
            });
});
        }

        let scroller = gtk4::ScrolledWindow::new();
        scroller.set_policy(gtk4::PolicyType::Never, gtk4::PolicyType::External);
        scroller.set_kinetic_scrolling(true);
        scroller.set_overlay_scrolling(false);
        scroller.set_has_frame(false);
        scroller.set_hexpand(true);
        scroller.set_vexpand(true);
        scroller.set_child(Some(&term));
        // The ScrolledWindow gives the terminal a new adjustment: listen to that one.
        badges.follow_scroll();

        let overlay = gtk4::Overlay::new();
        overlay.set_hexpand(true);
        overlay.set_vexpand(true);
        let layer = crate::piclayer::Layer::new(&term);
        overlay.set_child(Some(layer.below()));
        overlay.add_overlay(&scroller);
        overlay.set_measure_overlay(&scroller, true);
        overlay.add_overlay(layer.widget());
        wire.set_layer(layer);
        overlay.add_overlay(badges.sizer());
        overlay.add_overlay(badges.widget());
        overlay.add_overlay(ghost.label());

        {
            let wire_w = Rc::downgrade(&wire);
            badges.sizer().connect_resize(move |_w, _width, _height| {
                crate::crash::guard("sizer resize", || {
                    if let Some(w) = wire_w.upgrade() {
                        if let Some(l) = w.layer() {
                            l.settle_width();
                        }
                        w.size_changed();
                    }
                    let w2 = wire_w.clone();
                    crate::timers::idle_add_local_once(move || {
                        if let Some(w) = w2.upgrade() {
                            w.size_changed();
                        }
                    });
                });
            });
        }
        {
            let wire_w = Rc::downgrade(&wire);
            term.connect_char_size_changed(move |_t, _w, _h| {
                crate::crash::guard("char size", || {
                    let w2 = wire_w.clone();
                    crate::timers::idle_add_local_once(move || {
                        if let Some(w) = w2.upgrade() {
                            w.size_changed();
                        }
                    });
                });
            });
        }

        let refresh_pending = Rc::new(Cell::new(false));
        let last_away = Rc::new(Cell::new(false));
        let last_cursor = Rc::new(Cell::new(-1i64));
        {
            let ghost_c = Rc::downgrade(&ghost);
            let pending = refresh_pending.clone();
            let log_c = log.clone();
            let last_cols_c = last_cols.clone();
            let term_w = term.downgrade();
            let badges_r = Rc::downgrade(&badges);
            let wire_w = Rc::downgrade(&wire);
            let away_c = last_away.clone();
            let last_cursor_c = last_cursor.clone();
            term.connect_contents_changed(move |_t| {
 crate::crash::guard("contents_changed", || {
                let Some(ghost_c) = ghost_c.upgrade() else { return; };
                let Some(badges_r) = badges_r.upgrade() else { return; };
                if pending.get() {
                    return;
                }
                pending.set(true);
                let g = ghost_c.clone();
                let p = pending.clone();
                let l = log_c.clone();
                let lc = last_cols_c.clone();
                let tw = term_w.clone();
                let bd = badges_r.clone();
                let ww = wire_w.clone();
                let la = away_c.clone();
                let lcur = last_cursor_c.clone();
                crate::timers::timeout_add_local_once(Duration::from_millis(14), move || {
                    p.set(false);
                    if let Some(tc) = tw.upgrade() {
                        let cur = tc.cursor_position().1;
                        if cur != lcur.get() {
                            lcur.set(cur);
                            bd.place_soon();
                        }
                        let cols = tc.column_count();
                        if cols != lc.get() {
                            lc.set(cols);
                            l.borrow_mut().forget_rows();
                            if l.borrow().at_prompt() {
                                let row = line_start(&tc, tc.cursor_position().1);
                                l.borrow_mut().set_prompt_row(row);
                                let recs_n = l.borrow().recs().len();
                                let prompts_n = l.borrow().prompt_rows_len();
                                let l2 = l.clone();
                                let tw2 = tw.clone();
                                let bd2 = bd.clone();
                                crate::timers::timeout_add_local_once(
                                    Duration::from_millis(60),
                                    move || {
                                        if let Some(tc2) = tw2.upgrade() {
                                            let lg = l2.borrow();
                                            if !lg.at_prompt()
                                                || lg.recs().len() != recs_n
                                                || lg.prompt_rows_len() != prompts_n
                                            {
                                                return;
                                            }
                                            drop(lg);
                                            let row2 = line_start(&tc2, tc2.cursor_position().1);
                                            l2.borrow_mut().set_prompt_row(row2);
                                            find_prompts_again(&tc2, &l2);
                                            refresh_badges_now(&tc2, &l2, &bd2);
                                        }
                                    },
                                );
                            }
                        }
                    }
                    if let Some(w) = ww.upgrade() {
                        if !w.has_relay() {
                            if let Some(tc) = tw.upgrade() {
                                let now_away = away(&tc, &w, &l);
                                if now_away != la.get() {
                                    la.set(now_away);
                                    bd.place_soon();
                                }
                            }
                        }
                    }
                    g.on_change();
                });
            });
});
        }
        {
            let ghost_c = Rc::downgrade(&ghost);
            let pending = refresh_pending.clone();
            term.connect_cursor_moved(move |_t| {
 crate::crash::guard("cursor_moved", || {
                let Some(ghost_c) = ghost_c.upgrade() else { return; };
                if pending.get() {
                    return;
                }
                pending.set(true);
                let g = ghost_c.clone();
                let p = pending.clone();
                crate::timers::timeout_add_local_once(Duration::from_millis(14), move || {
                    p.set(false);
                    g.on_change();
                });
            });
});
        }

        if vteprops::available() {
            let log_c = log.clone();
            let ghost_vi = Rc::downgrade(&ghost);
            let cbs_c = Rc::downgrade(&shell_cbs);
            let typed_c = typed_at_enter.clone();
            let pid_c = pid.clone();
            let last_cols_c = last_cols.clone();
            let term_w = term.downgrade();
            let badges_c = Rc::downgrade(&badges);
            let prompt_seen_c = prompt_seen.clone();
            let taught_c = taught.clone();
            let wire_c = Rc::downgrade(&wire);
            let track_c = track.clone();
            let far_pid_c = far_pid.clone();
            let start_dir_c = start_dir.clone();
            let titles_c = titles.clone();
            vteprops::connect(&term, move |name| {
                let Some(ghost_vi) = ghost_vi.upgrade() else { return; };
                let Some(cbs_c) = cbs_c.upgrade() else { return; };
                let Some(badges_c) = badges_c.upgrade() else { return; };
                let Some(wire_c) = wire_c.upgrade() else { return; };
                if name == shellint::PROP_WAIT {
                    let tc = match term_w.upgrade() {
                        Some(t) => t,
                        None => return,
                    };
                    let val = match vteprops::string(&tc, name) {
                        Some(v) => v,
                        None => return,
                    };
                    if let Ok(n) = val.parse::<u64>() {
                        wire_c.placed(n);
                    }
                    return;
                }
                if name == shellint::PROP_FED {
                    wire_c.fed();
                    return;
                }
                if name == crate::rowgate::PROP_ROW {
                    let tc = match term_w.upgrade() {
                        Some(t) => t,
                        None => return,
                    };
                    let val = match vteprops::string(&tc, name) {
                        Some(v) => v,
                        None => return,
                    };
                    let n = match val.parse::<u64>() {
                        Ok(n) => n,
                        Err(_) => return,
                    };
                    let row = line_start(&tc, tc.cursor_position().1);
                    let before = log_c.borrow().prev_prompt(i64::MAX);
                    if log_c.borrow().at_prompt() {
                        log_c.borrow_mut().set_prompt_row(row);
                    }
                    let after = log_c.borrow().prev_prompt(i64::MAX);
                    if before != after {
                        refresh_badges_now(&tc, &log_c, &badges_c);
                    }
                    wire_c.row_seen(n);
                    return;
                }
                // VTE also emits termprop-changed for its own properties of
                // other types (vte.shell.precmd, vte.progress.value, ...).
                // Reading those as strings makes VTE print a CRITICAL, so
                // ignore every name that is not one of ours.
                if name != shellint::PROP_PRE
                    && name != shellint::PROP_POST
                    && name != shellint::PROP_PROMPT
                {
                    return;
                }
                let tc = match term_w.upgrade() {
                    Some(t) => t,
                    None => return,
                };
                let val = match vteprops::string(&tc, name) {
                    Some(v) => v,
                    None => return,
                };
                let pid = pid_c.get();
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs() as i64)
                    .unwrap_or(0);
                let mut ev: Option<ShellEv> = None;
                if val.starts_with('~') {
                    // A far shell that was taught to send its events.
                    let ok = taught_c.get()
                        || place::scan(pid, None)
                            .front
                            .is_some_and(|f| f.argv.iter().any(|a| a.contains("VAANAM_HOOK")));
                    if !ok {
                        return;
                    }
                    let far_ev = match shellint::parse_far(name, &val) {
                        Some(e) => e,
                        None => return,
                    };
                    if name == shellint::PROP_PRE || name == shellint::PROP_POST {
                        let _ = typed_c.borrow_mut().take();
                    }
                    match far_ev {
                        shellint::FarEv::Prompt { tag: _, host, folder } => {
                            track_c.borrow_mut().far_prompt(&host, &folder);
                            wire_c.keys_calm();
                            let place = place_now(
                                &tc,
                                pid,
                                &track_c,
                                &far_pid_c,
                                start_dir_c.borrow().clone(),
                                None,
                            );
                            let row = line_start(&tc, tc.cursor_position().1);
                            log_c.borrow_mut().on_far_prompt(row);
                            let _ = place;
                            ev = Some(ShellEv::Prompt);
                        }
                        shellint::FarEv::Pre { tag, n, line } => {
                            let place = place_now(
                                &tc,
                                pid,
                                &track_c,
                                &far_pid_c,
                                start_dir_c.borrow().clone(),
                                None,
                            );
                            let (label, folder) = far_label_folder(&place);
                            let mut lg = log_c.borrow_mut();
                            lg.on_far_pre(tag, n, &line, &label, folder.as_deref(), now);
                            if let Some(r) = lg.recs().last() {
                                ev = Some(ShellEv::Start(r.clone()));
                            }
                        }
                        shellint::FarEv::Post { tag, n, exit, ms, line } => {
                            let place = place_now(
                                &tc,
                                pid,
                                &track_c,
                                &far_pid_c,
                                start_dir_c.borrow().clone(),
                                None,
                            );
                            let (label, folder) = far_label_folder(&place);
                            let mut lg = log_c.borrow_mut();
                            if let Some(r) = lg.on_far_post(
                                tag,
                                n,
                                exit,
                                ms,
                                &line,
                                &label,
                                folder.as_deref(),
                                now,
                            ) {
                                let need = r.prompt_row.is_none();
                                ev = Some(ShellEv::End(r));
                                drop(lg);
                                if need {
                                    find_prompts_again(&tc, &log_c);
                                }
                            }
                        }
                    }
                } else {
                    // A local event. When the ssh of the pane still runs, its far side
                    // printed this event to look like the local shell: ignore it.
                    let running = log_c.borrow().running().is_some();
                    let scan = place::scan(pid, None);
                    let front_pid = scan.front.as_ref().map(|f| f.pid);
                    if place::forged(front_pid, far_pid_c.get(), pid, running) {
                        if let Some(p) = front_pid {
                            far_pid_c.set(p);
                        }
                        return;
                    }
                    // Only the start of a command may use the typed text, and only once. What a person
                    // types later goes to the program, and it can be a password.
                    let typed = if name == shellint::PROP_PROMPT { None } else { typed_c.borrow_mut().take() };
                    let typed_ref = typed.as_deref().filter(|_| name == shellint::PROP_PRE);
                    let cwd = if pid > 0 { crate::os::pid_cwd(pid) } else { None };
                    {
                        let mut lg = log_c.borrow_mut();
                        if name == shellint::PROP_PROMPT {
                            ghost_vi.set_vi(val.ends_with("|vi"));
                            prompt_seen_c.set(true);
                            let row = line_start(&tc, tc.cursor_position().1);
                            lg.on_prompt(row);
                            ev = Some(ShellEv::Prompt);
                            crate::startline::once("first prompt");
                            wire_c.clear_progress();
                            titles_c.borrow_mut().prompt();
                            if !crate::os::foreground_name(pid)
                                .is_some_and(|n| n.trim_start_matches('-') == "fish")
                            {
                                wire_c.keys_reset();
                            }
                        } else if name == shellint::PROP_PRE {
                            if let Some(p) = shellint::parse_pre(&val) {
                                lg.on_pre(p.n, &p.line, typed_ref, cwd.as_deref(), now);
                                if let Some(r) = lg.recs().last() {
                                    ev = Some(ShellEv::Start(r.clone()));
                                }
                            }
                        } else if name == shellint::PROP_POST {
                            if let Some(p) = shellint::parse_post(&val) {
                                if let Some(r) = lg.on_post(
                                    p.n,
                                    p.exit,
                                    p.ms,
                                    &p.line,
                                    typed_ref,
                                    cwd.as_deref(),
                                    now,
                                ) {
                                    let need = r.prompt_row.is_none();
                                    ev = Some(ShellEv::End(r));
                                    drop(lg);
                                    if need {
                                        find_prompts_again(&tc, &log_c);
                                    }
                                }
                            }
                        }
                    }
                    if name == shellint::PROP_PROMPT || name == shellint::PROP_PRE {
                        let uri = tc.current_directory_uri().map(|u| u.to_string());
                        track_c.borrow_mut().local_event(uri.as_deref());
                        taught_c.set(false);
                    }
                }
                let cols = tc.column_count();
                if cols != last_cols_c.get() {
                    last_cols_c.set(cols);
                    log_c.borrow_mut().forget_rows();
                    if log_c.borrow().at_prompt() {
                        let row = line_start(&tc, tc.cursor_position().1);
                        log_c.borrow_mut().set_prompt_row(row);
                        let recs_n = log_c.borrow().recs().len();
                        let prompts_n = log_c.borrow().prompt_rows_len();
                        let l2 = log_c.clone();
                        let tw2 = term_w.clone();
                        crate::timers::timeout_add_local_once(
                            Duration::from_millis(60),
                            move || {
                                if let Some(tc2) = tw2.upgrade() {
                                    let lg = l2.borrow();
                                    if !lg.at_prompt()
                                        || lg.recs().len() != recs_n
                                        || lg.prompt_rows_len() != prompts_n
                                    {
                                        return;
                                    }
                                    drop(lg);
                                    let row2 = line_start(&tc2, tc2.cursor_position().1);
                                    l2.borrow_mut().set_prompt_row(row2);
                                }
                            },
                        );
                    }
                }
                if name == shellint::PROP_PROMPT {
                    let (first, _upper) = rows_total(&tc);
                    log_c.borrow_mut().trim_rows(first as i64);
                }
                if name == shellint::PROP_PROMPT || name == shellint::PROP_POST {
                    let cols = tc.column_count();
                    let prompt_cols = {
                        let (_c, row) = tc.cursor_position();
                        if row >= 0 && cols > 0 {
                            let (text, _l) = tc.text_range_format(
                                vte4::Format::Text,
                                row,
                                0,
                                row,
                                cols,
                            );
                            let s = text.map(|t| t.to_string()).unwrap_or_default();
                            let trimmed = s.trim_end();
                            let mut n = 0i64;
                            for c in trimmed.chars() {
                                n += if (c as u32) >= 0x1100 { 2 } else { 1 };
                            }
                            n
                        } else {
                            0
                        }
                    };
                    let (list, mark) = {
                        let lg = log_c.borrow();
                        let list = lg.badges(5000);
                        let mark = match lg.last() {
                            Some(rec) => match lg.output_rows(rec.n, cols, prompt_cols) {
                                Some((first, last)) => {
                                    let failed = match rec.exit {
                                        Some(e) => !matches!(e, 0 | 130 | 143 | -1),
                                        None => false,
                                    };
                                    Some((first, last, failed))
                                }
                                None => None,
                            },
                            None => None,
                        };
                        (list, mark)
                    };
                    let bands = band_rows(&log_c.borrow());
                    badges_c.set_bands(bands);
                    badges_c.set(list, mark);
                }
                if let Some(e) = ev {
                    for cb in cbs_c.borrow().iter() {
                        crate::crash::guard("shell event", || cb(&e));
                    }
                }
            });
        }

        let dress = crate::textlook::Dress::new(&cfg.text);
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
            start_dir,
            track,
            far_pid,
            refresh_pending,
            spawned: Rc::new(Cell::new(false)),
            closed,
            lent: RefCell::new(None),
            lent_real: RefCell::new(None),
            lent_carry: RefCell::new(crate::carry::Carry::default()),
            key_buf,
            log,
            shell_cbs,
            shell_integration: cfg.shell_integration,
            prompt: cfg.prompt.clone(),
            typed_at_enter,
            badges,
            badges_enabled: Cell::new(cfg.badges),
            jump_row: Rc::new(Cell::new(None)),
            mark_source: Rc::new(Cell::new(None)),
            paste_guard: Rc::new(RefCell::new(dropin::PasteGuard::new())),
            paste_guard_enabled: Cell::new(cfg.paste_guard),
            hooked,
            taught,
            jump_gen: Rc::new(Cell::new(0)),
            jump_tick: Rc::new(RefCell::new(None)),
            dress,
            lines: Cell::new(10000),
            spare_on: Cell::new([false, false]),
            wire,
            start_now: RefCell::new(None),
            titles,
            titles_on: Cell::new(cfg.program_titles),
            own_program,
            _alive: crate::timers::one("term"),
        });

        {
            let gen_c = t.jump_gen.clone();
            let tick_cell = t.jump_tick.clone();
            let scroll_ctl =
                gtk4::EventControllerScroll::new(gtk4::EventControllerScrollFlags::BOTH_AXES);
            scroll_ctl.set_propagation_phase(gtk4::PropagationPhase::Capture);
            scroll_ctl.connect_scroll(move |_c, _dx, _dy| crate::crash::guard("scroll", || {
                gen_c.set(gen_c.get().wrapping_add(1));
                if let Some(id) = tick_cell.borrow_mut().take() {
                    id.stop();
                }
                glib::Propagation::Proceed
            }).unwrap_or(glib::Propagation::Proceed));
            t.term.add_controller(scroll_ctl);
        }

        t.apply_config(cfg);
        t.apply_theme(theme);
        t
    }

    pub fn apply_config(&self, cfg: &Config) {
        self.dress.set_look(&cfg.text);
        self.lines.set(cfg.scrollback);
        self.fit_lines();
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
        let base = self.dress.font(&pango::FontDescription::from_string(&cfg.font));
        *self.base_font.borrow_mut() = base;
        self.font_scale.set(cfg.font_scale);
        let scaled = Self::scaled_font(&self.base_font.borrow(), cfg.font_scale);
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.term.set_font(Some(&scaled));
        }));
        self.dress.shape(&self.term);
        self.badges_enabled.set(cfg.badges);
        self.badges.set_enabled(cfg.badges);
        self.paste_guard_enabled.set(cfg.paste_guard);
        self.titles_on.set(cfg.program_titles);
        self.wire.set_config(cfg);
    }

    /// The number of lines for VTE: the setting, and 200000 more while copy mode (who 0) or the session log (who 1) needs them.
    fn fit_lines(&self) {
        let n = if self.spare_on.get().contains(&true) {
            crate::scrollval::with_spare(self.lines.get(), 200_000)
        } else {
            self.lines.get()
        };
        // compare first: VTE does work for each call
        if self.term.scrollback_lines() != n {
            self.term.set_scrollback_lines(n);
        }
    }

    /// Turn the extra lines on or off for copy mode (who 0) or the session log (who 1).
    pub fn spare(&self, who: usize, on: bool) {
        if who > 1 {
            return;
        }
        let mut s = self.spare_on.get();
        s[who] = on;
        self.spare_on.set(s);
        self.fit_lines();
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

    pub(crate) fn vte(&self) -> vte4::Terminal {
        self.term.clone()
    }

    /// Start the shell that waits for the window, with this many columns and rows. False: nothing waits.
    pub(crate) fn start_early(&self, cols: i64, rows: i64) -> bool {
        let start = self.start_now.borrow_mut().take();
        let start = match start {
            Some(f) => f,
            None => return false,
        };
        if self.spawned.get() || cols < 2 || rows < 1 {
            return false;
        }
        self.term.set_size(cols, rows);
        start();
        true
    }

    pub fn root(&self) -> &gtk4::Overlay {
        &self.overlay
    }

    pub fn ghost(&self) -> &Rc<Ghost> {
        &self.ghost
    }

    pub fn dress(&self) -> &crate::textlook::Dress {
        &self.dress
    }

    /// Set the base font again from `cfg.font` through the dress, keeping the
    /// present scale. Used when a profile is put on after `new`.
    pub fn refresh_font(&self, cfg: &Config) {
        let base = self.dress.font(&pango::FontDescription::from_string(&cfg.font));
        *self.base_font.borrow_mut() = base;
        let scaled = Self::scaled_font(&self.base_font.borrow(), self.font_scale.get());
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.term.set_font(Some(&scaled));
        }));
    }

    pub fn wire(&self) -> &Rc<crate::proglue::Wire> {
        &self.wire
    }

    /// Ask the relay to stop at a clean place before the shell is lent.
    pub fn settle(&self, done: Box<dyn FnOnce(bool)>) {
        self.wire.freeze(done);
    }

    /// Let the relay go on after a settle that did not lead to a lend.
    pub fn unsettle(&self) {
        self.wire.thaw();
    }

    pub fn pid(&self) -> i32 {
        self.pid.get()
    }

    /// The place of this pane: a local folder or a far host.
    pub fn place(&self) -> crate::place::Place {
        let typed = self.log.borrow().running().map(|r| r.line.clone());
        place_now(
            &self.term,
            self.pid.get(),
            &self.track,
            &self.far_pid,
            self.start_dir.borrow().clone(),
            typed.as_deref(),
        )
    }

    /// What stands on the prompt as far as the window knows.
    pub fn typed_line(&self) -> Option<String> {
        self.ghost
            .typed()
            .or_else(|| (*self.key_buf.borrow()).clone())
    }

    /// True when the pane can take a typed line: a shell, a program that reads
    /// lines like a shell (ssh, tmux, ...), or a program we do not know.
    pub fn takes_a_line(&self) -> bool {
        let pid = self.pid.get();
        if pid <= 0 {
            return false;
        }
        match crate::os::foreground_name(pid) {
            Some(name) => {
                let base = name.trim_start_matches('-');
                matches!(
                    base,
                    "bash" | "zsh" | "fish" | "sh" | "dash" | "ksh"
                        | "ssh" | "mosh" | "mosh-client" | "tmux" | "tmux: client"
                        | "screen" | "su" | "sudo"
                )
            }
            None => true,
        }
    }

    /// True when the pane shows a full-screen program: the second screen, or a program
    /// that draws the screen itself.
    pub fn full_screen(&self) -> bool {
        away(&self.term, &self.wire, &self.log)
    }

    /// True when a command runs that draws the screen itself (raw mode, not a far one).
    pub fn draws_itself(&self) -> bool {
        let lg = self.log.borrow();
        if lg.at_prompt() {
            return false;
        }
        let running = match lg.running() {
            Some(r) => r,
            None => return false,
        };
        if running.far.is_some() {
            return false;
        }
        drop(lg);
        self.wire.raw(&self.term)
    }

    /// True when the foreground program of this pane is a local shell.
    pub fn at_local_shell(&self) -> bool {
        let pid = self.pid.get();
        if pid <= 0 {
            return false;
        }
        match crate::os::foreground_name(pid) {
            Some(name) => {
                let base = name.trim_start_matches('-');
                matches!(base, "bash" | "zsh" | "fish" | "sh" | "dash" | "ksh")
            }
            None => false,
        }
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
        self.jump_row.set(None);
        if text == "\n" || text == "\r" || text == "\r\n" {
            let typed = self
                .ghost
                .typed()
                .or_else(|| (*self.key_buf.borrow()).clone());
            *self.typed_at_enter.borrow_mut() = typed;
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
        let profile = self.dress.profile();
        let mac = crate::os::is_mac();
        let set = profile
            .as_ref()
            .and_then(|p| p.shell.clone())
            .or_else(|| self.shell.clone());
        if let Some(name) = set.as_deref().filter(|n| !crate::os::has_program(n)) {
            eprintln!("vaanam-rs: the shell of the settings does not exist: {}", name);
        }
        let shell = set
            .filter(|n| crate::os::has_program(n))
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

        let mut argv = shell_argv(&shell, exec, mac);

        let workdir = cwd
            .filter(|d| !d.is_empty() && crate::disk::is_dir(d))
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
        if let Some(p) = profile.as_ref() {
            for (k, v) in &p.env {
                let entry = format!("{}={}", k, v);
                let prefix = format!("{}=", k);
                if let Some(pos) = envv.iter().position(|e| e.starts_with(&prefix)) {
                    envv[pos] = entry;
                } else {
                    envv.push(entry);
                }
            }
        }

        let pre_argv = argv.clone();
        let pre_envv = envv.clone();
        let mut hooked = false;

        if exec.is_none()
            && self.shell_integration
            && !HOOKS_FAILED.load(Ordering::Relaxed)
            && std::env::var("VAANAM_SHELL_INTEGRATION").ok().as_deref() != Some("0")
            && vteprops::available()
        {
            let dir = shell_dir();
            let zdotdir = std::env::var("ZDOTDIR").ok();
            let prompt_mode = self.prompt.as_str();
            if let Some(mut plan) = shellint::prepare(&argv, &dir, zdotdir.as_deref(), prompt_mode) {
                if std::env::var("VAANAM_TEST_BAD_HOOKS").ok().as_deref() == Some("1") {
                    let bad = format!("{}/vaanam_bad_hook.sh", dir);
                    plan.files.push((bad.clone(), "exit 3\n".to_string()));
                    plan.argv = vec![shell.clone(), bad];
                }
                match shellint::install(&plan) {
                    Ok(()) => {
                        argv = plan.argv;
                        for (k, v) in plan.env {
                            let entry = format!("{}={}", k, v);
                            let prefix = format!("{}=", k);
                            if let Some(pos) =
                                envv.iter().position(|e| e.starts_with(&prefix))
                            {
                                envv[pos] = entry;
                            } else {
                                envv.push(entry);
                            }
                        }
                        hooked = true;
                    }
                    Err(e) => {
                        eprintln!("vaanam-rs: shell integration: {}", e);
                    }
                }
            }
        }

        self.hooked.set(hooked);
        self.own_program.set(exec.is_some());
        *self.start_dir.borrow_mut() = Some(workdir.clone());

        let argv_owned = argv.clone();
        let envv_owned = envv.clone();
        let workdir_owned = workdir.clone();
        let spawned = self.spawned.clone();
        let term_w = self.term.downgrade();
        let pid = self.pid.clone();
        let closed = self.closed.clone();
        let wire_w = Rc::downgrade(&self.wire);
        let restart = if hooked {
            Some(Restart {
                argv: pre_argv,
                env: pre_envv,
                dir: workdir.clone(),
            })
        } else {
            None
        };

        let do_spawn = move || {
            if spawned.get() {
                return;
            }
            let Some(term) = term_w.upgrade() else { return; };
            let Some(wire) = wire_w.upgrade() else { return; };
            spawned.set(true);
            spawn_async(
                &term,
                &pid,
                &closed,
                &argv_owned,
                &envv_owned,
                &workdir_owned,
                hooked,
                restart.clone(),
                &wire,
            );
        };

        if self.term.width() > 1 && self.term.is_mapped() {
            do_spawn();
            return;
        }

        *self.start_now.borrow_mut() = Some(Rc::new(do_spawn.clone()));
        let do_spawn_map = do_spawn.clone();
        let term_map = self.term.clone();
        let spawned_map = self.spawned.clone();
        let map_id = Rc::new(Cell::new(None::<glib::SignalHandlerId>));
        let map_id_c = map_id.clone();
        let map_id_cb = map_id.clone();
        let handler = term_map.connect_map(move |_t| {
 crate::crash::guard("map", || {
            if spawned_map.get() {
                return;
            }
            let d = do_spawn_map.clone();
            let id_cell = map_id_cb.clone();
            crate::timers::idle_add_local_once(move || {
                id_cell.set(None);
                d();
            });
        });
});
        map_id.set(Some(handler));
        let do_spawn_timeout = do_spawn.clone();
        let spawned_timeout = self.spawned.clone();
        let term_timeout = self.term.downgrade();
        let started = std::time::Instant::now();
        crate::timers::timeout_add_local(Duration::from_millis(100), move || {
            if spawned_timeout.get() {
                if let Some(id) = map_id_c.take() {
                    if let Some(t) = term_timeout.upgrade() {
                        t.disconnect(id);
                    }
                }
                return glib::ControlFlow::Break;
            }
            let Some(term_timeout) = term_timeout.upgrade() else { return glib::ControlFlow::Break; };
            let w = term_timeout.width();
            let elapsed = started.elapsed();
            if w >= 2 || elapsed >= Duration::from_secs(5) {
                if let Some(id) = map_id_c.take() {
                    term_timeout.disconnect(id);
                }
                do_spawn_timeout();
                return glib::ControlFlow::Break;
            }
            glib::ControlFlow::Continue
        });
    }

    pub fn apply_theme(&self, theme: &'static themes::Theme) {
        self.dress.paint(&self.term, &self.overlay, &self.ghost, &self.badges, theme);
    }

    fn folder_name(&self, place: &crate::place::Place) -> String {
        if let Some(cwd) = place.local() {
            if let Ok(home) = std::env::var("HOME") {
                if !home.is_empty() && cwd == home.as_str() {
                    return "~".to_string();
                }
            }
            let base = std::path::Path::new(cwd)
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

    pub fn title(&self) -> String {
        let place = self.place();
        if let Some(far) = place.far() {
            return crate::place::title(far);
        }
        let folder = self.folder_name(&place);
        let pid = self.pid.get();
        if self.titles_on.get() {
            let program_runs = self.own_program.get()
                || (pid > 0 && crate::os::foreground_pid(pid).is_some_and(|p| p != pid));
            if program_runs {
                let shown = self.titles.borrow().shown().map(|s| s.to_string());
                if let Some(t) = shown {
                    return t;
                }
            }
        }
        if pid > 0 {
            if let Some(name) = crate::os::foreground_name(pid) {
                let base = name.trim_start_matches('-');
                if !base.is_empty()
                    && !matches!(base, "zsh" | "bash" | "sh" | "fish" | "dash" | "login")
                {
                    return format!("{} \u{00b7} {}", base, folder);
                }
            }
        }
        folder
    }

    /// Show a shell that outlived its window. False = the terminal could not be taken, start a new shell.
    pub fn adopt(self: &Rc<Self>, pid: i32, fd: std::os::fd::OwnedFd) -> bool {
        let pty = match vte4::Pty::foreign_sync(fd, gtk4::gio::Cancellable::NONE) {
            Ok(p) => p,
            Err(e) => {
                eprintln!("vaanam-rs: a held shell: {}", e);
                return false;
            }
        };
        self.spawned.set(true);
        self.pid.set(pid);
        self.hooked.set(true);
        crate::anchor::hold(pid, pty.fd());
        self.wire.set_carry(crate::carry::take(pid));
        if !self.wire.engage(&self.term, pty.fd()) {
            self.term.set_pty(Some(&pty));
            self.wire.feed_carry(&self.term);
        }
        // The shell is no child of this process: watch it by its pid.
        let me = Rc::downgrade(self);
        let mut round = 0;
        crate::timers::timeout_add_local(Duration::from_millis(250), move || {
            let Some(t) = me.upgrade() else { return glib::ControlFlow::Break };
            if t.closed.get() {
                return glib::ControlFlow::Break;
            }
            // SAFETY: signal 0 asks only if the process is there.
            if unsafe { libc::kill(pid, 0) } != 0 {
                crate::anchor::release(pid);
                t.pid.set(0);
                for cb in t.exited_cbs.borrow().iter() {
                    cb();
                }
                return glib::ControlFlow::Break;
            }
            round += 1;
            if round == 3 || round == 4 {
                // One column less and back: the shell and full-screen programs draw their picture again.
                let (rows, cols) = (t.term.row_count() as i32, t.term.column_count() as i32);
                let _ = pty.set_size(rows, if round == 3 { cols - 1 } else { cols });
            }
            if round == 5 && !t.log.borrow().active() {
                let front = crate::os::foreground_pid(pid);
                if front == Some(pid) {
                    let row = line_start(&t.term, t.term.cursor_position().1);
                    t.log.borrow_mut().adopted_at_prompt(row);
                }
            }
            glib::ControlFlow::Continue
        });
        true
    }

    /// Hand the shell to another window: return its pid, a second handle of the pty master
    /// and what the relay still held. This window stops reading the pty, so no output is lost.
    pub fn lend(&self) -> Option<(i32, std::os::fd::OwnedFd, crate::carry::Carry)> {
        let pid = self.pid.get();
        if pid <= 0 {
            return None;
        }
        let relay_real = self.wire.real();
        let had_relay = relay_real.is_some();
        let (fd, old_pty) = match &relay_real {
            Some(real) => (real.try_clone().ok()?, None),
            None => {
                let pty = self.term.pty()?;
                let fd = pty.fd().try_clone_to_owned().ok()?;
                (fd, Some(pty))
            }
        };
        // set_pty(None) crashes in libvte 0.84 (it reads the null pointer): give it an empty pty.
        let empty = match vte4::Pty::new_sync(vte4::PtyFlags::DEFAULT, gtk4::gio::Cancellable::NONE) {
            Ok(p) => p,
            Err(e) => {
                eprintln!("vaanam-rs: empty pty: {}", e);
                return None;
            }
        };
        let carry = if had_relay {
            let c = self.wire.leave().unwrap_or_default();
            *self.lent_carry.borrow_mut() = c.clone();
            c
        } else {
            crate::carry::Carry::default()
        };
        if let Some(real) = relay_real {
            *self.lent_real.borrow_mut() = Some(real);
        } else if let Some(pty) = old_pty {
            *self.lent.borrow_mut() = Some(pty);
        }
        self.term.set_pty(Some(&empty));
        Some((pid, fd, carry))
    }

    /// Take the pty back after a lend that did not happen.
    pub fn give_back(&self) {
        let real = self.lent_real.borrow_mut().take();
        if let Some(real) = real {
            match vte4::Pty::foreign_sync(real, gtk4::gio::Cancellable::NONE) {
                Ok(pty) => {
                    self.wire.set_carry(self.lent_carry.take());
                    if !self.wire.engage(&self.term, pty.fd()) {
                        self.term.set_pty(Some(&pty));
                        self.wire.feed_carry(&self.term);
                    }
                }
                Err(e) => eprintln!("vaanam-rs: a held shell: {}", e),
            }
            return;
        }
        let pty = self.lent.borrow_mut().take();
        if let Some(pty) = pty {
            self.term.set_pty(Some(&pty));
        }
    }

    /// The shell belongs to another window now. No signal to any process.
    pub fn let_go(&self) {
        self.closed.set(true);
        self.spawned.set(true);
        crate::anchor::release(self.pid.get());
        self.pid.set(0);
        *self.lent.borrow_mut() = None;
        *self.lent_real.borrow_mut() = None;
        *self.lent_carry.borrow_mut() = crate::carry::Carry::default();
        self.term.set_scrollback_lines(0);
        self.term.reset(true, true);
        // VTE sends SIGHUP to the child it watches when the terminal object is finalized.
        // Leak one reference on purpose so the shell in the other window is not ended.
        std::mem::forget(self.term.clone());
    }

    /// The tab or pane closes: end its shell now. The widget itself can live longer than the pane.
    pub fn close(&self) {
        self.closed.set(true);
        self.spawned.set(true); // a shell that did not start yet stays unborn
        crate::anchor::release(self.pid.get());
        hang_up(self.pid.replace(0));
        self.wire.stop();
    }

    /// A folder on this computer, or None when the pane is on another one.
    pub fn cwd(&self) -> Option<String> {
        self.place().local().map(|s| s.to_string())
    }

    /// The folder for a new local shell: the local folder, or for a far place
    /// the folder of the local shell, else the start folder.
    pub fn base_dir(&self) -> Option<String> {
        match self.place() {
            crate::place::Place::Local(d) => d,
            crate::place::Place::Far(_) => {
                let pid = self.pid.get();
                let shell = if pid > 0 { crate::os::pid_cwd(pid) } else { None };
                shell
                    .filter(|s| !s.is_empty())
                    .or_else(|| self.start_dir.borrow().clone())
            }
        }
    }

    /// Top-left pixel of the cursor cell in widget coordinates.
    pub fn cursor_pixel(&self) -> Option<(f64, f64)> {
        let w = self.term.width();
        let h = self.term.height();
        if w <= 0 || h <= 0 {
            return None;
        }
        let (col, row) = self.term.cursor_position();
        let cw = self.term.char_width() as f64;
        let ch = self.term.char_height() as f64;
        if cw <= 0.0 || ch <= 0.0 {
            return None;
        }
        let top = top_row(&self.term);
        let x = (col as f64) * cw;
        let y = ((row as f64) - top) * ch;
        Some((x, y))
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
        let top = top_row(&self.term) as f32;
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

    pub fn connect_shell<F: Fn(&ShellEv) + 'static>(&self, f: F) {
        self.shell_cbs.borrow_mut().push(Box::new(f));
    }

    pub fn log(&self) -> std::cell::Ref<'_, cmdlog::Log> {
        self.log.borrow()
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
        let home = std::env::var("HOME").unwrap_or_default();
        let place = self.place();
        let d = match place.far() {
            Some(far) => {
                let far_dir = far.path.clone().unwrap_or_default();
                let local_dir = {
                    let pid = self.pid.get();
                    if pid > 0 {
                        crate::os::pid_cwd(pid).unwrap_or_default()
                    } else {
                        String::new()
                    }
                };
                let d_far = crate::crash::guard("command check", || {
                    decide::decide_run(line, &far_dir, &home, false)
                })
                .unwrap_or_else(|| decide::Decision::check_failed());
                let d_local = crate::crash::guard("command check", || {
                    decide::decide_run(line, &local_dir, &home, false)
                })
                .unwrap_or_else(|| decide::Decision::check_failed());
                stricter(d_far, d_local)
            }
            None => {
                let cwd = place.local().unwrap_or("").to_string();
                crate::crash::guard("command check", || {
                    decide::decide_run(line, &cwd, &home, false)
                })
                .unwrap_or_else(|| decide::Decision::check_failed())
            }
        };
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
        if crate::textglue::copy_clean(&self.term) {
            return;
        }
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.term.copy_clipboard_format(vte4::Format::Text);
        }));
    }

    fn paste_clipboard_fallback(&self) {
        let disabled = !self.term.is_input_enabled();
        if disabled {
            self.term.set_input_enabled(true);
        }
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.term.paste_clipboard();
        }));
        if disabled {
            let term = self.term.clone();
            crate::timers::timeout_add_local_once(Duration::from_millis(200), move || {
                term.set_input_enabled(false);
            });
        }
    }

    pub fn paste(self: &Rc<Self>) {
        if !self.paste_guard_enabled.get() {
            self.paste_clipboard_fallback();
            return;
        }
        let clipboard = match gdk::Display::default() {
            Some(d) => d.clipboard(),
            None => {
                self.paste_clipboard_fallback();
                return;
            }
        };
        let term = self.clone();
        clipboard.read_text_async(gtk4::gio::Cancellable::NONE, move |res| {
            match res {
                Ok(Some(text)) => {
                    let s = text.to_string();
                    if s.is_empty() {
                        term.paste_clipboard_fallback();
                    } else {
                        let _ = term.paste_check(&s);
                    }
                }
                _ => {
                    term.paste_clipboard_fallback();
                }
            }
        });
    }

    fn paste_text_enabled(&self, text: &str) {
        let disabled = !self.term.is_input_enabled();
        if disabled {
            self.term.set_input_enabled(true);
        }
        self.term.paste_text(text);
        if disabled {
            self.term.set_input_enabled(false);
        }
    }

    /// Forget a paste that waits for a second try.
    pub fn forget_paste(&self) {
        *self.paste_guard.borrow_mut() = dropin::PasteGuard::new();
    }

    pub fn paste_check(&self, text: &str) -> Result<(), String> {
        if !self.paste_guard_enabled.get() {
            self.paste_text_enabled(text);
            return Ok(());
        }
        let at_prompt = self.ghost.prompt_text().is_some()
            && self.log.borrow().at_prompt();
        let now = glib::monotonic_time() / 1000;
        let res = self.paste_guard.borrow_mut().check(text, at_prompt, now);
        match res {
            dropin::Paste::Go => {
                self.paste_text_enabled(text);
                Ok(())
            }
            dropin::Paste::Hold(msg) => {
                for cb in self.risk_cbs.borrow().iter() {
                    cb(&msg);
                }
                Err(msg)
            }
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
        if let Some(l) = self.wire().layer() {
            l.before_wrap();
        }
        self.term.set_font(Some(&fd));
    }

    pub fn zoom_reset(&self) {
        self.font_scale.set(1.0);
        let base = self.base_font.borrow();
        let fd = Self::scaled_font(&base, 1.0);
        if let Some(l) = self.wire().layer() {
            l.before_wrap();
        }
        self.term.set_font(Some(&fd));
    }

    pub fn set_input_enabled(&self, on: bool) {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.term.set_input_enabled(on);
        }));
    }

    /// The user taught this shell to send its events: marks from a far side count now.
    pub fn set_taught(&self) {
        self.taught.set(true);
    }

    pub fn selection_text(&self) -> Option<String> {
        self.term
            .text_selected(vte4::Format::Text)
            .map(|s| s.to_string())
    }

    /// Text of one row of the terminal, trimmed at the end, at most 80 letters, quotes as '.
    pub fn row_text(&self, row: i64) -> String {
        let cols = self.term.column_count();
        if cols <= 0 || row < 0 {
            return String::new();
        }
        let (text, _len) = self.term.text_range_format(vte4::Format::Text, row, 0, row, cols);
        let s = text.map(|t| t.to_string()).unwrap_or_default();
        let trimmed = s.trim_end();
        let mut out = String::new();
        for c in trimmed.chars().take(80) {
            if c == '"' {
                out.push('\'');
            } else {
                out.push(c);
            }
        }
        out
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
        payload.push_str(&crate::session::banner_line(banner));
        payload.push_str("\x1b[0m\r\n");
        if !self.wire.keep_first(payload.as_bytes()) {
            self.term.feed(payload.as_bytes());
        }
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

    pub fn badges_state_line(&self) -> String {
        self.badges.state_line()
    }

    fn prompt_cols(&self) -> i64 {
        let cols = self.term.column_count();
        if cols <= 0 {
            return 0;
        }
        let (_col, row) = self.term.cursor_position();
        if row < 0 {
            return 0;
        }
        let (text, _len) = self.term.text_range_format(
            vte4::Format::Text,
            row,
            0,
            row,
            cols,
        );
        let s = text.map(|t| t.to_string()).unwrap_or_default();
        let trimmed = s.trim_end();
        let mut n = 0i64;
        for c in trimmed.chars() {
            n += if (c as u32) >= 0x1100 { 2 } else { 1 };
        }
        n
    }

    fn scroll_to_row(&self, row: i64) {
        let target = (row - 1).max(0) as f64;
        self.animate_to(target);
    }

    /// Move the view to `target` (a row) over 160 ms with ease-out.
    fn animate_to(&self, target: f64) {
        let from = top_row(&self.term);
        if (target - from).abs() < 0.001 {
            set_top_row(&self.term, target);
            return;
        }
        if let Some(id) = self.jump_tick.borrow_mut().take() {
            id.stop();
        }
        let gen = self.jump_gen.get().wrapping_add(1);
        self.jump_gen.set(gen);
        let term = self.term.clone();
        let gen_c = self.jump_gen.clone();
        let tick_cell = self.jump_tick.clone();
        let start = Instant::now();
        let dur = Duration::from_millis(160);
        let id = self.term.add_tick_callback(move |_w, _clock| crate::crash::guard("tick_callback", || {
            if gen_c.get() != gen {
                return glib::ControlFlow::Break;
            }
            let elapsed = start.elapsed();
            let t = (elapsed.as_secs_f64() / dur.as_secs_f64()).min(1.0);
            let e = 1.0 - (1.0 - t).powi(3);
            let v = from + (target - from) * e;
            set_top_row(&term, v);
            if t >= 1.0 {
                set_top_row(&term, target);
                *tick_cell.borrow_mut() = None;
                glib::ControlFlow::Break
            } else {
                glib::ControlFlow::Continue
            }
        }).unwrap_or(glib::ControlFlow::Continue));
        *self.jump_tick.borrow_mut() = Some(id);
    }

    fn mark_command(&self, rec: &cmdlog::Rec) {
        let cols = self.term.column_count();
        let prompt_cols = self.prompt_cols();
        let mark = {
            let lg = self.log.borrow();
            match lg.output_rows(rec.n, cols, prompt_cols) {
                Some((first, last)) => {
                    let failed = match rec.exit {
                        Some(e) => !matches!(e, 0 | 130 | 143 | -1),
                        None => false,
                    };
                    Some((first, last, failed))
                }
                None => None,
            }
        };
        let list = self.log.borrow().badges(5000);
        self.badges.set(list, mark);
        if let Some(old) = self.mark_source.take() {
            old.stop();
        }
        let badges_w = Rc::downgrade(&self.badges);
        let term_c = self.term.clone();
        let log_c = self.log.clone();
        let src_c = self.mark_source.clone();
        let id = crate::timers::timeout_add_local_once(Duration::from_millis(1500), move || {
            src_c.set(None);
            if let Some(b) = badges_w.upgrade() {
                refresh_badges_now(&term_c, &log_c, &b);
            }
        });
        self.mark_source.set(Some(id));
    }

    pub fn jump_command(&self, dir: i32) -> bool {
        if dir != -1 && dir != 1 {
            return false;
        }
        if !self.log.borrow().active() {
            return self.fallback_jump(dir);
        }
        let top = top_row(&self.term).floor() as i64;
        let prompts: Vec<i64> = {
            let lg = self.log.borrow();
            lg.recs()
                .iter()
                .filter_map(|r| r.prompt_row)
                .collect()
        };
        let last_jump = self.jump_row.get();
        let target = jump_target(&prompts, top, last_jump, dir);
        let row = match target {
            Some(r) => r,
            None => {
                if dir > 0 {
                    let (_lo, up) = rows_total(&self.term);
                    let page = page_rows(&self.term);
                    self.animate_to((up - page).max(0.0));
                    self.jump_row.set(None);
                    return true;
                }
                return false;
            }
        };
        self.jump_row.set(Some(row));
        self.scroll_to_row(row);
        let rec = {
            let lg = self.log.borrow();
            lg.recs()
                .iter()
                .find(|r| r.prompt_row == Some(row))
                .cloned()
        };
        if let Some(r) = rec {
            self.mark_command(&r);
        }
        true
    }

    fn fallback_jump(&self, dir: i32) -> bool {
        let prompt = match self.ghost.prompt_text() {
            Some(p) if !p.is_empty() => p,
            _ => return false,
        };
        let cols = self.term.column_count();
        if cols <= 0 {
            return false;
        }
        let (_col, cursor_row) = self.term.cursor_position();
        if cursor_row < 0 {
            return false;
        }
        let top = top_row(&self.term).floor() as i64;
        let mut row = if dir < 0 { top - 1 } else { top + 1 };
        let limit = if dir < 0 { 0 } else { cursor_row };
        while row >= 0 && row <= limit {
            let (text, _len) = self.term.text_range_format(
                vte4::Format::Text,
                row,
                0,
                row,
                cols,
            );
            let s = text.map(|t| t.to_string()).unwrap_or_default();
            if s.starts_with(&prompt) {
                self.jump_row.set(Some(row));
                self.scroll_to_row(row);
                return true;
            }
            row += dir as i64;
        }
        false
    }

    /// The first and last row of the last command's output, as used by
    /// `last_output`. None when there is no finished command or no rows.
    #[allow(dead_code)]
    pub fn last_rows(&self) -> Option<(i64, i64)> {
        let cols = self.term.column_count();
        if cols <= 0 {
            return None;
        }
        let prompt_cols = self.prompt_cols();
        let lg = self.log.borrow();
        let rec = lg.last()?;
        lg.output_rows(rec.n, cols, prompt_cols)
    }

    pub fn last_output(&self) -> Option<String> {
        let cols = self.term.column_count();
        if cols <= 0 {
            return None;
        }
        let prompt_cols = self.prompt_cols();
        let (first, last) = {
            let lg = self.log.borrow();
            let rec = lg.last()?;
            lg.output_rows(rec.n, cols, prompt_cols)?
        };
        if last < first {
            return None;
        }
        let start = first.max(last - 5000 + 1);
        let (text, _len) = self.term.text_range_format(
            vte4::Format::Text,
            start,
            0,
            last,
            cols,
        );
        let s = text.map(|t| t.to_string()).unwrap_or_default();
        let trimmed = s.trim_end_matches('\n').to_string();
        if trimmed.trim().is_empty() {
            None
        } else {
            Some(trimmed)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        hex_val, is_modifier_key, percent_decode, shell_argv, trim_link,
        uri_to_path,
    };
    use crate::decide::{self, Verdict};
    use gtk4::gdk;
    use gtk4::pango;

    #[test]
    fn restart_without_hooks_cases() {
        assert!(super::restart_without_hooks(true, 100, 3, false));
        assert!(super::restart_without_hooks(true, 2000, 1, false));
        assert!(!super::restart_without_hooks(true, 2001, 3, false));
        assert!(!super::restart_without_hooks(true, 100, 0, false));
        assert!(!super::restart_without_hooks(false, 100, 3, false));
        assert!(!super::restart_without_hooks(true, 100, 3, true));
    }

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

    #[test]
    fn trim_link_empty_and_punctuation() {
        assert_eq!(trim_link(""), "");
        assert_eq!(trim_link("...))):::"), "");
        assert_eq!(trim_link("https://x.test/a."), "https://x.test/a");
        assert_eq!(trim_link("https://x.test/a)"), "https://x.test/a");
        assert_eq!(trim_link("https://x.test/a;"), "https://x.test/a");
        assert_eq!(trim_link("https://x.test/a:"), "https://x.test/a");
        assert_eq!(trim_link("https://x.test/a,"), "https://x.test/a");
    }

    #[test]
    fn trim_link_non_ascii_and_long() {
        assert_eq!(trim_link("https://x.test/தமிழ்."), "https://x.test/தமிழ்");
        assert_eq!(trim_link("https://x.test/😀)"), "https://x.test/😀");
        let long = format!("https://x.test/{}", "a".repeat(10000));
        assert_eq!(trim_link(&long), long.as_str());
        let long_punct = format!("{}...", long);
        assert_eq!(trim_link(&long_punct), long.as_str());
    }

    #[test]
    fn trim_link_table() {
        let cases: &[(&str, &str)] = &[
            ("", ""),
            ("...))):::", ""),
            ("https://x.test/a.", "https://x.test/a"),
            ("https://x.test/a,", "https://x.test/a"),
            ("https://x.test/a;", "https://x.test/a"),
            ("https://x.test/a:", "https://x.test/a"),
            ("https://x.test/a)", "https://x.test/a"),
            ("https://x.test/a]", "https://x.test/a"),
            ("https://x.test/a'", "https://x.test/a"),
            ("https://x.test/a\"", "https://x.test/a"),
            (
                "https://en.wikipedia.org/wiki/A_(b)",
                "https://en.wikipedia.org/wiki/A_(b)",
            ),
            ("https://x.test/a_(b))", "https://x.test/a_(b)"),
        ];
        for (input, want) in cases {
            assert_eq!(trim_link(input), *want, "input: {:?}", input);
        }
    }

    #[test]
    fn link_at_text_trim_cases() {
        assert_eq!(super::link_at_text("(https://a.b/c)"), vec!["https://a.b/c"]);
        assert_eq!(super::link_at_text("https://a.b/c."), vec!["https://a.b/c"]);
        assert_eq!(
            super::link_at_text("https://en.wikipedia.org/wiki/A_(b)"),
            vec!["https://en.wikipedia.org/wiki/A_(b)"]
        );
        assert_eq!(super::link_at_text("<https://a.b>"), vec!["https://a.b"]);
        assert_eq!(
            super::link_at_text("https://a.b/?x=1,"),
            vec!["https://a.b/?x=1"]
        );
    }

    #[test]
    fn hex_val_all_cases() {
        assert_eq!(hex_val(b'0'), Some(0));
        assert_eq!(hex_val(b'9'), Some(9));
        assert_eq!(hex_val(b'a'), Some(10));
        assert_eq!(hex_val(b'f'), Some(15));
        assert_eq!(hex_val(b'A'), Some(10));
        assert_eq!(hex_val(b'F'), Some(15));
        assert_eq!(hex_val(b'g'), None);
        assert_eq!(hex_val(b'/'), None);
        assert_eq!(hex_val(0), None);
        assert_eq!(hex_val(255), None);
    }

    #[test]
    fn percent_decode_basic_and_incomplete() {
        assert_eq!(percent_decode(""), "");
        assert_eq!(percent_decode("%41"), "A");
        assert_eq!(percent_decode("%2f"), "/");
        assert_eq!(percent_decode("%"), "%");
        assert_eq!(percent_decode("%2"), "%2");
        assert_eq!(percent_decode("%ZZ"), "%ZZ");
        assert_eq!(percent_decode("%2G"), "%2G");
        assert_eq!(percent_decode("%41%"), "A%");
        assert_eq!(percent_decode("%41%2"), "A%2");
        assert_eq!(percent_decode("%00"), "\0");
    }

    #[test]
    fn percent_decode_utf8_and_long() {
        assert_eq!(
            percent_decode("%E0%AE%A4%E0%AE%AE%E0%AE%BF%E0%AE%B4%E0%AF%8D"),
            "தமிழ்"
        );
        assert_eq!(percent_decode("%F0%9F%98%80"), "😀");
        assert_eq!(percent_decode("e%CC%81"), "e\u{0301}");
        assert_eq!(percent_decode("%FF"), "\u{FFFD}");
        let long = "%41".repeat(10000);
        assert_eq!(percent_decode(&long), "A".repeat(10000));
    }

    #[test]
    fn uri_to_path_edge_cases() {
        assert_eq!(uri_to_path(""), None);
        assert_eq!(uri_to_path("file:"), None);
        assert_eq!(uri_to_path("file://"), None);
        assert_eq!(uri_to_path("file://host"), None);
        assert_eq!(uri_to_path("file:/"), Some("/".to_string()));
        assert_eq!(uri_to_path("file:///"), Some("/".to_string()));
        assert_eq!(uri_to_path("file://host/"), Some("/".to_string()));
        assert_eq!(uri_to_path("file://host/path"), Some("/path".to_string()));
        assert_eq!(uri_to_path("file://host//path"), Some("//path".to_string()));
        assert_eq!(uri_to_path("file:/tmp"), Some("/tmp".to_string()));
        assert_eq!(
            uri_to_path("file:///tmp/%E0%AE%A4"),
            Some("/tmp/த".to_string())
        );
        assert_eq!(
            uri_to_path("file:///tmp/%F0%9F%98%80"),
            Some("/tmp/😀".to_string())
        );
        assert_eq!(uri_to_path("file:///tmp/%"), Some("/tmp/%".to_string()));
        assert_eq!(uri_to_path("file:///tmp/%2"), Some("/tmp/%2".to_string()));
        assert_eq!(uri_to_path("file:///tmp/%ZZ"), Some("/tmp/%ZZ".to_string()));
        assert_eq!(
            uri_to_path("file:///tmp/a%2Fb"),
            Some("/tmp/a/b".to_string())
        );
        assert_eq!(
            uri_to_path("file:///tmp/a%00b"),
            Some("/tmp/a\0b".to_string())
        );
        assert_eq!(
            uri_to_path("file:///tmp/a%FF"),
            Some("/tmp/a\u{FFFD}".to_string())
        );
    }

    #[test]
    fn is_modifier_key_cases() {
        for k in [
            gdk::Key::Shift_L,
            gdk::Key::Shift_R,
            gdk::Key::Control_L,
            gdk::Key::Control_R,
            gdk::Key::Alt_L,
            gdk::Key::Alt_R,
            gdk::Key::Super_L,
            gdk::Key::Super_R,
            gdk::Key::Meta_L,
            gdk::Key::Meta_R,
            gdk::Key::Caps_Lock,
            gdk::Key::Shift_Lock,
            gdk::Key::ISO_Level3_Shift,
            gdk::Key::ISO_Level5_Shift,
        ] {
            assert!(is_modifier_key(k), "expected modifier: {:?}", k);
        }
        for k in [
            gdk::Key::a,
            gdk::Key::Return,
            gdk::Key::Escape,
            gdk::Key::F1,
            gdk::Key::space,
        ] {
            assert!(!is_modifier_key(k), "expected non-modifier: {:?}", k);
        }
    }

    #[test]
    fn risk_gate_boundaries() {
        assert!(super::risk_gate("rm -rf /", 2, true, None));
        assert!(!super::risk_gate(
            "rm -rf /",
            2,
            true,
            Some(("rm -rf /", 6.0))
        ));
        assert!(super::risk_gate(
            "rm -rf /",
            2,
            true,
            Some(("rm -rf /", 6.0001))
        ));
        assert!(super::risk_gate(
            "rm -rf /",
            2,
            true,
            Some(("ls", 1.0))
        ));
        assert!(!super::risk_gate(
            "rm -rf /",
            1,
            true,
            Some(("rm -rf /", 1.0))
        ));
        assert!(!super::risk_gate("rm -rf /", 0, true, None));
        assert!(!super::risk_gate("rm -rf /", 3, false, None));
        assert!(!super::risk_gate(
            "rm -rf /",
            3,
            true,
            Some(("rm -rf /", 6.0))
        ));
        assert!(super::risk_gate(
            "rm -rf /",
            3,
            true,
            Some(("rm -rf /", 6.0001))
        ));
    }

    #[test]
    fn shell_argv_empty_and_repeated() {
        assert_eq!(
            shell_argv("/bin/zsh", Some(""), true),
            vec!["/bin/zsh", "-l", "-c", ""]
        );
        assert_eq!(
            shell_argv("/bin/bash", Some(""), false),
            vec!["/bin/bash", "-c", ""]
        );
        assert_eq!(shell_argv("/bin/sh", None, false), vec!["/bin/sh"]);
        assert_eq!(shell_argv("/bin/sh", None, true), vec!["/bin/sh", "-l"]);
        let a = shell_argv("/bin/zsh", Some("echo hi"), true);
        let b = shell_argv("/bin/zsh", Some("echo hi"), true);
        assert_eq!(a, b);
    }

    #[test]
    fn link_at_text_empty_and_long() {
        assert!(super::link_at_text("").is_empty());
        assert!(super::link_at_text("no url here").is_empty());
        let long = format!("https://x.test/{}", "a".repeat(10000));
        assert_eq!(super::link_at_text(&long), vec![long.clone()]);
        let text = format!("prefix {} suffix", long);
        assert_eq!(super::link_at_text(&text), vec![long]);
    }

    #[test]
    fn link_at_text_non_ascii() {
        let got = super::link_at_text("see https://x.test/தமிழ் and https://x.test/😀");
        assert_eq!(got, vec!["https://x.test/தமிழ்", "https://x.test/😀"]);
    }

    #[test]
    fn link_at_text_trailing_bracket() {
        let got = super::link_at_text("[https://example.com/x]");
        assert_eq!(got, vec!["https://example.com/x"]);
    }

    #[test]
    fn last_link_in_empty_and_long() {
        assert_eq!(super::last_link_in(""), None);
        assert_eq!(super::last_link_in("no links"), None);
        let long = format!("https://x.test/{}", "a".repeat(10000));
        assert_eq!(super::last_link_in(&long).as_deref(), Some(long.as_str()));
        let text = format!("{} and https://x.test/b", long);
        assert_eq!(
            super::last_link_in(&text).as_deref(),
            Some("https://x.test/b")
        );
    }

    #[test]
    fn last_link_in_non_ascii_and_punctuation() {
        assert_eq!(
            super::last_link_in("see https://x.test/தமிழ்]").as_deref(),
            Some("https://x.test/தமிழ்")
        );
        assert_eq!(
            super::last_link_in("see https://x.test/😀'").as_deref(),
            Some("https://x.test/😀")
        );
        assert_eq!(
            super::last_link_in("see https://x.test/a\"").as_deref(),
            Some("https://x.test/a")
        );
    }

    #[test]
    fn last_link_in_trailing_colon() {
        assert_eq!(
            super::last_link_in("see https://x.test/a:").as_deref(),
            Some("https://x.test/a")
        );
        assert_eq!(
            super::last_link_in("see https://x.test/a;").as_deref(),
            Some("https://x.test/a")
        );
    }

    #[test]
    fn jump_target_example() {
        let prompts = [0, 2, 33, 35, 79];
        assert_eq!(super::jump_target(&prompts, 48, None, -1), Some(35));
        assert_eq!(super::jump_target(&prompts, 48, None, 1), Some(79));
    }

    #[test]
    fn jump_target_no_prompt_above() {
        let prompts = [0, 2, 33, 35];
        assert_eq!(super::jump_target(&prompts, 0, None, -1), Some(35));
        assert_eq!(super::jump_target(&prompts, 0, None, 1), Some(2));
    }

    #[test]
    fn jump_target_down_past_last() {
        let prompts = [0, 2, 33, 35, 79];
        assert_eq!(super::jump_target(&prompts, 79, None, 1), None);
        assert_eq!(super::jump_target(&prompts, 79, Some(79), 1), None);
    }

    #[test]
    fn jump_target_after_jump() {
        let prompts = [0, 2, 33, 35, 79];
        assert_eq!(super::jump_target(&prompts, 48, Some(35), -1), Some(33));
        assert_eq!(super::jump_target(&prompts, 48, Some(35), 1), Some(79));
        assert_eq!(super::jump_target(&prompts, 48, Some(33), -1), Some(2));
    }

    #[test]
    fn jump_target_empty_and_bad_dir() {
        assert_eq!(super::jump_target(&[], 10, None, -1), None);
        assert_eq!(super::jump_target(&[], 10, None, 1), None);
        assert_eq!(super::jump_target(&[1, 2], 10, None, 0), None);
        assert_eq!(super::jump_target(&[1, 2], 10, None, 2), None);
    }

    #[test]
    fn scaled_font_cases() {
        let mut fd = pango::FontDescription::from_string("Monospace 10");
        let scaled = super::Term::scaled_font(&fd, 2.0);
        assert_eq!(scaled.size(), fd.size() * 2);
        let scaled_half = super::Term::scaled_font(&fd, 0.5);
        assert_eq!(scaled_half.size(), fd.size() / 2);
        let scaled_tiny = super::Term::scaled_font(&fd, 0.0);
        assert_eq!(scaled_tiny.size(), 1);
        fd.set_size(0);
        let unscaled = super::Term::scaled_font(&fd, 2.0);
        assert_eq!(unscaled.size(), 0);
        // Pango rejects negative sizes in set_size (g_return_if_fail), so a
        // negative base size cannot be built through the public API. Check the
        // guard directly instead: a non-positive size must be left untouched.
        let mut neg = pango::FontDescription::from_string("Monospace 10");
        neg.set_size(0);
        let kept = super::Term::scaled_font(&neg, 2.0);
        assert_eq!(kept.size(), 0);
    }

    #[test]
    fn base_candidates_order() {
        // 30 lines, nothing dropped: the old answer 0 comes first.
        use super::base_candidates;
        assert_eq!(base_candidates(30, 17, 14, Some(0))[0], 0);
        // After `clear`: the cursor is on row 33, the adjustment starts at 0 again.
        let c = base_candidates(33, 0, 14, Some(0));
        assert!(!c.contains(&0));
        assert!(c.contains(&31));
        assert_eq!(c.len(), 14);
        // Past the scrollback: the cursor is at the bottom, so its row comes first.
        assert_eq!(base_candidates(233, 36, 14, Some(180))[0], 184);
        assert!(base_candidates(3, 0, 14, None).iter().all(|b| *b >= 0));
    }
}
