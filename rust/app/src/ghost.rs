//! Grey type-ahead text after the cursor (port of the type-ahead part of
//! vaanam/ghost.py). No plain-English, no AI, no status texts.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::time::Duration;

use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{pango, Label};
use vte4::prelude::*;

use crate::calc;
use crate::nl;
use crate::suggest::SuggestEngine;

const PROMPT_CHARS: &[char] = &[
    '$', '#', '%', '>', '\u{276f}', '\u{279c}', '\u{00bb}', '\u{03bb}',
];

const LOCAL_SHELLS: &[&str] = &["bash", "zsh", "sh", "dash", "ksh"];
const REMOTE_SHELLS: &[&str] = &["ssh", "mosh", "mosh-client"];

const ELLIPSIS: char = '\u{2026}';
const RET: &str = "\u{23ce}";

#[derive(Debug, Clone, PartialEq)]
pub struct Offer {
    pub command: String,
    pub hint: String,
    pub fix: bool,
}

fn has_control(s: &str) -> bool {
    s.chars().any(|c| (c as u32) < 32 || (c as u32) == 127)
}

/// Escape a row text for diagnostics: cut to 120 characters, printable ASCII
/// kept as is, everything else written as \u{XXXX}.
fn escape_row_text(s: &str) -> String {
    let mut out = String::new();
    for ch in s.chars().take(120) {
        let u = ch as u32;
        if (0x20..=0x7E).contains(&u) {
            out.push(ch);
        } else {
            out.push_str(&format!("\\u{{{:04X}}}", u));
        }
    }
    out
}

/// True for CJK / full-width / emoji characters (main ranges).
fn is_wide(c: char) -> bool {
    let u = c as u32;
    if u < 0x1100 {
        return false;
    }
    matches!(
        u,
        0x1100..=0x115F
            | 0x2E80..=0xA4CF
            | 0xAC00..=0xD7A3
            | 0xF900..=0xFAFF
            | 0xFE30..=0xFE4F
            | 0xFF00..=0xFF60
            | 0xFFE0..=0xFFE6
            | 0x1F300..=0x1FAFF
            | 0x20000..=0x3FFFD
    )
}

/// Width of one character in terminal cells: wide characters take two.
fn cell_width(c: char) -> usize {
    if is_wide(c) {
        2
    } else {
        1
    }
}

/// Width of a text in terminal cells.
fn text_width(s: &str) -> usize {
    s.chars().map(cell_width).sum()
}

/// Split a cursor row into (before, after) at `col` cells. Pads with spaces
/// when the row is shorter than `col`. Rejects tabs and newlines.
fn split_row(text: &str, col: usize) -> Option<(String, String)> {
    let mut t = text;
    if let Some(s) = t.strip_suffix('\n') {
        t = s;
    }
    if let Some(s) = t.strip_suffix('\r') {
        t = s;
    }
    if t.contains('\n') || t.contains('\t') || t.contains('\r') {
        return None;
    }
    let mut before = String::new();
    let mut after = String::new();
    let mut width = 0usize;
    let mut full = false;
    for ch in t.chars() {
        if full {
            after.push(ch);
            continue;
        }
        let w = cell_width(ch);
        if width + w <= col {
            before.push(ch);
            width += w;
        } else {
            full = true;
            after.push(ch);
        }
    }
    while width < col {
        before.push(' ');
        width += 1;
    }
    Some((before, after))
}

/// True when the row looks like a fresh prompt: nothing after the cursor,
/// something before it, at most 200 chars, ending in a prompt character.
fn prompt_ok(before: &str, after: &str) -> bool {
    if !after.trim().is_empty() {
        return false;
    }
    if before.trim().is_empty() {
        return false;
    }
    if text_width(before) > 200 {
        return false;
    }
    let stripped = before.trim_end();
    match stripped.chars().last() {
        Some(c) => PROMPT_CHARS.contains(&c),
        None => false,
    }
}

/// Cut a suffix to `room` characters, using an ellipsis when it is longer.
/// Returns None when there is no room (less than 2).
fn typed_ahead_prompt(before: &str, after: &str, keys: &str) -> Option<String> {
    if keys.is_empty() {
        return None;
    }
    if !after.trim().is_empty() {
        return None;
    }
    if !before.ends_with(keys) {
        return None;
    }
    let cand = &before[..before.len() - keys.len()];
    if prompt_ok(cand, "") {
        Some(cand.to_string())
    } else {
        None
    }
}

#[cfg(test)]
fn cut_suffix(suffix: &str, room: usize) -> Option<String> {
    if room < 2 {
        return None;
    }
    let units: usize = suffix.chars().count();
    if units <= room {
        return Some(suffix.to_string());
    }
    let mut out: String = suffix.chars().take(room - 1).collect();
    out.push(ELLIPSIS);
    Some(out)
}

