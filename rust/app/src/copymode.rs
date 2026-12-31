//! Copy mode engine: vi-like cursor, selection and view over a terminal grid.

use crate::gridtext::{
    after, before, class, next_word, prev_word, selection_text, snap, word_at, word_end,
    Class, Grid, Pos, Shape,
};

/// The rows on the screen: the first one and how many.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct View {
    pub top: i64,
    pub rows: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Char(char),
    Ctrl(char),
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
    Enter,
    Esc,
    Backspace,
    Tab,
}

/// A selection longer than this many rows is copied in slices by the window.
pub const LONG_ROWS: i64 = 5000;
/// A block selection longer than this many rows is copied in slices by the window.
pub const LONG_BLOCK_ROWS: i64 = 1000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Act {
    Nothing,
    Moved,
    Copy(String),
    CopyRange(Pos, Pos, Shape),
    Empty,
    Leave,
    Search(bool),
    Again(bool),
    Word(String, bool),
}

pub struct Engine {
    cur: Pos,
    anchor: Option<Pos>,
    shape: Shape,
    view: View,
    want: usize,
    want_end: bool,
    count: Option<usize>,
}

fn first_letter_in_row(cells: &[String], cols: usize) -> Option<usize> {
    let n = cols.min(cells.len());
    for i in 0..n {
        if !cells[i].is_empty() {
            return Some(i);
        }
    }
    None
}

fn last_letter_in_row(cells: &[String], cols: usize) -> Option<usize> {
    let mut i = cols.min(cells.len());
    while i > 0 {
        i -= 1;
        if !cells[i].is_empty() {
            return Some(i);
        }
    }
    None
}

fn first_nonblank_in_row(cells: &[String], cols: usize) -> Option<usize> {
    let n = cols.min(cells.len());
    for i in 0..n {
        if class(&cells[i], false) != Class::Space {
            return Some(i);
        }
    }
    None
}

fn row_has_text(cells: &[String], cols: usize) -> bool {
    let n = cols.min(cells.len());
    for i in 0..n {
        if class(&cells[i], false) != Class::Space {
            return true;
        }
    }
    false
}

fn last_text_row(g: &dyn Grid) -> i64 {
    let first = g.first();
    let last = g.last();
    let cols = g.cols();
    let mut row = last;
    let mut steps = 0i64;
    while row >= first && steps < 200 {
        let cells = g.cells(row);
        if row_has_text(&cells, cols) {
            return row;
        }
        if row == first {
            break;
        }
        row -= 1;
        steps += 1;
    }
    last
}

fn max_top(g: &dyn Grid, rows: i64) -> i64 {
    let first = g.first();
    let last = g.last();
    let rows = rows.max(1);
    let m = last + 1 - rows;
    if m < first {
        first
    } else {
        m
    }
}

fn clamp_view(g: &dyn Grid, v: View) -> View {
    let first = g.first();
    let rows = v.rows.max(1);
    let top = v.top.clamp(first, max_top(g, rows));
    View { top, rows }
}

fn clamp_pos(g: &dyn Grid, p: Pos) -> Pos {
    let first = g.first();
    let last = g.last();
    let row = p.row.clamp(first, last);
    let cells = g.cells(row);
    let col = snap(&cells, p.col);
    Pos { row, col }
}

fn target_col(g: &dyn Grid, row: i64, want: usize, want_end: bool) -> usize {
    let cells = g.cells(row);
    let cols = g.cols();
    if want_end {
        last_letter_in_row(&cells, cols).unwrap_or(0)
    } else {
        snap(&cells, want)
    }
}

impl Engine {
    pub fn new(cur: Pos, view: View) -> Engine {
        Engine {
            cur,
            anchor: None,
            shape: Shape::Chars,
            view,
            want: cur.col,
            want_end: false,
            count: None,
        }
    }

    pub fn cursor(&self) -> Pos {
        self.cur
    }

    pub fn view(&self) -> View {
        self.view
    }

    pub fn selection(&self) -> Option<(Pos, Pos, Shape)> {
        self.anchor.map(|a| (a, self.cur, self.shape))
    }

    fn clamp_all(&mut self, g: &dyn Grid) {
        let first = g.first();
        let last = g.last();
        if first > last {
            return;
        }
        self.view = clamp_view(g, self.view);
        self.cur = clamp_pos(g, self.cur);
        if let Some(a) = self.anchor {
            self.anchor = Some(clamp_pos(g, a));
        }
        if self.cur.row < self.view.top {
            self.view.top = self.cur.row;
        } else if self.cur.row >= self.view.top + self.view.rows {
            self.view.top = self.cur.row + 1 - self.view.rows;
        }
        self.view = clamp_view(g, self.view);
    }

    pub fn set_view(&mut self, g: &dyn Grid, v: View) {
        let first = g.first();
        let last = g.last();
        if first > last {
            return;
        }
        let rows = v.rows.max(1);
        let top = v.top.clamp(first, max_top(g, rows));
        self.view = View { top, rows };
        self.cur = clamp_pos(g, self.cur);
        if let Some(a) = self.anchor {
            self.anchor = Some(clamp_pos(g, a));
        }
        let bottom = self.view.top + self.view.rows - 1;
        if self.cur.row < self.view.top {
            self.cur.row = self.view.top;
            self.cur.col = target_col(g, self.cur.row, self.want, self.want_end);
        } else if self.cur.row > bottom {
            self.cur.row = bottom.min(last);
            self.cur.col = target_col(g, self.cur.row, self.want, self.want_end);
        }
        self.cur = clamp_pos(g, self.cur);
    }

    pub fn go(&mut self, g: &dyn Grid, p: Pos) {
        let first = g.first();
        let last = g.last();
        if first > last {
            return;
        }
        self.clamp_all(g);
        let p = clamp_pos(g, p);
        let bottom = self.view.top + self.view.rows - 1;
        if p.row < self.view.top || p.row > bottom {
            let rows = self.view.rows.max(1);
            let top = (p.row - rows / 2).clamp(first, max_top(g, rows));
            self.view.top = top;
        }
        self.cur = p;
        self.want = self.cur.col;
        self.want_end = false;
        self.count = None;
    }

    fn move_vertical(&mut self, g: &dyn Grid, delta: i64) -> bool {
        let first = g.first();
        let last = g.last();
        let old_row = self.cur.row;
        let mut row = self.cur.row.saturating_add(delta);
        if row < first {
            row = first;
        }
        if row > last {
            row = last;
        }
        if row == old_row {
            return false;
        }
        self.cur.row = row;
        self.cur.col = target_col(g, row, self.want, self.want_end);
        self.cur = clamp_pos(g, self.cur);
        true
    }

