//! Copy mode and search, wired to the window.

use super::*;
use crate::copymode::{Act, Engine, Key, View};
use crate::findbar::FindOpts;
use crate::gridtext::{self, Grid, Pos, Shape};
use crate::marklayer::{MarkLayer, Span, Tone};
use crate::scan;
use std::collections::HashMap;
use vte4::prelude::*;

/// The text of a VTE terminal as a `Grid`.
pub(crate) struct TermGrid {
    term: vte4::Terminal,
    first: i64,
    last: i64,
    cols: usize,
    cache: RefCell<HashMap<i64, Rc<Vec<String>>>>,
    block: RefCell<(i64, Vec<(String, bool)>)>,
    seen: Cell<i64>,
    step: Cell<i64>,
}

impl TermGrid {
    pub(crate) fn new(term: &vte4::Terminal) -> TermGrid {
        let (lo, hi) = crate::term::rows_total(term);
        let first = lo.ceil() as i64;
        let last = (hi.floor() as i64 - 1).max(first);
        let cols = term.column_count().max(1) as usize;
        TermGrid {
            term: term.clone(),
            first,
            last,
            cols,
            cache: RefCell::new(HashMap::new()),
            block: RefCell::new((0, Vec::new())),
            seen: Cell::new(first - 1),
            step: Cell::new(16),
        }
    }

    fn rows(&self, from: i64, to: i64) -> Vec<(String, bool)> {
        let mut out = rowread::rows(from, to, 1000, &mut |a, b| {
            let (text, _) = self.term.text_range_format(vte4::Format::Text, a, 0, b, 0);
            text.map(|g| g.to_string()).unwrap_or_default()
        });
        if to > self.last {
            if let Some(last) = out.last_mut() {
                last.1 = false;
            }
        }
        out
    }

    fn row_raw(&self, row: i64) -> (String, bool) {
        {
            let b = self.block.borrow();
            let (start, rows) = &*b;
            if row >= *start && row < *start + rows.len() as i64 {
                if let Some(r) = rows.get((row - *start) as usize) {
                    return r.clone();
                }
            }
        }
        if row == self.seen.get() + 1 && row <= self.last {
            let step = self.step.get();
            let to = (row + step).min(self.last + 1);
            let rows = self.rows(row, to);
            let ans = rows.first().cloned().unwrap_or_default();
            *self.block.borrow_mut() = (row, rows);
            self.seen.set(to - 1);
            self.step.set((step * 2).min(1024));
            return ans;
        }
        if row != self.seen.get() {
            self.step.set(16);
        }
        let (text, _) = self.term.text_range_format(
            vte4::Format::Text,
            row,
            0,
            row + 1,
            0,
        );
        let s = text.map(|g| g.to_string()).unwrap_or_default();
        let wrapped = !s.ends_with('\n') && row < self.last;
        let text = s.strip_suffix('\n').unwrap_or(&s).to_string();
        self.seen.set(row);
        (text, wrapped)
    }
}

impl Grid for TermGrid {
    fn first(&self) -> i64 {
        self.first
    }

    fn last(&self) -> i64 {
        self.last
    }

    fn cols(&self) -> usize {
        self.cols
    }

    fn cells(&self, row: i64) -> Rc<Vec<String>> {
        if let Some(v) = self.cache.borrow().get(&row) {
            return v.clone();
        }
        let raw = self.text(row);
        let mut cells = Vec::with_capacity(self.cols);
        if raw.is_ascii() && !raw.contains('\t') {
            for ch in raw.chars() {
                cells.push(ch.to_string());
            }
            while cells.len() < self.cols {
                cells.push(String::new());
            }
            cells.truncate(self.cols);
        } else {
            for c in 0..self.cols {
                let (t, _) = self.term.text_range_format(
                    vte4::Format::Text,
                    row,
                    c as i64,
                    row,
                    c as i64 + 1,
                );
                cells.push(t.map(|g| g.to_string()).unwrap_or_default());
            }
        }
        let rc = Rc::new(cells);
        self.cache.borrow_mut().insert(row, rc.clone());
        rc
    }

    fn text(&self, row: i64) -> String {
        self.row_raw(row).0
    }

    fn wrapped(&self, row: i64) -> bool {
        self.row_raw(row).1
    }
}

struct CopyState {
    term: Rc<Term>,
    engine: Engine,
    cols: i64,
    hold: f64,
    upper: f64,
    entry_upper: f64,
    // VTE went down with new output; put back when it has finished.
    push: bool,
    handlers: Vec<(glib::Object, glib::SignalHandlerId)>,
    pending: Option<(bool, Pos, View)>,
}

#[derive(Default)]
struct FindState {
    text: String,
    opts: FindOpts,
    down: bool,
    pages: Vec<Page>,
    cur: Option<(usize, usize)>,
    error: String,
    re: Option<regex::Regex>,
    gen: u64,
    t0: Option<std::time::Instant>,
    took: Option<u64>,
}

struct Page {
    term: Rc<Term>,
    found: deepfind::Found,
    dirty: Rc<Cell<bool>>,
    handler: Option<glib::SignalHandlerId>,
}

pub(crate) struct TextNav {
    layer: Rc<MarkLayer>,
    on: RefCell<Option<Rc<Term>>>,
    copy: RefCell<Option<CopyState>>,
    find: RefCell<FindState>,
    timer: Cell<bool>,
    cost_ms: Cell<u64>,
    ours: Cell<bool>,
}

impl TextNav {
    pub(crate) fn new() -> Rc<TextNav> {
        Rc::new(TextNav {
            layer: MarkLayer::new(),
            on: RefCell::new(None),
            copy: RefCell::new(None),
            find: RefCell::new(FindState::default()),
            timer: Cell::new(false),
            cost_ms: Cell::new(0),
            ours: Cell::new(false),
        })
    }

    pub(crate) fn attach(&self, state: &Rc<RefCell<State>>, term: &Rc<Term>) {
        let accent = state.borrow().theme.accent.to_string();
        self.layer.set_accent(&accent);
        let old = self.on.borrow().clone();
        if let Some(old_term) = old {
            if Rc::ptr_eq(&old_term, term) {
                return;
            }
            old_term.root().remove_overlay(self.layer.widget());
        }
        term.root().add_overlay(self.layer.widget());
        self.on.replace(Some(term.clone()));
    }

    pub(crate) fn detach(&self, _state: &Rc<RefCell<State>>) {
        self.layer.clear();
        let old = self.on.borrow_mut().take();
        if let Some(term) = old {
            term.root().remove_overlay(self.layer.widget());
        }
    }
}

fn weak(state: &Rc<RefCell<State>>) -> Weak<RefCell<State>> {
    Rc::downgrade(state)
}

fn with_state<F: FnOnce(&Rc<RefCell<State>>)>(w: &Weak<RefCell<State>>, f: F) {
    if let Some(st) = w.upgrade() {
        f(&st);
    }
}

fn disconnect_all(handlers: Vec<(glib::Object, glib::SignalHandlerId)>) {
    for (obj, id) in handlers {
        let _ = obj.disconnect(id);
    }
}

fn clear_pages(nav: &Rc<TextNav>) {
    let pages = {
        let mut f = nav.find.borrow_mut();
        f.re = None;
        f.gen += 1;
        std::mem::take(&mut f.pages)
    };
    for mut p in pages {
        if let Some(id) = p.handler.take() {
            let _ = p.term.widget().disconnect(id);
        }
    }
}

