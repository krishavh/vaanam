use super::*;

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};

use gtk4::glib;
use gtk4::prelude::*;
use vte4::prelude::*;

use crate::bulk;
use crate::gridtext::{self, Grid};
use crate::term::first_row;
use crate::timers::Stop;

const DOT: &str = "  \u{00b7}  ";

struct Work {
    id: u64,
    what: String,
    term: Weak<Term>,
    copy: bool,
    stop: bool,
    since: Instant,
    shown: Option<Instant>,
    percent: i64,
}

thread_local! {
    static WORK: RefCell<Vec<Work>> = RefCell::new(Vec::new());
    static NEXT_ID: Cell<u64> = Cell::new(1);
    static LONGEST: Cell<u64> = Cell::new(0);
}

/// One running work. When it is dropped, its entry goes away.
pub(crate) struct Ticket {
    id: u64,
}

impl Drop for Ticket {
    fn drop(&mut self) {
        let id = self.id;
        let _ = WORK.try_with(|w| {
            if let Ok(mut v) = w.try_borrow_mut() {
                v.retain(|x| x.id != id);
            }
        });
    }
}

fn sign_show(state: &Rc<RefCell<State>>, text: &str) {
    let (label, source) = {
        let st = state.borrow();
        (st.toast_label.clone(), st.toast_source.clone())
    };
    if let Some(id) = source.take() {
        id.stop();
    }
    label.set_text(text);
    label.set_visible(true);
    let source2 = source.clone();
    let label2 = label.clone();
    let id = crate::timers::timeout_add_local_once(Duration::from_millis(1500), move || {
        source2.set(None);
        label2.set_visible(false);
    });
    source.set(Some(id));
}

/// `what`: "COPYING", "SAVING", "READING". `copy`: a copy (then copy mode takes no other key).
pub(crate) fn begin(state: &Rc<RefCell<State>>, term: &Rc<Term>, what: &str, copy: bool) -> Ticket {
    let id = NEXT_ID.with(|n| {
        let id = n.get();
        n.set(id.wrapping_add(1));
        id
    });
    let work = Work {
        id,
        what: what.to_string(),
        term: Rc::downgrade(term),
        copy,
        stop: false,
        since: Instant::now(),
        shown: None,
        percent: 0,
    };
    WORK.with(|w| {
        if let Ok(mut v) = w.try_borrow_mut() {
            v.push(work);
        }
    });
    let text = format!("{}{}ESC STOPS", what, DOT);
    toast(state, &text, 2500);
    Ticket { id }
}

impl Ticket {
    /// The user pressed Esc for this work.
    pub(crate) fn stopped(&self) -> bool {
        WORK.try_with(|w| {
            if let Ok(v) = w.try_borrow() {
                v.iter().find(|x| x.id == self.id).map(|x| x.stop).unwrap_or(false)
            } else {
                false
            }
        })
        .unwrap_or(false)
    }

    /// Remember the percent; show `bulk::sign(what, percent)` at most every 150 ms.
    pub(crate) fn show(&self, state: &Rc<RefCell<State>>, done: i64, total: i64) {
        let pct = bulk::percent(done, total);
        let what = WORK
            .try_with(|w| {
                if let Ok(mut v) = w.try_borrow_mut() {
                    let now = Instant::now();
                    let newest = v.last().map(|x| x.id);
                    let mut out = None;
                    for x in v.iter_mut() {
                        if x.id == self.id {
                            x.percent = pct;
                            if newest == Some(self.id) {
                                let due = match x.shown {
                                    None => now.duration_since(x.since) >= Duration::from_millis(150),
                                    Some(last) => now.duration_since(last) >= Duration::from_millis(150),
                                };
                                if due {
                                    x.shown = Some(now);
                                    out = Some(x.what.clone());
                                }
                            }
                            break;
                        }
                    }
                    out
                } else {
                    None
                }
            })
            .ok()
            .flatten();
        if let Some(what) = what {
            let text = bulk::sign(&what, pct);
            sign_show(state, &text);
        }
    }
}

