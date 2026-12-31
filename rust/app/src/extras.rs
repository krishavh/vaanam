//! extras.rs: glue between the window and the new views (settings, letter labels,
//! completion list, postcard, sticky command).
//! Part of the window: works on the `State` of main.rs.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use vte4::prelude::*;

use crate::complete;
use crate::grab;
use crate::popview;
use crate::postcard;
use crate::settings;
use crate::sticky;
use crate::term::Term;
use crate::views;
use crate::{active_term, config_dir_path, toast, State};

/// What belongs to the window, not to one terminal.
pub struct Extras {
    pub pop: Rc<popview::PopList>,
    pub grab: Rc<popview::GrabLayer>,
    grab_term: RefCell<Option<Rc<Term>>>,
    pop_term: RefCell<Option<Rc<Term>>>,
    pop_replace: Cell<usize>,
    pop_gen: Cell<u64>,
    wired: Cell<bool>,
    postcard_risky_at: Cell<Option<i64>>,
}

impl Extras {
    pub fn new() -> Rc<Self> {
        Rc::new(Extras {
            pop: popview::PopList::new(),
            grab: popview::GrabLayer::new(),
            grab_term: RefCell::new(None),
            pop_term: RefCell::new(None),
            pop_replace: Cell::new(0),
            pop_gen: Cell::new(0),
            wired: Cell::new(false),
            postcard_risky_at: Cell::new(None),
        })
    }
}

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub(crate) fn cut_chars(text: &str, max: usize) -> String {
    let mut out = String::new();
    for (i, ch) in text.chars().enumerate() {
        if i >= max {
            break;
        }
        out.push(ch);
    }
    out
}

pub(crate) fn last_chars(text: &str, n: usize) -> String {
    let mut chars: Vec<char> = text.chars().collect();
    if chars.len() <= n {
        return text.to_string();
    }
    let start = chars.len() - n;
    chars.drain(..start);
    chars.into_iter().collect()
}

/// Escape plain text so an HTML parser keeps it as text, and keep line ends.
fn escape_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\n' => out.push_str("<br>"),
            _ => out.push(ch),
        }
    }
    out
}