fn prompt_rows(term: &Rc<Term>) -> Vec<i64> {
    let mut v: Vec<i64> = term
        .log()
        .recs()
        .iter()
        .filter_map(|r| r.prompt_row)
        .collect();
    v.sort_unstable();
    v.dedup();
    v
}

fn cursor_mark(grid: &TermGrid, p: Pos) -> scan::Mark {
    let cells = grid.cells(p.row);
    let mut byte = 0usize;
    for c in 0..p.col.min(cells.len()) {
        byte += cells[c].len();
    }
    scan::Mark { row: p.row, byte }
}

fn hit_pos(grid: &TermGrid, m: scan::Mark) -> Pos {
    let cells = grid.cells(m.row);
    Pos {
        row: m.row,
        col: gridtext::col_of_byte(&cells, m.byte),
    }
}

pub(crate) fn copy_start(state: &Rc<RefCell<State>>) {
    let term = match active_term(state) {
        Some(t) => t,
        None => return,
    };
    let nav = state.borrow().nav.clone();
    if nav.copy.borrow().is_some() {
        copy_leave(state);
        return;
    }
    let fb = state.borrow().findbar.clone();
    if fb.is_open() {
        fb.close();
    }
    let widget = term.widget();
    term.spare(0, true);
    let top = crate::term::top_row(widget).ceil();
    let rows = crate::term::page_rows(widget).floor().max(1.0);
    let view = View {
        top: top as i64,
        rows: rows as i64,
    };
    crate::term::set_top_row(widget, top);
    let (ccol, crow) = widget.cursor_position();
    let cur = if crow >= view.top && crow < view.top + view.rows {
        Pos {
            row: crow,
            col: ccol.max(0) as usize,
        }
    } else {
        Pos {
            row: view.top + view.rows - 1,
            col: 0,
        }
    };
    let grid = TermGrid::new(widget);
    let mut engine = Engine::new(cur, view);
    engine.go(&grid, cur);
    let mut handlers: Vec<(glib::Object, glib::SignalHandlerId)> = Vec::new();
    let mut hold = 0.0;
    let mut upper = 0.0;
    if let Some(adj) = widget.vadjustment() {
        hold = adj.value();
        upper = adj.upper();
        let w = weak(state);
        let id = adj.connect_value_changed(move |_| {
            with_state(&w, |st| {
                crate::crash::guard("copy-view", || view_moved(st));
            });
        });
        handlers.push((adj.clone().upcast::<glib::Object>(), id));
    }
    {
        let w = weak(state);
        let id = widget.connect_contents_changed(move |_| {
            with_state(&w, |st| {
                crate::crash::guard("copy-contents", || {
                    hold_view(st);
                    schedule(st);
                });
            });
        });
        handlers.push((widget.clone().upcast::<glib::Object>(), id));
    }
    for prop in ["columns", "rows"] {
        let w = weak(state);
        let id = widget.connect_notify_local(Some(prop), move |_, _| {
            with_state(&w, |st| {
                crate::crash::guard("copy-size", || schedule(st));
            });
        });
        handlers.push((widget.clone().upcast::<glib::Object>(), id));
    }
    let cs = CopyState {
        term: term.clone(),
        engine,
        cols: widget.column_count(),
        hold,
        upper,
        entry_upper: upper,
        push: false,
        handlers,
        pending: None,
    };
    nav.copy.replace(Some(cs));
    nav.attach(state, &term);
    redraw(state);
    focus_focus_terminal(state);
}

pub(crate) fn copy_open(state: &Rc<RefCell<State>>) -> bool {
    let nav = state.borrow().nav.clone();
    let open = nav.copy.borrow().is_some();
    open
}

pub(crate) fn copy_on(state: &Rc<RefCell<State>>, term: &Rc<Term>) -> bool {
    let nav = state.borrow().nav.clone();
    let c = nav.copy.borrow();
    match c.as_ref() {
        Some(cs) => Rc::ptr_eq(&cs.term, term),
        None => false,
    }
}

/// A click in copy mode: the cursor goes there.
#[allow(dead_code)]
pub(crate) fn copy_click(state: &Rc<RefCell<State>>, row: i64, col: usize) {
    let nav = state.borrow().nav.clone();
    let term = match nav.copy.borrow().as_ref() {
        Some(cs) => cs.term.clone(),
        None => return,
    };
    let grid = TermGrid::new(term.widget());
    let row = row.clamp(grid.first(), grid.last());
    if let Some(cs) = nav.copy.borrow_mut().as_mut() {
        cs.engine.go(&grid, Pos { row, col });
    }
    follow(state);
}

pub(crate) fn copy_action(state: &Rc<RefCell<State>>, id: &str) -> bool {
    let nav = state.borrow().nav.clone();
    if nav.copy.borrow().is_none() {
        return false;
    }
    match id {
        "copy" => {
            run(state, Key::Char('y'));
            true
        }
        "find" => {
            run(state, Key::Char('/'));
            true
        }
        "cmd-prev" => {
            run(state, Key::Char('{'));
            true
        }
        "cmd-next" => {
            run(state, Key::Char('}'));
            true
        }
        "copy-mode" => false,
        "zoom-in" | "zoom-out" | "zoom-reset" | "next-sky" | "toggle-hud" | "fullscreen" => false,
        "select-all" => {
            select_everything(state);
            true
        }
        _ => {
            copy_leave(state);
            false
        }
    }
}

pub(crate) fn copy_leave(state: &Rc<RefCell<State>>) {
    let nav = state.borrow().nav.clone();
    let cs = { nav.copy.borrow_mut().take() };
    if let Some(cs) = cs {
        disconnect_all(cs.handlers);
        let widget = cs.term.widget();
        cs.term.spare(0, false);
        if let Some(adj) = widget.vadjustment() {
            adj.set_value(adj.upper() - adj.page_size());
        }
        clear_pages(&nav);
        nav.detach(state);
        nav.layer.clear();
    }
}

pub(crate) fn pushed(hold: f64, old_upper: f64, value: f64, upper: f64, page: f64) -> bool {
    upper > old_upper + 0.5 && value + page >= upper - 1.0 && value > hold + 0.5
}

fn view_moved(state: &Rc<RefCell<State>>) {
    let nav = state.borrow().nav.clone();
    if nav.ours.get() {
        return;
    }
    let (term, hold, old_upper) = match nav.copy.borrow().as_ref() {
        Some(cs) => (cs.term.clone(), cs.hold, cs.upper),
        None => return,
    };
    let widget = term.widget();
    let adj = match widget.vadjustment() {
        Some(a) => a,
        None => return,
    };
    let value = adj.value();
    let upper = adj.upper();
    let page = adj.page_size();
    if pushed(hold, old_upper, value, upper, page) {
        if let Some(cs) = nav.copy.borrow_mut().as_mut() {
            cs.push = true;
        }
        return;
    } else if (value - hold).abs() < 0.5 {
        if let Some(cs) = nav.copy.borrow_mut().as_mut() {
            cs.upper = upper;
            cs.push = false;
        }
    } else {
        let top = crate::term::top_row(widget).ceil() as i64;
        let rows = crate::term::page_rows(widget).floor().max(1.0) as i64;
        let view = View { top, rows };
        let grid = TermGrid::new(widget);
        if let Some(cs) = nav.copy.borrow_mut().as_mut() {
            cs.hold = value;
            cs.upper = upper;
            cs.push = false;
            cs.engine.set_view(&grid, view);
        }
    }
    redraw(state);
}