    fn ensure_cursor_in_view(&mut self, g: &dyn Grid) {
        let first = g.first();
        let rows = self.view.rows.max(1);
        let bottom = self.view.top + rows - 1;
        if self.cur.row < self.view.top {
            self.view.top = self.cur.row;
        } else if self.cur.row > bottom {
            self.view.top = self.cur.row + 1 - rows;
        }
        self.view.top = self.view.top.clamp(first, max_top(g, rows));
    }

    fn move_h(&mut self, g: &dyn Grid, n: usize) -> bool {
        let first = g.first();
        let cols = g.cols();
        let mut changed = false;
        for _ in 0..n {
            let cells = g.cells(self.cur.row);
            if let Some(c) = before(&cells, self.cur.col) {
                if c != self.cur.col {
                    self.cur.col = c;
                    changed = true;
                }
            } else if self.cur.col == 0 && self.cur.row > first && g.wrapped(self.cur.row - 1) {
                let prev = self.cur.row - 1;
                let pcells = g.cells(prev);
                self.cur.row = prev;
                self.cur.col = last_letter_in_row(&pcells, cols).unwrap_or(0);
                changed = true;
            } else {
                break;
            }
        }
        if changed {
            self.want = self.cur.col;
            self.want_end = false;
        }
        changed
    }

    fn move_l(&mut self, g: &dyn Grid, n: usize) -> bool {
        let last = g.last();
        let cols = g.cols();
        let mut changed = false;
        for _ in 0..n {
            let cells = g.cells(self.cur.row);
            if let Some(c) = after(&cells, self.cur.col) {
                if c != self.cur.col {
                    self.cur.col = c;
                    changed = true;
                }
            } else if self.cur.row < last && g.wrapped(self.cur.row) {
                let next = self.cur.row + 1;
                let ncells = g.cells(next);
                self.cur.row = next;
                self.cur.col = first_letter_in_row(&ncells, cols).unwrap_or(0);
                changed = true;
            } else {
                break;
            }
        }
        if changed {
            self.want = self.cur.col;
            self.want_end = false;
        }
        changed
    }

    fn move_word(&mut self, g: &dyn Grid, n: usize, big: bool, kind: u8) -> bool {
        let mut changed = false;
        for _ in 0..n {
            let old = self.cur;
            let next = match kind {
                0 => next_word(g, self.cur, big),
                1 => prev_word(g, self.cur, big),
                _ => word_end(g, self.cur, big),
            };
            if next == old {
                break;
            }
            self.cur = next;
            changed = true;
        }
        if changed {
            self.want = self.cur.col;
            self.want_end = false;
        }
        changed
    }

    fn move_to_row(&mut self, g: &dyn Grid, row: i64) -> bool {
        let first = g.first();
        let last = g.last();
        let row = row.clamp(first, last);
        if row == self.cur.row {
            return false;
        }
        self.cur.row = row;
        self.cur.col = target_col(g, row, self.want, self.want_end);
        self.cur = clamp_pos(g, self.cur);
        true
    }

    fn scroll_view(&mut self, g: &dyn Grid, delta: i64) -> bool {
        let first = g.first();
        let last = g.last();
        let rows = self.view.rows.max(1);
        let old_top = self.view.top;
        let old_row = self.cur.row;
        let old_col = self.cur.col;
        let mut top = self.view.top.saturating_add(delta);
        let mt = max_top(g, rows);
        if top < first {
            top = first;
        }
        if top > mt {
            top = mt;
        }
        self.view.top = top;
        let bottom = self.view.top + rows - 1;
        if self.cur.row < self.view.top {
            self.cur.row = self.view.top;
            self.cur.col = target_col(g, self.cur.row, self.want, self.want_end);
        } else if self.cur.row > bottom {
            self.cur.row = bottom.min(last);
            self.cur.col = target_col(g, self.cur.row, self.want, self.want_end);
        }
        self.cur = clamp_pos(g, self.cur);
        self.view.top != old_top || self.cur.row != old_row || self.cur.col != old_col
    }

    fn half_page(&mut self, g: &dyn Grid, down: bool, n: usize) -> bool {
        let first = g.first();
        let last = g.last();
        let rows = self.view.rows.max(1);
        let step = (rows / 2).max(1) * n as i64;
        let mt = max_top(g, rows);
        let old_top = self.view.top;
        let old_row = self.cur.row;
        if down {
            if self.view.top.saturating_add(step) > mt {
                self.view.top = mt;
                self.cur.row = last;
            } else {
                self.view.top += step;
                self.cur.row = (self.cur.row + step).min(last);
            }
        } else if self.view.top.saturating_sub(step) < first {
            self.view.top = first;
            self.cur.row = first;
        } else {
            self.view.top -= step;
            self.cur.row = (self.cur.row - step).max(first);
        }
        self.cur.row = self.cur.row.clamp(first, last);
        self.cur.col = target_col(g, self.cur.row, self.want, self.want_end);
        self.cur = clamp_pos(g, self.cur);
        self.view.top = self.view.top.clamp(first, mt);
        self.view.top != old_top || self.cur.row != old_row
    }

    fn full_page(&mut self, g: &dyn Grid, down: bool, n: usize) -> bool {
        let first = g.first();
        let last = g.last();
        let rows = self.view.rows.max(1);
        let step = (rows - 2).max(1) * n as i64;
        let mt = max_top(g, rows);
        let old_top = self.view.top;
        let old_row = self.cur.row;
        if down {
            if self.view.top.saturating_add(step) > mt {
                self.view.top = mt;
                self.cur.row = last;
            } else {
                self.view.top += step;
                self.cur.row = (self.cur.row + step).min(last);
            }
        } else if self.view.top.saturating_sub(step) < first {
            self.view.top = first;
            self.cur.row = first;
        } else {
            self.view.top -= step;
            self.cur.row = (self.cur.row - step).max(first);
        }
        self.cur.row = self.cur.row.clamp(first, last);
        self.cur.col = target_col(g, self.cur.row, self.want, self.want_end);
        self.cur = clamp_pos(g, self.cur);
        self.view.top = self.view.top.clamp(first, mt);
        self.view.top != old_top || self.cur.row != old_row
    }