/// True when a shell word has no unquoted metacharacter.
fn is_safe_word(s: &str) -> bool {
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;
    for ch in s.chars() {
        if escaped {
            escaped = false;
            continue;
        }
        if in_single {
            if ch == '\'' {
                in_single = false;
            }
            continue;
        }
        if in_double {
            if ch == '"' {
                in_double = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '$' || ch == '`' {
                return false;
            }
            continue;
        }
        match ch {
            '\\' => escaped = true,
            '\'' => in_single = true,
            '"' => in_double = true,
            '&' | '?' | ';' | '$' | '`' | '(' | ')' | '|' | '<' | '>' | '*' | '[' | ']' | '{'
            | '}' | '~' | '#' | '!' | '\n' | ' ' | '\t' => return false,
            _ => {}
        }
    }
    !in_single && !in_double && !escaped
}

/// Wrap text in single quotes, escaping a quote as `'\''`.
fn single_quote(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('\'');
    for ch in text.chars() {
        if ch == '\'' {
            out.push_str("'\\''");
        } else {
            out.push(ch);
        }
    }
    out.push('\'');
    out
}

/// One shell word that the shell reads back as `text`.
fn shell_word(text: &str) -> String {
    if let Some(q) = complete::quote_word(text) {
        if is_safe_word(&q) {
            return q;
        }
    }
    single_quote(text)
}

/// One shell word for a path: a leading `~/` stays outside the quotes so the shell
/// expands the home folder. A tilde anywhere else is quoted like any other text.
fn shell_path_word(text: &str) -> String {
    if text == "~" {
        return "~".to_string();
    }
    if let Some(rest) = text.strip_prefix("~/") {
        if rest.is_empty() {
            return "~/".to_string();
        }
        if is_safe_word(rest) {
            return format!("~/{}", rest);
        }
        return format!("~/{}", shell_word(rest));
    }
    shell_word(text)
}

fn hex_rgb_f64(hex: &str) -> [f64; 3] {
    let h = hex.trim().trim_start_matches('#');
    if h.len() != 6 {
        return [0.0, 0.0, 0.0];
    }
    let r = u8::from_str_radix(&h[0..2], 16).unwrap_or(0) as f64 / 255.0;
    let g = u8::from_str_radix(&h[2..4], 16).unwrap_or(0) as f64 / 255.0;
    let b = u8::from_str_radix(&h[4..6], 16).unwrap_or(0) as f64 / 255.0;
    [r, g, b]
}

fn font_px(cfg: &crate::config::Config) -> f64 {
    let base = cfg
        .font
        .split_whitespace()
        .last()
        .and_then(|s| s.parse::<f64>().ok())
        .unwrap_or(13.0);
    (base * cfg.font_scale).max(6.0)
}

fn config_json_path() -> std::path::PathBuf {
    config_dir_path().join("config.json")
}

fn read_config_json() -> Result<serde_json::Value, String> {
    let path = config_json_path();
    if !path.exists() {
        return Ok(serde_json::json!({}));
    }
    let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
    serde_json::from_str(&text).map_err(|e| e.to_string())
}

fn sky_label(name: &str) -> String {
    let mut chars = name.chars();
    match chars.next() {
        Some(c) => {
            let mut s = String::new();
            s.extend(c.to_uppercase());
            s.push_str(chars.as_str());
            s
        }
        None => String::new(),
    }
}

fn monospace_families(window: &gtk4::ApplicationWindow) -> Vec<String> {
    let ctx = window.pango_context();
    let mut fonts: Vec<String> = ctx
        .list_families()
        .into_iter()
        .filter(|f| f.is_monospace())
        .map(|f| f.name().to_string())
        .collect();
    fonts.sort();
    fonts.dedup();
    fonts
}

// ---- settings -----------------------------------------------------------

pub fn wire_settings(state: &Rc<RefCell<State>>) {
    let extras = state.borrow().extras.clone();
    if extras.wired.get() {
        return;
    }
    extras.wired.set(true);

    let sv = state.borrow().settings.clone();
    {
        let weak = Rc::downgrade(state);
        sv.connect_change(move |key, value| {
 crate::crash::guard("change", || {
            if let Some(st) = weak.upgrade() {
                on_settings_change(&st, key, value);
            }
        });
});
    }
    {
        let weak = Rc::downgrade(state);
        sv.connect_closed(move || {
 crate::crash::guard("closed", || {
            crate::userkeysglue::settings_closed();
            crate::profview::clear();
            crate::wsglue::forget();
            if let Some(st) = weak.upgrade() {
                crate::focus_focus_terminal(&st);
            }
        });
});
    }
    {
        let weak = Rc::downgrade(state);
        extras.pop.connect_take(move |cand| {
 crate::crash::guard("take", || {
            if let Some(st) = weak.upgrade() {
                take_completion(&st, cand);
            }
        });
});
    }
}

fn on_settings_change(state: &Rc<RefCell<State>>, key: &str, value: serde_json::Value) {
    if crate::profglue::change(state, key, &value) {
        return;
    }
    if crate::wsglue::change(state, key, &value) {
        return;
    }
    if key.starts_with("@key:") {
        crate::userkeysglue::settings_ask(state, key, value.as_str().unwrap_or(""));
        return;
    }
    if key == "@open-file" {
        let path = config_json_path();
        if !path.exists() {
            let _ = std::fs::write(&path, "{}\n");
        }
        let s = path.to_string_lossy().to_string();
        crate::action_open_link_path(state, &s);
        return;
    }
    if key == "theme" {
        if let Some(name) = value.as_str() {
            crate::set_theme_by_name(state, name);
        }
        return;
    }
    match settings::write_key(&config_dir_path(), key, value) {
        Ok(()) => {
            crate::reload::reload_config(state);
        }
        Err(msg) => {
            toast(state, &msg, 3000);
        }
    }
}

pub fn toggle_settings(state: &Rc<RefCell<State>>) {
    let sv = state.borrow().settings.clone();
    if sv.is_open() {
        sv.close();
        crate::focus_focus_terminal(state);
        return;
    }
    let root = match read_config_json() {
        Ok(v) => v,
        Err(_) => {
            toast(state, "CONFIG NOT VALID", 3000);
            return;
        }
    };
    let skies: Vec<(String, String)> = crate::themes::choices()
        .into_iter()
        .map(|name| (name.to_string(), sky_label(name)))
        .collect();
    let window = state.borrow().window.clone();
    let fonts = monospace_families(&window);
    let (w, h) = {
        let s = state.borrow();
        (s.window.width(), s.window.height())
    };
    let accent = state.borrow().theme.accent.to_string();
    sv.set_accent(&accent);
    sv.set_lists(crate::profglue::schemes());
    sv.open(root, skies, fonts, w, h);
}

pub fn settings_changed_on_disk(state: &Rc<RefCell<State>>) {
    let sv = state.borrow().settings.clone();
    if !sv.is_open() {
        return;
    }
    if let Ok(root) = read_config_json() {
        sv.refresh(root);
    }
}

pub fn settings_line(state: &Rc<RefCell<State>>) -> String {
    let sv = state.borrow().settings.clone();
    sv.state_line()
}

// ---- letter labels ------------------------------------------------------

fn detach_grab(state: &Rc<RefCell<State>>) {
    let extras = state.borrow().extras.clone();
    let grab = extras.grab.clone();
    grab.hide();
    let old = extras.grab_term.borrow_mut().take();
    if let Some(term) = old {
        term.root().remove_overlay(grab.widget());
    }
}

fn close_grab(state: &Rc<RefCell<State>>) {
    detach_grab(state);
}

pub fn grab_start(state: &Rc<RefCell<State>>) {
    let term = match active_term(state) {
        Some(t) => t,
        None => {
            toast(state, "NOTHING TO PICK ON THE SCREEN", 2500);
            return;
        }
    };
    let t = term.widget();
    let top = crate::term::top_row(t);
    let rows = t.row_count();
    let cols = t.column_count();
    let mut lines: Vec<String> = Vec::with_capacity(rows.max(0) as usize);
    for r in 0..rows {
        let row = top.floor() as i64 + r as i64;
        let (text, _) = t.text_range_format(vte4::Format::Text, row, 0, row, cols);
        lines.push(text.map(|s| s.to_string()).unwrap_or_default());
    }
    let refs: Vec<&str> = lines.iter().map(|s| s.as_str()).collect();
    let hits = grab::find(&refs);
    if hits.is_empty() {
        toast(state, "NOTHING TO PICK ON THE SCREEN", 2500);
        return;
    }
    let labels = grab::labels(&hits);
    let cw = t.char_width() as f64;
    let ch = t.char_height() as f64;
    let top_px = -(top - top.floor()) * ch;
    let accent = state.borrow().theme.accent.to_string();
    let extras = state.borrow().extras.clone();
    let grab = extras.grab.clone();
    detach_grab(state);
    grab.set_accent(&accent);
    grab.widget().set_halign(gtk4::Align::Fill);
    grab.widget().set_valign(gtk4::Align::Fill);
    grab.widget().set_hexpand(true);
    grab.widget().set_vexpand(true);
    term.root().add_overlay(grab.widget());
    grab.show(hits, labels, cw, ch, 0.0, top_px);
    *extras.grab_term.borrow_mut() = Some(term);
}

/// The full path of a text from the screen: `~`, a path from the working folder, `file.rs:12`.
pub(crate) fn full_path(text: &str, cwd: &str, home: &str) -> String {
    let mut p = text;
    while let Some((head, tail)) = p.rsplit_once(':') {
        if head.is_empty() || !tail.chars().all(|c| c.is_ascii_digit()) {
            break;
        }
        p = head;
    }
    let p = crate::flow::expand_home(p, home);
    if p.starts_with('/') || cwd.is_empty() {
        p
    } else {
        format!("{}/{}", cwd.trim_end_matches('/'), p.trim_start_matches("./"))
    }
}

fn copy_text(state: &Rc<RefCell<State>>, text: &str) {
    if let Some(display) = gdk::Display::default() {
        display.clipboard().set_text(text);
    }
    toast(state, &format!("COPIED  \u{00b7}  {}", cut_chars(text, 40)), 2000);
}

fn grab_activate(state: &Rc<RefCell<State>>, i: usize) {
    let extras = state.borrow().extras.clone();
    let grab = extras.grab.clone();
    let hit = match grab.hit(i) {
        Some(h) => h,
        None => {
            close_grab(state);
            return;
        }
    };
    close_grab(state);
    match hit.kind {
        grab::Kind::Path => {
            if let Some(term) = active_term(state) {
                if crate::remoteglue::refuse_far(state, &term) {
                    return;
                }
            }
            let home = std::env::var("HOME").unwrap_or_default();
            let cwd = active_term(state).and_then(|t| t.cwd()).unwrap_or_default();
            views::peek_path(state, &full_path(&hit.text, &cwd, &home));
        }
        grab::Kind::Url => {
            if hit.text.starts_with("file:") {
                if let Some(term) = active_term(state) {
                    if crate::remoteglue::refuse_far(state, &term) {
                        return;
                    }
                }
            }
            crate::open_target(state, &hit.text);
        }
        grab::Kind::Email => crate::open_target(state, &format!("mailto:{}", hit.text)),
        // A hash or a number has nothing to open.
        _ => copy_text(state, &hit.text),
    }
}

fn is_modifier(k: gdk::Key) -> bool {
    use gdk::Key;
    matches!(
        k,
        Key::Shift_L | Key::Shift_R | Key::Control_L | Key::Control_R | Key::Alt_L | Key::Alt_R | Key::Meta_L
            | Key::Meta_R | Key::Super_L | Key::Super_R | Key::ISO_Level3_Shift | Key::Caps_Lock
    )
}

pub fn grab_key(state: &Rc<RefCell<State>>, keyval: gdk::Key, shift: bool) -> bool {
    let extras = state.borrow().extras.clone();
    let grab = extras.grab.clone();
    if !grab.is_open() {
        return false;
    }
    if keyval == gdk::Key::Escape {
        close_grab(state);
        return true;
    }
    // Shift or Alt alone: the letter comes next.
    if is_modifier(keyval) {
        return true;
    }
    if keyval == gdk::Key::BackSpace {
        let _ = grab.back();
        if !grab.is_open() {
            close_grab(state);
        }
        return true;
    }
    if let Some(c) = keyval.to_unicode() {
        if c.is_ascii_alphabetic() {
            let typed = grab.letter(c.to_ascii_lowercase());
            match typed {
                grab::Typed::Keep(_) => {}
                grab::Typed::Done(i) => {
                    let hit = match grab.hit(i) {
                        Some(h) => h,
                        None => {
                            close_grab(state);
                            return true;
                        }
                    };
                    if shift {
                        let text = if matches!(&hit.kind, grab::Kind::Path) {
                            shell_path_word(&hit.text)
                        } else {
                            shell_word(&hit.text)
                        };
                        close_grab(state);
                        if let Some(term) = active_term(state) {
                            term.feed_text(&text);
                        }
                    } else {
                        copy_text(state, &hit.text);
                        close_grab(state);
                    }
                }
                grab::Typed::None => {
                    close_grab(state);
                }
            }
            return true;
        }
    }
    close_grab(state);
    true
}

/// Alt+letter: open the hit under the letter (link or path).
pub fn grab_open_key(state: &Rc<RefCell<State>>, keyval: gdk::Key) -> bool {
    let extras = state.borrow().extras.clone();
    let grab = extras.grab.clone();
    if !grab.is_open() {
        return false;
    }
    if let Some(c) = keyval.to_unicode() {
        if c.is_ascii_alphabetic() {
            let typed = grab.letter(c.to_ascii_lowercase());
            if let grab::Typed::Done(i) = typed {
                grab_activate(state, i);
            }
            return true;
        }
    }
    false
}

pub fn grab_line(state: &Rc<RefCell<State>>) -> String {
    let g = state.borrow().extras.grab.clone();
    g.state_line()
}

// ---- completion list ----------------------------------------------------

fn detach_pop(state: &Rc<RefCell<State>>) {
    let extras = state.borrow().extras.clone();
    let pop = extras.pop.clone();
    pop.hide();
    let old = extras.pop_term.borrow_mut().take();
    if let Some(term) = old {
        term.root().remove_overlay(pop.widget());
    }
    extras.pop_replace.set(0);
    extras.pop_gen.set(extras.pop_gen.get().wrapping_add(1));
}

fn close_pop(state: &Rc<RefCell<State>>) {
    detach_pop(state);
}

fn build_world(state: &Rc<RefCell<State>>, term: &Rc<Term>) -> complete::RealWorld {
    let cwd = term.cwd().unwrap_or_default();
    let home = std::env::var("HOME").unwrap_or_default();
    let eng = state.borrow().engine.clone();
    let commands = {
        let eng = eng.clone();
        Box::new(move || eng.borrow().known_commands())
    };
    let hosts = Box::new(|| {
        crate::sshpick::load_hosts(None)
            .into_iter()
            .map(|h| h.alias)
            .collect()
    });
    let table = {
        let eng = eng.clone();
        Box::new(move |cmd: &str| eng.borrow().table_for(cmd))
    };
    let vars = Box::new(|| std::env::vars().map(|(k, _)| k).collect());
    let history = {
        let eng = eng.clone();
        Box::new(move |prefix: &str| {
            let all = eng.borrow().recent_history(400);
            all.into_iter()
                .filter(|l| l.starts_with(prefix))
                .collect()
        })
    };
    complete::RealWorld::new(cwd, home, commands, hosts, table, vars, history)
}

fn complete_open_inner(state: &Rc<RefCell<State>>, quiet: bool) -> bool {
    let term = match active_term(state) {
        Some(t) => t,
        None => return false,
    };
    let typed = match term.ghost().typed() {
        Some(t) => t,
        None => return false,
    };
    if term.log().running().is_some() {
        return false;
    }
    let world = build_world(state, &term);
    let list = complete::complete(&typed, &world, 60);
    if list.items.is_empty() {
        if !quiet {
            toast(state, "NOTHING TO COMPLETE", 2000);
        }
        return false;
    }
    if list.items.len() == 1 {
        let cand = list.items[0].clone();
        apply_completion(state, &term, list.replace, &cand);
        return true;
    }
    let extras = state.borrow().extras.clone();
    let pop = extras.pop.clone();
    detach_pop(state);
    let (accent, font, fpx) = {
        let s = state.borrow();
        (
            s.theme.accent.to_string(),
            s.cfg.font.clone(),
            font_px(&s.cfg),
        )
    };
    pop.set_colors(&accent, &font, fpx);
    pop.widget().set_halign(gtk4::Align::Fill);
    pop.widget().set_valign(gtk4::Align::Fill);
    pop.widget().set_hexpand(true);
    pop.widget().set_vexpand(true);
    term.root().add_overlay(pop.widget());
    let (cx, cy) = term.cursor_pixel().unwrap_or((0.0, 0.0));
    let cw = term.widget().char_width() as f64;
    let ch = term.widget().char_height() as f64;
    let x = cx - (list.replace as f64) * cw;
    let y = cy;
    let (w, h) = {
        let s = state.borrow();
        (s.window.width(), s.window.height())
    };
    pop.show(&list, x, y, ch, w, h);
    *extras.pop_term.borrow_mut() = Some(term);
    extras.pop_replace.set(list.replace);
    extras.pop_gen.set(extras.pop_gen.get().wrapping_add(1));
    true
}

pub fn complete_open(state: &Rc<RefCell<State>>) -> bool {
    complete_open_inner(state, false)
}

/// How to turn `typed_word` into `insert`: characters to delete, then text to type.
/// Keeps the longest common beginning so only the differing part is replaced.
pub(crate) fn completion_edit(typed_word: &str, insert: &str) -> (usize, String) {
    let tw: Vec<char> = typed_word.chars().collect();
    let ins: Vec<char> = insert.chars().collect();
    let mut common = 0usize;
    while common < tw.len() && common < ins.len() && tw[common] == ins[common] {
        common += 1;
    }
    let del = tw.len() - common;
    let text: String = ins[common..].iter().collect();
    (del, text)
}

fn apply_completion(state: &Rc<RefCell<State>>, term: &Rc<Term>, replace: usize, cand: &complete::Cand) {
    let typed = term.ghost().typed().unwrap_or_default();
    let typed_word = last_chars(&typed, replace);
    let (del, text) = completion_edit(&typed_word, &cand.insert);
    if del > 0 {
        let dels = "\x7f".repeat(del);
        term.feed_text(&dels);
    }
    if !text.is_empty() {
        term.feed_text(&text);
    }
    close_pop(state);
    if cand.insert.ends_with('/') {
        let gen = state.borrow().extras.pop_gen.get();
        let st = state.clone();
        crate::timers::timeout_add_local_once(std::time::Duration::from_millis(30), move || {
            if st.borrow().extras.pop_gen.get() != gen {
                return;
            }
            if !complete_open_inner(&st, true) {
                close_pop(&st);
            }
        });
    }
}

fn take_completion(state: &Rc<RefCell<State>>, cand: &complete::Cand) {
    let extras = state.borrow().extras.clone();
    let term = match extras.pop_term.borrow().clone() {
        Some(t) => t,
        None => {
            close_pop(state);
            return;
        }
    };
    let replace = extras.pop_replace.get();
    apply_completion(state, &term, replace, cand);
}

pub fn complete_key(
    state: &Rc<RefCell<State>>,
    keyval: gdk::Key,
    ctrl: bool,
    alt: bool,
    shift: bool,
    cmd: bool,
) -> bool {
    let _ = (alt, shift, cmd);
    let extras = state.borrow().extras.clone();
    let pop = extras.pop.clone();
    if !pop.is_open() {
        return false;
    }
    if keyval == gdk::Key::Down {
        pop.step(1);
        return true;
    }
    if keyval == gdk::Key::Up {
        pop.step(-1);
        return true;
    }
    if keyval == gdk::Key::Page_Down {
        pop.step(8);
        return true;
    }
    if keyval == gdk::Key::Page_Up {
        pop.step(-8);
        return true;
    }
    if ctrl {
        if let Some(c) = keyval.to_unicode() {
            if c == 'n' || c == 'N' {
                pop.step(1);
                return true;
            }
            if c == 'p' || c == 'P' {
                pop.step(-1);
                return true;
            }
        }
    }
    if keyval == gdk::Key::Tab || keyval == gdk::Key::Return || keyval == gdk::Key::KP_Enter {
        if let Some(cand) = pop.current() {
            take_completion(state, &cand);
        } else {
            close_pop(state);
        }
        return true;
    }
    if keyval == gdk::Key::Escape {
        close_pop(state);
        return true;
    }
    if matches!(
        keyval,
        gdk::Key::Left | gdk::Key::Right | gdk::Key::Home | gdk::Key::End
    ) {
        close_pop(state);
        return false;
    }
    let printable = keyval
        .to_unicode()
        .map(|c| !c.is_control())
        .unwrap_or(false);
    if keyval == gdk::Key::BackSpace || printable {
        let gen = extras.pop_gen.get();
        let st = state.clone();
        crate::timers::timeout_add_local_once(std::time::Duration::from_millis(30), move || {
            if st.borrow().extras.pop_gen.get() != gen {
                return;
            }
            if !complete_open_inner(&st, true) {
                close_pop(&st);
            }
        });
        return false;
    }
    close_pop(state);
    false
}

pub fn pop_line(state: &Rc<RefCell<State>>) -> String {
    let p = state.borrow().extras.pop.clone();
    p.state_line()
}

// ---- postcard -----------------------------------------------------------

fn sky_texture(state: &Rc<RefCell<State>>) -> Option<gdk::Texture> {
    let sky = state.borrow().sky.clone()?;
    let area = sky.widget();
    let w = area.width().max(1) as f64;
    let h = area.height().max(1) as f64;
    let paintable = gtk4::WidgetPaintable::new(Some(area));
    let snapshot = gtk4::Snapshot::new();
    paintable.snapshot(&snapshot, w, h);
    let node = snapshot.to_node()?;
    let window = state.borrow().window.clone();
    let native = window.native()?;
    let renderer = native.renderer()?;
    // Only the sky over the text: not the glass of the side panel, not the round window edge.
    let hud = state.borrow().hud.clone();
    let side = if hud.is_shown() { hud.widget().width() as f64 + 12.0 } else { 0.0 };
    let edge = 6.0;
    let part = gtk4::graphene::Rect::new(
        edge as f32,
        edge as f32,
        (w - side - 2.0 * edge).max(1.0) as f32,
        (h - 2.0 * edge).max(1.0) as f32,
    );
    Some(renderer.render_texture(&node, Some(&part)))
}

fn pictures_dir() -> std::path::PathBuf {
    let home = std::env::var("HOME").unwrap_or_default();
    let base = glib::user_special_dir(glib::UserDirectory::Pictures)
        .map(|p| std::path::PathBuf::from(p))
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::PathBuf::from(&home));
    base.join("Vaanam")
}