fn hold_view(state: &Rc<RefCell<State>>) {
    let nav = state.borrow().nav.clone();
    let (term, hold) = {
        let mut c = nav.copy.borrow_mut();
        let cs = match c.as_mut() {
            Some(cs) => cs,
            None => return,
        };
        if !cs.push {
            return;
        }
        cs.push = false;
        (cs.term.clone(), cs.hold)
    };
    let widget = term.widget();
    let adj = match widget.vadjustment() {
        Some(a) => a,
        None => return,
    };
    if let Some(cs) = nav.copy.borrow_mut().as_mut() {
        cs.upper = adj.upper();
    }
    nav.ours.set(true);
    adj.set_value(hold);
    nav.ours.set(false);
    redraw(state);
}

fn follow(state: &Rc<RefCell<State>>) {
    let nav = state.borrow().nav.clone();
    let (term, top) = match nav.copy.borrow().as_ref() {
        Some(cs) => (cs.term.clone(), cs.engine.view().top),
        None => return,
    };
    let widget = term.widget();
    nav.ours.set(true);
    crate::term::set_top_row(widget, top as f64);
    nav.ours.set(false);
    if let Some(adj) = widget.vadjustment() {
        let v = adj.value();
        if let Some(cs) = nav.copy.borrow_mut().as_mut() {
            cs.hold = v;
            cs.upper = adj.upper();
        }
    }
    redraw(state);
}

fn run(state: &Rc<RefCell<State>>, key: Key) {
    let nav = state.borrow().nav.clone();
    let term = match nav.copy.borrow().as_ref() {
        Some(cs) => cs.term.clone(),
        None => return,
    };
    if crate::bulkglue::copying(&term) {
        if key == Key::Esc {
            crate::bulkglue::esc(state);
        }
        return;
    }
    let widget = term.widget();
    let grid = TermGrid::new(widget);
    let prompts = prompt_rows(&term);
    let act = {
        let mut c = nav.copy.borrow_mut();
        match c.as_mut() {
            Some(cs) => cs.engine.key(&grid, &prompts, key),
            None => return,
        }
    };
    match act {
        Act::Nothing => {}
        Act::Moved => follow(state),
        Act::Copy(text) => {
            let n = text.lines().count();
            crate::bulkglue::set_clipboard(text);
            copy_leave(state);
            let msg = if n == 1 {
                "COPIED  \u{00b7}  1 LINE".to_string()
            } else {
                format!("COPIED  \u{00b7}  {} LINES", n)
            };
            toast(state, &msg, 2000);
        }
        Act::CopyRange(a, b, shape) => {
            crate::bulkglue::copy_range(state, &term, a, b, shape, true, "COPIED");
        }
        Act::Empty => toast(state, "NOTHING TO COPY", 1500),
        Act::Leave => copy_leave(state),
        Act::Search(down) => {
            let (cur, view) = match nav.copy.borrow().as_ref() {
                Some(cs) => (cs.engine.cursor(), cs.engine.view()),
                None => return,
            };
            if let Some(cs) = nav.copy.borrow_mut().as_mut() {
                cs.pending = Some((down, cur, view));
            }
            let fb = state.borrow().findbar.clone();
            fb.open("");
            sync_findbar_margin(state);
        }
        Act::Again(same) => {
            let has_text = !nav.find.borrow().text.is_empty();
            if !has_text {
                toast(state, "NOTHING TO SEARCH YET  \u{00b7}  PRESS /", 2000);
                return;
            }
            let down = {
                let f = nav.find.borrow();
                f.down == same
            };
            let dirty = nav.find.borrow().pages.iter().any(|p| p.dirty.get());
            let no_pages = nav.find.borrow().pages.is_empty();
            if dirty || no_pages {
                let text = nav.find.borrow().text.clone();
                let opts = nav.find.borrow().opts;
                let _ = search(state, &text, opts);
            }
            next_hit(state, down);
        }
        Act::Word(w, down) => {
            let opts = FindOpts {
                regex: false,
                case: true,
                word: true,
                all: false,
            };
            nav.find.borrow_mut().down = down;
            let _ = search(state, &w, opts);
            next_hit(state, down);
        }
    }
}

fn next_hit(state: &Rc<RefCell<State>>, down: bool) {
    let nav = state.borrow().nav.clone();
    let term = match nav.copy.borrow().as_ref() {
        Some(cs) => cs.term.clone(),
        None => return,
    };
    let widget = term.widget();
    let grid = TermGrid::new(widget);
    let cur = match nav.copy.borrow().as_ref() {
        Some(cs) => cs.engine.cursor(),
        None => return,
    };
    let m = cursor_mark(&grid, cur);
    let (next, searching) = {
        let f = nav.find.borrow();
        match f.pages.first() {
            Some(p) => {
                let searching = p.found.percent().is_some();
                if down {
                    (
                        scan::after(&p.found.hits, m).or_else(|| p.found.hits.first().map(|_| 0)),
                        searching,
                    )
                } else {
                    let above = scan::before(&p.found.hits, m);
                    if above.is_none() && searching {
                        (None, true)
                    } else {
                        (
                            above.or_else(|| p.found.hits.last().map(|_| p.found.hits.len() - 1)),
                            searching,
                        )
                    }
                }
            }
            None => (None, false),
        }
    };
    if !down && searching && next.is_none() {
        toast(state, "STILL SEARCHING ABOVE", 1500);
        return;
    }
    let idx = match next {
        Some(i) => i,
        None => {
            toast(state, "NO MATCH", 1500);
            return;
        }
    };
    let hit = {
        let f = nav.find.borrow();
        f.pages.first().and_then(|p| p.found.hits.get(idx).copied())
    };
    let hit = match hit {
        Some(h) => h,
        None => {
            toast(state, "NO MATCH", 1500);
            return;
        }
    };
    let pos = hit_pos(&grid, hit.start);
    if let Some(cs) = nav.copy.borrow_mut().as_mut() {
        cs.engine.go(&grid, pos);
    }
    nav.find.borrow_mut().cur = Some((0, idx));
    follow(state);
}