    fn paragraph(&mut self, g: &dyn Grid, forward: bool) -> i64 {
        let first = g.first();
        let last = g.last();
        let cols = g.cols();
        if forward {
            let mut seen_text = row_has_text(&g.cells(self.cur.row), cols);
            let mut row = self.cur.row + 1;
            while row <= last {
                let cells = g.cells(row);
                if row_has_text(&cells, cols) {
                    seen_text = true;
                } else if seen_text {
                    return row;
                }
                row += 1;
            }
            last_text_row(g)
        } else {
            let mut seen_text = row_has_text(&g.cells(self.cur.row), cols);
            let mut row = self.cur.row - 1;
            while row >= first {
                let cells = g.cells(row);
                if row_has_text(&cells, cols) {
                    seen_text = true;
                } else if seen_text {
                    return row;
                }
                row -= 1;
            }
            first
        }
    }

    fn move_prompt(&mut self, g: &dyn Grid, prompts: &[i64], forward: bool) -> bool {
        let first = g.first();
        let last = g.last();
        let target = if prompts.is_empty() {
            self.paragraph(g, forward)
        } else if forward {
            let mut t = None;
            for &p in prompts {
                if p > self.cur.row {
                    t = Some(p);
                    break;
                }
            }
            t.unwrap_or_else(|| last_text_row(g))
        } else {
            let mut t = None;
            for &p in prompts.iter().rev() {
                if p < self.cur.row {
                    t = Some(p);
                    break;
                }
            }
            t.unwrap_or(first)
        };
        let target = target.clamp(first, last);
        let rows = self.view.rows.max(1);
        let bottom = self.view.top + rows - 1;
        let old_top = self.view.top;
        if target < self.view.top || target > bottom {
            self.view.top = target.clamp(first, max_top(g, rows));
        }
        let old = self.cur;
        self.cur = Pos { row: target, col: 0 };
        self.want = 0;
        self.want_end = false;
        self.cur != old || self.view.top != old_top
    }

    fn toggle_shape(&mut self, shape: Shape) -> bool {
        if self.anchor.is_none() {
            self.anchor = Some(self.cur);
            self.shape = shape;
            return true;
        }
        if self.shape == shape {
            self.anchor = None;
        } else {
            self.shape = shape;
        }
        true
    }

    fn copy_selection(&mut self, g: &dyn Grid, lines_only: bool) -> Act {
        let (a, b, shape) = if let Some(a) = self.anchor {
            (a, self.cur, self.shape)
        } else if lines_only {
            (self.cur, self.cur, Shape::Lines)
        } else {
            return Act::Leave;
        };
        let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
        let rows = hi.row - lo.row + 1;
        let long = match shape {
            Shape::Block => rows > LONG_BLOCK_ROWS,
            _ => rows > LONG_ROWS,
        };
        if long {
            return Act::CopyRange(a, b, shape);
        }
        let text = selection_text(g, a, b, shape);
        if text.trim().is_empty() {
            Act::Empty
        } else {
            Act::Copy(text)
        }
    }

    fn line_text(&self, g: &dyn Grid) -> String {
        let first = g.first();
        let last = g.last();
        let total = (last - first + 1).max(0);
        let row_no = self.cur.row - first + 1;
        let mut s = format!("COPY  {}/{}", row_no, total);
        if let Some(a) = self.anchor {
            let (lo, hi) = if a <= self.cur { (a, self.cur) } else { (self.cur, a) };
            let rows = hi.row - lo.row + 1;
            match self.shape {
                Shape::Chars => {
                    if rows <= 1 {
                        s.push_str("  CHARACTERS");
                    } else {
                        s.push_str(&format!("  CHARACTERS {} rows", rows));
                    }
                }
                Shape::Lines => {
                    if rows <= 1 {
                        s.push_str("  LINES");
                    } else {
                        s.push_str(&format!("  LINES {} rows", rows));
                    }
                }
                Shape::Block => {
                    let cols = a.col.abs_diff(self.cur.col) + 1;
                    s.push_str(&format!("  BLOCK {} x {}", rows, cols));
                }
            }
        }
        if let Some(c) = self.count {
            s.push_str(&format!("  {}", c));
        }
        s
    }

    pub fn key(&mut self, g: &dyn Grid, prompts: &[i64], k: Key) -> Act {
        let had_count = self.count.is_some();
        let act = self.press(g, prompts, k);
        if !matches!(act, Act::Leave | Act::Copy(_) | Act::CopyRange(_, _, _)) {
            self.ensure_cursor_in_view(g);
        }
        if had_count && self.count.is_none() && act == Act::Nothing {
            Act::Moved
        } else {
            act
        }
    }