pub fn postcard(state: &Rc<RefCell<State>>) {
    let term = match active_term(state) {
        Some(t) => t,
        None => {
            toast(state, "NO COMMAND TO PICTURE", 2500);
            return;
        }
    };
    let (cmd_line, cwd, ms, exit) = {
        let lg = term.log();
        match lg.last() {
            Some(r) => (
                r.line.clone(),
                r.cwd.clone().unwrap_or_default(),
                r.ms,
                r.exit,
            ),
            None => {
                toast(state, "NO COMMAND TO PICTURE", 2500);
                return;
            }
        }
    };
    let selection = term
        .widget()
        .text_selected(vte4::Format::Text)
        .map(|s| s.to_string())
        .filter(|s| !s.is_empty());
    let rows = term.last_rows();
    let cols = term.widget().column_count();
    let html = if let Some(sel) = selection.clone() {
        escape_html(&sel)
    } else if let Some((first, last)) = rows {
        let (text, _) = term
            .widget()
            .text_range_format(vte4::Format::Html, first, 0, last, cols);
        text.map(|s| s.to_string()).unwrap_or_default()
    } else {
        escape_html(&term.last_output().unwrap_or_default())
    };
    if html.trim().is_empty() {
        toast(state, "NO OUTPUT TO PICTURE", 2500);
        return;
    }
    let lines = postcard::trim(postcard::parse_html(&html), 40);
    let theme = state.borrow().theme;
    let fg = hex_rgb_f64(theme.fg);
    let accent = hex_rgb_f64(theme.accent);
    let palette_bg = hex_rgb_f64(theme.palette[0]);
    let home = std::env::var("HOME").unwrap_or_default();
    let short_cwd = crate::starview::short_cwd(&cwd, &home);
    let dur = crate::cmdlog::dur(ms);
    let stamp = glib::DateTime::now_local()
        .ok()
        .and_then(|dt| dt.format("%Y-%m-%d %H:%M").ok())
        .map(|s| s.to_string())
        .unwrap_or_default();
    let footer = format!("{} \u{00b7} {} \u{00b7} {}", short_cwd, dur, stamp);
    let failed = exit.map(|e| e != 0).unwrap_or(false);
    let card = postcard::Card {
        command: cmd_line.clone(),
        lines,
        footer,
        failed,
        fg,
        accent,
        font: state.borrow().cfg.font.clone(),
        palette_bg,
    };
    if postcard::risky(&card) {
        let now = now_secs();
        let extras = state.borrow().extras.clone();
        let last = extras.postcard_risky_at.get();
        let ok = match last {
            Some(t) if now - t <= 4 => true,
            _ => false,
        };
        if !ok {
            extras.postcard_risky_at.set(Some(now));
            toast(state, "MAY SHOW A SECRET  \u{00b7}  AGAIN TO MAKE THE PICTURE", 3000);
            return;
        }
    }
    let sky = sky_texture(state);
    let window = state.borrow().window.clone();
    let ctx = window.pango_context();
    let (node, out_w, out_h) = match postcard::node(&card, sky.as_ref(), &ctx, 2.0) {
        Some(v) => v,
        None => {
            toast(state, "COULD NOT MAKE THE PICTURE", 2500);
            return;
        }
    };
    let native = match window.native() {
        Some(n) => n,
        None => {
            toast(state, "COULD NOT MAKE THE PICTURE", 2500);
            return;
        }
    };
    let renderer = match native.renderer() {
        Some(r) => r,
        None => {
            toast(state, "COULD NOT MAKE THE PICTURE", 2500);
            return;
        }
    };
    // The sky is larger than the card: cut the picture to the size of the card.
    let size = gtk4::graphene::Rect::new(0.0, 0.0, out_w as f32, out_h as f32);
    let texture = renderer.render_texture(&node, Some(&size));
    let dir = pictures_dir();
    if !dir.exists() {
        if let Err(e) = std::fs::create_dir_all(&dir) {
            eprintln!("vaanam-rs: postcard folder: {}", e);
            toast(state, "COULD NOT SAVE THE POSTCARD", 2500);
            return;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
        }
    }
    let stamp_file = glib::DateTime::now_local()
        .ok()
        .and_then(|dt| dt.format("%Y-%m-%d-%H%M").ok())
        .map(|s| s.to_string())
        .unwrap_or_else(|| "0000-00-00-0000".to_string());
    let name = postcard::file_name(&cmd_line, &stamp_file);
    let path = dir.join(&name);
    if let Err(e) = texture.save_to_png(&path) {
        eprintln!("vaanam-rs: postcard save: {}", e);
        toast(state, "COULD NOT SAVE THE POSTCARD", 2500);
        return;
    }
    if let Some(display) = gdk::Display::default() {
        display.clipboard().set_texture(&texture);
    }
    toast(
        state,
        &format!("POSTCARD  \u{00b7}  COPIED AND SAVED  \u{00b7}  {}", name),
        3000,
    );
    if let Some(sky) = state.borrow().sky.clone() {
        sky.meteor(0.6);
    }
}