pub(crate) fn copy_key(
    state: &Rc<RefCell<State>>,
    keyval: gdk::Key,
    ctrl: bool,
    shift: bool,
    alt: bool,
    cmd: bool,
) -> bool {
    let nav = state.borrow().nav.clone();
    let term = match nav.copy.borrow().as_ref() {
        Some(cs) => cs.term.clone(),
        None => return false,
    };
    let active = match active_term(state) {
        Some(t) => t,
        None => {
            copy_leave(state);
            return false;
        }
    };
    if !Rc::ptr_eq(&active, &term) {
        copy_leave(state);
        return false;
    }
    let widget = term.widget();
    if widget.root().is_none() {
        copy_leave(state);
        return false;
    }
    if is_modifier_key(keyval) {
        return true;
    }
    match userkeysglue::copy_press(state, keyval, ctrl, shift, alt, cmd) {
        userkeysglue::CopyUse::Swallowed => return true,
        userkeysglue::CopyUse::Action { id, index, digit, name } => {
            match id.as_str() {
                "ghost-accept" | "ghost-word" | "ghost-hide" | "resolve"
                | "word-move" | "line-move" | "word-delete" | "line-delete"
                | "open-link" => return true,
                "copy-mode" => {
                    copy_leave(state);
                    return true;
                }
                _ => {
                    if !copy_action(state, &id) {
                        userkeysglue::run_hit(state, &id, index, digit, &name);
                    }
                    return true;
                }
            }
        }
        userkeysglue::CopyUse::NotMine => {}
    }
    let letter = keyval
        .to_unicode()
        .map(|c| c.is_ascii_alphabetic())
        .unwrap_or(false);
    if alt || cmd || (ctrl && (shift || !letter)) {
        let key = normalize_key(keyval);
        let mut shift_arg = shift;
        if key == "+" || key == "-" {
            shift_arg = false;
        }
        let action = keymap::action_for(
            ctrl,
            shift_arg,
            alt,
            cmd,
            &key,
            keymap::is_mac(),
            &is_supported,
        );
        match action {
            Some("copy-mode") => {
                copy_leave(state);
                return true;
            }
            Some(id) => {
                if copy_action(state, id) {
                    return true;
                }
                return false;
            }
            None => return true,
        }
    }
    let k = if ctrl {
        let ch = match keyval.to_unicode() {
            Some(c) => c.to_ascii_lowercase(),
            None => return true,
        };
        Key::Ctrl(ch)
    } else {
        match keyval {
            gdk::Key::Up | gdk::Key::KP_Up => Key::Up,
            gdk::Key::Down | gdk::Key::KP_Down => Key::Down,
            gdk::Key::Left | gdk::Key::KP_Left => Key::Left,
            gdk::Key::Right | gdk::Key::KP_Right => Key::Right,
            gdk::Key::Home | gdk::Key::KP_Home => Key::Home,
            gdk::Key::End | gdk::Key::KP_End => Key::End,
            gdk::Key::Page_Up | gdk::Key::KP_Page_Up => Key::PageUp,
            gdk::Key::Page_Down | gdk::Key::KP_Page_Down => Key::PageDown,
            gdk::Key::Return | gdk::Key::KP_Enter => Key::Enter,
            gdk::Key::Escape => Key::Esc,
            gdk::Key::BackSpace => Key::Backspace,
            gdk::Key::Tab => Key::Tab,
            _ => match keyval.to_unicode() {
                Some(ch) => Key::Char(ch),
                None => return true,
            },
        }
    };
    run(state, k);
    true
}

pub(crate) fn copy_line(state: &Rc<RefCell<State>>) -> String {
    let nav = state.borrow().nav.clone();
    let cs = nav.copy.borrow();
    let cs = match cs.as_ref() {
        Some(cs) => cs,
        None => return "COPYMODE open=false".to_string(),
    };
    let term = cs.term.clone();
    let widget = term.widget();
    let grid = TermGrid::new(widget);
    let cur = cs.engine.cursor();
    let view = cs.engine.view();
    let sel = match cs.engine.selection() {
        None => "none",
        Some((_, _, Shape::Chars)) => "chars",
        Some((_, _, Shape::Lines)) => "lines",
        Some((_, _, Shape::Block)) => "block",
    };
    let sign = nav.layer.sign();
    let (hits, select, ticks, _) = nav.layer.counts();
    let cell = grid
        .cells(cur.row)
        .get(cur.col)
        .cloned()
        .unwrap_or_default();
    format!(
        "COPYMODE open=true row={} col={} top={} sel={} sign=\"{}\" marks={},{},{} cell=\"{}\"",
        cur.row - grid.first(),
        cur.col,
        view.top - grid.first(),
        sel,
        sign,
        hits,
        select,
        ticks,
        cell
    )
}

fn key_named(name: &str) -> Option<Key> {
    match name {
        "Esc" => Some(Key::Esc),
        "Enter" => Some(Key::Enter),
        "Up" => Some(Key::Up),
        "Down" => Some(Key::Down),
        "Left" => Some(Key::Left),
        "Right" => Some(Key::Right),
        "Home" => Some(Key::Home),
        "End" => Some(Key::End),
        "PageUp" => Some(Key::PageUp),
        "PageDown" => Some(Key::PageDown),
        "Backspace" => Some(Key::Backspace),
        _ => {
            if let Some(rest) = name.strip_prefix("ctrl+") {
                let mut it = rest.chars();
                let ch = it.next()?;
                if it.next().is_some() {
                    return None;
                }
                Some(Key::Ctrl(ch.to_ascii_lowercase()))
            } else {
                let mut it = name.chars();
                let ch = it.next()?;
                if it.next().is_some() {
                    return None;
                }
                Some(Key::Char(ch))
            }
        }
    }
}

pub(crate) fn copy_script(state: &Rc<RefCell<State>>, name: &str) {
    if let Some(k) = key_named(name) {
        run(state, k);
    }
}

fn search(state: &Rc<RefCell<State>>, text: &str, opts: FindOpts) -> Result<(), String> {
    let nav = state.borrow().nav.clone();
    {
        let mut f = nav.find.borrow_mut();
        f.text = text.to_string();
        f.opts = opts;
        f.error.clear();
    }
    if text.is_empty() {
        clear_pages(&nav);
        nav.find.borrow_mut().cur = None;
        return Ok(());
    }
    let t0 = std::time::Instant::now();
    let re = match scan::compile(
        text,
        scan::Opts {
            regex: opts.regex,
            case: opts.case,
            word: opts.word,
        },
    ) {
        Ok(Some(re)) => re,
        Ok(None) => {
            clear_pages(&nav);
            nav.find.borrow_mut().cur = None;
            return Ok(());
        }
        Err(e) => {
            clear_pages(&nav);
            nav.find.borrow_mut().cur = None;
            nav.find.borrow_mut().error = e.clone();
            return Err(e);
        }
    };
    let in_copy = nav.copy.borrow().is_some();
    let terms: Vec<Rc<Term>> = if in_copy {
        match nav.copy.borrow().as_ref() {
            Some(cs) => vec![cs.term.clone()],
            None => Vec::new(),
        }
    } else if opts.all {
        all_terms(state)
    } else {
        match active_term(state) {
            Some(t) => vec![t],
            None => Vec::new(),
        }
    };
    let old_info = {
        let f = nav.find.borrow();
        f.cur.and_then(|(pi, hi)| {
            f.pages.get(pi).and_then(|p| {
                p.found
                    .hits
                    .get(hi)
                    .map(|h| (Rc::as_ptr(&p.term), h.start))
            })
        })
    };
    let old_pages = {
        let mut f = nav.find.borrow_mut();
        std::mem::take(&mut f.pages)
    };
    let mut old_map: HashMap<*const Term, Page> = HashMap::new();
    for p in old_pages {
        old_map.insert(Rc::as_ptr(&p.term), p);
    }
    let key = format!("{}|{}{}{}", text, opts.regex, opts.case, opts.word);
    let mut pages: Vec<Page> = Vec::new();
    for term in terms {
        let widget = term.widget();
        let grid = TermGrid::new(widget);
        let first = grid.first();
        let last = grid.last();
        let cols = grid.cols();
        let key_ptr = Rc::as_ptr(&term);
        let mut reuse = old_map.remove(&key_ptr);
        if let Some(p) = reuse.as_mut() {
            if let Some(id) = p.handler.take() {
                let _ = p.term.widget().disconnect(id);
            }
        }
        let mut found = match reuse.as_mut() {
            Some(p) => {
                if p.found.keep(&key, cols, first, last).is_some() {
                    std::mem::replace(
                        &mut p.found,
                        deepfind::Found::new(&key, cols, first, last),
                    )
                } else {
                    deepfind::Found::new(&key, cols, first, last)
                }
            }
            None => deepfind::Found::new(&key, cols, first, last),
        };
        let split = found.split();
        let rows = grid.rows(split, last + 1);
        let hits = scan::find(&rows, split, &re);
        found.near(hits);
        found.advance(last, &|r| deepfind::line_start(r, first, &|x| grid.wrapped(x)));
        let dirty = Rc::new(Cell::new(false));
        let w = weak(state);
        let dirty2 = dirty.clone();
        let id = widget.connect_contents_changed(move |_| {
            dirty2.set(true);
            with_state(&w, |st| {
                crate::crash::guard("find-contents", || schedule(st));
            });
        });
        pages.push(Page {
            term,
            found,
            dirty,
            handler: Some(id),
        });
    }
    for (_, p) in old_map {
        if let Some(id) = p.handler {
            let _ = p.term.widget().disconnect(id);
        }
    }
    let cost = t0.elapsed().as_millis() as u64;
    nav.cost_ms.set(cost);
    let mut new_cur = None;
    if let Some((term_ptr, m)) = old_info {
        for (pi, p) in pages.iter().enumerate() {
            if Rc::as_ptr(&p.term) == term_ptr {
                if let Some(hi) = p.found.hits.iter().position(|h| h.start == m) {
                    new_cur = Some((pi, hi));
                }
                break;
            }
        }
    }
    let gen = {
        let mut f = nav.find.borrow_mut();
        f.pages = pages;
        f.cur = new_cur;
        f.re = Some(re);
        f.gen += 1;
        f.t0 = Some(t0);
        f.took = None;
        f.gen
    };
    walk(state, gen);
    Ok(())
}

