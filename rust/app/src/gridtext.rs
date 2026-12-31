//! Pure grid text helpers: cell geometry, selections, word motions.

use std::rc::Rc;

/// A place in the text: `col` is a column of cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Pos {
    pub row: i64,
    pub col: usize,
}

/// The rows that the terminal has. `cells` may be shorter than the width: missing cells are empty.
pub trait Grid {
    fn first(&self) -> i64;
    fn last(&self) -> i64;
    fn cols(&self) -> usize;
    fn cells(&self, row: i64) -> Rc<Vec<String>>;
    /// The whole row as text. Same as all cells joined, but faster.
    fn text(&self, row: i64) -> String;
    /// True when the row goes on in the next row (the terminal wrapped a long line).
    fn wrapped(&self, row: i64) -> bool;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    Chars,
    Lines,
    Block,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Class {
    Space,
    Word,
    Punct,
}

/// The column of the last non-empty cell; 0 when there is none.
pub fn end_col(cells: &[String]) -> usize {
    let mut i = cells.len();
    while i > 0 {
        i -= 1;
        if !cells[i].is_empty() {
            return i;
        }
    }
    0
}

/// The column of the letter that covers `col`.
pub fn snap(cells: &[String], col: usize) -> usize {
    let end = end_col(cells);
    let mut i = col.min(end);
    loop {
        if !cells.get(i).map(|s| s.is_empty()).unwrap_or(true) {
            return i;
        }
        if i == 0 {
            return 0;
        }
        i -= 1;
    }
}

/// The next non-empty cell right of `col`; None at the end.
pub fn after(cells: &[String], col: usize) -> Option<usize> {
    let mut i = match col.checked_add(1) {
        Some(v) => v,
        None => return None,
    };
    while i < cells.len() {
        if !cells[i].is_empty() {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// The nearest non-empty cell left of `col`.
pub fn before(cells: &[String], col: usize) -> Option<usize> {
    let mut i = col.min(cells.len());
    while i > 0 {
        i -= 1;
        if !cells[i].is_empty() {
            return Some(i);
        }
    }
    None
}

/// How many columns the letter in `col` covers.
pub fn width_at(cells: &[String], col: usize, cols: usize) -> usize {
    let limit = if col < cols { cols - col } else { 1 };
    let limit = limit.max(1);
    if col >= cells.len() || cells[col].is_empty() {
        return 1.min(limit);
    }
    let mut i = col + 1;
    while i < cells.len() {
        if !cells[i].is_empty() {
            return (i - col).min(limit).max(1);
        }
        i += 1;
    }
    // Last non-empty cell: at most one trailing empty cell, only for wide non-ASCII.
    let c = cells[col].chars().next().unwrap_or('\0');
    if !c.is_ascii() && is_wide(c) && col + 1 < cols {
        2.min(limit).max(1)
    } else {
        1.min(limit).max(1)
    }
}

/// True for East Asian wide characters and emoji.
pub fn is_wide(c: char) -> bool {
    let u = c as u32;
    (0x1100..=0x115F).contains(&u)
        || (0x2E80..=0xA4CF).contains(&u)
        || (0xAC00..=0xD7A3).contains(&u)
        || (0xF900..=0xFAFF).contains(&u)
        || (0xFE30..=0xFE4F).contains(&u)
        || (0xFF00..=0xFF60).contains(&u)
        || (0xFFE0..=0xFFE6).contains(&u)
        || (0x1F300..=0x1FAFF).contains(&u)
        || (0x20000..=0x3FFFD).contains(&u)
}

/// The column of the cell that holds this byte of the joined row text.
pub fn col_of_byte(cells: &[String], byte: usize) -> usize {
    let mut offset = 0usize;
    for (i, cell) in cells.iter().enumerate() {
        let len = cell.len();
        if byte < offset + len {
            return i;
        }
        offset += len;
    }
    let end = end_col(cells);
    if cells.iter().all(|s| s.is_empty()) {
        return 0;
    }
    let w = width_at(cells, end, cells.len().max(end + 2));
    end + w
}

fn is_punct_char(c: char) -> bool {
    let u = c as u32;
    matches!(
        c,
        '«' | '»'
            | '„'
            | '“'
            | '”'
            | '’'
            | '‘'
            | '…'
            | '–'
            | '—'
            | '·'
            | '•'
            | '│'
            | '─'
            | '┌'
            | '┐'
            | '└'
            | '┘'
            | '├'
            | '┤'
            | '┬'
            | '┴'
            | '┼'
    ) || (0x2000..=0x206F).contains(&u)
        || (0x2500..=0x257F).contains(&u)
        || (0x2580..=0x259F).contains(&u)
        || (0x3000..=0x303F).contains(&u)
        || (0xFF00..=0xFF0F).contains(&u)
        || (0xFF1A..=0xFF20).contains(&u)
        || (0xFF3B..=0xFF40).contains(&u)
        || (0xFF5B..=0xFF65).contains(&u)
}

/// True when the first char of the cell is a word character.
pub fn is_word(cell: &str) -> bool {
    let c = match cell.chars().next() {
        Some(c) => c,
        None => return false,
    };
    if c.is_alphanumeric() || c == '_' {
        return true;
    }
    if c.is_ascii() {
        return false;
    }
    if c.is_whitespace() {
        return false;
    }
    !is_punct_char(c)
}

/// Class of a cell for word motions.
pub fn class(cell: &str, big: bool) -> Class {
    if cell.trim().is_empty() {
        return Class::Space;
    }
    if big {
        return Class::Word;
    }
    if is_word(cell) {
        Class::Word
    } else {
        Class::Punct
    }
}

fn cell_class(cells: &[String], col: usize, cols: usize, big: bool) -> Class {
    if let Some(s) = cells.get(col) {
        if !s.is_empty() {
            return class(s, big);
        }
    }
    let mut i = col.min(cells.len());
    while i > 0 {
        i -= 1;
        if !cells[i].is_empty() {
            let w = width_at(cells, i, cols);
            if col < i + w {
                return class(&cells[i], big);
            }
            return Class::Space;
        }
    }
    Class::Space
}

fn blank_row(g: &dyn Grid, row: i64) -> bool {
    g.text(row).trim().is_empty()
}

fn last_text_col(cells: &[String], cols: usize) -> Option<usize> {
    let mut i = cols.min(cells.len());
    while i > 0 {
        i -= 1;
        if !cells[i].is_empty() {
            return Some(i);
        }
    }
    None
}

fn last_text_pos(g: &dyn Grid, from: Pos) -> Pos {
    let mut row = g.last();
    let first = g.first();
    let mut steps = 0i64;
    while row >= first && steps < 5000 {
        let cells = g.cells(row);
        if let Some(c) = last_text_col(&cells, g.cols()) {
            if row > from.row || (row == from.row && c >= from.col) {
                return Pos { row, col: c };
            }
        }
        if row == first {
            break;
        }
        row -= 1;
        steps += 1;
    }
    from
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

fn step_right(g: &dyn Grid, p: Pos) -> Option<(Pos, bool)> {
    let cols = g.cols();
    let last = g.last();
    let cells = g.cells(p.row);
    let mut i = p.col.saturating_add(1);
    while i < cols {
        if let Some(s) = cells.get(i) {
            if !s.is_empty() {
                return Some((Pos { row: p.row, col: i }, false));
            }
        }
        i += 1;
    }
    if p.row >= last {
        return None;
    }
    let next = p.row + 1;
    let wrapped = g.wrapped(p.row);
    let ncells = g.cells(next);
    if let Some(i) = first_letter_in_row(&ncells, cols) {
        return Some((Pos { row: next, col: i }, !wrapped));
    }
    Some((Pos { row: next, col: 0 }, true))
}

fn step_left(g: &dyn Grid, p: Pos) -> Option<(Pos, bool)> {
    let cols = g.cols();
    let first = g.first();
    let cells = g.cells(p.row);
    let mut i = p.col.min(cols);
    while i > 0 {
        i -= 1;
        if let Some(s) = cells.get(i) {
            if !s.is_empty() {
                return Some((Pos { row: p.row, col: i }, false));
            }
        }
    }
    if p.row <= first {
        return None;
    }
    let prev = p.row - 1;
    let wrapped = g.wrapped(prev);
    let pcells = g.cells(prev);
    if let Some(i) = last_letter_in_row(&pcells, cols) {
        return Some((Pos { row: prev, col: i }, !wrapped));
    }
    Some((Pos { row: prev, col: 0 }, true))
}

fn snap_pos(g: &dyn Grid, p: Pos) -> Pos {
    let cells = g.cells(p.row);
    Pos { row: p.row, col: snap(&cells, p.col) }
}

fn class_at(g: &dyn Grid, p: Pos, big: bool) -> Class {
    let cells = g.cells(p.row);
    cell_class(&cells, p.col, g.cols(), big)
}

/// vi `w`: start of the next word.
pub fn next_word(g: &dyn Grid, p: Pos, big: bool) -> Pos {
    let mut cur = snap_pos(g, p);
    let mut prev = class_at(g, cur, big);
    let mut steps = 0i64;
    loop {
        if steps >= 5000 {
            return cur;
        }
        steps += 1;
        let (n, gap) = match step_right(g, cur) {
            Some(v) => v,
            None => return last_text_pos(g, p),
        };
        if gap && blank_row(g, n.row) {
            return Pos { row: n.row, col: 0 };
        }
        let c = class_at(g, n, big);
        if c != Class::Space && (gap || c != prev) {
            return n;
        }
        prev = c;
        cur = n;
    }
}

/// vi `b`: start of this or the previous word.
pub fn prev_word(g: &dyn Grid, p: Pos, big: bool) -> Pos {
    let mut cur = snap_pos(g, p);
    let mut steps = 0i64;
    loop {
        if steps >= 5000 {
            return cur;
        }
        steps += 1;
        let (n, gap) = match step_left(g, cur) {
            Some(v) => v,
            None => return Pos { row: g.first(), col: 0 },
        };
        if gap && blank_row(g, n.row) {
            return Pos { row: n.row, col: 0 };
        }
        cur = n;
        if class_at(g, cur, big) != Class::Space {
            break;
        }
    }
    loop {
        if steps >= 5000 {
            return cur;
        }
        steps += 1;
        let (n, gap) = match step_left(g, cur) {
            Some(v) => v,
            None => break,
        };
        if gap || class_at(g, n, big) != class_at(g, cur, big) {
            break;
        }
        cur = n;
    }
    cur
}

/// vi `e`: end of this or the next word.
pub fn word_end(g: &dyn Grid, p: Pos, big: bool) -> Pos {
    let mut cur = snap_pos(g, p);
    let mut steps = 0i64;
    loop {
        if steps >= 5000 {
            return cur;
        }
        steps += 1;
        let (n, _) = match step_right(g, cur) {
            Some(v) => v,
            None => return last_text_pos(g, p),
        };
        cur = n;
        if class_at(g, cur, big) != Class::Space {
            break;
        }
    }
    loop {
        if steps >= 5000 {
            return cur;
        }
        steps += 1;
        let (n, gap) = match step_right(g, cur) {
            Some(v) => v,
            None => break,
        };
        if gap || class_at(g, n, big) != class_at(g, cur, big) {
            break;
        }
        cur = n;
    }
    cur
}

/// The word under `p`, or the next word to the right in the same row.
pub fn word_at(g: &dyn Grid, p: Pos) -> Option<(Pos, Pos, String)> {
    let mut cur = snap_pos(g, p);
    let mut steps = 0i64;
    while class_at(g, cur, false) == Class::Space {
        if steps >= 5000 {
            return None;
        }
        steps += 1;
        let (n, _) = match step_right(g, cur) {
            Some(v) => v,
            None => return None,
        };
        if n.row != cur.row {
            return None;
        }
        cur = n;
    }
    let cls = class_at(g, cur, false);
    let mut start = cur;
    loop {
        if steps >= 5000 {
            break;
        }
        steps += 1;
        let (n, gap) = match step_left(g, start) {
            Some(v) => v,
            None => break,
        };
        if gap || class_at(g, n, false) != cls {
            break;
        }
        start = n;
    }
    let mut end = cur;
    loop {
        if steps >= 5000 {
            break;
        }
        steps += 1;
        let (n, gap) = match step_right(g, end) {
            Some(v) => v,
            None => break,
        };
        if gap || class_at(g, n, false) != cls {
            break;
        }
        end = n;
    }
    let mut text = String::new();
    let mut row = start.row;
    let mut col = start.col;
    let mut guard = 0i64;
    loop {
        if guard >= 5000 {
            break;
        }
        guard += 1;
        let cells = g.cells(row);
        if let Some(s) = cells.get(col) {
            text.push_str(s);
        }
        if row == end.row && col == end.col {
            break;
        }
        match step_right(g, Pos { row, col }) {
            Some((n, _)) => {
                row = n.row;
                col = n.col;
            }
            None => break,
        }
    }
    Some((start, end, text))
}

/// Different ASCII punctuation characters of `link`, sorted, '-' first.
pub fn word_chars_for(link: &str) -> String {
    let mut chars: Vec<char> = link
        .chars()
        .filter(|c| c.is_ascii() && !c.is_ascii_alphanumeric() && !c.is_ascii_whitespace())
        .collect();
    chars.sort_unstable();
    chars.dedup();
    if let Some(pos) = chars.iter().position(|&c| c == '-') {
        let c = chars.remove(pos);
        chars.insert(0, c);
    }
    chars.into_iter().collect()
}

/// Columns `[from, to)` of `row` covered by the selection.
pub fn selection_ranges(
    g: &dyn Grid,
    a: Pos,
    b: Pos,
    shape: Shape,
    row: i64,
) -> Option<(usize, usize)> {
    let first = g.first();
    let last = g.last();
    if row < first || row > last {
        return None;
    }
    let (mut start, mut end) = if a <= b { (a, b) } else { (b, a) };
    let cols = g.cols();

    match shape {
        Shape::Lines => {
            while start.row > first && g.wrapped(start.row - 1) {
                start.row -= 1;
            }
            while end.row < last && g.wrapped(end.row) {
                end.row += 1;
            }
            if row < start.row || row > end.row {
                None
            } else {
                Some((0, cols))
            }
        }
        Shape::Chars => {
            if row < start.row || row > end.row {
                return None;
            }
            if start.row == end.row {
                let cells = g.cells(row);
                let from = snap(&cells, start.col);
                let to_col = snap(&cells, end.col);
                let to = to_col + width_at(&cells, to_col, cols);
                Some((from, to.min(cols)))
            } else if row == start.row {
                let cells = g.cells(row);
                let from = snap(&cells, start.col);
                Some((from, cols))
            } else if row == end.row {
                let cells = g.cells(row);
                let to_col = snap(&cells, end.col);
                let to = to_col + width_at(&cells, to_col, cols);
                Some((0, to.min(cols)))
            } else {
                Some((0, cols))
            }
        }
        Shape::Block => {
            if row < start.row || row > end.row {
                return None;
            }
            let left = start.col.min(end.col);
            let right = start.col.max(end.col);
            let cells = g.cells(row);
            let from = snap(&cells, left);
            let endc = end_col(&cells);
            let text_end = if cells.iter().all(|s| s.is_empty()) {
                0
            } else {
                endc + width_at(&cells, endc, cols)
            };
            if left >= text_end {
                return Some((from, from));
            }
            let to_col = snap(&cells, right);
            let to = to_col + width_at(&cells, to_col, cols);
            Some((from, to.min(cols)))
        }
    }
}

/// The text to copy for a selection.
pub fn selection_text(g: &dyn Grid, a: Pos, b: Pos, shape: Shape) -> String {
    let (mut start, mut end) = if a <= b { (a, b) } else { (b, a) };
    let first = g.first();
    let last = g.last();
    let cols = g.cols();

    if shape == Shape::Lines {
        while start.row > first && g.wrapped(start.row - 1) {
            start.row -= 1;
        }
        while end.row < last && g.wrapped(end.row) {
            end.row += 1;
        }
    }

    let mut out = String::new();
    let mut row = start.row;
    while row <= end.row {
        if let Some((from, to)) = selection_ranges(g, a, b, shape, row) {
            let full = from == 0 && to >= cols;
            let piece = if full && shape != Shape::Block {
                g.text(row)
            } else {
                let cells = g.cells(row);
                let mut s = String::new();
                let lo = from.min(cells.len());
                let hi = to.min(cells.len());
                for i in lo..hi {
                    s.push_str(&cells[i]);
                }
                s
            };
            out.push_str(&piece);
            if row < end.row {
                if shape == Shape::Block || !g.wrapped(row) {
                    out.push('\n');
                }
            }
        }
        row += 1;
    }
    tidy(&out)
}

/// Remove trailing spaces, tabs and CR from each line.
pub fn tidy(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut first = true;
    for line in text.split('\n') {
        if !first {
            out.push('\n');
        }
        first = false;
        let trimmed = line.trim_end_matches(|c| c == ' ' || c == '\t' || c == '\r');
        out.push_str(trimmed);
    }
    if out.is_empty() && !text.is_empty() {
        text.to_string()
    } else {
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake {
        rows: Vec<(Vec<String>, bool)>,
        cols: usize,
    }

    impl Fake {
        fn new(rows: Vec<(Vec<&str>, bool)>, cols: usize) -> Self {
            Fake {
                rows: rows
                    .into_iter()
                    .map(|(r, w)| (r.into_iter().map(|s| s.to_string()).collect(), w))
                    .collect(),
                cols,
            }
        }

        fn from_owned(rows: Vec<(Vec<String>, bool)>, cols: usize) -> Self {
            Fake { rows, cols }
        }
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
            Rc::new(self.rows[row as usize].0.clone())
        }
        fn text(&self, row: i64) -> String {
            self.rows[row as usize].0.join("")
        }
        fn wrapped(&self, row: i64) -> bool {
            self.rows[row as usize].1
        }
    }

    fn cells(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn end_col_and_snap() {
        let c = cells(&["a", "b", "", ""]);
        assert_eq!(end_col(&c), 1);
        assert_eq!(snap(&c, 3), 1);
        assert_eq!(snap(&c, 0), 0);
        assert_eq!(end_col(&cells(&["", ""])), 0);
        assert_eq!(snap(&cells(&["", ""]), 1), 0);
    }

    #[test]
    fn after_before() {
        let c = cells(&["a", "", "b", ""]);
        assert_eq!(after(&c, 0), Some(2));
        assert_eq!(after(&c, 2), None);
        assert_eq!(before(&c, 3), Some(2));
        assert_eq!(before(&c, 0), None);
    }

    #[test]
    fn width_ascii_and_wide() {
        let c = cells(&["a", "", "b"]);
        assert_eq!(width_at(&c, 0, 4), 2);
        assert_eq!(width_at(&c, 2, 4), 1);
        let w = cells(&["中", ""]);
        assert_eq!(width_at(&w, 0, 2), 2);
        assert_eq!(width_at(&w, 0, 1), 1);
        let t = cells(&["க", "ோ", "ல", "ம்"]);
        assert_eq!(width_at(&t, 0, 4), 1);
    }

    #[test]
    fn is_wide_ranges() {
        assert!(is_wide('中'));
        assert!(is_wide('가'));
        assert!(is_wide('😀'));
        assert!(!is_wide('a'));
        assert!(!is_wide('க'));
    }

    #[test]
    fn col_of_byte_tamil() {
        let c = cells(&["க", "ோ", "ல", "ம்"]);
        assert_eq!(col_of_byte(&c, 0), 0);
        assert_eq!(col_of_byte(&c, 3), 1);
        assert_eq!(col_of_byte(&c, 6), 2);
        assert_eq!(col_of_byte(&c, 9), 3);
        assert_eq!(col_of_byte(&c, 100), 4);
        assert_eq!(col_of_byte(&cells(&["", ""]), 0), 0);
    }

    #[test]
    fn tidy_blank_ends() {
        assert_eq!(tidy("a  \nb\t\n"), "a\nb\n");
        assert_eq!(tidy("  a  "), "  a");
        assert_eq!(tidy("   "), "   ");
        assert_eq!(tidy("a\r\nb\r"), "a\nb");
        assert_eq!(tidy("a\n\nb"), "a\n\nb");
    }

    #[test]
    fn is_word_and_class() {
        assert!(is_word("a"));
        assert!(is_word("_"));
        assert!(is_word("க"));
        assert!(!is_word(" "));
        assert!(!is_word("«"));
        assert!(!is_word("─"));
        assert_eq!(class("", false), Class::Space);
        assert_eq!(class(" ", false), Class::Space);
        assert_eq!(class("a", false), Class::Word);
        assert_eq!(class("«", false), Class::Punct);
        assert_eq!(class("«", true), Class::Word);
    }

    #[test]
    fn selection_chars_same_row() {
        let g = Fake::new(vec![(vec!["a", "b", "c", "d"], false)], 4);
        let a = Pos { row: 0, col: 1 };
        let b = Pos { row: 0, col: 2 };
        assert_eq!(selection_ranges(&g, a, b, Shape::Chars, 0), Some((1, 3)));
        assert_eq!(selection_text(&g, a, b, Shape::Chars), "bc");
    }

    #[test]
    fn selection_chars_multi_row() {
        let g = Fake::new(
            vec![
                (vec!["a", "b", "c"], false),
                (vec!["d", "e", "f"], false),
            ],
            3,
        );
        let a = Pos { row: 0, col: 1 };
        let b = Pos { row: 1, col: 1 };
        assert_eq!(selection_ranges(&g, a, b, Shape::Chars, 0), Some((1, 3)));
        assert_eq!(selection_ranges(&g, a, b, Shape::Chars, 1), Some((0, 2)));
        assert_eq!(selection_text(&g, a, b, Shape::Chars), "bc\nde");
    }

    #[test]
    fn selection_lines_wrapped() {
        let g = Fake::new(
            vec![
                (vec!["a", "b"], true),
                (vec!["c", "d"], false),
            ],
            2,
        );
        let a = Pos { row: 1, col: 0 };
        let b = Pos { row: 1, col: 0 };
        assert_eq!(selection_ranges(&g, a, b, Shape::Lines, 0), Some((0, 2)));
        assert_eq!(selection_ranges(&g, a, b, Shape::Lines, 1), Some((0, 2)));
        assert_eq!(selection_text(&g, a, b, Shape::Lines), "abcd");
    }

    #[test]
    fn selection_block_wide_edge() {
        let g = Fake::new(vec![(vec!["中", "", "a"], false)], 3);
        let a = Pos { row: 0, col: 1 };
        let b = Pos { row: 0, col: 1 };
        assert_eq!(selection_ranges(&g, a, b, Shape::Block, 0), Some((0, 2)));
        assert_eq!(selection_text(&g, a, b, Shape::Block), "中");
    }

    #[test]
    fn selection_block_short_row() {
        let g = Fake::new(
            vec![
                (vec!["a", "b", "c"], false),
                (vec!["d"], false),
            ],
            3,
        );
        let a = Pos { row: 0, col: 2 };
        let b = Pos { row: 1, col: 2 };
        assert_eq!(selection_ranges(&g, a, b, Shape::Block, 1), Some((0, 0)));
        assert_eq!(selection_text(&g, a, b, Shape::Block), "c\n");
    }

    #[test]
    fn word_motions_ascii() {
        let g = Fake::new(vec![(vec!["a", " ", "b", "c"], false)], 4);
        let p = Pos { row: 0, col: 0 };
        assert_eq!(next_word(&g, p, false), Pos { row: 0, col: 2 });
        assert_eq!(prev_word(&g, Pos { row: 0, col: 3 }, false), Pos { row: 0, col: 2 });
        assert_eq!(word_end(&g, p, false), Pos { row: 0, col: 3 });
        assert_eq!(word_end(&g, Pos { row: 0, col: 2 }, false), Pos { row: 0, col: 3 });
    }

    #[test]
    fn word_motions_wrapped() {
        let g = Fake::new(
            vec![
                (vec!["a", "b"], true),
                (vec!["c", "d"], false),
            ],
            2,
        );
        let p = Pos { row: 0, col: 0 };
        assert_eq!(next_word(&g, p, false), Pos { row: 1, col: 1 });
        assert_eq!(word_end(&g, Pos { row: 0, col: 1 }, false), Pos { row: 1, col: 1 });
    }

    #[test]
    fn word_motions_empty_row() {
        let g = Fake::new(
            vec![
                (vec!["a"], false),
                (vec![" "], false),
                (vec!["b"], false),
            ],
            1,
        );
        let p = Pos { row: 0, col: 0 };
        assert_eq!(next_word(&g, p, false), Pos { row: 1, col: 0 });
        assert_eq!(prev_word(&g, Pos { row: 2, col: 0 }, false), Pos { row: 1, col: 0 });
        assert_eq!(word_end(&g, p, false), Pos { row: 2, col: 0 });
    }

    #[test]
    fn word_at_basic() {
        let g = Fake::new(vec![(vec!["a", "b", " ", "c"], false)], 4);
        let p = Pos { row: 0, col: 0 };
        let (s, e, t) = word_at(&g, p).unwrap();
        assert_eq!(s, Pos { row: 0, col: 0 });
        assert_eq!(e, Pos { row: 0, col: 1 });
        assert_eq!(t, "ab");
        let p2 = Pos { row: 0, col: 2 };
        let (s2, e2, t2) = word_at(&g, p2).unwrap();
        assert_eq!(s2, Pos { row: 0, col: 3 });
        assert_eq!(e2, Pos { row: 0, col: 3 });
        assert_eq!(t2, "c");
    }

    #[test]
    fn word_chars_for_links() {
        assert_eq!(word_chars_for("https://a.b/c?d=1"), "./:=?");
        assert_eq!(word_chars_for("abc"), "");
        assert_eq!(word_chars_for("a-b_c"), "-_");
    }

    #[test]
    fn selection_block_multiple_rows() {
        let g = Fake::new(
            vec![
                (vec!["a", "b", "c"], false),
                (vec!["d", "e", "f"], false),
            ],
            3,
        );
        let a = Pos { row: 0, col: 1 };
        let b = Pos { row: 1, col: 2 };
        assert_eq!(selection_ranges(&g, a, b, Shape::Block, 0), Some((1, 3)));
        assert_eq!(selection_ranges(&g, a, b, Shape::Block, 1), Some((1, 3)));
        assert_eq!(selection_text(&g, a, b, Shape::Block), "bc\nef");
    }

    #[test]
    fn selection_chars_wide() {
        let g = Fake::new(vec![(vec!["中", "", "a"], false)], 3);
        let a = Pos { row: 0, col: 1 };
        let b = Pos { row: 0, col: 1 };
        assert_eq!(selection_ranges(&g, a, b, Shape::Chars, 0), Some((0, 2)));
        assert_eq!(selection_text(&g, a, b, Shape::Chars), "中");
    }

    #[test]
    fn selection_lines_extension() {
        let g = Fake::new(
            vec![
                (vec!["a"], true),
                (vec!["b"], true),
                (vec!["c"], false),
            ],
            1,
        );
        let a = Pos { row: 1, col: 0 };
        let b = Pos { row: 1, col: 0 };
        assert_eq!(selection_ranges(&g, a, b, Shape::Lines, 0), Some((0, 1)));
        assert_eq!(selection_ranges(&g, a, b, Shape::Lines, 2), Some((0, 1)));
        assert_eq!(selection_text(&g, a, b, Shape::Lines), "abc");
    }

    #[test]
    fn word_motions_at_ends() {
        let g = Fake::new(vec![(vec!["a", "b"], false)], 2);
        assert_eq!(next_word(&g, Pos { row: 0, col: 1 }, false), Pos { row: 0, col: 1 });
        assert_eq!(prev_word(&g, Pos { row: 0, col: 0 }, false), Pos { row: 0, col: 0 });
        assert_eq!(word_end(&g, Pos { row: 0, col: 1 }, false), Pos { row: 0, col: 1 });
    }

    #[test]
    fn col_of_byte_ascii() {
        let c = cells(&["a", "b", "c"]);
        assert_eq!(col_of_byte(&c, 0), 0);
        assert_eq!(col_of_byte(&c, 1), 1);
        assert_eq!(col_of_byte(&c, 2), 2);
        assert_eq!(col_of_byte(&c, 3), 3);
    }

    #[test]
    fn width_at_tab_like() {
        let c = cells(&["\t", "", "", "x"]);
        assert_eq!(width_at(&c, 0, 4), 3);
        assert_eq!(width_at(&c, 3, 4), 1);
    }

    #[test]
    fn selection_block_empty_row() {
        let g = Fake::new(
            vec![
                (vec!["a", "b"], false),
                (vec!["", ""], false),
            ],
            2,
        );
        let a = Pos { row: 0, col: 0 };
        let b = Pos { row: 1, col: 1 };
        assert_eq!(selection_ranges(&g, a, b, Shape::Block, 1), Some((0, 0)));
        assert_eq!(selection_text(&g, a, b, Shape::Block), "ab\n");
    }

    #[test]
    fn word_at_next_word() {
        let g = Fake::new(vec![(vec![" ", "a", "b"], false)], 3);
        let p = Pos { row: 0, col: 0 };
        let (s, e, t) = word_at(&g, p).unwrap();
        assert_eq!(s, Pos { row: 0, col: 1 });
        assert_eq!(e, Pos { row: 0, col: 2 });
        assert_eq!(t, "ab");
    }

    #[test]
    fn tidy_only_blanks() {
        assert_eq!(tidy(" \t "), " \t ");
        assert_eq!(tidy(" \n "), "\n");
        assert_eq!(tidy(""), "");
    }

    #[test]
    fn selection_chars_reverse() {
        let g = Fake::new(vec![(vec!["a", "b", "c"], false)], 3);
        let a = Pos { row: 0, col: 2 };
        let b = Pos { row: 0, col: 0 };
        assert_eq!(selection_ranges(&g, a, b, Shape::Chars, 0), Some((0, 3)));
        assert_eq!(selection_text(&g, a, b, Shape::Chars), "abc");
    }

    #[test]
    fn word_motions_big() {
        let g = Fake::new(vec![(vec!["a", "-", "b"], false)], 3);
        assert_eq!(next_word(&g, Pos { row: 0, col: 0 }, false), Pos { row: 0, col: 1 });
        assert_eq!(next_word(&g, Pos { row: 0, col: 0 }, true), Pos { row: 0, col: 2 });
    }

    #[test]
    fn selection_text_no_row_limit() {
        let mut rows: Vec<(Vec<String>, bool)> = Vec::new();
        for i in 0..9000 {
            rows.push((vec![format!("{}", i % 10)], false));
        }
        let g = Fake::from_owned(rows, 1);
        let a = Pos { row: 0, col: 0 };
        let b = Pos { row: 8999, col: 0 };
        let text = selection_text(&g, a, b, Shape::Lines);
        assert_eq!(text.lines().count(), 9000);
    }

    #[test]
    fn selection_does_not_call_cells_for_full_rows() {
        struct Counting {
            inner: Fake,
            calls: std::cell::Cell<usize>,
        }
        impl Grid for Counting {
            fn first(&self) -> i64 { self.inner.first() }
            fn last(&self) -> i64 { self.inner.last() }
            fn cols(&self) -> usize { self.inner.cols() }
            fn cells(&self, row: i64) -> Rc<Vec<String>> {
                self.calls.set(self.calls.get() + 1);
                self.inner.cells(row)
            }
            fn text(&self, row: i64) -> String { self.inner.text(row) }
            fn wrapped(&self, row: i64) -> bool { self.inner.wrapped(row) }
        }
        let g = Counting {
            inner: Fake::new(
                vec![
                    (vec!["a", "b"], false),
                    (vec!["c", "d"], false),
                    (vec!["e", "f"], false),
                ],
                2,
            ),
            calls: std::cell::Cell::new(0),
        };
        let a = Pos { row: 0, col: 0 };
        let b = Pos { row: 2, col: 1 };
        assert_eq!(selection_ranges(&g, a, b, Shape::Lines, 1), Some((0, 2)));
        assert_eq!(g.calls.get(), 0);
        assert_eq!(selection_text(&g, a, b, Shape::Lines), "ab\ncd\nef");
        assert_eq!(g.calls.get(), 0);
        let a2 = Pos { row: 0, col: 0 };
        let b2 = Pos { row: 2, col: 1 };
        assert_eq!(selection_ranges(&g, a2, b2, Shape::Chars, 1), Some((0, 2)));
        assert_eq!(g.calls.get(), 0);
    }

    #[test]
    fn wide_letter_empty_cell_class() {
        let g = Fake::new(vec![(vec!["漢", "", "字", ""], false)], 4);
        let p = Pos { row: 0, col: 0 };
        assert_eq!(next_word(&g, p, false), Pos { row: 0, col: 2 });
        assert_eq!(word_end(&g, p, false), Pos { row: 0, col: 2 });
        assert_eq!(word_end(&g, Pos { row: 0, col: 2 }, false), Pos { row: 0, col: 2 });
    }

    #[test]
    fn wrapped_word_motions() {
        let g = Fake::new(
            vec![
                (vec!["a", "b"], true),
                (vec!["c", "d"], false),
            ],
            2,
        );
        assert_eq!(word_end(&g, Pos { row: 0, col: 0 }, false), Pos { row: 1, col: 1 });
        assert_eq!(prev_word(&g, Pos { row: 1, col: 1 }, false), Pos { row: 0, col: 0 });
        let g2 = Fake::new(
            vec![
                (vec!["f", "o", "o", " ", " "], true),
                (vec!["b", "a", "r", " ", " "], false),
            ],
            5,
        );
        assert_eq!(next_word(&g2, Pos { row: 0, col: 0 }, false), Pos { row: 1, col: 0 });
    }

    #[test]
    fn word_at_wrapped() {
        let g = Fake::new(
            vec![
                (vec!["a", "b"], true),
                (vec!["c", "d"], false),
            ],
            2,
        );
        let (s, e, t) = word_at(&g, Pos { row: 0, col: 0 }).unwrap();
        assert_eq!(s, Pos { row: 0, col: 0 });
        assert_eq!(e, Pos { row: 1, col: 1 });
        assert_eq!(t, "abcd");
    }

    #[test]
    fn wide_letter_columns_are_starts() {
        let g = Fake::new(vec![(vec!["漢", "", "字", ""], false)], 4);
        assert_eq!(word_end(&g, Pos { row: 0, col: 0 }, false), Pos { row: 0, col: 2 });
        assert_eq!(next_word(&g, Pos { row: 0, col: 0 }, false), Pos { row: 0, col: 2 });
        assert_eq!(prev_word(&g, Pos { row: 0, col: 2 }, false), Pos { row: 0, col: 0 });
    }

    #[test]
    fn word_motions_unwrapped_rows() {
        let g = Fake::new(
            vec![
                (vec!["f", "o", "o"], false),
                (vec!["b", "a", "r"], false),
            ],
            3,
        );
        assert_eq!(next_word(&g, Pos { row: 0, col: 0 }, false), Pos { row: 1, col: 0 });
        assert_eq!(word_end(&g, Pos { row: 0, col: 2 }, false), Pos { row: 1, col: 2 });
        assert_eq!(prev_word(&g, Pos { row: 1, col: 0 }, false), Pos { row: 0, col: 0 });
        assert_eq!(word_end(&g, Pos { row: 0, col: 0 }, false), Pos { row: 0, col: 2 });
    }

    #[test]
    fn word_motions_wrapped_foobar() {
        let g = Fake::new(
            vec![
                (vec!["f", "o", "o"], true),
                (vec!["b", "a", "r"], false),
            ],
            3,
        );
        assert_eq!(next_word(&g, Pos { row: 0, col: 0 }, false), Pos { row: 1, col: 2 });
        assert_eq!(word_end(&g, Pos { row: 0, col: 0 }, false), Pos { row: 1, col: 2 });
        assert_eq!(prev_word(&g, Pos { row: 1, col: 2 }, false), Pos { row: 0, col: 0 });
        let (s, e, t) = word_at(&g, Pos { row: 1, col: 1 }).unwrap();
        assert_eq!(s, Pos { row: 0, col: 0 });
        assert_eq!(e, Pos { row: 1, col: 2 });
        assert_eq!(t, "foobar");
    }
}