// ---- sticky header and map ----------------------------------------------

fn sticky_commands(term: &Rc<Term>) -> Vec<(i64, String, Option<i32>, Option<i64>)> {
    let lg = term.log();
    let mut out = Vec::new();
    for r in lg.recs() {
        let line = if crate::history::is_secret_line(&r.line) {
            String::new()
        } else {
            r.line.clone()
        };
        let row = r.prompt_row.unwrap_or(-1);
        out.push((row, line, r.exit, Some(r.ms)));
    }
    out
}

fn update_sticky(term: &Rc<Term>, sticky: &Rc<sticky::Sticky>) {
    sticky.set_commands(sticky_commands(term));
}

pub fn wire_sticky(state: &Rc<RefCell<State>>, term: &Rc<Term>) {
    crate::readlight::watch(state, term);
    let sticky = sticky::Sticky::new(term.widget());
    let (accent, fg, font, fpx) = {
        let s = state.borrow();
        (
            s.theme.accent.to_string(),
            s.theme.fg.to_string(),
            s.cfg.font.clone(),
            font_px(&s.cfg),
        )
    };
    sticky.set_colors(&accent, &fg, &font, fpx);
    let on = state.borrow().cfg.sticky;
    sticky.set_enabled(on);
    term.root().add_overlay(sticky.header());
    term.root().add_overlay(sticky.map());
    sticky.header().set_halign(gtk4::Align::Fill);
    sticky.header().set_valign(gtk4::Align::Start);
    sticky.header().set_widget_name("vaanam-sticky-head");
    // The map keeps its own narrow place at the edge; stretched, it takes every click of the pane.
    sticky.map().set_widget_name("vaanam-map");
    {
        let weak = Rc::downgrade(term);
        sticky.connect_now(move || {
            let t = match weak.upgrade() {
                Some(t) => t,
                None => return sticky::Now::default(),
            };
            let second = t.full_screen();
            let draws = t.draws_itself();
            let (at_prompt, prompt_row) = {
                let lg = t.log();
                let at_prompt = lg.at_prompt();
                let prompt_row = lg.recs().last().and_then(|r| r.end_row);
                (at_prompt, prompt_row)
            };
            sticky::Now {
                second,
                draws,
                at_prompt,
                prompt_row,
            }
        });
    }
    update_sticky(term, &sticky);
    {
        let weak = Rc::downgrade(term);
        sticky.connect_jump(move |row| {
 crate::crash::guard("jump", || {
            if let Some(t) = weak.upgrade() {
                crate::term::set_top_row(t.widget(), row as f64);
            }
        });
});
    }
    {
        // The terminal keeps this closure: a strong reference here would keep a closed terminal alive.
        let weak = Rc::downgrade(term);
        term.connect_shell(move |_ev| {
 crate::crash::guard("shell", || {
            if let Some(t) = weak.upgrade() {
                update_sticky(&t, &sticky);
            }
        });
});
    }
}