fn finish_walk(nav: &Rc<TextNav>) {
    let mut f = nav.find.borrow_mut();
    if f.took.is_none() {
        if let Some(t0) = f.t0 {
            f.took = Some(t0.elapsed().as_millis() as u64);
        }
    }
}

fn walk(state: &Rc<RefCell<State>>, gen: u64) {
    let nav = state.borrow().nav.clone();
    let has_next = nav
        .find
        .borrow()
        .pages
        .iter()
        .any(|p| p.found.next().is_some());
    if !has_next {
        finish_walk(&nav);
        return;
    }
    let w = weak(state);
    let nav_c = nav.clone();
    let mut last_status = std::time::Instant::now();
    crate::timers::slices(move || {
        crate::crash::guard("find-walk", || {
            let state = match w.upgrade() {
                Some(s) => s,
                None => return glib::ControlFlow::Break,
            };
            let mut stop = false;
            let mut redraw_now = false;
            let mut status_now = false;
            let mut page_idx: Option<usize> = None;
            let mut range: Option<(i64, i64)> = None;
            {
                let f = nav_c.find.borrow();
                if f.gen != gen || f.re.is_none() {
                    return glib::ControlFlow::Break;
                }
                for (i, p) in f.pages.iter().enumerate() {
                    if let Some(r) = p.found.next() {
                        page_idx = Some(i);
                        range = Some(r);
                        break;
                    }
                }
            }
            let (pi, from, to) = match (page_idx, range) {
                (Some(i), Some((a, b))) => (i, a, b),
                _ => {
                    finish_walk(&nav_c);
                    return glib::ControlFlow::Break;
                }
            };
            let term = {
                let f = nav_c.find.borrow();
                match f.pages.get(pi) {
                    Some(p) => p.term.clone(),
                    None => {
                        finish_walk(&nav_c);
                        return glib::ControlFlow::Break;
                    }
                }
            };
            let re = {
                let f = nav_c.find.borrow();
                match f.re.clone() {
                    Some(r) => r,
                    None => {
                        finish_walk(&nav_c);
                        return glib::ControlFlow::Break;
                    }
                }
            };
            let grid = TermGrid::new(term.widget());
            let page_cols = {
                let f = nav_c.find.borrow();
                f.pages.get(pi).map(|p| p.found.cols())
            };
            let cols_bad = match page_cols {
                Some(c) => c != grid.cols(),
                None => true,
            };
            if to > grid.last() + 1 || from < grid.first() || cols_bad {
                if let Some(p) = nav_c.find.borrow_mut().pages.get_mut(pi) {
                    p.dirty.set(true);
                }
                crate::crash::guard("find-walk", || schedule(&state));
                finish_walk(&nav_c);
                return glib::ControlFlow::Break;
            }
            let from = deepfind::line_start(from, grid.first(), &|x| grid.wrapped(x));
            let rows = grid.rows(from, to);
            let hits = scan::find(&rows, from, &re);
            let mut need_first = false;
            {
                let mut f = nav_c.find.borrow_mut();
                if f.gen != gen {
                    return glib::ControlFlow::Break;
                }
                let n = match f.pages.get_mut(pi) {
                    Some(p) => p.found.older(from, hits),
                    None => 0,
                };
                if let Some((cpi, hi)) = f.cur {
                    if cpi == pi {
                        f.cur = Some((cpi, hi + n));
                    }
                }
                if f.cur.is_none() {
                    let has_hits = f
                        .pages
                        .get(pi)
                        .map(|p| !p.found.hits.is_empty())
                        .unwrap_or(false);
                    if has_hits {
                        need_first = true;
                    }
                }
            }
            if need_first {
                let fb = state.borrow().findbar.clone();
                if fb.is_open() {
                    let in_copy = nav_c.copy.borrow().is_some();
                    let first_cur = choose_first(&state, &nav_c, in_copy);
                    nav_c.find.borrow_mut().cur = first_cur;
                    if first_cur.is_some() {
                        show_hit(&state);
                    }
                }
            }
            let now = std::time::Instant::now();
            if now.duration_since(last_status).as_millis() >= 150 {
                last_status = now;
                status_now = true;
            }
            let more = nav_c
                .find
                .borrow()
                .pages
                .iter()
                .any(|p| p.found.next().is_some());
            if !more {
                finish_walk(&nav_c);
                status_now = true;
                redraw_now = true;
                stop = true;
            }
            if status_now {
                let fb = state.borrow().findbar.clone();
                if fb.is_open() {
                    let st = status(&state);
                    fb.set_status(&st);
                }
            }
            if redraw_now {
                redraw(&state);
            }
            if stop {
                glib::ControlFlow::Break
            } else {
                glib::ControlFlow::Continue
            }
        })
        .unwrap_or(glib::ControlFlow::Break)
    });
}

/// Select every line of the active terminal in copy mode.
pub(crate) fn select_everything(state: &Rc<RefCell<State>>) {
    let term = match active_term(state) {
        Some(t) => t,
        None => return,
    };
    if !copy_on(state, &term) {
        copy_start(state);
    }
    let nav = state.borrow().nav.clone();
    let shape = {
        let c = nav.copy.borrow();
        match c.as_ref() {
            Some(cs) => cs.engine.selection().map(|(_, _, s)| s),
            None => return,
        }
    };
    if let Some(s) = shape {
        let key = match s {
            Shape::Chars => Key::Char('v'),
            Shape::Lines => Key::Char('V'),
            Shape::Block => Key::Ctrl('v'),
        };
        run(state, key);
    }
    run(state, Key::Char('g'));
    run(state, Key::Char('V'));
    run(state, Key::Char('G'));
    toast(state, "ALL LINES SELECTED  \u{00b7}  Y COPIES  \u{00b7}  ESC LEAVES", 2500);
}