    fn press(&mut self, g: &dyn Grid, prompts: &[i64], k: Key) -> Act {
        let first = g.first();
        let last = g.last();
        if first > last {
            return Act::Nothing;
        }
        self.clamp_all(g);

        if let Key::Char(c) = k {
            if c.is_ascii_digit() {
                if self.count.is_some() || c != '0' {
                    let d = c.to_digit(10).unwrap_or(0) as usize;
                    let cur = self.count.unwrap_or(0);
                    let next = cur.saturating_mul(10).saturating_add(d);
                    self.count = Some(next.min(99999));
                    return Act::Moved;
                }
            }
        }

        let count_opt = self.count.take();
        let n = count_opt.unwrap_or(1).max(1);
        let has_count = count_opt.is_some();

        match k {
            Key::Char('h') | Key::Left | Key::Backspace => {
                if self.move_h(g, n) { Act::Moved } else { Act::Nothing }
            }
            Key::Char('l') | Key::Right => {
                if self.move_l(g, n) { Act::Moved } else { Act::Nothing }
            }
            Key::Char('j') | Key::Down => {
                if self.move_vertical(g, n as i64) { Act::Moved } else { Act::Nothing }
            }
            Key::Char('k') | Key::Up => {
                if self.move_vertical(g, -(n as i64)) { Act::Moved } else { Act::Nothing }
            }
            Key::Char('w') => {
                if self.move_word(g, n, false, 0) { Act::Moved } else { Act::Nothing }
            }
            Key::Char('W') => {
                if self.move_word(g, n, true, 0) { Act::Moved } else { Act::Nothing }
            }
            Key::Char('b') => {
                if self.move_word(g, n, false, 1) { Act::Moved } else { Act::Nothing }
            }
            Key::Char('B') => {
                if self.move_word(g, n, true, 1) { Act::Moved } else { Act::Nothing }
            }
            Key::Char('e') => {
                if self.move_word(g, n, false, 2) { Act::Moved } else { Act::Nothing }
            }
            Key::Char('E') => {
                if self.move_word(g, n, true, 2) { Act::Moved } else { Act::Nothing }
            }
            Key::Char('0') | Key::Home => {
                let old = self.cur;
                self.cur.col = 0;
                self.want = 0;
                self.want_end = false;
                if self.cur != old { Act::Moved } else { Act::Nothing }
            }
            Key::Char('^') => {
                let cells = g.cells(self.cur.row);
                let col = first_nonblank_in_row(&cells, g.cols()).unwrap_or(0);
                let old = self.cur;
                self.cur.col = col;
                self.want = col;
                self.want_end = false;
                if self.cur != old { Act::Moved } else { Act::Nothing }
            }
            Key::Char('$') | Key::End => {
                let cells = g.cells(self.cur.row);
                let col = last_letter_in_row(&cells, g.cols()).unwrap_or(0);
                let old = self.cur;
                self.cur.col = col;
                self.want = col;
                self.want_end = true;
                if self.cur != old { Act::Moved } else { Act::Nothing }
            }
            Key::Char('g') => {
                let target = if has_count {
                    (first + n as i64 - 1).clamp(first, last)
                } else {
                    first
                };
                let old = self.cur;
                self.cur.row = target;
                self.cur.col = target_col(g, target, self.want, self.want_end);
                self.cur = clamp_pos(g, self.cur);
                self.ensure_cursor_in_view(g);
                if self.cur != old { Act::Moved } else { Act::Nothing }
            }
            Key::Char('G') => {
                let target = if has_count {
                    (first + n as i64 - 1).clamp(first, last)
                } else {
                    last_text_row(g)
                };
                let old = self.cur;
                self.cur.row = target;
                self.cur.col = target_col(g, target, self.want, self.want_end);
                self.cur = clamp_pos(g, self.cur);
                self.ensure_cursor_in_view(g);
                if self.cur != old { Act::Moved } else { Act::Nothing }
            }
            Key::Char('{') => {
                if self.move_prompt(g, prompts, false) { Act::Moved } else { Act::Nothing }
            }
            Key::Char('}') => {
                if self.move_prompt(g, prompts, true) { Act::Moved } else { Act::Nothing }
            }
            Key::Char('H') => {
                let target = self.view.top.min(last);
                if self.move_to_row(g, target) { Act::Moved } else { Act::Nothing }
            }
            Key::Char('M') => {
                let target = (self.view.top + self.view.rows / 2).min(last);
                if self.move_to_row(g, target) { Act::Moved } else { Act::Nothing }
            }
            Key::Char('L') => {
                let target = (self.view.top + self.view.rows - 1).min(last);
                if self.move_to_row(g, target) { Act::Moved } else { Act::Nothing }
            }
            Key::Ctrl('u') => {
                if self.half_page(g, false, n) { Act::Moved } else { Act::Nothing }
            }
            Key::Ctrl('d') => {
                if self.half_page(g, true, n) { Act::Moved } else { Act::Nothing }
            }
            Key::Ctrl('b') | Key::PageUp => {
                if self.full_page(g, false, n) { Act::Moved } else { Act::Nothing }
            }
            Key::Ctrl('f') | Key::PageDown => {
                if self.full_page(g, true, n) { Act::Moved } else { Act::Nothing }
            }
            Key::Ctrl('e') => {
                let mut changed = false;
                for _ in 0..n {
                    if self.scroll_view(g, 1) {
                        changed = true;
                    } else {
                        break;
                    }
                }
                if changed { Act::Moved } else { Act::Nothing }
            }
            Key::Ctrl('y') => {
                let mut changed = false;
                for _ in 0..n {
                    if self.scroll_view(g, -1) {
                        changed = true;
                    } else {
                        break;
                    }
                }
                if changed { Act::Moved } else { Act::Nothing }
            }
            Key::Char('z') => {
                let rows = self.view.rows.max(1);
                let old = self.view.top;
                let top = (self.cur.row - rows / 2).clamp(first, max_top(g, rows));
                self.view.top = top;
                if self.view.top != old { Act::Moved } else { Act::Nothing }
            }
            Key::Char('v') => {
                if self.toggle_shape(Shape::Chars) { Act::Moved } else { Act::Nothing }
            }
            Key::Char('V') => {
                if self.toggle_shape(Shape::Lines) { Act::Moved } else { Act::Nothing }
            }
            Key::Ctrl('v') | Key::Char('r') => {
                if self.toggle_shape(Shape::Block) { Act::Moved } else { Act::Nothing }
            }
            Key::Char('o') => {
                if let Some(a) = self.anchor {
                    let old = self.cur;
                    self.cur = a;
                    self.anchor = Some(old);
                    self.want = self.cur.col;
                    self.want_end = false;
                    Act::Moved
                } else {
                    Act::Nothing
                }
            }
            Key::Char('y') => self.copy_selection(g, true),
            Key::Ctrl('c') => self.copy_selection(g, false),
            Key::Enter => self.copy_selection(g, false),
            Key::Char('/') => Act::Search(true),
            Key::Char('?') => Act::Search(false),
            Key::Char('n') => Act::Again(true),
            Key::Char('N') => Act::Again(false),
            Key::Char('*') => {
                if let Some((_, _, text)) = word_at(g, self.cur) {
                    Act::Word(text, true)
                } else {
                    Act::Nothing
                }
            }
            Key::Char('#') => {
                if let Some((_, _, text)) = word_at(g, self.cur) {
                    Act::Word(text, false)
                } else {
                    Act::Nothing
                }
            }
            Key::Char('q') | Key::Char('i') | Key::Esc => Act::Leave,
            _ => Act::Nothing,
        }
    }