/// Esc: asks the newest work of the ACTIVE terminal to stop.
pub(crate) fn esc(state: &Rc<RefCell<State>>) -> bool {
    let active = match active_term(state) {
        Some(t) => t,
        None => return false,
    };
    WORK.try_with(|w| {
        if let Ok(mut v) = w.try_borrow_mut() {
            for x in v.iter_mut().rev() {
                if x.stop {
                    continue;
                }
                if let Some(t) = x.term.upgrade() {
                    if Rc::ptr_eq(&t, &active) {
                        x.stop = true;
                        return true;
                    }
                }
            }
        }
        false
    })
    .unwrap_or(false)
}

/// A copy runs that belongs to this terminal and was not asked to stop.
pub(crate) fn copying(term: &Rc<Term>) -> bool {
    WORK.try_with(|w| {
        if let Ok(v) = w.try_borrow() {
            for x in v.iter() {
                if !x.copy || x.stop {
                    continue;
                }
                if let Some(t) = x.term.upgrade() {
                    if Rc::ptr_eq(&t, term) {
                        return true;
                    }
                }
            }
        }
        false
    })
    .unwrap_or(false)
}

/// "BULK running=2 what=\"COPYING\" percent=40 longest=9"
pub(crate) fn info() -> String {
    let longest = LONGEST.with(|c| c.get());
    WORK.try_with(|w| {
        if let Ok(v) = w.try_borrow() {
            if let Some(x) = v.last() {
                return format!(
                    "BULK running={} what=\"{}\" percent={} longest={}",
                    v.len(),
                    x.what,
                    x.percent,
                    longest
                );
            }
        }
        format!("BULK running=0 what=\"\" percent=0 longest={}", longest)
    })
    .unwrap_or_else(|_| format!("BULK running=0 what=\"\" percent=0 longest={}", longest))
}

/// Text into the clipboard without a second copy of it in memory.
pub(crate) fn set_clipboard(text: String) {
    let display = gdk::Display::default();
    let Some(display) = display else {
        eprintln!("bulkglue: no display for clipboard");
        return;
    };
    let clipboard = display.clipboard();
    if text.len() < 1_000_000 {
        clipboard.set_text(&text);
        return;
    }
    let mut text = text;
    text.shrink_to_fit();
    let bytes = glib::Bytes::from_owned(text.into_bytes());
    let provider = gdk::ContentProvider::new_union(&[
        gdk::ContentProvider::for_bytes("text/plain;charset=utf-8", &bytes),
        gdk::ContentProvider::for_bytes("text/plain", &bytes),
    ]);
    if let Err(e) = clipboard.set_content(Some(&provider)) {
        eprintln!("bulkglue: clipboard set_content failed: {}", e);
    }
}

fn note(first: &str, lines: u64, lost: i64) -> String {
    let mut s = if lines == 1 {
        format!("{}{}1 LINE", first, DOT)
    } else {
        format!("{}{}{} LINES", first, DOT, bulk::grouped(lines))
    };
    if lost > 0 {
        s.push_str(DOT);
        s.push_str(&bulk::grouped(lost as u64));
        s.push_str(" OLD LINES WERE GONE");
    }
    s
}

fn too_large_text(size: u64, key: &str) -> String {
    let mut s = format!(
        "TOO LARGE TO COPY{}{}{}SAVE IT AS A FILE OR OPEN THE PAGER",
        DOT,
        bulk::size_text(size),
        DOT
    );
    if !key.is_empty() {
        s.push_str(DOT);
        s.push_str(key);
    }
    s
}

enum Mode {
    Plan {
        plan: bulk::Plan,
        drop_last_break: bool,
    },
    Block {
        row: i64,
        end_row: i64,
        left: usize,
        right: usize,
    },
}

