//! Window reactions to shell events: sky moments, day stars, offers, alerts.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::rc::Rc;

use gtk4::gio;
use gtk4::glib;
use gtk4::prelude::*;
use vte4::TerminalExt;

use crate::alertrules::{self, Alert, AlertCfg, Ended};
use crate::cmdlog::{self, Star};
use crate::eta;
use crate::fixit;
use crate::oracle;
use crate::progress;
use crate::recap;
use crate::term::{ShellEv, Term};
use crate::{active_tab, toast, State};

thread_local! {
    static RECAP_DONE: RefCell<HashSet<i32>> = RefCell::new(HashSet::new());
}

/// True when this terminal has not shown the recap card yet.
fn recap_needed(done: &HashSet<i32>, pid: i32) -> bool {
    !done.contains(&pid)
}

/// Remember that this terminal got the recap card.
fn recap_mark(done: &mut HashSet<i32>, pid: i32) {
    done.insert(pid);
}

/// A next-step ghost offer is allowed only on a fresh terminal that did not
/// just show the recap card.
fn next_step_allowed(fresh: bool, recap_shown: bool) -> bool {
    fresh && !recap_shown
}

/// A cached eta label can be reused only while it is still in the overlay.
fn eta_label_usable(has_parent: bool) -> bool {
    has_parent
}

/// The end row of a command's output, captured when the command ends.
fn fix_end_row(rec_end_row: Option<i64>, cursor_row: i64) -> i64 {
    rec_end_row.unwrap_or(cursor_row)
}

/// True when a folder text names a folder on another computer: not empty and
/// not starting with `/` or `~`.
pub fn is_far_folder(cwd: &str) -> bool {
    match cwd.chars().next() {
        Some(c) => c != '/' && c != '~',
        None => false,
    }
}

/// The folder text stored with a star: local folder, or `HOST:/folder` /
/// `HOST:` for a far shell.
fn star_folder(rec: &cmdlog::Rec) -> String {
    match &rec.far {
        Some(host) => match &rec.cwd {
            Some(folder) if !folder.is_empty() => format!("{}:{}", host, folder),
            _ => format!("{}:", host),
        },
        None => rec.cwd.clone().unwrap_or_default(),
    }
}