pub(crate) fn find_changed(state: &Rc<RefCell<State>>, text: &str, opts: FindOpts) -> String {
    let fb = state.borrow().findbar.clone();
    if !fb.is_open() {
        return String::new();
    }
    let nav = state.borrow().nav.clone();
    if let Err(e) = search(state, text, opts) {
        redraw(state);
        return e;
    }
    if text.is_empty() {
        redraw(state);
        return String::new();
    }
    let in_copy = nav.copy.borrow().is_some();
    let first_cur = choose_first(state, &nav, in_copy);
    nav.find.borrow_mut().cur = first_cur;
    if first_cur.is_some() {
        show_hit(state);
    } else {
        redraw(state);
    }
    status(state)
}

fn choose_first(state: &Rc<RefCell<State>>, nav: &Rc<TextNav>, in_copy: bool) -> Option<(usize, usize)> {
    let f = nav.find.borrow();
    if f.pages.is_empty() {
        return None;
    }
    if in_copy {
        let (down, cur, _view) = match nav.copy.borrow().as_ref() {
            Some(cs) => match cs.pending {
                Some((d, p, v)) => (d, p, v),
                None => (f.down, cs.engine.cursor(), cs.engine.view()),
            },
            None => return None,
        };
        let term = nav.copy.borrow().as_ref().map(|cs| cs.term.clone());
        let term = match term {
            Some(t) => t,
            None => return None,
        };
        let grid = TermGrid::new(term.widget());
        let m = cursor_mark(&grid, cur);
        let p = &f.pages[0];
        let idx = if down {
            scan::after(&p.found.hits, m).or_else(|| p.found.hits.first().map(|_| 0))
        } else {
            scan::before(&p.found.hits, m)
                .or_else(|| p.found.hits.last().map(|_| p.found.hits.len() - 1))
        };
        return idx.map(|i| (0, i));
    }
    let active = active_term(state);
    let active_ptr = active.as_ref().map(|t| Rc::as_ptr(t));
    let mut active_idx = None;
    for (i, p) in f.pages.iter().enumerate() {
        if Some(Rc::as_ptr(&p.term)) == active_ptr {
            active_idx = Some(i);
            break;
        }
    }
    if let Some(i) = active_idx {
        let p = &f.pages[i];
        let widget = p.term.widget();
        let top = crate::term::top_row(widget);
        let rows = crate::term::page_rows(widget);
        let last_row = (top + rows).floor() as i64;
        let m = scan::Mark {
            row: last_row,
            byte: usize::MAX,
        };
        if let Some(idx) = scan::at_or_before(&p.found.hits, m) {
            return Some((i, idx));
        }
        if !p.found.hits.is_empty() {
            return Some((i, 0));
        }
    }
    for (i, p) in f.pages.iter().enumerate() {
        if !p.found.hits.is_empty() {
            return Some((i, 0));
        }
    }
    None
}

fn status(state: &Rc<RefCell<State>>) -> String {
    let nav = state.borrow().nav.clone();
    let f = nav.find.borrow();
    if f.text.is_empty() {
        return String::new();
    }
    if !f.error.is_empty() {
        return f.error.clone();
    }
    let total: usize = f.pages.iter().map(|p| p.found.hits.len()).sum();
    let cur = f.cur;
    let (page_idx, hit_idx) = match cur {
        Some((pi, hi)) => (pi, hi),
        None => (0, 0),
    };
    let this = f.pages.get(page_idx).map(|p| p.found.hits.len()).unwrap_or(0);
    let elsewhere = total.saturating_sub(this);
    let current = match cur {
        Some(_) if total > 0 => Some(hit_idx),
        _ => None,
    };
    let percent = f.pages.iter().filter_map(|p| p.found.percent()).min();
    let text = scan::count_text(current, this, elsewhere);
    deepfind::status(&text, percent)
}

fn step_pages(lens: &[usize], cur: Option<(usize, usize)>, down: bool) -> Option<(usize, usize)> {
    let total: usize = lens.iter().sum();
    if total == 0 {
        return None;
    }
    let n = lens.len();
    let (mut pi, hi) = match cur {
        Some((p, h)) => (p, h),
        None => {
            if down {
                for i in 0..n {
                    if lens[i] > 0 {
                        return Some((i, 0));
                    }
                }
            } else {
                for i in (0..n).rev() {
                    if lens[i] > 0 {
                        return Some((i, lens[i] - 1));
                    }
                }
            }
            return None;
        }
    };
    if pi >= n {
        pi = 0;
    }
    let len = lens[pi];
    if len == 0 {
        for k in 1..=n {
            let i = if down { (pi + k) % n } else { (pi + n - k) % n };
            if lens[i] > 0 {
                return Some((i, if down { 0 } else { lens[i] - 1 }));
            }
        }
        return None;
    }
    if down {
        if hi + 1 < len {
            return Some((pi, hi + 1));
        }
        for k in 1..=n {
            let i = (pi + k) % n;
            if lens[i] > 0 {
                return Some((i, 0));
            }
        }
        Some((pi, 0))
    } else {
        if hi > 0 {
            return Some((pi, hi - 1));
        }
        for k in 1..=n {
            let i = (pi + n - k) % n;
            if lens[i] > 0 {
                return Some((i, lens[i] - 1));
            }
        }
        Some((pi, len - 1))
    }
}

pub(crate) fn find_step(state: &Rc<RefCell<State>>, down: bool) -> String {
    let nav = state.borrow().nav.clone();
    let dirty = nav.find.borrow().pages.iter().any(|p| p.dirty.get());
    if dirty {
        let text = nav.find.borrow().text.clone();
        let opts = nav.find.borrow().opts;
        let _ = search(state, &text, opts);
    }
    let lens: Vec<usize> = nav
        .find
        .borrow()
        .pages
        .iter()
        .map(|p| p.found.hits.len())
        .collect();
    let cur = nav.find.borrow().cur;
    let searching = nav
        .find
        .borrow()
        .pages
        .iter()
        .any(|p| p.found.percent().is_some());
    if !down && searching {
        if let Some((_, hi)) = cur {
            if hi == 0 {
                return status(state);
            }
        }
    }
    if let Some((pi, hi)) = step_pages(&lens, cur, down) {
        nav.find.borrow_mut().cur = Some((pi, hi));
        show_hit(state);
    }
    status(state)
}

fn show_hit(state: &Rc<RefCell<State>>) {
    let nav = state.borrow().nav.clone();
    let (pi, hi) = match nav.find.borrow().cur {
        Some(c) => c,
        None => return,
    };
    let (term, hit) = {
        let f = nav.find.borrow();
        let p = match f.pages.get(pi) {
            Some(p) => p,
            None => return,
        };
        let hit = match p.found.hits.get(hi) {
            Some(h) => *h,
            None => return,
        };
        (p.term.clone(), hit)
    };
    let active = active_term(state);
    let same = active.as_ref().map(|t| Rc::ptr_eq(t, &term)).unwrap_or(false);
    if !same {
        let tab_id = {
            let s = state.borrow();
            let mut found = None;
            for t in s.tabs.iter() {
                if t.panes.terms().iter().any(|x| Rc::ptr_eq(x, &term)) {
                    found = Some(t.id);
                    break;
                }
            }
            found
        };
        if let Some(id) = tab_id {
            switch_to_tab(state, id);
            let panes = {
                let s = state.borrow();
                s.tabs
                    .iter()
                    .find(|t| t.id == id)
                    .map(|t| t.panes.clone())
            };
            if let Some(panes) = panes {
                panes.set_active(&term);
            }
        }
        let fb = state.borrow().findbar.clone();
        fb.refocus();
    }
    nav.attach(state, &term);
    let in_copy = nav.copy.borrow().is_some();
    if in_copy {
        let grid = TermGrid::new(term.widget());
        let pos = hit_pos(&grid, hit.start);
        if let Some(cs) = nav.copy.borrow_mut().as_mut() {
            cs.engine.go(&grid, pos);
        }
        follow(state);
    } else {
        let widget = term.widget();
        let top = crate::term::top_row(widget);
        let page = crate::term::page_rows(widget);
        let row = hit.start.row as f64;
        if row < top || row >= top + page {
            crate::term::set_top_row(widget, row - page / 2.0);
        }
        redraw(state);
    }
}