pub fn sticky_line(state: &Rc<RefCell<State>>) -> String {
    let term = match active_term(state) {
        Some(t) => t,
        None => return "STICKY none".to_string(),
    };
    let lg = term.log();
    let n = lg.recs().len();
    let running = lg.running().is_some();
    let mut map_w = 0i32;
    let mut header_on = false;
    let mut child = term.root().first_child();
    while let Some(c) = child {
        if c.widget_name() == "vaanam-map" && c.is_visible() {
            map_w = c.width();
        }
        if c.widget_name() == "vaanam-sticky-head" && c.is_visible() && c.opacity() > 0.5 {
            header_on = true;
        }
        child = c.next_sibling();
    }
    let header = if header_on { "header=on" } else { "header=off" };
    format!("STICKY n={} running={} {} map={}", n, running, header, map_w)
}

#[cfg(test)]
mod tests {
    use super::{
        completion_edit, cut_chars, escape_html, full_path, hex_rgb_f64, is_safe_word, last_chars,
        shell_path_word, shell_word, single_quote, sky_label,
    };

    fn unquote(s: &str) -> String {
        let mut out = String::new();
        let mut chars = s.chars().peekable();
        while let Some(ch) = chars.next() {
            match ch {
                '\'' => {
                    while let Some(c) = chars.next() {
                        if c == '\'' {
                            break;
                        }
                        out.push(c);
                    }
                }
                '"' => {
                    while let Some(c) = chars.next() {
                        if c == '"' {
                            break;
                        }
                        if c == '\\' {
                            if let Some(n) = chars.next() {
                                out.push(n);
                            }
                        } else {
                            out.push(c);
                        }
                    }
                }
                '\\' => {
                    if let Some(n) = chars.next() {
                        out.push(n);
                    }
                }
                _ => out.push(ch),
            }
        }
        out
    }