/// Cut a list of (text, class) parts to `room` terminal cells in total, using
/// an ellipsis on the last visible part when it does not fit. A wide
/// character is never split.
fn cut_parts(parts: Vec<(String, &'static str)>, room: usize) -> Vec<(String, &'static str)> {
    let total: usize = parts.iter().map(|(t, _)| text_width(t)).sum();
    if total <= room {
        return parts;
    }
    let mut out: Vec<(String, &'static str)> = Vec::new();
    let mut remaining = room;
    for (text, cls) in parts {
        if remaining == 0 {
            break;
        }
        let w = text_width(&text);
        if w <= remaining {
            out.push((text, cls));
            remaining -= w;
        } else {
            if remaining == 1 {
                out.push((ELLIPSIS.to_string(), cls));
            } else {
                let mut s = String::new();
                let mut used = 0usize;
                for ch in text.chars() {
                    let cw = cell_width(ch);
                    if used + cw > remaining - 1 {
                        break;
                    }
                    s.push(ch);
                    used += cw;
                }
                s.push(ELLIPSIS);
                out.push((s, cls));
            }
            break;
        }
    }
    out
}

/// True when a key may act on the answer that the ghost holds. After Escape
/// the answer is hidden and must not be used until the user types again.
fn key_may_use_answer(dismissed: bool, visible: bool) -> bool {
    !dismissed && visible
}

/// What an empty typed line shows: a flash message wins over an offer hint.
fn empty_line_choice(flash_present: bool, offer_present: bool) -> &'static str {
    if flash_present {
        "flash"
    } else if offer_present {
        "offer"
    } else {
        "empty"
    }
}

/// The sign of the key that takes the answer: the user's own key when it was changed, "" when it is switched off.
fn take_sign() -> String {
    let mac = crate::os::is_mac();
    if crate::userkeysglue::current().changed.contains("resolve") {
        crate::keymap::pretty(&crate::keymap::first_key("resolve", mac), mac)
    } else {
        crate::os::answer_sign().to_string()
    }
}

pub struct Ghost {
    label: Label,
    term: vte4::Terminal,
    engine: Rc<RefCell<SuggestEngine>>,
    pid: Rc<Cell<i32>>,
    enabled: Cell<bool>,
    require_focus: Cell<bool>,
    fg: RefCell<String>,
    accent: RefCell<String>,
    router: nl::Router,
    ans: RefCell<Option<nl::Answer>>,
    ask: Cell<bool>,
    intent: RefCell<Option<(String, String)>>,
    last_line: RefCell<Option<String>>,
    busy: Cell<bool>,
    status: RefCell<String>,
    fail: RefCell<Option<String>>,
    intent_cb: RefCell<Option<Box<dyn Fn(&str, &str)>>>,
    prompt: RefCell<Option<String>>,
    remote: Cell<bool>,
    last_fg_check: Cell<Option<std::time::Instant>>,
    started_at: Cell<Option<std::time::Instant>>,
    typed: RefCell<Option<String>>,
    suffix: RefCell<Option<String>>,
    dismissed: Cell<bool>,
    vi: Cell<bool>,
    last_markup: RefCell<Option<String>>,
    last_ms: Cell<i32>,
    last_mt: Cell<i32>,
    last_attrs_key: RefCell<Option<String>>,
    destroyed: Cell<bool>,
    keyed: Cell<bool>,
    why: RefCell<&'static str>,
    last_fg: RefCell<String>,
    cap_why: RefCell<&'static str>,
    cap_row: RefCell<String>,
    cap_tries: Cell<u32>,
    last_before: RefCell<Option<String>>,
    capture_retry_pending: Cell<bool>,
    keys_before: RefCell<Option<String>>,
    offer: RefCell<Option<Offer>>,
    offer_shown: Cell<bool>,
    calc: RefCell<Option<calc::Answer>>,
    flash: RefCell<Option<String>>,
    self_weak: RefCell<Weak<Ghost>>,
}

impl Ghost {
    pub fn new(
        term: &vte4::Terminal,
        engine: Rc<RefCell<SuggestEngine>>,
        pid: Rc<Cell<i32>>,
    ) -> Rc<Ghost> {
        let label = Label::new(None);
        label.set_halign(gtk4::Align::Start);
        label.set_valign(gtk4::Align::Start);
        label.set_can_target(false);
        label.set_visible(false);
        label.set_use_markup(true);
        label.set_xalign(0.0);
        label.set_ellipsize(pango::EllipsizeMode::None);
        label.add_css_class("vaanam-ghost");
        Rc::new_cyclic(|weak| Ghost {
            label,
            term: term.clone(),
            engine,
            pid,
            enabled: Cell::new(true),
            require_focus: Cell::new(true),
            fg: RefCell::new("#e6e6e6".to_string()),
            accent: RefCell::new("#7aa2f7".to_string()),
            router: nl::Router::new(),
            ans: RefCell::new(None),
            ask: Cell::new(false),
            intent: RefCell::new(None),
            last_line: RefCell::new(None),
            busy: Cell::new(false),
            status: RefCell::new(String::new()),
            fail: RefCell::new(None),
            intent_cb: RefCell::new(None),
            prompt: RefCell::new(None),
            remote: Cell::new(false),
            last_fg_check: Cell::new(None),
            started_at: Cell::new(Some(std::time::Instant::now())),
            typed: RefCell::new(None),
            suffix: RefCell::new(None),
            dismissed: Cell::new(false),
            vi: Cell::new(false),
            last_markup: RefCell::new(None),
            last_ms: Cell::new(-1),
            last_mt: Cell::new(-1),
            last_attrs_key: RefCell::new(None),
            destroyed: Cell::new(false),
            keyed: Cell::new(false),
            why: RefCell::new("no-prompt"),
            last_fg: RefCell::new(String::new()),
            cap_why: RefCell::new("not-tried"),
            cap_row: RefCell::new(String::new()),
            cap_tries: Cell::new(0),
            last_before: RefCell::new(None),
            capture_retry_pending: Cell::new(false),
            keys_before: RefCell::new(Some(String::new())),
            offer: RefCell::new(None),
            offer_shown: Cell::new(false),
            calc: RefCell::new(None),
            flash: RefCell::new(None),
            self_weak: RefCell::new(weak.clone()),
        })
    }

    pub fn label(&self) -> &Label {
        &self.label
    }

    pub fn set_offer(&self, o: Option<Offer>) {
        *self.offer.borrow_mut() = o;
        self.offer_shown.set(false);
        if let Some(g) = self.self_weak.borrow().upgrade() {
            g.schedule_refresh();
        }
    }

    pub fn offer(&self) -> Option<Offer> {
        self.offer.borrow().clone()
    }

    pub fn is_remote(&self) -> bool {
        self.remote.get()
    }

    #[allow(dead_code)]
    pub fn set_enabled(&self, on: bool) {
        self.enabled.set(on);
        if !on {
            self.hide();
        }
    }

    pub fn set_require_focus(&self, on: bool) {
        self.require_focus.set(on);
    }

    pub fn set_fg(&self, hex: &str) {
        if !hex.is_empty() {
            *self.fg.borrow_mut() = hex.to_string();
            *self.last_markup.borrow_mut() = None;
        }
    }

    pub fn set_accent(&self, hex: &str) {
        if !hex.is_empty() {
            *self.accent.borrow_mut() = hex.to_string();
            *self.last_markup.borrow_mut() = None;
        }
    }

    pub fn connect_intent<F: Fn(&str, &str) + 'static>(&self, f: F) {
        *self.intent_cb.borrow_mut() = Some(Box::new(f));
    }

    pub fn visible_suffix(&self) -> Option<String> {
        if self.calc.borrow().is_some() {
            return None;
        }
        if self.label.is_visible() {
            self.suffix.borrow().clone()
        } else {
            None
        }
    }

    /// True when the ghost label is visible and shows a plain-English part
    /// (a command hint, a lookup hint, an intent hint, busy or fail text).
    pub fn shows_plain_english(&self) -> bool {
        if !self.label.is_visible() {
            return false;
        }
        self.ans.borrow().is_some()
            || self.ask.get()
            || self.intent.borrow().is_some()
            || self.busy.get()
            || self.fail.borrow().is_some()
    }

    pub fn typed(&self) -> Option<String> {
        self.typed.borrow().clone()
    }

    /// The captured prompt text, if any (used to size output regions).
    pub fn prompt_text(&self) -> Option<String> {
        self.prompt.borrow().clone()
    }

    /// (kind, command, source) for the `nl?` script step.
    pub fn nl_debug(&self) -> (String, String, String) {
        if let Some(a) = self.ans.borrow().clone() {
            return ("command".to_string(), a.command, a.source);
        }
        if let Some((name, _q)) = self.intent.borrow().clone() {
            if name == "shortcuts" {
                return ("intent".to_string(), String::new(), "rule-intent".to_string());
            }
        }
        if self.ask.get() {
            return ("lookup".to_string(), String::new(), String::new());
        }
        ("none".to_string(), String::new(), String::new())
    }

    pub fn note_typed(&self) {
        self.keyed.set(true);
        *self.keys_before.borrow_mut() = None;
    }

    pub fn note_text(&self, text: &str) {
        if text.chars().any(|c| (c as u32) < 32 || (c as u32) == 127) {
            self.note_edit();
            return;
        }
        self.keyed.set(true);
        let mut kb = self.keys_before.borrow_mut();
        match kb.as_mut() {
            Some(k) => k.push_str(text),
            None => *kb = Some(text.to_string()),
        }
    }

    pub fn note_edit(&self) {
        self.keyed.set(true);
        *self.keys_before.borrow_mut() = None;
    }

    pub fn debug_line(&self) -> String {
        let why = *self.why.borrow();
        let cap = *self.cap_why.borrow();
        let fg = self.last_fg.borrow().clone();
        let fg_s = if fg.is_empty() { "-".to_string() } else { fg };
        let prompt = match self.prompt.borrow().clone() {
            Some(p) => format!("\"{}\"", p),
            None => "-".to_string(),
        };
        let cap_row = self.cap_row.borrow().clone();
        let offer_s = match self.offer.borrow().clone() {
            Some(o) => o.command,
            None => "-".to_string(),
        };
        let calc_s = match self.calc.borrow().clone() {
            Some(a) => a.text,
            None => "-".to_string(),
        };
        format!(
            "why={} cap={} tries={} fg={} prompt={} keyed={} {} offer={} calc={}",
            why,
            cap,
            self.cap_tries.get(),
            fg_s,
            prompt,
            self.keyed.get(),
            cap_row,
            offer_s,
            calc_s
        )
    }

    fn hide(&self) {
        if self.label.is_visible() {
            self.label.set_visible(false);
        }
    }

    /// Feed text to the shell even when terminal input is disabled (scripted
    /// runs lock input, and VTE drops feed_child while input is disabled).
    fn feed(&self, text: &str) {
        let disabled = !self.term.is_input_enabled();
        if disabled {
            self.term.set_input_enabled(true);
        }
        self.term.feed_child(text.as_bytes());
        if disabled {
            self.term.set_input_enabled(false);
        }
    }

    fn row_parts(&self) -> Option<(String, String)> {
        self.row_parts_diag().0.ok()
    }

    /// Returns (result, col, row, cols, raw row text). On failure the error
    /// string names the step that failed: "cursor", "text-none" or "split".
    fn row_parts_diag(&self) -> (Result<(String, String), &'static str>, i64, i64, i64, String) {
        let (col, row) = self.term.cursor_position();
        let cols = self.term.column_count();
        if cols <= 0 || col < 0 || row < 0 {
            return (Err("cursor"), col, row, cols, String::new());
        }
        let res = self
            .term
            .text_range_format(vte4::Format::Text, row, 0, row, cols);
        let text = match res.0 {
            Some(t) => t,
            None => return (Err("text-none"), col, row, cols, String::new()),
        };
        let s = text.to_string();
        match split_row(&s, col as usize) {
            Some(p) => (Ok(p), col, row, cols, s),
            None => (Err("split"), col, row, cols, s),
        }
    }

    fn capture(&self) {
        self.cap_tries.set(self.cap_tries.get() + 1);
        if self.prompt.borrow().is_some() {
            return;
        }
        if let Some(last) = self.last_fg_check.get() {
            if last.elapsed() < Duration::from_millis(250) {
                *self.cap_why.borrow_mut() = "fg-not-shell";
                return;
            }
        }
        let pid = self.pid.get();
        let name = match crate::os::foreground_name(pid) {
            Some(n) => n,
            None => {
                if crate::os::is_mac() {
                    "zsh".to_string()
                } else {
                    *self.last_fg.borrow_mut() = String::new();
                    self.last_fg_check.set(Some(std::time::Instant::now()));
                    *self.cap_why.borrow_mut() = "fg-not-shell";
                    return;
                }
            }
        };
        let name = name.strip_prefix('-').unwrap_or(&name).to_string();
        *self.last_fg.borrow_mut() = name.clone();
        let remote = if LOCAL_SHELLS.contains(&name.as_str()) {
            false
        } else if REMOTE_SHELLS.contains(&name.as_str()) {
            true
        } else {
            self.last_fg_check.set(Some(std::time::Instant::now()));
            *self.cap_why.borrow_mut() = "fg-not-shell";
            return;
        };
        self.last_fg_check.set(None);
        self.remote.set(remote);

        let (res, col, row, cols, raw) = self.row_parts_diag();
        let esc = escape_row_text(&raw);
        let mut cap_row = format!(
            "col={} row={} cols={} text=\"{}\"",
            col, row, cols, esc
        );
        let (before, after) = match res {
            Ok(p) => p,
            Err(step) => {
                cap_row.push_str(&format!(" step={}", step));
                *self.cap_row.borrow_mut() = cap_row;
                *self.cap_why.borrow_mut() = "row-unreadable";
                return;
            }
        };
        *self.cap_row.borrow_mut() = cap_row;

        let keyed = self.keyed.get();
        if keyed {
            if !remote {
                let keys_opt = self.keys_before.borrow().clone();
                if let Some(k) = keys_opt {
                    if !k.is_empty() {
                        if let Some(cand) = typed_ahead_prompt(&before, &after, &k) {
                            *self.prompt.borrow_mut() = Some(cand);
                            *self.cap_why.borrow_mut() = "ok-typed-ahead";
                            return;
                        }
                    }
                }
            }
            let same_as_last = self.last_before.borrow().as_deref() == Some(before.as_str());
            let ok = !remote && prompt_ok(&before, &after) && same_as_last;
            if ok {
                *self.prompt.borrow_mut() = Some(before);
                *self.cap_why.borrow_mut() = "ok";
                return;
            }
            *self.last_before.borrow_mut() = Some(before);
            *self.cap_why.borrow_mut() = "keyed-before-prompt";
            return;
        }

        if !prompt_ok(&before, &after) {
            *self.last_before.borrow_mut() = Some(before);
            *self.cap_why.borrow_mut() = "prompt-not-ok";
            return;
        }
        *self.prompt.borrow_mut() = Some(before);
        *self.cap_why.borrow_mut() = "ok";
    }

    pub fn refresh(&self) {
        if self.destroyed.get() || !self.enabled.get() {
            *self.why.borrow_mut() = "disabled";
            self.hide();
            return;
        }
        if self.prompt.borrow().is_none() {
            *self.why.borrow_mut() = "no-prompt";
            self.hide();
            return;
        }
        if self.require_focus.get() && !self.term.has_focus() {
            *self.why.borrow_mut() = "no-focus";
            self.hide();
            return;
        }
        let (before, after) = match self.row_parts() {
            Some(p) => p,
            None => {
                *self.typed.borrow_mut() = None;
                *self.why.borrow_mut() = "row-unreadable";
                self.hide();
                return;
            }
        };
        let prompt = match self.prompt.borrow().clone() {
            Some(p) => p,
            None => {
                *self.why.borrow_mut() = "no-prompt";
                self.hide();
                return;
            }
        };
        if !after.trim().is_empty() {
            *self.typed.borrow_mut() = None;
            *self.why.borrow_mut() = "text-after-cursor";
            self.hide();
            return;
        }
        let typed = match before.strip_prefix(&prompt) {
            Some(t) => t.to_string(),
            None => {
                *self.typed.borrow_mut() = None;
                *self.calc.borrow_mut() = None;
                *self.flash.borrow_mut() = None;
                *self.why.borrow_mut() = "prompt-changed";
                self.hide();
                return;
            }
        };
        let remote = self.remote.get();
        if typed.is_empty() {
            *self.typed.borrow_mut() = Some(String::new());
            *self.ans.borrow_mut() = None;
            self.ask.set(false);
            *self.intent.borrow_mut() = None;
            *self.last_line.borrow_mut() = None;
            *self.fail.borrow_mut() = None;
            *self.calc.borrow_mut() = None;
            self.dismissed.set(false);
            let flash_present = self.flash.borrow().is_some();
            let offer = self.offer.borrow().clone();
            let offer_ok = match &offer {
                Some(o) => (!remote || o.fix) && !self.dismissed.get(),
                None => false,
            };
            match empty_line_choice(flash_present, offer_ok) {
                "flash" => {
                    self.offer_shown.set(false);
                    *self.suffix.borrow_mut() = None;
                    *self.why.borrow_mut() = "flash";
                    self.show();
                    return;
                }
                "offer" => {
                    if let Some(o) = offer {
                        *self.suffix.borrow_mut() = Some(o.command.clone());
                        self.offer_shown.set(true);
                        *self.why.borrow_mut() = "offer";
                        self.show();
                        return;
                    }
                }
                _ => {}
            }
            self.offer_shown.set(false);
            *self.suffix.borrow_mut() = None;
            *self.why.borrow_mut() = "empty";
            self.hide();
            return;
        }
        let prev = self.typed.borrow().clone();
        if prev.as_deref() != Some(typed.as_str()) {
            self.dismissed.set(false);
        }
        *self.typed.borrow_mut() = Some(typed.clone());

        let mut offer_suffix: Option<String> = None;
        let cur_offer = self.offer.borrow().clone();
        if let Some(o) = cur_offer {
            if (!remote || o.fix) && o.command.starts_with(&typed) && o.command.len() > typed.len() {
                offer_suffix = Some(o.command[typed.len()..].to_string());
            } else if !o.command.starts_with(&typed) {
                *self.offer.borrow_mut() = None;
                self.offer_shown.set(false);
            }
        }
        let suffix = if let Some(s) = offer_suffix {
            self.offer_shown.set(false);
            Some(s)
        } else {
            let cwd = if remote {
                None
            } else {
                crate::os::pid_cwd(self.pid.get())
            };
            let sug = {
                let mut eng = self.engine.borrow_mut();
                crate::crash::guard("suggestion", || eng.suggest(&typed, cwd.as_deref(), remote)).flatten()
            };
            match sug {
                Some(s) if !s.suffix.is_empty() => Some(s.suffix),
                _ => None,
            }
        };
        *self.suffix.borrow_mut() = suffix.clone();

        self.update_plain(&typed);

        if self.dismissed.get() {
            *self.why.borrow_mut() = "dismissed";
            self.hide();
            return;
        }
        if suffix.is_none()
            && self.ans.borrow().is_none()
            && !self.ask.get()
            && self.intent.borrow().is_none()
            && !self.busy.get()
            && self.fail.borrow().is_none()
            && self.calc.borrow().is_none()
            && self.flash.borrow().is_none()
        {
            *self.why.borrow_mut() = "no-suggestion";
            self.hide();
            return;
        }
        self.show();
    }

    fn update_plain(&self, typed: &str) {
        if self.last_line.borrow().as_deref() == Some(typed) {
            return;
        }
        *self.last_line.borrow_mut() = Some(typed.to_string());
        *self.ans.borrow_mut() = None;
        self.ask.set(false);
        *self.intent.borrow_mut() = None;
        *self.fail.borrow_mut() = None;
        *self.calc.borrow_mut() = None;

        let calc_ans = glib::DateTime::now_local()
            .ok()
            .and_then(|dt| calc::answer(typed, dt.to_unix(), dt.utc_offset().as_seconds()));
        if let Some(a) = calc_ans {
            *self.calc.borrow_mut() = Some(a);
            return;
        }

        if let Some(q) = nl::shortcut_request(typed) {
            *self.intent.borrow_mut() = Some(("shortcuts".to_string(), q));
            return;
        }

        let looks = {
            let eng = self.engine.borrow();
            let f = |w: &str| eng.is_command(w);
            self.router.looks_like_request(typed, Some(&f))
        };
        if !looks {
            return;
        }
        match self.router.quick(typed) {
            Some(a) => {
                *self.ans.borrow_mut() = Some(a);
            }
            None => {
                self.ask.set(true);
            }
        }
    }

    fn build_parts(&self) -> Vec<(String, &'static str)> {
        let mut parts: Vec<(String, &'static str)> = Vec::new();
        let sign = take_sign();
        let calc_ans = self.calc.borrow().clone();
        if let Some(a) = calc_ans {
            parts.push((format!("   {}", a.text), "a"));
            if !sign.is_empty() {
                parts.push((format!("   {}  copy", sign), "h"));
            }
        } else {
            if let Some(s) = self.suffix.borrow().clone() {
                if !s.is_empty() {
                    parts.push((s, "g"));
                }
            }
            if self.offer_shown.get() {
                if let Some(o) = self.offer.borrow().clone() {
                    parts.push((format!("   {}", o.hint), "h"));
                }
            }
            if let Some(a) = self.ans.borrow().clone() {
                if sign.is_empty() {
                    parts.push((format!("   {}", a.command), "a"));
                } else {
                    parts.push((format!("   {}  {}", sign, a.command), "a"));
                }
                if !a.note.is_empty() {
                    parts.push((format!(" ({})", a.note), "h"));
                }
            } else if self.ask.get() && self.fail.borrow().is_none() {
                if !sign.is_empty() {
                    parts.push((format!("   {}  look it up", sign), "h"));
                }
            }
            if let Some((name, _q)) = self.intent.borrow().clone() {
                if name == "shortcuts" {
                    parts.push((format!("   {}  show shortcuts", RET), "h"));
                }
            }
            if self.busy.get() {
                parts.push((format!("   {} {}", ELLIPSIS, self.status.borrow()), "a"));
            }
            if let Some(f) = self.fail.borrow().clone() {
                parts.push((format!("   {}", f), "h"));
            }
        }
        if let Some(f) = self.flash.borrow().clone() {
            parts.push((format!("   {}", f), "a"));
        }
        parts
    }

    fn markup_for(&self, parts: &[(String, &'static str)]) -> String {
        let fg = self.fg.borrow().clone();
        let accent = self.accent.borrow().clone();
        let mut out = String::new();
        for (text, cls) in parts {
            let (color, alpha) = match *cls {
                "g" => (fg.as_str(), 45),
                "h" => (fg.as_str(), 30),
                _ => (accent.as_str(), 85),
            };
            let esc = glib::markup_escape_text(text);
            out.push_str(&format!(
                "<span alpha=\"{}%\" foreground=\"{}\">{}</span>",
                alpha, color, esc
            ));
        }
        out
    }

    fn apply_font(&self) {
        let desc = match self.term.font_desc() {
            Some(d) => d,
            None => return,
        };
        let mut fd = desc.clone();
        let scale = self.term.font_scale();
        let size = fd.size();
        if size > 0 && scale != 1.0 {
            fd.set_size(((size as f64) * scale).max(1.0) as i32);
        }
        let key = fd.to_string();
        if self.last_attrs_key.borrow().as_deref() == Some(key.as_str()) {
            return;
        }
        let attrs = pango::AttrList::new();
        attrs.insert(pango::AttrFontDesc::new(&fd));
        self.label.set_attributes(Some(&attrs));
        *self.last_attrs_key.borrow_mut() = Some(key);
    }

    fn show(&self) {
        if self.destroyed.get() || !self.enabled.get() {
            *self.why.borrow_mut() = "disabled";
            return;
        }
        let parts = self.build_parts();
        if parts.is_empty() {
            self.hide();
            return;
        }
        let cw = self.term.char_width();
        let ch = self.term.char_height();
        if cw <= 0 || ch <= 0 {
            *self.why.borrow_mut() = "no-room";
            self.hide();
            return;
        }
        let (col, row) = self.term.cursor_position();
        let cols = self.term.column_count();
        let rows = self.term.row_count();
        let top = crate::term::top_row(&self.term);
        let y_row = row as f64 - top;
        if y_row < 0.0 || y_row >= rows as f64 {
            *self.why.borrow_mut() = "no-room";
            self.hide();
            return;
        }
        let room = cols - col - 1;
        if room < 2 {
            *self.why.borrow_mut() = "no-room";
            self.hide();
            return;
        }
        let parts = cut_parts(parts, room as usize);
        if parts.is_empty() {
            *self.why.borrow_mut() = "no-room";
            self.hide();
            return;
        }
        let markup = self.markup_for(&parts);
        if self.last_markup.borrow().as_deref() != Some(markup.as_str()) {
            self.label.set_markup(&markup);
            *self.last_markup.borrow_mut() = Some(markup);
        }
        self.apply_font();
        let ms = (col * cw) as i32;
        // Same baseline as the terminal: VTE puts the letters in the middle of the cell (cell height
        // scale 1.12); a sign from another font (the Enter sign) makes the line of the label higher.
        let up = {
            let line = self.label.layout();
            let own = line.baseline() as f64 / pango::SCALE as f64;
            let plain = self.label.create_pango_layout(Some("x"));
            plain.set_attributes(self.label.attributes().as_ref());
            let base = plain.baseline() as f64 / pango::SCALE as f64;
            let h = plain.pixel_size().1 as f64;
            (ch as f64 - h) / 2.0 + base - own
        };
        let mt = (y_row * ch as f64 + up).round().max(0.0) as i32;
        if self.last_ms.get() != ms {
            self.label.set_margin_start(ms);
            self.last_ms.set(ms);
        }
        if self.last_mt.get() != mt {
            self.label.set_margin_top(mt);
            self.last_mt.set(mt);
        }
        if !self.label.is_visible() {
            self.label.set_visible(true);
        }
        *self.why.borrow_mut() = "ok";
    }

    fn schedule_refresh(self: &Rc<Self>) {
        if self.destroyed.get() {
            return;
        }
        let weak = Rc::downgrade(self);
        crate::timers::timeout_add_local_once(Duration::from_millis(14), move || {
            if let Some(g) = weak.upgrade() {
                g.refresh();
            }
        });
    }

    pub fn accept_all(self: &Rc<Self>) -> bool {
        let suffix = match self.visible_suffix() {
            Some(s) => s,
            None => return false,
        };
        if suffix.is_empty() || has_control(&suffix) {
            return false;
        }
        self.feed(&suffix);
        self.hide();
        self.schedule_refresh();
        true
    }

    pub fn accept_word(self: &Rc<Self>) -> bool {
        let suffix = match self.visible_suffix() {
            Some(s) => s,
            None => return false,
        };
        let word = {
            let eng = self.engine.borrow();
            eng.next_word(&suffix)
        };
        if word.is_empty() || has_control(&word) {
            return false;
        }
        self.feed(&word);
        self.schedule_refresh();
        true
    }

    /// The shell edits in vi mode: Esc belongs to the shell.
    pub fn set_vi(&self, on: bool) {
        self.vi.set(on);
    }

    pub fn is_vi(&self) -> bool {
        self.vi.get()
    }

    /// True when something on the screen went away. An offer that nobody sees does not take the key.
    pub fn dismiss(&self) -> bool {
        if self.offer.borrow().is_some() {
            let seen = self.label.is_visible();
            *self.offer.borrow_mut() = None;
            self.offer_shown.set(false);
            self.hide();
            return seen;
        }
        if !self.label.is_visible() {
            return false;
        }
        self.dismissed.set(true);
        self.hide();
        true
    }

    pub fn ctrl_enter(self: &Rc<Self>) -> bool {
        if !key_may_use_answer(self.dismissed.get(), self.label.is_visible()) {
            return false;
        }
        let cur_calc = self.calc.borrow().clone();
        if let Some(a) = cur_calc {
            self.label.display().clipboard().set_text(&a.value);
            self.feed("\x15");
            *self.flash.borrow_mut() = Some(format!("copied {}", a.value));
            let weak = Rc::downgrade(self);
            crate::timers::timeout_add_local_once(Duration::from_millis(1500), move || {
                if let Some(g) = weak.upgrade() {
                    *g.flash.borrow_mut() = None;
                    g.refresh();
                }
            });
            self.refresh();
            return true;
        }
        let cur_ans = self.ans.borrow().clone();
        if let Some(a) = cur_ans {
            if !a.command.is_empty() {
                self.feed("\x15");
                self.feed(&a.command);
                return true;
            }
        }
        if self.ask.get() {
            self.start_resolve();
            return true;
        }
        false
    }

    pub fn enter_intent(self: &Rc<Self>) -> bool {
        if !key_may_use_answer(self.dismissed.get(), self.label.is_visible()) {
            return false;
        }
        let typed = self.typed.borrow().clone().unwrap_or_default();
        if typed.starts_with('=') {
            let cur_calc = self.calc.borrow().clone();
            if let Some(a) = cur_calc {
                self.label.display().clipboard().set_text(&a.value);
                self.feed("\x15");
                *self.flash.borrow_mut() = Some(format!("copied {}", a.value));
                let weak = Rc::downgrade(self);
                crate::timers::timeout_add_local_once(Duration::from_millis(1500), move || {
                    if let Some(g) = weak.upgrade() {
                        *g.flash.borrow_mut() = None;
                        g.refresh();
                    }
                });
                self.refresh();
                return true;
            }
        }
        let pair = self.intent.borrow().clone();
        if let Some((name, query)) = pair {
            if name == "shortcuts" {
                self.feed("\x15");
                if let Some(cb) = self.intent_cb.borrow().as_ref() {
                    cb(&name, &query);
                }
                return true;
            }
        }
        false
    }

    fn start_resolve(self: &Rc<Self>) {
        if self.busy.get() {
            return;
        }
        let line = match self.typed.borrow().clone() {
            Some(t) => t,
            None => return,
        };
        if line.is_empty() {
            return;
        }
        self.busy.set(true);
        *self.status.borrow_mut() = "looking".to_string();
        *self.fail.borrow_mut() = None;
        self.show();

        let (tx, rx) = std::sync::mpsc::channel::<Option<nl::Answer>>();
        let line_c = line.clone();
        let spawned = std::thread::Builder::new()
            .name("vaanam-nl".to_string())
            .spawn(move || {
                let router = nl::Router::new();
                let ans = router.resolve(&line_c);
                let _ = tx.send(ans);
            });
        if spawned.is_err() {
            self.busy.set(false);
            *self.status.borrow_mut() = String::new();
            *self.fail.borrow_mut() = Some("no command found".to_string());
            self.arm_fail_clear();
            self.show();
            return;
        }

        let weak = Rc::downgrade(self);
        let start = std::time::Instant::now();
        crate::timers::timeout_add_local(Duration::from_millis(100), move || {
            let g = match weak.upgrade() {
                Some(g) => g,
                None => return glib::ControlFlow::Break,
            };
            if g.destroyed.get() {
                return glib::ControlFlow::Break;
            }
            match rx.try_recv() {
                Ok(ans) => {
                    g.finish_resolve(&line, ans);
                    glib::ControlFlow::Break
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    if start.elapsed() > Duration::from_secs(12) {
                        g.finish_resolve(&line, None);
                        glib::ControlFlow::Break
                    } else {
                        glib::ControlFlow::Continue
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    g.finish_resolve(&line, None);
                    glib::ControlFlow::Break
                }
            }
        });
    }

    fn finish_resolve(self: &Rc<Self>, line: &str, ans: Option<nl::Answer>) {
        self.busy.set(false);
        *self.status.borrow_mut() = String::new();
        let cur = self.typed.borrow().clone().unwrap_or_default();
        if cur != line {
            self.refresh();
            return;
        }
        match ans {
            Some(a) if !a.command.is_empty() => {
                *self.ans.borrow_mut() = Some(a);
                self.ask.set(false);
                *self.fail.borrow_mut() = None;
            }
            _ => {
                *self.fail.borrow_mut() = Some("no command found".to_string());
                self.arm_fail_clear();
            }
        }
        self.refresh();
    }

    fn arm_fail_clear(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        crate::timers::timeout_add_local_once(Duration::from_secs(2), move || {
            if let Some(g) = weak.upgrade() {
                if g.fail.borrow().is_some() {
                    *g.fail.borrow_mut() = None;
                    g.refresh();
                }
            }
        });
    }

    pub fn note_enter(&self) {
        let line = self.typed.borrow().clone().unwrap_or_default();
        let line = line.trim().to_string();
        if !line.is_empty() {
            let remote = self.remote.get();
            let cwd = if remote {
                None
            } else {
                crate::os::pid_cwd(self.pid.get())
            };
            let mut eng = self.engine.borrow_mut();
            eng.remember(&line, cwd.as_deref());
        }
        *self.offer.borrow_mut() = None;
        self.offer_shown.set(false);
        *self.prompt.borrow_mut() = None;
        self.last_fg_check.set(None);
        self.started_at.set(Some(std::time::Instant::now()));
        self.keyed.set(false);
        self.cap_tries.set(0);
        *self.last_before.borrow_mut() = None;
        *self.keys_before.borrow_mut() = Some(String::new());
        *self.typed.borrow_mut() = None;
        *self.suffix.borrow_mut() = None;
        *self.ans.borrow_mut() = None;
        self.ask.set(false);
        *self.intent.borrow_mut() = None;
        *self.last_line.borrow_mut() = None;
        self.busy.set(false);
        *self.status.borrow_mut() = String::new();
        *self.fail.borrow_mut() = None;
        *self.calc.borrow_mut() = None;
        *self.flash.borrow_mut() = None;
        self.dismissed.set(false);
        self.hide();
    }

    /// Called by the terminal signal glue: capture the prompt on the first
    /// change after start / Enter, then refresh.
    pub fn on_change(self: &Rc<Self>) {
        if self.destroyed.get() || !self.enabled.get() {
            return;
        }
        if self.prompt.borrow().is_none() {
            self.capture();
        }
        self.refresh();
        if self.prompt.borrow().is_none() {
            self.schedule_capture_retry();
        }
    }

    fn schedule_capture_retry(self: &Rc<Self>) {
        if self.capture_retry_pending.get() {
            return;
        }
        self.capture_retry_pending.set(true);
        let weak = Rc::downgrade(self);
        crate::timers::timeout_add_local_once(Duration::from_millis(400), move || {
            if let Some(g) = weak.upgrade() {
                g.capture_retry_pending.set(false);
                if g.destroyed.get() || !g.enabled.get() {
                    return;
                }
                if g.prompt.borrow().is_none() {
                    g.capture();
                    g.refresh();
                    if g.prompt.borrow().is_none() {
                        let within = match g.started_at.get() {
                            Some(t) => t.elapsed() <= Duration::from_secs(30),
                            None => false,
                        };
                        if within {
                            g.schedule_capture_retry();
                        }
                    }
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wide_ranges() {
        assert!(!is_wide('a'));
        assert!(!is_wide('$'));
        assert!(is_wide('\u{1100}'));
        assert!(is_wide('\u{65e5}'));
        assert!(is_wide('\u{ac00}'));
        assert!(is_wide('\u{ff21}'));
        assert!(is_wide('\u{1f642}'));
        assert!(!is_wide('\u{00e9}'));
    }

    #[test]
    fn split_row_pads_and_rejects() {
        let (b, a) = split_row("abc", 5).expect("split");
        assert_eq!(b, "abc  ");
        assert_eq!(a, "");
        let (b, a) = split_row("abcdef", 3).expect("split");
        assert_eq!(b, "abc");
        assert_eq!(a, "def");
        assert!(split_row("a\tb", 1).is_none());
        assert!(split_row("a\nb", 1).is_none());
        assert_eq!(
            split_row("\u{65e5}x", 2),
            Some(("\u{65e5}".to_string(), "x".to_string()))
        );
        let (b, a) = split_row("abc\n", 2).expect("split");
        assert_eq!(b, "ab");
        assert_eq!(a, "c");
    }

    #[test]
    fn prompt_rules() {
        assert!(prompt_ok("user@host:~$ ", ""));
        assert!(prompt_ok("$ ", ""));
        assert!(prompt_ok("lambda \u{03bb} ", ""));
        assert!(!prompt_ok("$ ", "ls"));
        assert!(!prompt_ok("", ""));
        assert!(!prompt_ok("   ", ""));
        assert!(!prompt_ok("user@host:~ ", ""));
        let long = format!("{}$ ", "x".repeat(250));
        assert!(!prompt_ok(&long, ""));
    }

    #[test]
    fn typed_ahead_rules() {
        assert_eq!(
            typed_ahead_prompt("ecyou@home:~$ ec", "", "ec").as_deref(),
            Some("ecyou@home:~$ ")
        );
        assert_eq!(
            typed_ahead_prompt("<user>@<host> ~ % echo vaa", "", "echo vaa").as_deref(),
            Some("<user>@<host> ~ % ")
        );
        assert_eq!(typed_ahead_prompt("user@host:~$ ec", "", "ecx"), None);
        assert_eq!(typed_ahead_prompt("user@host:~$ ec", "", ""), None);
        assert_eq!(typed_ahead_prompt("user@host:~$ ec", "x", "ec"), None);
        assert_eq!(typed_ahead_prompt("ec", "", "ec"), None);
    }

    #[test]
    fn cut_suffix_rules() {
        assert_eq!(cut_suffix("status", 10).as_deref(), Some("status"));
        assert_eq!(cut_suffix("abcdefgh", 5).as_deref(), Some("abcd\u{2026}"));
        assert_eq!(cut_suffix("ab", 2).as_deref(), Some("ab"));
        assert!(cut_suffix("abc", 1).is_none());
        assert!(cut_suffix("abc", 0).is_none());
    }

    #[test]
    fn has_control_edges() {
        assert!(!has_control(""));
        assert!(!has_control("abc"));
        assert!(!has_control("\u{00E9}"));
        assert!(!has_control("\u{65E5}"));
        assert!(!has_control("\u{1F642}"));
        assert!(!has_control("e\u{0301}"));
        assert!(has_control("\n"));
        assert!(has_control("\t"));
        assert!(has_control("\r"));
        assert!(has_control("\u{001B}"));
        assert!(has_control("\u{007F}"));
        assert!(has_control("\u{0000}"));
        assert!(has_control("a\u{007F}b"));
    }

    #[test]
    fn escape_row_text_edges() {
        assert_eq!(escape_row_text(""), "");
        assert_eq!(escape_row_text("abc"), "abc");
        assert_eq!(escape_row_text("a b"), "a b");
        assert_eq!(escape_row_text("\n"), "\\u{000A}");
        assert_eq!(escape_row_text("\t"), "\\u{0009}");
        assert_eq!(escape_row_text("\u{007F}"), "\\u{007F}");
        assert_eq!(escape_row_text("\u{00E9}"), "\\u{00E9}");
        assert_eq!(escape_row_text("\u{65E5}"), "\\u{65E5}");
        assert_eq!(escape_row_text("\u{1F642}"), "\\u{1F642}");
        assert_eq!(escape_row_text("e\u{0301}"), "e\\u{0301}");
        let exact = "a".repeat(120);
        assert_eq!(escape_row_text(&exact), exact);
        let long = "a".repeat(130);
        assert_eq!(escape_row_text(&long), "a".repeat(120));
        let mixed = format!("{}\u{00E9}b", "a".repeat(119));
        assert_eq!(
            escape_row_text(&mixed),
            format!("{}\\u{{00E9}}", "a".repeat(119))
        );
    }

    #[test]
    fn is_wide_boundaries() {
        assert!(!is_wide('\u{10FF}'));
        assert!(is_wide('\u{1100}'));
        assert!(is_wide('\u{115F}'));
        assert!(!is_wide('\u{1160}'));
        assert!(!is_wide('\u{2E7F}'));
        assert!(is_wide('\u{2E80}'));
        assert!(is_wide('\u{A4CF}'));
        assert!(!is_wide('\u{A4D0}'));
        assert!(!is_wide('\u{ABFF}'));
        assert!(is_wide('\u{AC00}'));
        assert!(is_wide('\u{D7A3}'));
        assert!(!is_wide('\u{D7A4}'));
        assert!(!is_wide('\u{F8FF}'));
        assert!(is_wide('\u{F900}'));
        assert!(is_wide('\u{FAFF}'));
        assert!(!is_wide('\u{FB00}'));
        assert!(!is_wide('\u{FE2F}'));
        assert!(is_wide('\u{FE30}'));
        assert!(is_wide('\u{FE4F}'));
        assert!(!is_wide('\u{FE50}'));
        assert!(!is_wide('\u{FEFF}'));
        assert!(is_wide('\u{FF00}'));
        assert!(is_wide('\u{FF60}'));
        assert!(!is_wide('\u{FF61}'));
        assert!(!is_wide('\u{FFDF}'));
        assert!(is_wide('\u{FFE0}'));
        assert!(is_wide('\u{FFE6}'));
        assert!(!is_wide('\u{FFE7}'));
        assert!(is_wide('\u{1F300}'));
        assert!(is_wide('\u{1FAFF}'));
        assert!(!is_wide('\u{1FB00}'));
        assert!(is_wide('\u{20000}'));
        assert!(is_wide('\u{3FFFD}'));
        assert!(!is_wide('\u{3FFFE}'));
        assert!(!is_wide('\u{0B85}'));
        assert!(!is_wide('\u{0301}'));
    }

    #[test]
    fn split_row_edges() {
        assert_eq!(split_row("", 0), Some((String::new(), String::new())));
        assert_eq!(split_row("", 3), Some(("   ".to_string(), String::new())));
        assert_eq!(split_row("abc", 0), Some((String::new(), "abc".to_string())));
        assert_eq!(split_row("abc", 3), Some(("abc".to_string(), String::new())));
        assert_eq!(split_row("abc", 4), Some(("abc ".to_string(), String::new())));
        assert_eq!(
            split_row("\u{00E9}x", 1),
            Some(("\u{00E9}".to_string(), "x".to_string()))
        );
        assert_eq!(
            split_row("\u{0B85}x", 1),
            Some(("\u{0B85}".to_string(), "x".to_string()))
        );
        assert_eq!(
            split_row("e\u{0301}x", 2),
            Some(("e\u{0301}".to_string(), "x".to_string()))
        );
        assert_eq!(
            split_row("\u{1F642}x", 2),
            Some(("\u{1F642}".to_string(), "x".to_string()))
        );
        assert_eq!(
            split_row("abc\n", 2),
            Some(("ab".to_string(), "c".to_string()))
        );
        assert_eq!(
            split_row("abc\r\n", 2),
            Some(("ab".to_string(), "c".to_string()))
        );
        assert_eq!(split_row("abc\n\r", 2), None);
        assert_eq!(split_row("abc\n\n", 2), None);
        assert_eq!(split_row("a\tb", 1), None);
        assert_eq!(split_row("a\nb", 1), None);
    }

    #[test]
    fn split_row_middle_cr() {
        assert_eq!(split_row("a\rb", 1), None);
    }

    #[test]
    fn prompt_ok_edges() {
        for c in PROMPT_CHARS {
            let s = format!("{} ", c);
            assert!(prompt_ok(&s, ""), "prompt char {:?}", c);
        }
        assert!(prompt_ok("$", ""));
        assert!(prompt_ok("$ ", ""));
        assert!(prompt_ok("$   ", ""));
        assert!(prompt_ok(" $", ""));
        assert!(prompt_ok("  $  ", ""));
        assert!(prompt_ok("x$", ""));
        assert!(prompt_ok("x$ ", ""));
        assert!(!prompt_ok("$ x", ""));
        assert!(!prompt_ok("x$  y", ""));
        assert!(prompt_ok("$ ", " "));
        assert!(prompt_ok("$ ", "\t"));
        assert!(prompt_ok("$ ", "\n"));
        assert!(!prompt_ok("$ ", "x"));
        assert!(!prompt_ok("", ""));
        assert!(!prompt_ok("   ", ""));
        assert!(!prompt_ok("$ ", "   x"));
        let max_ok = format!("{}$", "x".repeat(199));
        assert_eq!(max_ok.chars().count(), 200);
        assert!(prompt_ok(&max_ok, ""));
        let too_long = format!("{}$", "x".repeat(200));
        assert_eq!(too_long.chars().count(), 201);
        assert!(!prompt_ok(&too_long, ""));
        let max_with_space = format!("{}$ ", "x".repeat(198));
        assert_eq!(max_with_space.chars().count(), 200);
        assert!(prompt_ok(&max_with_space, ""));
        let too_long_with_space = format!("{}$ ", "x".repeat(199));
        assert_eq!(too_long_with_space.chars().count(), 201);
        assert!(!prompt_ok(&too_long_with_space, ""));
        assert!(prompt_ok("$\n", ""));
        assert!(prompt_ok("$\t", ""));
        assert!(prompt_ok("\u{03BB} ", ""));
        assert!(prompt_ok("\u{03BB}", ""));
        assert!(!prompt_ok("\u{03BB} x", ""));
        assert!(!prompt_ok("\u{1F642}", ""));
        assert!(!prompt_ok("$\u{0301}", ""));
    }

    #[test]
    fn typed_ahead_prompt_edges() {
        assert_eq!(typed_ahead_prompt("user@host:~$ ec", "", ""), None);
        assert_eq!(typed_ahead_prompt("user@host:~$ ec", "x", "ec"), None);
        assert_eq!(typed_ahead_prompt("user@host:~$ ec", " ", "ec").as_deref(), Some("user@host:~$ "));
        assert_eq!(typed_ahead_prompt("user@host:~$ ec", "\t", "ec").as_deref(), Some("user@host:~$ "));
        assert_eq!(typed_ahead_prompt("user@host:~$ ec", "\n", "ec").as_deref(), Some("user@host:~$ "));
        assert_eq!(typed_ahead_prompt("user@host:~$ ec", "", "ecx"), None);
        assert_eq!(typed_ahead_prompt("user@host:~$ ec", "", "c"), None);
        assert_eq!(typed_ahead_prompt("user@host:~$ ec", "", "ec "), None);
        assert_eq!(typed_ahead_prompt("ec", "", "ec"), None);
        assert_eq!(typed_ahead_prompt("$ ec", "", "ec").as_deref(), Some("$ "));
        assert_eq!(typed_ahead_prompt("\u{03BB} ec", "", "ec").as_deref(), Some("\u{03BB} "));
        assert_eq!(
            typed_ahead_prompt("user@host:~$ \u{00E9}", "", "\u{00E9}").as_deref(),
            Some("user@host:~$ ")
        );
        assert_eq!(
            typed_ahead_prompt("user@host:~$ e\u{0301}", "", "e\u{0301}").as_deref(),
            Some("user@host:~$ ")
        );
        assert_eq!(typed_ahead_prompt("user@host:~$ ec", "", "ec").as_deref(), Some("user@host:~$ "));
        assert_eq!(typed_ahead_prompt("user@host:~$ ec", "", "ec").as_deref(), Some("user@host:~$ "));
    }

    #[test]
    fn cut_suffix_edges() {
        assert_eq!(cut_suffix("", 2).as_deref(), Some(""));
        assert!(cut_suffix("", 1).is_none());
        assert!(cut_suffix("", 0).is_none());
        assert_eq!(cut_suffix("a", 2).as_deref(), Some("a"));
        assert_eq!(cut_suffix("ab", 2).as_deref(), Some("ab"));
        assert_eq!(cut_suffix("abc", 2).as_deref(), Some("a\u{2026}"));
        assert_eq!(cut_suffix("abc", 3).as_deref(), Some("abc"));
        assert_eq!(cut_suffix("abcd", 3).as_deref(), Some("ab\u{2026}"));
        assert_eq!(cut_suffix("\u{65E5}\u{672C}\u{8A9E}", 3).as_deref(), Some("\u{65E5}\u{672C}\u{8A9E}"));
        assert_eq!(cut_suffix("\u{65E5}\u{672C}\u{8A9E}", 2).as_deref(), Some("\u{65E5}\u{2026}"));
        assert_eq!(cut_suffix("\u{1F642}\u{1F642}", 2).as_deref(), Some("\u{1F642}\u{1F642}"));
        assert_eq!(cut_suffix("e\u{0301}x", 2).as_deref(), Some("e\u{2026}"));
        assert_eq!(cut_suffix("e\u{0301}x", 3).as_deref(), Some("e\u{0301}x"));
        assert_eq!(cut_suffix("abc", usize::MAX).as_deref(), Some("abc"));
        assert_eq!(cut_suffix("a\u{2026}", 2).as_deref(), Some("a\u{2026}"));
        assert_eq!(cut_suffix("abc", 2).as_deref(), Some("a\u{2026}"));
    }

    // cut_suffix counts UTF-16 units but cuts by chars
    #[test]
    fn cut_suffix_room_is_chars() {
        let out = cut_suffix("\u{1F642}\u{1F642}", 2).expect("fits");
        assert_eq!(out.chars().count(), 2);
        assert_eq!(out, "\u{1F642}\u{1F642}");
        let out = cut_suffix("\u{1F642}\u{1F642}\u{1F642}", 2).expect("cut");
        assert_eq!(out.chars().count(), 2);
        assert!(out.ends_with(ELLIPSIS));
    }

    #[test]
    fn offer_prefix_rule() {
        let cmd = "git status";
        assert!(cmd.starts_with(""));
        assert!(cmd.starts_with("git"));
        assert!(cmd.starts_with("git "));
        assert!(cmd.starts_with("git s"));
        assert!(!cmd.starts_with("git x"));
        assert!(!cmd.starts_with("git status "));
        let typed = "git s";
        assert_eq!(&cmd[typed.len()..], "tatus");
    }

    #[test]
    fn cut_parts_edges() {
        assert!(cut_parts(Vec::new(), 0).is_empty());
        assert!(cut_parts(Vec::new(), 5).is_empty());
        let unchanged = vec![("ab".to_string(), "g"), ("cd".to_string(), "a")];
        assert_eq!(cut_parts(unchanged.clone(), 4), unchanged);
        assert!(cut_parts(vec![("abc".to_string(), "g")], 0).is_empty());
        assert_eq!(
            cut_parts(vec![("abc".to_string(), "g")], 1),
            vec![("\u{2026}".to_string(), "g")]
        );
        assert_eq!(
            cut_parts(vec![("abc".to_string(), "g")], 2),
            vec![("a\u{2026}".to_string(), "g")]
        );
        assert_eq!(
            cut_parts(vec![("ab".to_string(), "g"), ("cd".to_string(), "a")], 3),
            vec![("ab".to_string(), "g"), ("\u{2026}".to_string(), "a")]
        );
        assert_eq!(
            cut_parts(vec![("ab".to_string(), "g"), ("cd".to_string(), "a")], 2),
            vec![("ab".to_string(), "g")]
        );
        assert_eq!(
            cut_parts(vec![("ab".to_string(), "g"), ("cd".to_string(), "a")], 1),
            vec![("\u{2026}".to_string(), "g")]
        );
        assert_eq!(
            cut_parts(
                vec![
                    ("a".to_string(), "g"),
                    ("bc".to_string(), "a"),
                    ("d".to_string(), "h")
                ],
                3
            ),
            vec![("a".to_string(), "g"), ("bc".to_string(), "a")]
        );
        assert_eq!(
            cut_parts(vec![("\u{65E5}\u{672C}\u{8A9E}".to_string(), "g")], 2),
            vec![("\u{2026}".to_string(), "g")]
        );
        assert_eq!(
            cut_parts(vec![("\u{65E5}\u{672C}\u{8A9E}".to_string(), "g")], 1),
            vec![("\u{2026}".to_string(), "g")]
        );
        assert_eq!(
            cut_parts(vec![("\u{65E5}\u{672C}\u{8A9E}".to_string(), "g")], 3),
            vec![("\u{65E5}\u{2026}".to_string(), "g")]
        );
        assert_eq!(
            cut_parts(vec![("".to_string(), "g"), ("abc".to_string(), "a")], 2),
            vec![("".to_string(), "g"), ("a\u{2026}".to_string(), "a")]
        );
    }

    #[test]
    fn cell_width_counts_wide_as_two() {
        assert_eq!(cell_width('a'), 1);
        assert_eq!(cell_width('$'), 1);
        assert_eq!(cell_width('\u{65e5}'), 2);
        assert_eq!(cell_width('\u{1F642}'), 2);
        assert_eq!(text_width("abc"), 3);
        assert_eq!(text_width("\u{65e5}\u{672C}\u{8A9E}"), 6);
        assert_eq!(text_width("a\u{65e5}b"), 4);
    }

    #[test]
    fn split_row_wide_prompt() {
        let row = "user@host:~/日本語$ ec";
        let (b, a) = split_row(row, 22).expect("split");
        assert_eq!(b, row);
        assert_eq!(a, "");
        let (b, a) = split_row(row, 20).expect("split");
        assert_eq!(b, "user@host:~/日本語$ ");
        assert_eq!(a, "ec");
        let (b, a) = split_row("🙂x", 2).expect("split");
        assert_eq!(b, "🙂");
        assert_eq!(a, "x");
    }

    #[test]
    fn cut_parts_counts_cells() {
        let out = cut_parts(vec![("日本語.txt".to_string(), "g")], 6);
        let shown: String = out.iter().map(|(t, _)| t.as_str()).collect();
        assert!(text_width(&shown) <= 6);
        assert!(shown.ends_with(ELLIPSIS));
        let out = cut_parts(vec![("日本語".to_string(), "g")], 6);
        assert_eq!(out, vec![("日本語".to_string(), "g")]);
        let out = cut_parts(vec![("日本語".to_string(), "g")], 3);
        assert_eq!(out, vec![("日…".to_string(), "g")]);
        assert!(text_width("日…") <= 3);
    }

    #[test]
    fn key_may_use_answer_after_escape() {
        assert!(key_may_use_answer(false, true));
        assert!(!key_may_use_answer(true, true));
        assert!(!key_may_use_answer(false, false));
        assert!(!key_may_use_answer(true, false));
    }

    #[test]
    fn empty_line_choice_keeps_flash() {
        assert_eq!(empty_line_choice(true, false), "flash");
        assert_eq!(empty_line_choice(true, true), "flash");
        assert_eq!(empty_line_choice(false, true), "offer");
        assert_eq!(empty_line_choice(false, false), "empty");
    }
}