pub fn utc_offset_now() -> i64 {
    match glib::DateTime::now_local() {
        Ok(dt) => dt.utc_offset().as_seconds(),
        Err(_) => 0,
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum SkyMove {
    None,
    Meteor(f32),
    Ember(f32),
}

pub fn sky_for(line: &str, exit: i32, ms: i64) -> SkyMove {
    if exit == 0 {
        if ms >= 2000 {
            let secs = (ms as f64) / 1000.0;
            let strength = if secs <= 2.0 {
                0.4
            } else if secs >= 120.0 {
                1.0
            } else {
                let l = (secs / 2.0).ln() / (120.0 / 2.0f64).ln();
                0.4 + 0.6 * l
            };
            return SkyMove::Meteor(strength as f32);
        }
        return SkyMove::None;
    }
    if exit == 130 || exit == 143 || exit == -1 {
        return SkyMove::None;
    }
    if exit == 1 {
        let prog = alertrules::program(line);
        let no_progs = [
            "grep", "rg", "ag", "diff", "cmp", "test", "[", "pgrep", "which", "type",
            "git-diff",
        ];
        if no_progs.contains(&prog.as_str()) {
            return SkyMove::None;
        }
        if line.contains("git diff --exit-code") {
            return SkyMove::None;
        }
    }
    let strength = if ms >= 10000 { 0.9 } else { 0.6 };
    SkyMove::Ember(strength)
}

pub fn branch_names_from_packed_refs(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.split_whitespace();
        let _sha = parts.next();
        let name = match parts.next() {
            Some(n) => n,
            None => continue,
        };
        if let Some(rest) = name.strip_prefix("refs/heads/") {
            if !rest.is_empty() {
                out.push(rest.to_string());
            }
        }
    }
    out
}

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Expand a leading `~` in a stored path to the home folder.
pub fn expand_home(path: &str, home: &str) -> String {
    if path == "~" {
        return home.to_string();
    }
    if let Some(rest) = path.strip_prefix("~/") {
        return format!("{}/{}", home, rest);
    }
    path.to_string()
}

fn resolve_git_dir(cwd: &str) -> Option<std::path::PathBuf> {
    let mut dir = Path::new(cwd);
    loop {
        let candidate = dir.join(".git");
        if let Ok(meta) = std::fs::symlink_metadata(&candidate) {
            if meta.is_dir() {
                return Some(candidate);
            }
            let text = std::fs::read_to_string(&candidate).ok()?;
            let line = text
                .lines()
                .find(|l| l.trim_start().starts_with("gitdir:"))?;
            let rest = line.trim_start().trim_start_matches("gitdir:").trim();
            if rest.is_empty() {
                return None;
            }
            let p = Path::new(rest);
            let gitdir = if p.is_absolute() {
                p.to_path_buf()
            } else {
                dir.join(p)
            };
            let common = gitdir.join("commondir");
            if let Ok(c) = std::fs::read_to_string(&common) {
                let c = c.trim();
                if !c.is_empty() {
                    let cp = Path::new(c);
                    let resolved = if cp.is_absolute() {
                        cp.to_path_buf()
                    } else {
                        gitdir.join(cp)
                    };
                    return Some(resolved);
                }
            }
            return Some(gitdir);
        }
        match dir.parent() {
            Some(p) if p != dir => dir = p,
            _ => return None,
        }
    }
}

fn git_branches(cwd: &str) -> Vec<String> {
    if cwd.is_empty() {
        return Vec::new();
    }
    let git_dir = match resolve_git_dir(cwd) {
        Some(g) => g,
        None => return Vec::new(),
    };
    let mut out = Vec::new();
    let heads = git_dir.join("refs").join("heads");
    collect_files(&heads, "", &mut out, 200);
    let packed = git_dir.join("packed-refs");
    if let Ok(text) = std::fs::read_to_string(&packed) {
        for b in branch_names_from_packed_refs(&text) {
            if out.len() >= 200 {
                break;
            }
            if !out.contains(&b) {
                out.push(b);
            }
        }
    }
    out
}

fn collect_files(dir: &Path, prefix: &str, out: &mut Vec<String>, max: usize) {
    if out.len() >= max {
        return;
    }
    let rd = match std::fs::read_dir(dir) {
        Ok(r) => r,
        Err(_) => return,
    };
    for entry in rd.flatten() {
        if out.len() >= max {
            return;
        }
        let path = entry.path();
        let name = match path.file_name().and_then(|n| n.to_str()) {
            Some(n) => n,
            None => continue,
        };
        let full = if prefix.is_empty() {
            name.to_string()
        } else {
            format!("{}/{}", prefix, name)
        };
        if path.is_dir() {
            collect_files(&path, &full, out, max);
        } else {
            out.push(full);
        }
    }
}

fn cwd_names(cwd: &str) -> Vec<String> {
    let mut out = Vec::new();
    if cwd.is_empty() {
        return out;
    }
    let rd = match std::fs::read_dir(cwd) {
        Ok(r) => r,
        Err(_) => return out,
    };
    for entry in rd.flatten() {
        if out.len() >= 2000 {
            break;
        }
        if let Some(name) = entry.file_name().to_str() {
            out.push(name.to_string());
        }
    }
    out
}

fn output_text(term: &Term, rec: &cmdlog::Rec, end_row: i64) -> String {
    let cols = term.widget().column_count();
    if cols <= 0 {
        return String::new();
    }
    let prompt_cols = term
        .ghost()
        .prompt_text()
        .map(|p| p.chars().count() as i64)
        .unwrap_or(2);
    let (start, _end) = match term.log().output_rows(rec.n, cols, prompt_cols) {
        Some(r) => r,
        None => return String::new(),
    };
    let end = end_row.max(start);
    let rows = end - start + 1;
    let (text, _len) = if rows > 60 {
        let first_end = start + 4;
        let last_start = end - 54;
        let (t1, _) = term.widget().text_range_format(
            vte4::Format::Text,
            start,
            0,
            first_end,
            cols,
        );
        let (t2, _) = term.widget().text_range_format(
            vte4::Format::Text,
            last_start,
            0,
            end,
            cols,
        );
        let mut s = t1.map(|s| s.to_string()).unwrap_or_default();
        s.push_str(&t2.map(|s| s.to_string()).unwrap_or_default());
        (Some(s), 0usize)
    } else {
        let (t, _) = term.widget().text_range_format(
            vte4::Format::Text,
            start,
            0,
            end,
            cols,
        );
        (t.map(|s| s.to_string()), 0usize)
    };
    text.unwrap_or_default()
}

/// Build the fix context for a failed command and ask `fixit` for a repair.
/// `commands` is the list of known program names (from the suggest engine).
pub fn fix_for(
    line: &str,
    exit: i32,
    output: &str,
    cwd: &str,
    commands: &[String],
) -> Option<fixit::Fix> {
    let names = cwd_names(cwd);
    let branches = git_branches(cwd);
    let is_cmd = |l: &str| {
        let prog = l.split_whitespace().next().unwrap_or("");
        commands.iter().any(|c| c == prog)
    };
    let ctx = fixit::Ctx {
        output,
        names: &names,
        branches: &branches,
        commands,
        exit,
        is_command: &is_cmd,
        line,
        mac: crate::os::is_mac(),
    };
    fixit::fix(&ctx)
}

pub struct Flow {
    store: RefCell<cmdlog::DayStore>,
    oracle: RefCell<oracle::Oracle>,
    enabled: bool,
    last_exit: Cell<i32>,
    last_sky: RefCell<String>,
    last_alert: RefCell<String>,
    last_offer: RefCell<Option<String>>,
    last_hint: RefCell<String>,
    last_fix: Cell<bool>,
    moon: Cell<Option<f32>>,
    moon_driver: Cell<Option<i32>>,
    last_far_star: Cell<Option<std::time::Instant>>,
    gen: Cell<u64>,
    gens: RefCell<HashMap<i32, u64>>,
    eta_labels: RefCell<HashMap<i32, gtk4::Label>>,
}

impl Flow {
    pub fn new(data_dir: &Path, enabled: bool) -> Self {
        let path = data_dir.join("day.jsonl");
        let mut store = cmdlog::DayStore::new(&path, 90);
        store.load(now_secs());
        // Cut the file once per start. An empty store can be a wrong clock: then leave the file.
        if !store.all().is_empty() {
            if let Err(e) = store.compact() {
                eprintln!("vaanam-rs: day file: {}", e);
            }
        }
        if std::env::var("VAANAM_TEST_ETA").map(|v| v == "1").unwrap_or(false) {
            let now = now_secs();
            for (i, ms) in [6000i64, 6050, 5980].iter().enumerate() {
                store.add(Star {
                    t: now - 100 - i as i64 * 100,
                    ms: *ms,
                    exit: 0,
                    line: "sleep 6".to_string(),
                    cwd: String::new(),
                });
            }
        }
        let mut oracle = oracle::Oracle::new();
        for s in store.all() {
            if is_far_folder(&s.cwd) {
                continue;
            }
            let seen = oracle::Seen {
                line: s.line.clone(),
                cwd: s.cwd.clone(),
                t: s.t,
                ok: s.exit == 0,
            };
            oracle.learn(0, &seen);
        }
        Flow {
            store: RefCell::new(store),
            oracle: RefCell::new(oracle),
            enabled,
            last_exit: Cell::new(0),
            last_sky: RefCell::new("none".to_string()),
            last_alert: RefCell::new("none".to_string()),
            last_offer: RefCell::new(None),
            last_hint: RefCell::new(String::new()),
            last_fix: Cell::new(false),
            moon: Cell::new(None),
            moon_driver: Cell::new(None),
            last_far_star: Cell::new(None),
            gen: Cell::new(0),
            gens: RefCell::new(HashMap::new()),
            eta_labels: RefCell::new(HashMap::new()),
        }
    }

    /// Every star in the day store, oldest first.
    pub fn stars(&self) -> Vec<Star> {
        self.store
            .borrow()
            .all()
            .iter()
            .map(|s| Star {
                t: s.t,
                ms: s.ms,
                exit: s.exit,
                line: s.line.clone(),
                cwd: s.cwd.clone(),
            })
            .collect()
    }

    fn set_offer(&self, term: &Term, o: Option<crate::ghost::Offer>) {
        let cmd = o.as_ref().map(|x| x.command.clone());
        let hint = o.as_ref().map(|x| x.hint.clone()).unwrap_or_default();
        let fix = o.as_ref().map(|x| x.fix).unwrap_or(false);
        *self.last_offer.borrow_mut() = cmd;
        *self.last_hint.borrow_mut() = hint;
        self.last_fix.set(fix);
        term.ghost().set_offer(o);
    }
}

/// True when a far star may be stored: the first one, or 100 ms after the last.
fn far_star_ok(last: Option<std::time::Instant>, now: std::time::Instant) -> bool {
    match last {
        None => true,
        Some(t) => now.saturating_duration_since(t) >= std::time::Duration::from_millis(100),
    }
}

fn is_fullscreen(line: &str) -> bool {
    let prog = alertrules::program(line);
    matches!(
        prog.as_str(),
        "vim"
            | "nvim"
            | "less"
            | "man"
            | "top"
            | "htop"
            | "btop"
            | "tmux"
            | "watch"
            | "nano"
            | "emacs"
            | "ssh"
            | "mosh"
    )
}

fn refresh_daysky(state: &Rc<RefCell<State>>, ms: i64, moments: bool) {
    let (ds, items, now, off, home, accent) = {
        let s = state.borrow();
        let now = now_secs();
        let off = utc_offset_now();
        let home = std::env::var("HOME").unwrap_or_default();
        let accent = s.theme.accent.to_string();
        let today = crate::views::work_day_start(now, off);
        let items = if std::env::var("VAANAM_TEST_STARS").is_ok_and(|v| v == "1") {
            crate::views::items_for_day(today, now, off)
        } else {
            s.flow.store.borrow().between(today, today + 86_400).into_iter().map(crate::views::star_to_item).collect()
        };
        (s.daysky.clone(), items, now, off, home, accent)
    };
    ds.set(items, now, off, &home, &accent);
    if moments && ms >= 1000 {
        if let Some((x, y)) = ds.newest() {
            let sky = state.borrow().sky.clone();
            if let Some(s) = sky {
                s.ripple(x as f32, y as f32, 0.35);
            }
        }
    }
}

fn is_active_term(state: &Rc<RefCell<State>>, term: &Rc<Term>) -> bool {
    let s = state.borrow();
    active_tab(&s)
        .map(|t| t.panes.active().pid() == term.pid())
        .unwrap_or(false)
}

fn recent_lines(term: &Term, max: usize) -> Vec<String> {
    let t = term.widget();
    let cols = t.column_count();
    if cols <= 0 {
        return Vec::new();
    }
    let (_, cur_row) = t.cursor_position();
    let start = (cur_row - (max as i64) * 2).max(0);
    let (text, _) = t.text_range_format(vte4::Format::Text, start, 0, cur_row, cols);
    let text = text.map(|s| s.to_string()).unwrap_or_default();
    let mut out: Vec<String> = text
        .lines()
        .map(|l| l.trim_end().to_string())
        .filter(|l| !l.trim().is_empty())
        .collect();
    if out.len() > max {
        out = out.split_off(out.len() - max);
    }
    out
}

fn eta_label_for(flow: &Flow, term: &Rc<Term>, pid: i32) -> gtk4::Label {
    let cached = flow.eta_labels.borrow().get(&pid).cloned();
    if let Some(l) = cached {
        if eta_label_usable(l.parent().is_some()) {
            return l;
        }
        flow.eta_labels.borrow_mut().remove(&pid);
    }
    let label = gtk4::Label::new(None);
    label.add_css_class("vaanam-eta");
    label.set_halign(gtk4::Align::End);
    label.set_valign(gtk4::Align::End);
    label.set_margin_end(8);
    label.set_margin_bottom(4);
    label.set_visible(false);
    term.root().add_overlay(&label);
    flow.eta_labels.borrow_mut().insert(pid, label.clone());
    label
}

fn hide_eta_label(flow: &Flow, pid: i32) {
    if let Some(l) = flow.eta_labels.borrow_mut().remove(&pid) {
        l.set_visible(false);
        if let Some(parent) = l.parent() {
            if let Some(ov) = parent.downcast_ref::<gtk4::Overlay>() {
                ov.remove_overlay(&l);
            }
        }
    }
}

fn start_eta(
    state: &Rc<RefCell<State>>,
    term: &Rc<Term>,
    n: u64,
    with_moon: bool,
    guess: Option<eta::Guess>,
) {
    let flow = state.borrow().flow.clone();
    let pid = term.pid();
    let g = flow.gen.get() + 1;
    flow.gen.set(g);
    flow.gens.borrow_mut().insert(pid, g);
    let state_w = Rc::downgrade(state);
    let term_w = Rc::downgrade(term);
    crate::timers::timeout_add_local_once(std::time::Duration::from_millis(1500), move || {
        let state = match state_w.upgrade() {
            Some(s) => s,
            None => return,
        };
        let flow = state.borrow().flow.clone();
        let term = match term_w.upgrade() {
            Some(t) => t,
            None => {
                if flow.gens.borrow().get(&pid).copied() == Some(g) {
                    flow.gens.borrow_mut().remove(&pid);
                }
                return;
            }
        };
        if flow.gens.borrow().get(&pid).copied() != Some(g) {
            return;
        }
        match term.log().running() {
            Some(r) if r.n == n => {}
            _ => {
                flow.gens.borrow_mut().remove(&pid);
                return;
            }
        }
        let state_w2 = Rc::downgrade(&state);
        let term_w2 = Rc::downgrade(&term);
        let tracker = Rc::new(RefCell::new(progress::Tracker::new()));
        let last: Rc<Cell<Option<f32>>> = Rc::new(Cell::new(None));
        let guess = Rc::new(guess);
        let start_secs = now_secs();
        crate::timers::timeout_add_local(std::time::Duration::from_millis(1000), move || {
            let state = match state_w2.upgrade() {
                Some(s) => s,
                None => return glib::ControlFlow::Break,
            };
            let flow = state.borrow().flow.clone();
            let term = match term_w2.upgrade() {
                Some(t) => t,
                None => {
                    if flow.gens.borrow().get(&pid).copied() == Some(g) {
                        flow.gens.borrow_mut().remove(&pid);
                    }
                    hide_eta_label(&flow, pid);
                    return glib::ControlFlow::Break;
                }
            };
            if flow.gens.borrow().get(&pid).copied() != Some(g) {
                return glib::ControlFlow::Break;
            }
            if crate::os::pid_cwd(pid).is_none() {
                flow.gens.borrow_mut().remove(&pid);
                hide_eta_label(&flow, pid);
                return glib::ControlFlow::Break;
            }
            let rec = match term.log().running() {
                Some(r) if r.n == n => r.clone(),
                _ => {
                    flow.gens.borrow_mut().remove(&pid);
                    hide_eta_label(&flow, pid);
                    return glib::ControlFlow::Break;
                }
            };
            let elapsed_ms = (now_secs() - start_secs).max(0) * 1000;
            let lines = recent_lines(&term, 6);
            let refs: Vec<&str> = lines.iter().map(|s| s.as_str()).collect();
            let fed = tracker.borrow_mut().feed(&refs);
            let real = term.wire().progress().or(fed);
            let p = match real {
                Some(v) => Some(v),
                None => match guess.as_ref().as_ref() {
                    Some(g) => eta::progress(elapsed_ms, g),
                    None => None,
                },
            };
            let prev = last.get();
            let changed = match (prev, p) {
                (None, None) => false,
                (Some(a), Some(b)) => (a - b).abs() > 0.004,
                _ => true,
            };
            if changed {
                last.set(p);
                if is_active_term(&state, &term) {
                    if with_moon {
                        let sky = state.borrow().sky.clone();
                        if let Some(s) = sky {
                            s.set_progress(p);
                        }
                        flow.moon.set(p);
                        flow.moon_driver.set(Some(pid));
                    }
                    if let Some(v) = p {
                        let tab_id = {
                            let s = state.borrow();
                            s.tabs
                                .iter()
                                .find(|t| t.panes.terms().iter().any(|x| x.pid() == pid))
                                .map(|t| t.id)
                        };
                        if let Some(tid) = tab_id {
                            crate::set_pane_mood(
                                &state,
                                tid,
                                pid,
                                crate::tabview::Mood::Running { frac: Some(v) },
                            );
                        }
                    }
                }
            }
            if elapsed_ms >= 5000 {
                if let Some(g) = guess.as_ref().as_ref() {
                    if let Some(text) = eta::left_words(elapsed_ms, g) {
                        let label = eta_label_for(&flow, &term, pid);
                        label.set_text(&text);
                        label.set_visible(true);
                    }
                }
            }
            let _ = rec;
            glib::ControlFlow::Continue
        });
    });
}

pub fn eta_debug(state: &Rc<RefCell<State>>) -> String {
    let term = match crate::active_term(state) {
        Some(t) => t,
        None => return "ETA guess=- sure=- left=\"-\"".to_string(),
    };
    let rec = match term.log().running() {
        Some(r) => r.clone(),
        None => return "ETA guess=- sure=- left=\"-\"".to_string(),
    };
    let flow = state.borrow().flow.clone();
    let store = flow.store.borrow();
    let past: Vec<eta::Past> = store
        .all()
        .iter()
        .map(|s| eta::Past {
            line: s.line.clone(),
            cwd: s.cwd.clone(),
            ms: s.ms,
            exit: s.exit,
            t: s.t,
        })
        .collect();
    let now = now_secs();
    let cwd = rec.cwd.clone().unwrap_or_default();
    match eta::guess(&rec.line, &cwd, &past, now) {
        Some(g) => {
            let elapsed_ms = (now - rec.started).max(0) * 1000;
            let left = eta::left_words(elapsed_ms, &g).unwrap_or_else(|| "-".to_string());
            format!("ETA guess={} sure={:.2} left=\"{}\"", g.ms, g.sure, left)
        }
        None => "ETA guess=- sure=- left=\"-\"".to_string(),
    }
}

pub fn on_shell(state: &Rc<RefCell<State>>, term: &Rc<Term>, ev: &ShellEv) {
    let flow = state.borrow().flow.clone();
    if !flow.enabled {
        return;
    }
    match ev {
        ShellEv::Start(rec) => {
            flow.set_offer(term, None);
            {
                let card = state.borrow().recap_card.clone();
                if card.is_shown() {
                    card.hide();
                }
            }
            let cfg = state.borrow().cfg.clone();
            let reactive = state.borrow().reactive;
            let with_moon = cfg.sky_moments && reactive && !is_fullscreen(&rec.line);
            if with_moon || cfg.expected_time {
                let guess = if cfg.expected_time {
                    let flow = state.borrow().flow.clone();
                    let store = flow.store.borrow();
                    let past: Vec<eta::Past> = store
                        .all()
                        .iter()
                        .map(|s| eta::Past {
                            line: s.line.clone(),
                            cwd: s.cwd.clone(),
                            ms: s.ms,
                            exit: s.exit,
                            t: s.t,
                        })
                        .collect();
                    let now = now_secs();
                    let cwd = star_folder(rec);
                    eta::guess(&rec.line, &cwd, &past, now)
                } else {
                    None
                };
                start_eta(state, term, rec.n, with_moon, guess);
            }
        }
        ShellEv::Prompt => {
            if term.place().far().is_some() {
                return;
            }
            let cfg = state.borrow().cfg.clone();
            let scripted = state.borrow().input_locked.get();
            let test_flow = std::env::var("VAANAM_TEST_FLOW")
                .map(|v| v == "1")
                .unwrap_or(false);
            let mut recap_offer_set = false;
            if cfg.recap && !(scripted && !test_flow) {
                let pid = term.pid();
                let needed = RECAP_DONE.with(|c| recap_needed(&c.borrow(), pid));
                if needed {
                    let now = now_secs();
                    let off = utc_offset_now();
                    let home = std::env::var("HOME").unwrap_or_default();
                    let test_recap = std::env::var("VAANAM_TEST_RECAP")
                        .map(|v| v == "1")
                        .unwrap_or(false);
                    let owned: Vec<(i64, i64, i32, String, String)> = if test_recap {
                        Vec::new()
                    } else {
                        let store = flow.store.borrow();
                        store
                            .all()
                            .iter()
                            .filter(|s| !is_far_folder(&s.cwd))
                            .map(|s| (s.t, s.ms, s.exit, s.line.clone(), s.cwd.clone()))
                            .collect()
                    };
                    let test_rows: Vec<recap::Row<'static>> = if test_recap {
                        crate::views::recap_test_rows(now)
                    } else {
                        Vec::new()
                    };
                    let rows: Vec<recap::Row> = if test_recap {
                        test_rows
                    } else {
                        owned
                            .iter()
                            .map(|(t, ms, exit, line, cwd)| {
                                (*t, *ms, *exit, line.as_str(), cwd.as_str())
                            })
                            .collect()
                    };
                    if let Some(back) = recap::back(&rows, now, off, &home) {
                        let mut command = back.command.clone();
                        if let Some(last) = rows.last() {
                            let last_cwd = expand_home(last.4, &home);
                            if term.cwd().as_deref() == Some(last_cwd.as_str()) {
                                command = None;
                            }
                        }
                        let card = state.borrow().recap_card.clone();
                        let accent = state.borrow().theme.accent.to_string();
                        card.show(&back.title, &back.lines, command.as_deref(), &accent);
                        RECAP_DONE.with(|c| recap_mark(&mut c.borrow_mut(), pid));
                        recap_offer_set = true;
                        if let Some(cmd) = command {
                            flow.set_offer(
                                term,
                                Some(crate::ghost::Offer {
                                    command: cmd,
                                    hint: "\u{21e5} go there".to_string(),
                                    fix: false,
                                }),
                            );
                        }
                    }
                }
            }
            if !cfg.next_step {
                return;
            }
            let fresh = term.log().recs().is_empty();
            if !next_step_allowed(fresh, recap_offer_set) {
                return;
            }
            let cwd = term.cwd();
            let now = now_secs();
            let next = flow
                .oracle
                .borrow_mut()
                .next(None, cwd.as_deref().unwrap_or(""), now);
            if let Some(cmd) = next {
                flow.set_offer(
                    term,
                    Some(crate::ghost::Offer {
                        command: cmd.command,
                        hint: "\u{21e5} next".to_string(),
                        fix: false,
                    }),
                );
            }
        }
        ShellEv::End(rec) => {
            let cfg = state.borrow().cfg.clone();
            let reactive = state.borrow().reactive;
            let exit = rec.exit.unwrap_or(-1);
            flow.last_exit.set(exit);

            let pid = term.pid();
            hide_eta_label(&flow, pid);
            if flow.moon_driver.get() == Some(pid) {
                flow.moon_driver.set(None);
                let last = flow.moon.get();
                let sky = state.borrow().sky.clone();
                if let Some(s) = sky {
                    if exit == 0 && last.map(|v| v > 0.5).unwrap_or(false) {
                        s.set_progress(Some(1.0));
                        flow.moon.set(Some(1.0));
                    } else {
                        s.set_progress(None);
                        flow.moon.set(None);
                    }
                } else {
                    flow.moon.set(None);
                }
            }

            if cfg.sky_moments && reactive {
                let mv = sky_for(&rec.line, exit, rec.ms);
                let sky = state.borrow().sky.clone();
                if let Some(s) = sky {
                    match mv {
                        SkyMove::Meteor(strength) => {
                            s.meteor(strength);
                            *flow.last_sky.borrow_mut() = "meteor".to_string();
                        }
                        SkyMove::Ember(strength) => {
                            s.ember(strength);
                            *flow.last_sky.borrow_mut() = "ember".to_string();
                        }
                        SkyMove::None => {
                            *flow.last_sky.borrow_mut() = "none".to_string();
                        }
                    }
                }
            } else {
                *flow.last_sky.borrow_mut() = "none".to_string();
            }

            let remote = term.ghost().is_remote();
            let scripted = state.borrow().input_locked.get();
            let test_flow = std::env::var("VAANAM_TEST_FLOW")
                .map(|v| v == "1")
                .unwrap_or(false);
            if cfg.day_stars && (rec.far.is_some() || !remote) && (!scripted || test_flow) {
                let now_i = std::time::Instant::now();
                let far_ok = rec.far.is_none() || far_star_ok(flow.last_far_star.get(), now_i);
                if far_ok {
                    if rec.far.is_some() {
                        flow.last_far_star.set(Some(now_i));
                    }
                    let star = Star {
                        t: now_secs(),
                        ms: rec.ms,
                        exit,
                        line: rec.line.clone(),
                        cwd: star_folder(rec),
                    };
                    flow.store.borrow_mut().add(star);
                    refresh_daysky(state, rec.ms, cfg.sky_moments);
                    crate::kolamglue::refresh(state);
                }
            } else if !scripted {
                crate::kolamglue::command_not_kept(state);
            }

            if rec.far.is_none() {
                let pane = term.pid();
                let cwd = star_folder(rec);
                let seen = oracle::Seen {
                    line: rec.line.clone(),
                    cwd,
                    t: now_secs(),
                    ok: exit == 0,
                };
                flow.oracle.borrow_mut().learn(pane.max(0) as u64, &seen);
            }

            if exit != 0 {
                if cfg.fix_it {
                    let rec_n = rec.n;
                    let line_c = rec.line.clone();
                    let cwd_c = if rec.far.is_some() {
                        String::new()
                    } else {
                        rec.cwd.clone().unwrap_or_default()
                    };
                    let end_row = fix_end_row(rec.end_row, term.widget().cursor_position().1);
                    let state_w = Rc::downgrade(state);
                    let term_w = Rc::downgrade(term);
                    crate::timers::timeout_add_local_once(
                        std::time::Duration::from_millis(40),
                        move || {
                            let state = match state_w.upgrade() {
                                Some(s) => s,
                                None => return,
                            };
                            let term = match term_w.upgrade() {
                                Some(t) => t,
                                None => return,
                            };
                            let last_n = term.log().last().map(|r| r.n);
                            if last_n != Some(rec_n) {
                                return;
                            }
                            let rec = match term.log().last() {
                                Some(r) => r.clone(),
                                None => return,
                            };
                            let output = output_text(&term, &rec, end_row);
                            let commands = {
                                let eng = state.borrow().engine.clone();
                                let e = eng.borrow();
                                e.known_commands()
                            };
                            let flow = state.borrow().flow.clone();
                            // In a thread: it reads the folder, and a network folder can hang.
                            let (tx, rx) = std::sync::mpsc::channel();
                            std::thread::spawn(move || {
                                let _ = tx.send(fix_for(&line_c, exit, &output, &cwd_c, &commands));
                            });
                            let term_w = Rc::downgrade(&term);
                            let mut left = 250; // 5 seconds
                            crate::timers::timeout_add_local(std::time::Duration::from_millis(20), move || {
                                let fix = match rx.try_recv() {
                                    Ok(fix) => fix,
                                    Err(std::sync::mpsc::TryRecvError::Empty) if left > 0 => {
                                        left -= 1;
                                        return glib::ControlFlow::Continue;
                                    }
                                    Err(_) => None,
                                };
                                let Some(term) = term_w.upgrade() else { return glib::ControlFlow::Break };
                                if term.log().last().map(|r| r.n) != Some(rec_n) || !term.log().at_prompt() {
                                    return glib::ControlFlow::Break; // another command by now
                                }
                                flow.set_offer(
                                    &term,
                                    fix.map(|fix| crate::ghost::Offer {
                                        command: fix.command,
                                        hint: format!("\u{21e5} {}", fix.why),
                                        fix: true,
                                    }),
                                );
                                glib::ControlFlow::Break
                            });
                        },
                    );
                } else {
                    flow.set_offer(term, None);
                }
            } else {
                if cfg.next_step && rec.far.is_none() {
                    let cwd = rec.cwd.clone();
                    let now = now_secs();
                    let seen = oracle::Seen {
                        line: rec.line.clone(),
                        cwd: star_folder(rec),
                        t: now,
                        ok: exit == 0,
                    };
                    let next = flow
                        .oracle
                        .borrow_mut()
                        .next(Some(&seen), cwd.as_deref().unwrap_or(""), now);
                    if let Some(cmd) = next {
                        flow.set_offer(
                            term,
                            Some(crate::ghost::Offer {
                                command: cmd.command,
                                hint: "\u{21e5} next".to_string(),
                                fix: false,
                            }),
                        );
                    } else {
                        flow.set_offer(term, None);
                    }
                } else {
                    flow.set_offer(term, None);
                }
            }

            let window_focused = state.borrow().window.is_active();
            let tab_active = {
                let s = state.borrow();
                active_tab(&s)
                    .map(|t| t.panes.active().pid() == term.pid())
                    .unwrap_or(false)
            };
            let ended = Ended {
                command: &rec.line,
                secs: (rec.ms.max(0) / 1000) as u64,
                exit_code: rec.exit,
                window_focused,
                tab_active,
                focus_sprint: false,
            };
            let acfg = AlertCfg::defaults();
            let alert = alertrules::decide(&ended, &acfg);
            crate::voiceglue::voice_command_ended(
                state,
                term.pid(),
                &rec.line,
                rec.exit,
                (rec.ms.max(0) / 1000) as u64,
            );
            let alert_name = match alert {
                Alert::None => "none",
                Alert::Toast => "toast",
                Alert::Desktop => "desktop",
            };
            *flow.last_alert.borrow_mut() = alert_name.to_string();
            if !scripted || test_flow {
                match alert {
                    Alert::None => {}
                    Alert::Toast => {
                        let title = alertrules::title(&ended);
                        toast(state, &title, 4000);
                    }
                    Alert::Desktop => {
                        let title = alertrules::title(&ended);
                        let body = rec.line.clone();
                        desktop_note(state, &title, &body);
                    }
                }
            }
        }
    }
}