    #[test]
    fn shell_words_are_one_safe_word() {
        let cases = [
            "https://example.com/a?b=1&c=2",
            "a;b",
            "$(rm -rf /)",
            "`id`",
            "plain",
            "with space",
            "it's",
            "a|b",
            "a>b",
            "a<b",
            "a*b",
            "a[b]",
            "a{b}",
            "a~b",
            "a#b",
            "a!b",
            "line1\nline2",
        ];
        for text in cases {
            let w = shell_word(text);
            assert!(is_safe_word(&w), "unsafe word for {:?}: {}", text, w);
            assert_eq!(unquote(&w), text, "wrong text for {:?}: {}", text, w);
        }
    }

    #[test]
    fn path_words_keep_the_home_tilde() {
        assert_eq!(shell_path_word("~/notes.txt"), "~/notes.txt");
        assert_eq!(shell_path_word("~"), "~");
        assert_eq!(shell_path_word("~/"), "~/");
        let w = shell_path_word("~/my docs/x");
        assert!(w.starts_with("~/"), "no home prefix: {}", w);
        assert!(is_safe_word(&w[2..]), "rest is not one safe word: {}", w);
        assert_eq!(unquote(&w[2..]), "my docs/x");
        let w = shell_path_word("a~b");
        assert!(is_safe_word(&w), "tilde in the middle must be quoted: {}", w);
        assert_eq!(unquote(&w), "a~b");
        let w = shell_path_word("https://example.com/~user/a?b=1&c=2");
        assert!(is_safe_word(&w), "url must stay one word: {}", w);
        assert_eq!(unquote(&w), "https://example.com/~user/a?b=1&c=2");
    }