pub(crate) fn find_enter(state: &Rc<RefCell<State>>) -> bool {
    let nav = state.borrow().nav.clone();
    let pending = {
        let mut c = nav.copy.borrow_mut();
        match c.as_mut() {
            Some(cs) => cs.pending.take(),
            None => None,
        }
    };
    if let Some((down, _cur, _view)) = pending {
        nav.find.borrow_mut().down = down;
        let fb = state.borrow().findbar.clone();
        fb.close();
        return true;
    }
    false
}

pub(crate) fn find_closed(state: &Rc<RefCell<State>>) {
    let nav = state.borrow().nav.clone();
    let in_copy = nav.copy.borrow().is_some();
    if in_copy {
        let pending = {
            let mut c = nav.copy.borrow_mut();
            match c.as_mut() {
                Some(cs) => cs.pending.take(),
                None => None,
            }
        };
        if let Some((_down, cur, view)) = pending {
            let term = nav.copy.borrow().as_ref().map(|cs| cs.term.clone());
            if let Some(term) = term {
                let grid = TermGrid::new(term.widget());
                if let Some(cs) = nav.copy.borrow_mut().as_mut() {
                    cs.engine.go(&grid, cur);
                    cs.engine.set_view(&grid, view);
                }
            }
            clear_pages(&nav);
            nav.find.borrow_mut().cur = None;
            redraw(state);
        }
    } else {
        clear_pages(&nav);
        nav.find.borrow_mut().cur = None;
        nav.find.borrow_mut().text.clear();
        nav.detach(state);
        nav.layer.clear();
    }
    let panes = {
        let s = state.borrow();
        s.tabs
            .iter()
            .find(|t| t.id == s.active_id)
            .map(|t| t.panes.clone())
    };
    if let Some(panes) = panes {
        panes.focus_active();
    }
}

fn schedule(state: &Rc<RefCell<State>>) {
    let nav = state.borrow().nav.clone();
    if nav.timer.get() {
        return;
    }
    nav.timer.set(true);
    let ms = (10 * nav.cost_ms.get()).max(60);
    let w = weak(state);
    crate::timers::timeout_add_local_once(Duration::from_millis(ms), move || {
        with_state(&w, |st| {
            crate::crash::guard("nav-refresh", || refresh(st));
        });
    });
}

fn refresh(state: &Rc<RefCell<State>>) {
    let nav = state.borrow().nav.clone();
    nav.timer.set(false);
    let in_copy = nav.copy.borrow().is_some();
    if in_copy {
        let term = nav.copy.borrow().as_ref().map(|cs| cs.term.clone());
        if let Some(term) = term {
            let widget = term.widget();
            let cols = widget.column_count();
            let old_cols = nav.copy.borrow().as_ref().map(|cs| cs.cols).unwrap_or(cols);
            if cols != old_cols {
                copy_leave(state);
                return;
            }
            if let Some(adj) = widget.vadjustment() {
                if let Some(cs) = nav.copy.borrow_mut().as_mut() {
                    cs.upper = adj.upper();
                }
            }
            let top = crate::term::top_row(widget).ceil() as i64;
            let rows = crate::term::page_rows(widget).floor().max(1.0) as i64;
            let view = View { top, rows };
            let grid = TermGrid::new(widget);
            if let Some(cs) = nav.copy.borrow_mut().as_mut() {
                if cs.engine.view().rows != rows {
                    cs.engine.set_view(&grid, view);
                }
            }
        }
    }
    let dirty = nav.find.borrow().pages.iter().any(|p| p.dirty.get());
    if dirty {
        let text = nav.find.borrow().text.clone();
        let opts = nav.find.borrow().opts;
        let _ = search(state, &text, opts);
        let fb = state.borrow().findbar.clone();
        if fb.is_open() {
            let st = status(state);
            fb.set_status(&st);
        }
    }
    redraw(state);
}

fn redraw(state: &Rc<RefCell<State>>) {
    let nav = state.borrow().nav.clone();
    let in_copy = nav.copy.borrow().is_some();
    let term = if in_copy {
        nav.copy.borrow().as_ref().map(|cs| cs.term.clone())
    } else {
        let f = nav.find.borrow();
        f.cur.and_then(|(pi, _)| f.pages.get(pi).map(|p| p.term.clone()))
    };
    let term = match term {
        Some(t) => t,
        None => {
            nav.layer.clear();
            return;
        }
    };
    let widget = term.widget();
    let top = crate::term::top_row(widget);
    let page = crate::term::page_rows(widget);
    let first = top.floor() as i64;
    let last = (top + page).floor() as i64;
    let grid = TermGrid::new(widget);
    let mut spans: Vec<Span> = Vec::new();
    if in_copy {
        if let Some(cs) = nav.copy.borrow().as_ref() {
            if let Some((a, b, shape)) = cs.engine.selection() {
                for row in first..=last {
                    let ranges = gridtext::selection_ranges(&grid, a, b, shape, row);
                    if let Some((from, to)) = ranges {
                        if from < to {
                            spans.push(Span {
                                row,
                                from,
                                to,
                                tone: Tone::Select,
                            });
                        }
                    }
                }
            }
        }
    }
    let cur_hit = nav.find.borrow().cur;
    let (hits, base, ticks): (Vec<scan::Hit>, usize, Vec<usize>) = {
        let f = nav.find.borrow();
        let pi = cur_hit.map(|(pi, _)| pi).unwrap_or(0);
        match f.pages.get(pi) {
            Some(p) => {
                let range = scan::rows_between(&p.found.hits, first, last);
                let hits: Vec<scan::Hit> = p
                    .found
                    .hits
                    .iter()
                    .skip(range.start)
                    .take(range.end.saturating_sub(range.start))
                    .copied()
                    .collect();
                let height = widget.height().max(1) as usize;
                let ticks = scan::ticks(&p.found.hits, grid.first(), grid.last(), height);
                (hits, range.start, ticks)
            }
            None => (Vec::new(), 0, Vec::new()),
        }
    };
    for (off, hit) in hits.iter().enumerate() {
        let idx = base + off;
        let tone = if cur_hit.map(|(_, hi)| hi) == Some(idx) {
            Tone::Current
        } else {
            Tone::Hit
        };
        let mut row = hit.start.row;
        let mut start_byte = hit.start.byte;
        while row <= hit.end.row {
            let end_byte = if row == hit.end.row {
                hit.end.byte
            } else {
                usize::MAX
            };
            if row >= first && row <= last {
                let cells = grid.cells(row);
                let from = gridtext::col_of_byte(&cells, start_byte);
                let to = if end_byte == usize::MAX {
                    cells.len()
                } else {
                    gridtext::col_of_byte(&cells, end_byte)
                };
                if from < to {
                    spans.push(Span {
                        row,
                        from,
                        to,
                        tone,
                    });
                }
            }
            row += 1;
            start_byte = 0;
        }
    }
    if in_copy {
        if let Some(cs) = nav.copy.borrow().as_ref() {
            let cur = cs.engine.cursor();
            if cur.row >= first && cur.row <= last {
                let cells = grid.cells(cur.row);
                let w = gridtext::width_at(&cells, cur.col, grid.cols());
                if w > 0 {
                    spans.push(Span {
                        row: cur.row,
                        from: cur.col,
                        to: cur.col + w,
                        tone: Tone::Cursor,
                    });
                }
            }
        }
    }
    let cw = widget.char_width() as f64;
    let ch = widget.char_height() as f64;
    let any = !ticks.is_empty();
    nav.layer.show(spans, ticks, cw, ch, top);
    let sign = if in_copy {
        let cs = nav.copy.borrow();
        if let Some(cs) = cs.as_ref() {
            let mut s = cs.engine.line(&grid);
            let st = status(state);
            if !st.is_empty() && any {
                s.push_str("  \u{00b7}  ");
                s.push_str(&st);
            }
            if cs.upper > cs.entry_upper + 0.5 {
                s.push_str("  \u{00b7}  NEW OUTPUT");
            }
            Some(s)
        } else {
            None
        }
    } else {
        None
    };
    nav.layer.set_sign(sign.as_deref());
}