fn note_args(title: &str, body: &str) -> Vec<String> {
    vec![
        "-e".to_string(),
        "on run argv".to_string(),
        "-e".to_string(),
        "display notification (item 2 of argv) with title (item 1 of argv)".to_string(),
        "-e".to_string(),
        "end run".to_string(),
        "--".to_string(),
        title.to_string(),
        body.to_string(),
    ]
}

pub(crate) fn desktop_note(state: &Rc<RefCell<State>>, title: &str, body: &str) {
    if crate::os::is_mac() {
        let mut cmd = std::process::Command::new("/usr/bin/osascript");
        for a in note_args(title, body) {
            cmd.arg(a);
        }
        match cmd.spawn() {
            Ok(mut child) => {
                std::thread::spawn(move || {
                    let _ = child.wait();
                });
            }
            Err(e) => eprintln!("vaanam-rs: osascript: {}", e),
        }
    } else {
        let app = state.borrow().window.application();
        if let Some(app) = app {
            let n = gio::Notification::new(title);
            n.set_body(Some(body));
            app.send_notification(Some("vaanam"), &n);
        }
    }
}

pub fn debug_line(state: &Rc<RefCell<State>>) -> String {
    let flow = state.borrow().flow.clone();
    let stars = flow.store.borrow().all().len();
    let last_exit = flow.last_exit.get();
    let sky = flow.last_sky.borrow().clone();
    let alert = flow.last_alert.borrow().clone();
    let offer = flow
        .last_offer
        .borrow()
        .clone()
        .unwrap_or_else(|| "-".to_string());
    let hint = flow.last_hint.borrow().clone();
    let hint_s = if hint.is_empty() { "-".to_string() } else { hint };
    let pairs = flow.oracle.borrow().len();
    let moon = flow
        .moon
        .get()
        .map(|v| format!("{:.2}", v))
        .unwrap_or_else(|| "-".to_string());
    format!(
        "FLOW stars={} last_exit={} sky={} alert={} offer={} hint={} pairs={} moon={}",
        stars, last_exit, sky, alert, offer, hint_s, pairs, moon
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sky_for_success_short() {
        assert_eq!(sky_for("ls", 0, 100), SkyMove::None);
        assert_eq!(sky_for("ls", 0, 1999), SkyMove::None);
    }

    #[test]
    fn sky_for_success_long() {
        match sky_for("make", 0, 2000) {
            SkyMove::Meteor(s) => assert!((s - 0.4).abs() < 0.01),
            _ => panic!("expected meteor"),
        }
        match sky_for("make", 0, 120_000) {
            SkyMove::Meteor(s) => assert!((s - 1.0).abs() < 0.01),
            _ => panic!("expected meteor"),
        }
    }

    #[test]
    fn sky_for_stopped() {
        assert_eq!(sky_for("sleep 10", 130, 5000), SkyMove::None);
        assert_eq!(sky_for("sleep 10", 143, 5000), SkyMove::None);
        assert_eq!(sky_for("sleep 10", -1, 5000), SkyMove::None);
    }

    #[test]
    fn sky_for_no_program() {
        assert_eq!(sky_for("grep foo bar", 1, 100), SkyMove::None);
        assert_eq!(sky_for("rg foo", 1, 100), SkyMove::None);
        assert_eq!(sky_for("diff a b", 1, 100), SkyMove::None);
        assert_eq!(sky_for("test -f x", 1, 100), SkyMove::None);
        assert_eq!(sky_for("git diff --exit-code", 1, 100), SkyMove::None);
    }

    #[test]
    fn sky_for_failure() {
        match sky_for("make", 2, 100) {
            SkyMove::Ember(s) => assert!((s - 0.6).abs() < 0.01),
            _ => panic!("expected ember"),
        }
        match sky_for("make", 2, 10_000) {
            SkyMove::Ember(s) => assert!((s - 0.9).abs() < 0.01),
            _ => panic!("expected ember"),
        }
    }

    #[test]
    fn packed_refs_branches() {
        let text = "# pack-refs with: peeled fully-peeled sorted\n\
                    1111111111111111111111111111111111111111 refs/heads/main\n\
                    2222222222222222222222222222222222222222 refs/heads/feature/x\n\
                    3333333333333333333333333333333333333333 refs/tags/v1\n";
        let got = branch_names_from_packed_refs(text);
        assert_eq!(got, vec!["main".to_string(), "feature/x".to_string()]);
    }

    #[test]
    fn packed_refs_empty() {
        assert!(branch_names_from_packed_refs("").is_empty());
        assert!(branch_names_from_packed_refs("# only comment\n").is_empty());
    }

    #[test]
    fn git_branches_nested_and_empty_cwd() {
        let dir = std::env::temp_dir().join(format!(
            "vaanam-flow-git-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let heads = dir.join(".git").join("refs").join("heads");
        std::fs::create_dir_all(heads.join("feature")).unwrap();
        std::fs::write(heads.join("main"), "1111\n").unwrap();
        std::fs::write(heads.join("feature").join("login"), "2222\n").unwrap();
        let got = git_branches(dir.to_str().unwrap());
        assert!(got.contains(&"main".to_string()), "got {:?}", got);
        assert!(got.contains(&"feature/login".to_string()), "got {:?}", got);
        assert!(!got.contains(&"login".to_string()), "got {:?}", got);
        assert!(git_branches("").is_empty());
        assert!(cwd_names("").is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn git_branches_worktree_file() {
        let dir = std::env::temp_dir().join(format!(
            "vaanam-flow-wt-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let main_git = dir.join("main").join(".git");
        let wt_git = dir.join("wt").join(".git");
        std::fs::create_dir_all(main_git.join("refs").join("heads")).unwrap();
        std::fs::write(main_git.join("refs").join("heads").join("trunk"), "1\n").unwrap();
        std::fs::create_dir_all(wt_git.parent().unwrap()).unwrap();
        std::fs::write(&wt_git, "gitdir: ../main/.git/worktrees/wt\n").unwrap();
        let wt_dir = main_git.join("worktrees").join("wt");
        std::fs::create_dir_all(&wt_dir).unwrap();
        std::fs::write(wt_dir.join("commondir"), "../..\n").unwrap();
        let got = git_branches(wt_git.parent().unwrap().to_str().unwrap());
        assert!(got.contains(&"trunk".to_string()), "got {:?}", got);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn recap_test_rows_shape() {
        let now = 1_700_000_000;
        let rows = crate::views::recap_test_rows(now);
        assert_eq!(rows.len(), 40);
        let last = rows.last().unwrap();
        assert_eq!(last.3, "cargo test");
        assert_eq!(last.4, "~/proj");
        assert_eq!(last.2, 1);
    }

    #[test]
    fn oracle_learns_failed_command() {
        let mut o = oracle::Oracle::new();
        let seen = oracle::Seen {
            line: "git status".to_string(),
            cwd: "/tmp".to_string(),
            t: 1,
            ok: false,
        };
        o.learn(7, &seen);
        // A single observation is not enough to predict a next command: the oracle
        // only offers a guess once a pair has been seen more than once.
        assert_eq!(o.len(), 0);
        let again = oracle::Seen {
            line: "git status".to_string(),
            cwd: "/tmp".to_string(),
            t: 2,
            ok: false,
        };
        o.learn(7, &again);
        assert!(o.len() >= 1);
    }

    #[test]
    fn recap_is_per_terminal() {
        let mut done = std::collections::HashSet::new();
        assert!(recap_needed(&done, 100));
        recap_mark(&mut done, 100);
        assert!(!recap_needed(&done, 100));
        // A second tab has a different pid and must still get the card.
        assert!(recap_needed(&done, 200));
    }

    #[test]
    fn recap_without_command_still_blocks_next_step() {
        // The card was shown, so no ghost next-step offer may appear.
        assert!(!next_step_allowed(true, true));
        assert!(next_step_allowed(true, false));
        assert!(!next_step_allowed(false, false));
    }

    #[test]
    fn detached_eta_label_is_not_reused() {
        assert!(eta_label_usable(true));
        assert!(!eta_label_usable(false));
    }

    #[test]
    fn fix_end_row_is_captured_at_end() {
        assert_eq!(fix_end_row(Some(42), 99), 42);
        assert_eq!(fix_end_row(None, 99), 99);
    }

    #[test]
    fn far_star_throttle() {
        let t0 = std::time::Instant::now();
        assert!(far_star_ok(None, t0));
        assert!(!far_star_ok(Some(t0), t0));
        assert!(!far_star_ok(Some(t0), t0 + std::time::Duration::from_millis(99)));
        assert!(far_star_ok(Some(t0), t0 + std::time::Duration::from_millis(100)));
        assert!(far_star_ok(Some(t0), t0 + std::time::Duration::from_millis(250)));
    }

    #[test]
    fn far_folder_detection() {
        assert!(!is_far_folder(""));
        assert!(!is_far_folder("/home/u/proj"));
        assert!(!is_far_folder("~/proj"));
        assert!(is_far_folder("host:/srv/app"));
        assert!(is_far_folder("host:"));
        assert!(is_far_folder("box"));
    }

    #[test]
    fn note_args_puts_dashdash_before_title() {
        let args = note_args("Tests", "all green");
        let pos = args.iter().position(|a| a == "--").expect("-- present");
        assert_eq!(args.get(pos + 1).map(|s| s.as_str()), Some("Tests"));
        assert_eq!(args.get(pos + 2).map(|s| s.as_str()), Some("all green"));
        let args2 = note_args("-e", "x");
        let pos2 = args2.iter().position(|a| a == "--").expect("-- present");
        assert_eq!(args2.get(pos2 + 1).map(|s| s.as_str()), Some("-e"));
    }
}