    #[test]
    fn plain_text_is_escaped() {
        assert_eq!(escape_html("a < b & c"), "a &lt; b &amp; c");
        assert_eq!(escape_html("line1\nline2"), "line1<br>line2");
        assert_eq!(escape_html("x > y"), "x &gt; y");
    }

    #[test]
    fn single_quotes_are_escaped() {
        assert_eq!(single_quote("plain"), "'plain'");
        assert_eq!(single_quote("it's"), "'it'\\''s'");
        assert_eq!(single_quote(""), "''");
    }

    #[test]
    fn safe_words_are_recognized() {
        assert!(is_safe_word("plain"));
        assert!(is_safe_word("'a b'"));
        assert!(is_safe_word("\"a b\""));
        assert!(!is_safe_word("a b"));
        assert!(!is_safe_word("a&b"));
        assert!(!is_safe_word("'unterminated"));
        assert!(!is_safe_word("a\\"));
    }

    #[test]
    fn cut_and_last_chars_keep_bounds() {
        assert_eq!(cut_chars("abcdef", 3), "abc");
        assert_eq!(cut_chars("ab", 5), "ab");
        assert_eq!(cut_chars("", 3), "");
        assert_eq!(last_chars("abcdef", 2), "ef");
        assert_eq!(last_chars("ab", 5), "ab");
        assert_eq!(last_chars("", 2), "");
    }