pub(crate) fn find_info(state: &Rc<RefCell<State>>) -> String {
    let nav = state.borrow().nav.clone();
    let f = nav.find.borrow();
    let hits: usize = f.pages.iter().map(|p| p.found.hits.len()).sum();
    let percent = f.pages.iter().filter_map(|p| p.found.percent()).min();
    let percent_s = match percent {
        Some(p) => p.to_string(),
        None => "-".to_string(),
    };
    let ms = match f.took {
        Some(t) => t,
        None => match f.t0 {
            Some(t0) => t0.elapsed().as_millis() as u64,
            None => 0,
        },
    };
    let cut = f.pages.iter().any(|p| p.found.cut());
    format!(
        "FINDINFO hits={} searching={} ms={} cut={}",
        hits, percent_s, ms, cut
    )
}

pub(crate) fn copy_clean(term: &vte4::Terminal) -> bool {
    // VTE 0.84 returns whole lines for a block selection while bidi is off; turn it on for the read.
    let bidi = term.enables_bidi();
    if !bidi {
        term.set_enable_bidi(true);
    }
    let text = term.text_selected(vte4::Format::Text).map(|t| t.to_string());
    if !bidi {
        term.set_enable_bidi(false);
    }
    let text = match text {
        Some(t) => t,
        None => return false,
    };
    if text.is_empty() {
        return false;
    }
    let tidy = clip_text(&text);
    if tidy.is_empty() {
        return false;
    }
    if let Some(display) = gdk::Display::default() {
        display.clipboard().set_text(&tidy);
    }
    true
}

fn clip_text(text: &str) -> String {
    let tidy = gridtext::tidy(text);
    tidy.trim_end_matches(|c| c == '\n' || c == '\r' || c == ' ' || c == '\t')
        .to_string()
}

pub(crate) const WORD_CHARS: &str = "-#%&+,./=?@\\_~\u{00b7}";

pub(crate) fn before_word_click(term: &vte4::Terminal, n_press: i32, x: f64, y: f64) {
    if n_press == 1 {
        term.set_word_char_exceptions(WORD_CHARS);
        return;
    }
    if n_press != 2 {
        return;
    }
    let cw = term.char_width() as f64;
    let ch = term.char_height() as f64;
    if cw <= 0.0 || ch <= 0.0 {
        return;
    }
    let col = (x / cw).floor() as i64;
    let top = crate::term::top_row(term);
    let row = (top + y / ch).floor() as i64;
    let grid = TermGrid::new(term);
    let mut start = row;
    let mut n = 0;
    while start > grid.first() && grid.wrapped(start - 1) && n < 20 {
        start -= 1;
        n += 1;
    }
    let mut end = row;
    n = 0;
    while end < grid.last() && grid.wrapped(end) && n < 20 {
        end += 1;
        n += 1;
    }
    let mut line = String::new();
    let mut byte = 0usize;
    for r in start..=end {
        let t = grid.text(r);
        if r == row {
            let cells = grid.cells(r);
            let mut b = 0usize;
            for c in 0..col.max(0) as usize {
                if let Some(cell) = cells.get(c) {
                    b += cell.len();
                }
            }
            byte = line.len() + b;
        }
        line.push_str(&t);
    }
    if let Some(link) = crate::links::at(&line, byte) {
        if let Some(slice) = line.get(link.start..link.end) {
            let chars = gridtext::word_chars_for(slice);
            term.set_word_char_exceptions(&chars);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pushed_detects_output_at_bottom() {
        assert!(pushed(10.0, 100.0, 90.0, 120.0, 30.0));
        assert!(!pushed(10.0, 100.0, 10.0, 100.0, 30.0));
        assert!(!pushed(10.0, 100.0, 50.0, 120.0, 30.0));
    }

    #[test]
    fn pushed_ignores_wheel() {
        assert!(!pushed(50.0, 100.0, 40.0, 100.0, 30.0));
        assert!(!pushed(50.0, 100.0, 50.0, 100.0, 30.0));
    }

    #[test]
    fn clip_text_drops_trailing_feeds() {
        assert_eq!(clip_text("12\n34 \n56\n"), "12\n34\n56");
        assert_eq!(clip_text("a\n\n"), "a");
        assert_eq!(clip_text("\n\n"), "");
        assert_eq!(clip_text(""), "");
        assert_eq!(clip_text("a\n\nb"), "a\n\nb");
    }

    #[test]
    fn key_names() {
        assert_eq!(key_named("Esc"), Some(Key::Esc));
        assert_eq!(key_named("Enter"), Some(Key::Enter));
        assert_eq!(key_named("PageUp"), Some(Key::PageUp));
        assert_eq!(key_named("ctrl+u"), Some(Key::Ctrl('u')));
        assert_eq!(key_named("j"), Some(Key::Char('j')));
        assert_eq!(key_named("ctrl+"), None);
        assert_eq!(key_named("ab"), None);
    }

    #[test]
    fn step_pages_one_page() {
        assert_eq!(step_pages(&[3], Some((0, 0)), true), Some((0, 1)));
        assert_eq!(step_pages(&[3], Some((0, 2)), true), Some((0, 0)));
        assert_eq!(step_pages(&[3], Some((0, 2)), false), Some((0, 1)));
        assert_eq!(step_pages(&[3], Some((0, 0)), false), Some((0, 2)));
    }

    #[test]
    fn step_pages_three_with_empty_middle() {
        let lens = [2, 0, 2];
        assert_eq!(step_pages(&lens, Some((0, 1)), true), Some((2, 0)));
        assert_eq!(step_pages(&lens, Some((2, 1)), true), Some((0, 0)));
        assert_eq!(step_pages(&lens, Some((2, 0)), false), Some((0, 1)));
        assert_eq!(step_pages(&lens, Some((0, 0)), false), Some((2, 1)));
    }

    #[test]
    fn step_pages_nothing_found() {
        assert_eq!(step_pages(&[], None, true), None);
        assert_eq!(step_pages(&[0, 0], Some((0, 0)), true), None);
        assert_eq!(step_pages(&[0, 0], None, false), None);
    }

    #[test]
    fn step_pages_cur_none() {
        assert_eq!(step_pages(&[2, 0, 3], None, true), Some((0, 0)));
        assert_eq!(step_pages(&[2, 0, 3], None, false), Some((2, 2)));
    }
}