    pub fn line(&self, g: &dyn Grid) -> String {
        self.line_text(g)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gridtext::Grid;
    use std::rc::Rc;

    struct Fake {
        rows: Vec<(Vec<String>, bool)>,
        cols: usize,
        calls: std::cell::Cell<usize>,
    }

    impl Fake {
        fn new(rows: &[&str], cols: usize) -> Self {
            let mut out = Vec::new();
            for r in rows {
                let mut cells = Vec::new();
                for ch in r.chars() {
                    if ch.is_ascii() {
                        cells.push(ch.to_string());
                    } else if is_cjk(ch) {
                        cells.push(ch.to_string());
                        cells.push(String::new());
                    } else {
                        cells.push(ch.to_string());
                    }
                }
                while cells.len() < cols {
                    cells.push(String::new());
                }
                cells.truncate(cols);
                out.push((cells, false));
            }
            Fake { rows: out, cols, calls: std::cell::Cell::new(0) }
        }

        fn calls(&self) -> usize {
            self.calls.get()
        }

        fn with_wrap(rows: &[(&str, bool)], cols: usize) -> Self {
            let mut out = Vec::new();
            for (r, w) in rows {
                let mut cells = Vec::new();
                for ch in r.chars() {
                    if ch.is_ascii() {
                        cells.push(ch.to_string());
                    } else if is_cjk(ch) {
                        cells.push(ch.to_string());
                        cells.push(String::new());
                    } else {
                        cells.push(ch.to_string());
                    }
                }
                while cells.len() < cols {
                    cells.push(String::new());
                }
                cells.truncate(cols);
                out.push((cells, *w));
            }
            Fake { rows: out, cols, calls: std::cell::Cell::new(0) }
        }
    }

    fn is_cjk(c: char) -> bool {
        let u = c as u32;
        (0x4E00..=0x9FFF).contains(&u) || (0x3040..=0x30FF).contains(&u)
    }

    impl Grid for Fake {
        fn first(&self) -> i64 {
            0
        }
        fn last(&self) -> i64 {
            self.rows.len() as i64 - 1
        }
        fn cols(&self) -> usize {
            self.cols
        }
        fn cells(&self, row: i64) -> Rc<Vec<String>> {
            self.calls.set(self.calls.get() + 1);
            Rc::new(self.rows[row as usize].0.clone())
        }
        fn text(&self, row: i64) -> String {
            self.rows[row as usize].0.join("")
        }
        fn wrapped(&self, row: i64) -> bool {
            self.rows[row as usize].1
        }
    }

    fn eng(rows: &[&str], cols: usize, cur: Pos, view: View) -> (Fake, Engine) {
        let g = Fake::new(rows, cols);
        let e = Engine::new(cur, view);
        (g, e)
    }

    #[test]
    fn new_and_accessors() {
        let (_g, e) = eng(&["abc"], 3, Pos { row: 0, col: 1 }, View { top: 0, rows: 1 });
        assert_eq!(e.cursor(), Pos { row: 0, col: 1 });
        assert_eq!(e.view(), View { top: 0, rows: 1 });
        assert_eq!(e.selection(), None);
        assert_eq!(e.count, None);
    }

    #[test]
    fn h_l_basic() {
        let (g, mut e) = eng(&["abc"], 3, Pos { row: 0, col: 2 }, View { top: 0, rows: 1 });
        assert_eq!(e.key(&g, &[], Key::Char('h')), Act::Moved);
        assert_eq!(e.cursor(), Pos { row: 0, col: 1 });
        assert_eq!(e.key(&g, &[], Key::Char('l')), Act::Moved);
        assert_eq!(e.cursor(), Pos { row: 0, col: 2 });
    }

    #[test]
    fn h_l_wrapped() {
        let g = Fake::with_wrap(&[("ab", true), ("cd", false)], 2);
        let mut e = Engine::new(Pos { row: 0, col: 1 }, View { top: 0, rows: 2 });
        assert_eq!(e.key(&g, &[], Key::Char('l')), Act::Moved);
        assert_eq!(e.cursor(), Pos { row: 1, col: 0 });
        assert_eq!(e.key(&g, &[], Key::Char('h')), Act::Moved);
        assert_eq!(e.cursor(), Pos { row: 0, col: 1 });
    }

    #[test]
    fn j_k_want_column() {
        let (g, mut e) = eng(&["abcd", "x", "abcd"], 4, Pos { row: 0, col: 3 }, View { top: 0, rows: 3 });
        assert_eq!(e.key(&g, &[], Key::Char('j')), Act::Moved);
        assert_eq!(e.cursor(), Pos { row: 1, col: 0 });
        assert_eq!(e.key(&g, &[], Key::Char('j')), Act::Moved);
        assert_eq!(e.cursor(), Pos { row: 2, col: 3 });
        assert_eq!(e.key(&g, &[], Key::Char('k')), Act::Moved);
        assert_eq!(e.cursor(), Pos { row: 1, col: 0 });
    }

    #[test]
    fn dollar_then_j() {
        let (g, mut e) = eng(&["abcd", "x", "abcd"], 4, Pos { row: 0, col: 0 }, View { top: 0, rows: 3 });
        assert_eq!(e.key(&g, &[], Key::Char('$')), Act::Moved);
        assert_eq!(e.cursor(), Pos { row: 0, col: 3 });
        assert_eq!(e.key(&g, &[], Key::Char('j')), Act::Moved);
        assert_eq!(e.cursor(), Pos { row: 1, col: 0 });
        assert_eq!(e.key(&g, &[], Key::Char('j')), Act::Moved);
        assert_eq!(e.cursor(), Pos { row: 2, col: 3 });
    }

    #[test]
    fn count_12j() {
        let rows: Vec<&str> = vec!["a"; 30];
        let (g, mut e) = eng(&rows, 1, Pos { row: 0, col: 0 }, View { top: 0, rows: 10 });
        assert_eq!(e.key(&g, &[], Key::Char('1')), Act::Moved);
        assert_eq!(e.key(&g, &[], Key::Char('2')), Act::Moved);
        assert_eq!(e.count, Some(12));
        assert_eq!(e.key(&g, &[], Key::Char('j')), Act::Moved);
        assert_eq!(e.cursor().row, 12);
        assert_eq!(e.count, None);
    }

    #[test]
    fn count_10l() {
        let (g, mut e) = eng(&["abcdefghijkl"], 12, Pos { row: 0, col: 0 }, View { top: 0, rows: 1 });
        assert_eq!(e.key(&g, &[], Key::Char('1')), Act::Moved);
        assert_eq!(e.key(&g, &[], Key::Char('0')), Act::Moved);
        assert_eq!(e.key(&g, &[], Key::Char('l')), Act::Moved);
        assert_eq!(e.cursor(), Pos { row: 0, col: 10 });
    }

    #[test]
    fn zero_after_one_is_count() {
        let (g, mut e) = eng(&["abcdefghijkl"], 12, Pos { row: 0, col: 5 }, View { top: 0, rows: 1 });
        assert_eq!(e.key(&g, &[], Key::Char('1')), Act::Moved);
        assert_eq!(e.key(&g, &[], Key::Char('0')), Act::Moved);
        assert_eq!(e.count, Some(10));
        assert_eq!(e.key(&g, &[], Key::Char('h')), Act::Moved);
        assert_eq!(e.cursor().col, 0);
    }

    #[test]
    fn zero_without_count_is_col_zero() {
        let (g, mut e) = eng(&["abcdef"], 6, Pos { row: 0, col: 4 }, View { top: 0, rows: 1 });
        assert_eq!(e.key(&g, &[], Key::Char('0')), Act::Moved);
        assert_eq!(e.cursor(), Pos { row: 0, col: 0 });
    }

    #[test]
    fn caret_and_dollar() {
        let (g, mut e) = eng(&["  abc  "], 7, Pos { row: 0, col: 0 }, View { top: 0, rows: 1 });
        assert_eq!(e.key(&g, &[], Key::Char('^')), Act::Moved);
        assert_eq!(e.cursor(), Pos { row: 0, col: 2 });
        assert_eq!(e.key(&g, &[], Key::Char('$')), Act::Moved);
        assert_eq!(e.cursor(), Pos { row: 0, col: 6 });
    }

    #[test]
    fn first_and_last_row() {
        let rows: Vec<&str> = vec!["a"; 30];
        let (g, mut e) = eng(&rows, 1, Pos { row: 10, col: 0 }, View { top: 5, rows: 10 });
        assert_eq!(e.key(&g, &[], Key::Char('g')), Act::Moved);
        assert_eq!(e.cursor().row, 0);
        assert_eq!(e.key(&g, &[], Key::Char('G')), Act::Moved);
        assert_eq!(e.cursor().row, 29);
    }

    #[test]
    fn g_with_count() {
        let rows: Vec<&str> = vec!["a"; 30];
        let (g, mut e) = eng(&rows, 1, Pos { row: 0, col: 0 }, View { top: 0, rows: 10 });
        assert_eq!(e.key(&g, &[], Key::Char('5')), Act::Moved);
        assert_eq!(e.key(&g, &[], Key::Char('G')), Act::Moved);
        assert_eq!(e.cursor().row, 4);
    }

    #[test]
    fn last_row_skips_blank_tail() {
        let (g, mut e) = eng(&["abc", "def", "   "], 3, Pos { row: 0, col: 0 }, View { top: 0, rows: 3 });
        assert_eq!(e.key(&g, &[], Key::Char('G')), Act::Moved);
        assert_eq!(e.cursor().row, 1);
    }

    #[test]
    fn prompts_braces() {
        let rows: Vec<&str> = vec!["a"; 30];
        let (g, mut e) = eng(&rows, 1, Pos { row: 10, col: 0 }, View { top: 5, rows: 10 });
        assert_eq!(e.key(&g, &[5, 15, 25], Key::Char('{')), Act::Moved);
        assert_eq!(e.cursor(), Pos { row: 5, col: 0 });
        assert_eq!(e.key(&g, &[5, 15, 25], Key::Char('}')), Act::Moved);
        assert_eq!(e.cursor(), Pos { row: 15, col: 0 });
    }

    #[test]
    fn paragraph_without_prompts() {
        let (g, mut e) = eng(&["aaa", "   ", "bbb", "   "], 3, Pos { row: 0, col: 0 }, View { top: 0, rows: 4 });
        assert_eq!(e.key(&g, &[], Key::Char('}')), Act::Moved);
        assert_eq!(e.cursor().row, 1);
        assert_eq!(e.key(&g, &[], Key::Char('}')), Act::Moved);
        assert_eq!(e.cursor().row, 3);
        assert_eq!(e.key(&g, &[], Key::Char('{')), Act::Moved);
        assert_eq!(e.cursor().row, 1);
    }

    #[test]
    fn top_middle_bottom_of_view() {
        let rows: Vec<&str> = vec!["a"; 30];
        let (g, mut e) = eng(&rows, 1, Pos { row: 12, col: 0 }, View { top: 10, rows: 10 });
        assert_eq!(e.key(&g, &[], Key::Char('H')), Act::Moved);
        assert_eq!(e.cursor().row, 10);
        assert_eq!(e.key(&g, &[], Key::Char('M')), Act::Moved);
        assert_eq!(e.cursor().row, 15);
        assert_eq!(e.key(&g, &[], Key::Char('L')), Act::Moved);
        assert_eq!(e.cursor().row, 19);
    }

    #[test]
    fn ctrl_u_d_at_ends() {
        let rows: Vec<&str> = vec!["a"; 30];
        let (g, mut e) = eng(&rows, 1, Pos { row: 0, col: 0 }, View { top: 0, rows: 10 });
        assert_eq!(e.key(&g, &[], Key::Ctrl('u')), Act::Nothing);
        assert_eq!(e.cursor().row, 0);
        assert_eq!(e.view().top, 0);
        assert_eq!(e.key(&g, &[], Key::Ctrl('d')), Act::Moved);
        assert_eq!(e.cursor().row, 5);
        assert_eq!(e.view().top, 5);
        assert_eq!(e.key(&g, &[], Key::Ctrl('d')), Act::Moved);
        assert_eq!(e.cursor().row, 10);
        assert_eq!(e.view().top, 10);
    }

    #[test]
    fn ctrl_d_hits_bottom() {
        let rows: Vec<&str> = vec!["a"; 30];
        let (g, mut e) = eng(&rows, 1, Pos { row: 25, col: 0 }, View { top: 20, rows: 10 });
        assert_eq!(e.key(&g, &[], Key::Ctrl('d')), Act::Moved);
        assert_eq!(e.view().top, 20);
        assert_eq!(e.cursor().row, 29);
    }

    #[test]
    fn ctrl_e_y() {
        let rows: Vec<&str> = vec!["a"; 30];
        let (g, mut e) = eng(&rows, 1, Pos { row: 10, col: 0 }, View { top: 10, rows: 10 });
        assert_eq!(e.key(&g, &[], Key::Ctrl('e')), Act::Moved);
        assert_eq!(e.view().top, 11);
        assert_eq!(e.cursor().row, 11);
        assert_eq!(e.key(&g, &[], Key::Ctrl('y')), Act::Moved);
        assert_eq!(e.view().top, 10);
        assert_eq!(e.cursor().row, 11);
    }

    #[test]
    fn z_centers_cursor() {
        let rows: Vec<&str> = vec!["a"; 30];
        let (g, mut e) = eng(&rows, 1, Pos { row: 20, col: 0 }, View { top: 0, rows: 10 });
        assert_eq!(e.key(&g, &[], Key::Char('z')), Act::Moved);
        assert_eq!(e.view().top, 15);
    }

    #[test]
    fn selection_toggles_and_o() {
        let (g, mut e) = eng(&["abcdef"], 6, Pos { row: 0, col: 2 }, View { top: 0, rows: 1 });
        assert_eq!(e.key(&g, &[], Key::Char('v')), Act::Moved);
        assert_eq!(e.selection(), Some((Pos { row: 0, col: 2 }, Pos { row: 0, col: 2 }, Shape::Chars)));
        assert_eq!(e.key(&g, &[], Key::Char('V')), Act::Moved);
        assert_eq!(e.selection().unwrap().2, Shape::Lines);
        assert_eq!(e.key(&g, &[], Key::Char('o')), Act::Moved);
        assert_eq!(e.cursor(), Pos { row: 0, col: 2 });
        assert_eq!(e.key(&g, &[], Key::Char('V')), Act::Moved);
        assert_eq!(e.selection(), None);
    }

    #[test]
    fn y_chars() {
        let (g, mut e) = eng(&["abcdef"], 6, Pos { row: 0, col: 1 }, View { top: 0, rows: 1 });
        e.key(&g, &[], Key::Char('v'));
        e.key(&g, &[], Key::Char('l'));
        e.key(&g, &[], Key::Char('l'));
        assert_eq!(e.key(&g, &[], Key::Char('y')), Act::Copy("bcd".to_string()));
    }

    #[test]
    fn y_lines() {
        let (g, mut e) = eng(&["abc", "def"], 3, Pos { row: 0, col: 0 }, View { top: 0, rows: 2 });
        e.key(&g, &[], Key::Char('V'));
        e.key(&g, &[], Key::Char('j'));
        assert_eq!(e.key(&g, &[], Key::Char('y')), Act::Copy("abc\ndef".to_string()));
    }

    #[test]
    fn y_block() {
        let (g, mut e) = eng(&["abc", "def"], 3, Pos { row: 0, col: 0 }, View { top: 0, rows: 2 });
        e.key(&g, &[], Key::Ctrl('v'));
        e.key(&g, &[], Key::Char('l'));
        e.key(&g, &[], Key::Char('j'));
        assert_eq!(e.key(&g, &[], Key::Char('y')), Act::Copy("ab\nde".to_string()));
    }

    #[test]
    fn y_without_selection_copies_line() {
        let (g, mut e) = eng(&["abc", "def"], 3, Pos { row: 1, col: 1 }, View { top: 0, rows: 2 });
        assert_eq!(e.key(&g, &[], Key::Char('y')), Act::Copy("def".to_string()));
    }

    #[test]
    fn ctrl_c_without_selection_leaves() {
        let (g, mut e) = eng(&["abc"], 3, Pos { row: 0, col: 0 }, View { top: 0, rows: 1 });
        assert_eq!(e.key(&g, &[], Key::Ctrl('c')), Act::Leave);
    }

    #[test]
    fn enter_without_selection_leaves() {
        let (g, mut e) = eng(&["abc"], 3, Pos { row: 0, col: 0 }, View { top: 0, rows: 1 });
        assert_eq!(e.key(&g, &[], Key::Enter), Act::Leave);
    }

    #[test]
    fn empty_copy() {
        let (g, mut e) = eng(&["   "], 3, Pos { row: 0, col: 0 }, View { top: 0, rows: 1 });
        assert_eq!(e.key(&g, &[], Key::Char('y')), Act::Empty);
    }

    #[test]
    fn search_keys() {
        let (g, mut e) = eng(&["abc"], 3, Pos { row: 0, col: 0 }, View { top: 0, rows: 1 });
        assert_eq!(e.key(&g, &[], Key::Char('/')), Act::Search(true));
        assert_eq!(e.key(&g, &[], Key::Char('?')), Act::Search(false));
        assert_eq!(e.key(&g, &[], Key::Char('n')), Act::Again(true));
        assert_eq!(e.key(&g, &[], Key::Char('N')), Act::Again(false));
    }

    #[test]
    fn star_and_hash() {
        let (g, mut e) = eng(&["abc def"], 7, Pos { row: 0, col: 0 }, View { top: 0, rows: 1 });
        assert_eq!(e.key(&g, &[], Key::Char('*')), Act::Word("abc".to_string(), true));
        assert_eq!(e.key(&g, &[], Key::Char('#')), Act::Word("abc".to_string(), false));
    }

    #[test]
    fn esc_always_leaves() {
        let (g, mut e) = eng(&["abc"], 3, Pos { row: 0, col: 0 }, View { top: 0, rows: 1 });
        e.key(&g, &[], Key::Char('v'));
        e.key(&g, &[], Key::Char('5'));
        assert_eq!(e.key(&g, &[], Key::Esc), Act::Leave);
    }

    #[test]
    fn q_and_i_leave() {
        let (g, mut e) = eng(&["abc"], 3, Pos { row: 0, col: 0 }, View { top: 0, rows: 1 });
        assert_eq!(e.key(&g, &[], Key::Char('q')), Act::Leave);
        assert_eq!(e.key(&g, &[], Key::Char('i')), Act::Leave);
    }

    #[test]
    fn line_sign() {
        let rows: Vec<&str> = vec!["a"; 30];
        let (g, mut e) = eng(&rows, 1, Pos { row: 11, col: 0 }, View { top: 0, rows: 10 });
        assert_eq!(e.line(&g), "COPY  12/30");
        e.key(&g, &[], Key::Char('v'));
        e.key(&g, &[], Key::Char('j'));
        assert_eq!(e.line(&g), "COPY  13/30  CHARACTERS 2 rows");
        e.key(&g, &[], Key::Char('5'));
        assert_eq!(e.line(&g), "COPY  13/30  CHARACTERS 2 rows  5");
    }

    #[test]
    fn grid_shorter_first_grew() {
        let g = Fake::new(&["a", "b", "c"], 1);
        let mut e = Engine::new(Pos { row: 0, col: 0 }, View { top: 0, rows: 2 });
        assert_eq!(e.key(&g, &[], Key::Char('j')), Act::Moved);
        assert_eq!(e.cursor().row, 1);
        let g2 = Fake::new(&["b", "c"], 1);
        assert_eq!(e.key(&g2, &[], Key::Char('j')), Act::Nothing);
        assert_eq!(e.cursor().row, 1);
    }

    #[test]
    fn set_view_brings_cursor_in() {
        let rows: Vec<&str> = vec!["a"; 30];
        let (g, mut e) = eng(&rows, 1, Pos { row: 2, col: 0 }, View { top: 0, rows: 10 });
        e.set_view(&g, View { top: 10, rows: 5 });
        assert_eq!(e.view(), View { top: 10, rows: 5 });
        assert_eq!(e.cursor().row, 10);
    }

    #[test]
    fn go_centers_outside_row() {
        let rows: Vec<&str> = vec!["a"; 30];
        let (g, mut e) = eng(&rows, 1, Pos { row: 0, col: 0 }, View { top: 0, rows: 10 });
        e.go(&g, Pos { row: 20, col: 0 });
        assert_eq!(e.cursor().row, 20);
        assert_eq!(e.view().top, 15);
    }

    #[test]
    fn block_tamil_and_cjk() {
        let mut g = Fake::new(&[""], 4);
        g.rows[0].0 = vec!["க".to_string(), "ோ".to_string(), "ல".to_string(), "ம்".to_string()];
        let mut e = Engine::new(Pos { row: 0, col: 0 }, View { top: 0, rows: 1 });
        e.key(&g, &[], Key::Ctrl('v'));
        e.key(&g, &[], Key::Char('l'));
        e.key(&g, &[], Key::Char('l'));
        assert_eq!(e.key(&g, &[], Key::Char('y')), Act::Copy("கோல".to_string()));
        let g2 = Fake::new(&["中a"], 4);
        let mut e2 = Engine::new(Pos { row: 0, col: 0 }, View { top: 0, rows: 1 });
        e2.key(&g2, &[], Key::Ctrl('v'));
        e2.key(&g2, &[], Key::Char('l'));
        assert_eq!(e2.key(&g2, &[], Key::Char('y')), Act::Copy("中a".to_string()));
    }

    #[test]
    fn j_into_wide_letter() {
        let g = Fake::new(&["abcd", "中a"], 4);
        let mut e = Engine::new(Pos { row: 0, col: 1 }, View { top: 0, rows: 2 });
        assert_eq!(e.key(&g, &[], Key::Char('j')), Act::Moved);
        assert_eq!(e.cursor(), Pos { row: 1, col: 0 });
    }

    #[test]
    fn unknown_key_nothing() {
        let (g, mut e) = eng(&["abc"], 3, Pos { row: 0, col: 0 }, View { top: 0, rows: 1 });
        assert_eq!(e.key(&g, &[], Key::Char('x')), Act::Nothing);
    }

    #[test]
    fn j_at_view_bottom_scrolls_view() {
        let rows: Vec<&str> = vec!["a"; 30];
        let (g, mut e) = eng(&rows, 1, Pos { row: 9, col: 0 }, View { top: 0, rows: 10 });
        assert_eq!(e.key(&g, &[], Key::Char('j')), Act::Moved);
        assert_eq!(e.cursor().row, 10);
        assert_eq!(e.view().top, 1);
    }

    #[test]
    fn w_into_next_row_scrolls_view() {
        let (g, mut e) = eng(&["abc", "def", "ghi"], 3, Pos { row: 0, col: 2 }, View { top: 0, rows: 1 });
        assert_eq!(e.key(&g, &[], Key::Char('w')), Act::Moved);
        assert_eq!(e.cursor().row, 1);
        assert_eq!(e.view().top, 1);
    }

    #[test]
    fn count_5000j_reads_few_rows() {
        let rows: Vec<&str> = vec!["a"; 30];
        let (g, mut e) = eng(&rows, 1, Pos { row: 0, col: 0 }, View { top: 0, rows: 10 });
        for c in "5000".chars() {
            e.key(&g, &[], Key::Char(c));
        }
        assert_eq!(e.key(&g, &[], Key::Char('j')), Act::Moved);
        assert_eq!(e.cursor().row, 29);
        assert!(g.calls() < 20, "cells called {} times", g.calls());
    }

    #[test]
    fn block_sign_anchor_right() {
        let (g, mut e) = eng(&["abcdef"], 6, Pos { row: 0, col: 4 }, View { top: 0, rows: 1 });
        e.key(&g, &[], Key::Ctrl('v'));
        e.key(&g, &[], Key::Char('h'));
        e.key(&g, &[], Key::Char('h'));
        assert_eq!(e.line(&g), "COPY  1/1  BLOCK 1 x 3");
    }

    #[test]
    fn count_then_noop_gives_moved() {
        let (g, mut e) = eng(&["abc"], 3, Pos { row: 0, col: 0 }, View { top: 0, rows: 1 });
        assert_eq!(e.key(&g, &[], Key::Char('5')), Act::Moved);
        assert_eq!(e.count, Some(5));
        assert_eq!(e.key(&g, &[], Key::Char('x')), Act::Moved);
        assert_eq!(e.count, None);
    }

    #[test]
    fn long_selection_gives_copy_range() {
        let rows: Vec<&str> = vec!["a"; 6000];
        let (g, mut e) = eng(&rows, 1, Pos { row: 5, col: 0 }, View { top: 0, rows: 10 });
        assert_eq!(e.key(&g, &[], Key::Char('g')), Act::Moved);
        assert_eq!(e.key(&g, &[], Key::Char('V')), Act::Moved);
        assert_eq!(e.key(&g, &[], Key::Char('G')), Act::Moved);
        assert_eq!(
            e.key(&g, &[], Key::Char('y')),
            Act::CopyRange(
                Pos { row: 0, col: 0 },
                Pos { row: 5999, col: 0 },
                Shape::Lines
            )
        );
        assert!(e.selection().is_some());
    }

    #[test]
    fn move_prompt_reports_view_change() {
        let rows: Vec<&str> = vec!["a"; 30];
        let (g, mut e) = eng(&rows, 1, Pos { row: 10, col: 0 }, View { top: 5, rows: 10 });
        assert_eq!(e.key(&g, &[5, 15, 25], Key::Char('}')), Act::Moved);
        assert_eq!(e.cursor().row, 15);
        assert_eq!(e.view().top, 15);
    }
}