    #[test]
    fn hex_colors_and_sky_labels() {
        assert_eq!(hex_rgb_f64("#ff0000"), [1.0, 0.0, 0.0]);
        assert_eq!(hex_rgb_f64("00ff00"), [0.0, 1.0, 0.0]);
        assert_eq!(hex_rgb_f64("bad"), [0.0, 0.0, 0.0]);
        assert_eq!(sky_label("dawn"), "Dawn");
        assert_eq!(sky_label(""), "");
    }

    #[test]
    fn completion_edits() {
        assert_eq!(completion_edit("moon/", "moon/README "), (0, "README ".to_string()));
        assert_eq!(completion_edit("", "notes.txt "), (0, "notes.txt ".to_string()));
        assert_eq!(completion_edit("mo", "moon/"), (0, "on/".to_string()));
        assert_eq!(completion_edit("read", "README "), (4, "README ".to_string()));
        assert_eq!(completion_edit("\u{e9}", "\u{e9}change "), (0, "change ".to_string()));
        assert_eq!(completion_edit("a b", "a\\ b "), (2, "\\ b ".to_string()));
    }

    #[test]
    fn full_paths() {
        assert_eq!(full_path("~/a/b.rs", "/w", "/home/u"), "/home/u/a/b.rs");
        assert_eq!(full_path("src/main.rs:12:5", "/w/", "/home/u"), "/w/src/main.rs");
        assert_eq!(full_path("./x.csv", "/w", ""), "/w/x.csv");
        assert_eq!(full_path("/etc/hosts", "/w", ""), "/etc/hosts");
        assert_eq!(full_path("a:b", "/w", ""), "/w/a:b");
        assert_eq!(full_path("notes.md:", "", ""), "notes.md");
    }
}