/// Copy the selection from a to b in slices.
pub(crate) fn copy_range(
    state: &Rc<RefCell<State>>,
    term: &Rc<Term>,
    a: gridtext::Pos,
    b: gridtext::Pos,
    shape: gridtext::Shape,
    from_mode: bool,
    first: &'static str,
) {
    if copying(term) {
        return;
    }
    let (a, b) = if a <= b { (a, b) } else { (b, a) };
    let grid = crate::textglue::TermGrid::new(term.widget());
    let gfirst = grid.first();
    let glast = grid.last();
    let mut a = a;
    let mut b = b;
    if a.row < gfirst {
        a.row = gfirst;
    }
    if b.row > glast {
        b.row = glast;
    }
    if a.row > b.row || a.row > glast || b.row < gfirst {
        return;
    }
    if a.row == b.row && a.col > b.col {
        return;
    }

    let mode = match shape {
        gridtext::Shape::Lines => {
            let mut first_row = a.row;
            while first_row > gfirst && grid.wrapped(first_row - 1) {
                first_row -= 1;
            }
            let mut last_row = b.row;
            while last_row < glast && grid.wrapped(last_row) {
                last_row += 1;
            }
            Mode::Plan {
                plan: bulk::Plan::new(first_row, 0, last_row, None),
                drop_last_break: true,
            }
        }
        gridtext::Shape::Chars => {
            let from = match gridtext::selection_ranges(&grid, a, b, shape, a.row) {
                Some((l, _)) => l,
                None => return,
            };
            let end = match gridtext::selection_ranges(&grid, a, b, shape, b.row) {
                Some((_, r)) => r,
                None => return,
            };
            let width = grid.cols();
            if end >= width {
                Mode::Plan {
                    plan: bulk::Plan::new(a.row, from as i64, b.row, None),
                    drop_last_break: true,
                }
            } else {
                Mode::Plan {
                    plan: bulk::Plan::new(a.row, from as i64, b.row, Some(end as i64)),
                    drop_last_break: false,
                }
            }
        }
        gridtext::Shape::Block => {
            let left = a.col.min(b.col);
            let right = a.col.max(b.col);
            Mode::Block {
                row: a.row,
                end_row: b.row,
                left,
                right,
            }
        }
    };

    let ticket = begin(state, term, "COPYING", true);
    let cols = term.widget().column_count();
    let state_weak = Rc::downgrade(state);
    let term_weak = Rc::downgrade(term);
    let mut mode = mode;
    let mut joiner = bulk::Joiner::new();
    let mut lost: i64 = 0;
    let mut block_first = true;

    crate::timers::slices(move || {
        let Some(state) = state_weak.upgrade() else {
            return glib::ControlFlow::Break;
        };
        let Some(term) = term_weak.upgrade() else {
            return glib::ControlFlow::Break;
        };
        if ticket.stopped() {
            toast(&state, &format!("COPY STOPPED{}NOTHING COPIED", DOT), 2000);
            return glib::ControlFlow::Break;
        }
        if from_mode && !crate::textglue::copy_on(&state, &term) {
            return glib::ControlFlow::Break;
        }
        if term.widget().column_count() != cols {
            toast(&state, &format!("THE WIDTH CHANGED{}COPY AGAIN", DOT), 2500);
            return glib::ControlFlow::Break;
        }

        let widget = term.widget();
        let start = Instant::now();
        let mut did = false;
        let mut done = 0i64;
        let mut total = 1i64;

        match &mut mode {
            Mode::Plan { plan, .. } => {
                let first = first_row(widget);
                lost += plan.skip_to(first);
                loop {
                    if did && start.elapsed() >= Duration::from_millis(8) {
                        break;
                    }
                    let Some(p) = plan.next(400) else {
                        break;
                    };
                    did = true;
                    let (text, _) = widget.text_range_format(
                        vte4::Format::Text,
                        p.row,
                        p.col,
                        p.end_row,
                        p.end_col,
                    );
                    if let Some(text) = text {
                        joiner.push(&text);
                    }
                    done = plan.done();
                    total = plan.total();
                }
            }
            Mode::Block {
                row,
                end_row,
                left,
                right,
            } => {
                let first = first_row(widget);
                if first > *row {
                    let skipped = first - *row;
                    lost += skipped;
                    *row = first;
                }
                let grid = crate::textglue::TermGrid::new(widget);
                while *row <= *end_row {
                    if did && start.elapsed() >= Duration::from_millis(8) {
                        break;
                    }
                    let text = grid.text(*row);
                    let piece = match bulk::block_row(&text, *left, *right) {
                        Some(s) => s,
                        None => gridtext::selection_text(
                            &grid,
                            gridtext::Pos {
                                row: *row,
                                col: *left,
                            },
                            gridtext::Pos {
                                row: *row,
                                col: *right,
                            },
                            gridtext::Shape::Block,
                        ),
                    };
                    if !block_first {
                        joiner.push("\n");
                    }
                    block_first = false;
                    joiner.push(&piece);
                    *row += 1;
                    did = true;
                }
                done = (*row - a.row).max(0);
                total = (*end_row - a.row + 1).max(1);
            }
        }

        let elapsed = start.elapsed().as_millis() as u64;
        LONGEST.with(|c| {
            if elapsed > c.get() {
                c.set(elapsed);
            }
        });

        if let Some(size) = bulk::too_large(joiner.len(), done, total, bulk::MAX_BYTES) {
            let mac = keymap::is_mac();
            let key = keymap::pretty(&keymap::first_key("scrollback-pager", mac), mac);
            let text = too_large_text(size, &key);
            toast(&state, &text, 6000);
            return glib::ControlFlow::Break;
        }

        let at_end = match &mode {
            Mode::Plan { plan, .. } => plan.over(),
            Mode::Block { row, end_row, .. } => *row > *end_row,
        };
        if !at_end {
            ticket.show(&state, done, total);
            return glib::ControlFlow::Continue;
        }

        let drop_last_break = match &mode {
            Mode::Plan { drop_last_break, .. } => *drop_last_break,
            Mode::Block { .. } => false,
        };
        let text = std::mem::replace(&mut joiner, bulk::Joiner::new()).finish(drop_last_break);
        if text.trim().is_empty() {
            toast(&state, "NOTHING TO COPY", 1500);
            return glib::ControlFlow::Break;
        }
        let lines = text.bytes().filter(|b| *b == b'\n').count() as u64 + 1;
        set_clipboard(text);
        if from_mode {
            crate::textglue::copy_leave(&state);
        }
        let text = note(first, lines, lost);
        toast(&state, &text, 2500);
        glib::ControlFlow::Break
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn note_text() {
        assert_eq!(note("COPIED", 1, 0), "COPIED  \u{00b7}  1 LINE");
        assert_eq!(note("COPIED", 2, 0), "COPIED  \u{00b7}  2 LINES");
        assert_eq!(
            note("COPIED", 2, 3),
            "COPIED  \u{00b7}  2 LINES  \u{00b7}  3 OLD LINES WERE GONE"
        );
    }

    #[test]
    fn too_large_text_has_key() {
        assert_eq!(
            too_large_text(128_000_000, "Ctrl+Shift+P"),
            "TOO LARGE TO COPY  \u{00b7}  128 MB  \u{00b7}  SAVE IT AS A FILE OR OPEN THE PAGER  \u{00b7}  Ctrl+Shift+P"
        );
        assert_eq!(
            too_large_text(128_000_000, ""),
            "TOO LARGE TO COPY  \u{00b7}  128 MB  \u{00b7}  SAVE IT AS A FILE OR OPEN THE PAGER"
        );
    }
}
