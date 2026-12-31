//! Pure planning and joining for a large copy. No GTK, no VTE.

/// More bytes than this do not go to the clipboard.
pub const MAX_BYTES: usize = 128_000_000;

/// One read from the terminal: from (row, col) up to (end_row, end_col), the end not included.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Piece {
    pub row: i64,
    pub col: i64,
    pub end_row: i64,
    pub end_col: i64,
}

/// The way through a selection of whole lines or of characters.
pub struct Plan {
    first: i64,
    from_col: i64,
    last: i64,
    to_col: Option<i64>,
    cur_row: i64,
    cur_col: i64,
    done: i64,
    total: i64,
}

impl Plan {
    /// Rows first..=last. `from_col`: first column in the first row. `to_col`: None = the whole last row with its line end;
    /// Some(c) = the last row only up to column c (c not included).
    pub fn new(first: i64, from_col: i64, last: i64, to_col: Option<i64>) -> Plan {
        let total = (last - first + 1).max(1);
        Plan {
            first,
            from_col,
            last,
            to_col,
            cur_row: first,
            cur_col: from_col,
            done: 0,
            total,
        }
    }

    /// The next piece with at most n rows (n < 1 counts as 1), None at the end.
    pub fn next(&mut self, n: i64) -> Option<Piece> {
        let n = n.max(1);
        if self.cur_row > self.last {
            return None;
        }

        if let Some(c) = self.to_col {
            if self.cur_row == self.last {
                let start_col = if self.last == self.first {
                    self.from_col
                } else {
                    0
                };
                if c <= start_col {
                    self.cur_row = self.last + 1;
                    self.cur_col = 0;
                    return None;
                }
                let piece = Piece {
                    row: self.cur_row,
                    col: start_col,
                    end_row: self.last,
                    end_col: c,
                };
                self.cur_row = self.last + 1;
                self.cur_col = 0;
                self.done += 1;
                return Some(piece);
            }

            let end_row = (self.cur_row + n).min(self.last);
            let piece = Piece {
                row: self.cur_row,
                col: self.cur_col,
                end_row,
                end_col: 0,
            };
            self.done += end_row - self.cur_row;
            self.cur_row = end_row;
            self.cur_col = 0;
            return Some(piece);
        }

        let end_row = (self.cur_row + n).min(self.last + 1);
        let piece = Piece {
            row: self.cur_row,
            col: self.cur_col,
            end_row,
            end_col: 0,
        };
        self.done += end_row - self.cur_row;
        self.cur_row = end_row;
        self.cur_col = 0;
        Some(piece)
    }

    /// The oldest rows are gone (the scrollback is full): go on at `row`, column 0, when we are above it.
    /// Gives the number of rows left out, 0 when nothing was lost.
    pub fn skip_to(&mut self, row: i64) -> i64 {
        if self.cur_row > self.last || row <= self.cur_row {
            return 0;
        }

        let lost = if row > self.last {
            (self.last + 1 - self.cur_row).max(0)
        } else {
            row - self.cur_row
        };

        self.done += lost;
        if row > self.last {
            self.cur_row = self.last + 1;
        } else {
            self.cur_row = row;
        }
        self.cur_col = 0;
        lost
    }

    /// Nothing is left: `next` would give None.
    pub fn over(&self) -> bool {
        if self.cur_row > self.last {
            return true;
        }
        if let Some(c) = self.to_col {
            if self.cur_row == self.last {
                let start_col = if self.last == self.first {
                    self.from_col
                } else {
                    0
                };
                if c <= start_col {
                    return true;
                }
            }
        }
        false
    }

    /// Rows done and rows in all (never 0 in all: at least 1).
    pub fn done(&self) -> i64 {
        self.done
    }

    pub fn total(&self) -> i64 {
        self.total
    }
}

/// Joins the pieces. Removes ' ', '\t' and '\r' before each '\n' and at the very end,
/// also when they were split over two pieces.
pub struct Joiner {
    out: String,
    pending: String,
}

impl Joiner {
    pub fn new() -> Joiner {
        Joiner {
            out: String::new(),
            pending: String::new(),
        }
    }

    fn is_blank(c: char) -> bool {
        c == ' ' || c == '\t' || c == '\r'
    }

    fn trim_end_blanks(s: &str) -> &str {
        s.trim_end_matches(Self::is_blank)
    }

    pub fn push(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }

        for segment in text.split_inclusive('\n') {
            if let Some(body) = segment.strip_suffix('\n') {
                let trimmed = Self::trim_end_blanks(body);
                if trimmed.is_empty() {
                    self.pending.clear();
                    self.out.push('\n');
                } else {
                    self.out.push_str(&self.pending);
                    self.pending.clear();
                    self.out.push_str(trimmed);
                    self.out.push('\n');
                }
            } else {
                let trimmed = Self::trim_end_blanks(segment);
                if trimmed.is_empty() {
                    self.pending.push_str(segment);
                } else {
                    self.out.push_str(&self.pending);
                    self.pending.clear();
                    self.out.push_str(trimmed);
                    let tail = &segment[trimmed.len()..];
                    self.pending.push_str(tail);
                }
            }
        }
    }

    /// Bytes so far (with the blanks that wait).
    pub fn len(&self) -> usize {
        self.out.len() + self.pending.len()
    }

    /// The whole text. When `drop_last_break` is true, exactly ONE '\n' at the end is removed first
    /// (if there is one), and then the trailing blanks before it.
    pub fn finish(mut self, drop_last_break: bool) -> String {
        if drop_last_break && self.out.ends_with('\n') {
            self.out.pop();
        }
        let trimmed_len = Self::trim_end_blanks(&self.out).len();
        self.out.truncate(trimmed_len);
        self.out
    }
}

/// Is the text too large? `bytes` so far, after `done` of `total` rows.
/// Gives the size in bytes of the whole text (an estimate) when it is.
pub fn too_large(bytes: usize, done: i64, total: i64, max: usize) -> Option<u64> {
    let bytes_u64 = bytes as u64;
    if bytes > max {
        let estimate = if done > 0 && total > 0 {
            let est = (bytes as u128)
                .saturating_mul(total.max(0) as u128)
                / (done as u128);
            est.min(u64::MAX as u128) as u64
        } else {
            0
        };
        return Some(estimate.max(bytes_u64));
    }

    if done >= 20_000 && total > 0 {
        let estimate = (bytes as u128)
            .saturating_mul(total as u128)
            / (done as u128);
        let limit = (max as u128) + (max as u128) / 4;
        if estimate > limit {
            return Some(estimate.min(u64::MAX as u128) as u64);
        }
    }

    None
}

/// "128 MB": whole megabytes (1 MB = 1_000_000 bytes), at least 1.
pub fn size_text(bytes: u64) -> String {
    let mb = (bytes / 1_000_000).max(1);
    format!("{} MB", mb)
}

/// 0..=99 while it runs.
pub fn percent(done: i64, total: i64) -> i64 {
    if total <= 0 || done <= 0 {
        return 0;
    }
    let p = (done as i128) * 100 / (total as i128);
    p.clamp(0, 99) as i64
}

/// "COPYING  ·  40 %  ·  ESC STOPS"
pub fn sign(what: &str, percent: i64) -> String {
    format!("{}  \u{00b7}  {} %  \u{00b7}  ESC STOPS", what, percent)
}

/// 1234567 -> "1 234 567" (a normal blank between groups of three).
pub fn grouped(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    let first = s.len() % 3;
    let mut i = 0;
    if first > 0 {
        out.push_str(&s[..first]);
        i = first;
    }
    while i < s.len() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(&s[i..i + 3]);
        i += 3;
    }
    out
}

/// One row of a block selection, columns left..=right (left <= right), when the row is plain ASCII
/// without a tab: then a letter is a column. None = the caller must look at the cells.
/// A row that is too short gives "" or the part that is there. Blanks at the end are removed.
pub fn block_row(text: &str, left: usize, right: usize) -> Option<String> {
    if left > right {
        return None;
    }
    if !text.is_ascii() || text.contains('\t') {
        return None;
    }
    let bytes = text.as_bytes();
    if left >= bytes.len() {
        return Some(String::new());
    }
    let end = (right + 1).min(bytes.len());
    let part = &text[left..end];
    Some(part.trim_end_matches(' ').to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_whole_lines() {
        let mut p = Plan::new(5, 0, 9, None);
        assert_eq!(p.total(), 5);
        assert_eq!(
            p.next(2),
            Some(Piece { row: 5, col: 0, end_row: 7, end_col: 0 })
        );
        assert_eq!(p.done(), 2);
        assert_eq!(
            p.next(2),
            Some(Piece { row: 7, col: 0, end_row: 9, end_col: 0 })
        );
        assert_eq!(
            p.next(2),
            Some(Piece { row: 9, col: 0, end_row: 10, end_col: 0 })
        );
        assert_eq!(p.next(2), None);
    }

    #[test]
    fn plan_partial_last() {
        let mut p = Plan::new(5, 3, 7, Some(4));
        assert_eq!(
            p.next(10),
            Some(Piece { row: 5, col: 3, end_row: 7, end_col: 0 })
        );
        assert_eq!(
            p.next(10),
            Some(Piece { row: 7, col: 0, end_row: 7, end_col: 4 })
        );
        assert_eq!(p.next(10), None);
    }

    #[test]
    fn plan_single_partial() {
        let mut p = Plan::new(5, 3, 5, Some(8));
        assert_eq!(p.total(), 1);
        assert_eq!(
            p.next(10),
            Some(Piece { row: 5, col: 3, end_row: 5, end_col: 8 })
        );
        assert_eq!(p.next(10), None);
    }

    #[test]
    fn plan_skip() {
        let mut p = Plan::new(5, 0, 9, None);
        assert_eq!(
            p.next(2),
            Some(Piece { row: 5, col: 0, end_row: 7, end_col: 0 })
        );
        assert_eq!(p.skip_to(8), 1);
        assert_eq!(
            p.next(5),
            Some(Piece { row: 8, col: 0, end_row: 10, end_col: 0 })
        );
        assert_eq!(p.skip_to(3), 0);
        assert_eq!(p.next(5), None);
    }

    #[test]
    fn plan_skip_past_end() {
        let mut p = Plan::new(5, 0, 9, None);
        assert_eq!(p.skip_to(12), 5);
        assert_eq!(p.next(5), None);
    }

    #[test]
    fn plan_over_matches_next() {
        let mut p1 = Plan::new(5, 0, 9, None);
        let mut p2 = Plan::new(5, 0, 9, None);
        loop {
            let over = p2.over();
            let a = p1.next(2);
            let b = p2.next(2);
            assert_eq!(a, b);
            if over {
                assert_eq!(a, None);
                break;
            }
            assert!(a.is_some());
        }
    }

    #[test]
    fn plan_over_partial() {
        let mut p = Plan::new(5, 3, 7, Some(4));
        assert!(!p.over());
        assert!(p.next(10).is_some());
        assert!(!p.over());
        assert!(p.next(10).is_some());
        assert!(p.over());
        assert_eq!(p.next(10), None);
    }

    #[test]
    fn plan_over_empty_partial() {
        let mut p = Plan::new(5, 3, 5, Some(2));
        assert!(p.over());
        assert_eq!(p.next(10), None);
    }

    #[test]
    fn joiner_basic() {
        let mut j = Joiner::new();
        j.push("ab  ");
        j.push("\ncd \t");
        j.push(" \n");
        j.push("e ");
        assert_eq!(j.finish(false), "ab\ncd\ne");
    }

    #[test]
    fn joiner_drop_last_break() {
        let mut j = Joiner::new();
        j.push("a ");
        j.push("b\n");
        assert_eq!(j.finish(true), "a b");

        let mut j = Joiner::new();
        j.push("a ");
        j.push("b\n");
        assert_eq!(j.finish(false), "a b\n");
    }

    #[test]
    fn joiner_two_breaks() {
        let mut j = Joiner::new();
        j.push("\n\n");
        assert_eq!(j.finish(true), "\n");
    }

    #[test]
    fn joiner_split_everywhere() {
        let mut text = String::new();
        for i in 0..40 {
            if i % 5 == 0 {
                text.push('\n');
            }
            text.push_str("தமிழ்  \t");
            if i % 3 == 0 {
                text.push('\n');
            }
        }
        let whole = {
            let mut j = Joiner::new();
            j.push(&text);
            j.finish(false)
        };
        for cut in 0..=text.len() {
            if !text.is_char_boundary(cut) {
                continue;
            }
            let mut j = Joiner::new();
            j.push(&text[..cut]);
            j.push(&text[cut..]);
            assert_eq!(j.finish(false), whole);
        }
    }

    #[test]
    fn too_large_rules() {
        assert_eq!(too_large(101, 0, 10, 100), Some(101));
        assert_eq!(too_large(100, 0, 10, 100), None);
        assert_eq!(too_large(100, 20_000, 100_000, 100), Some(500));
        assert_eq!(too_large(100, 19_999, 100_000, 100), None);
    }

    #[test]
    fn size_text_rules() {
        assert_eq!(size_text(0), "1 MB");
        assert_eq!(size_text(1_000_000), "1 MB");
        assert_eq!(size_text(128_000_000), "128 MB");
    }

    #[test]
    fn percent_rules() {
        assert_eq!(percent(0, 10), 0);
        assert_eq!(percent(5, 10), 50);
        assert_eq!(percent(10, 10), 99);
        assert_eq!(percent(1, 0), 0);
    }

    #[test]
    fn sign_text() {
        assert_eq!(sign("COPYING", 40), "COPYING  \u{00b7}  40 %  \u{00b7}  ESC STOPS");
    }

    #[test]
    fn grouped_text() {
        assert_eq!(grouped(1234567), "1 234 567");
        assert_eq!(grouped(999), "999");
        assert_eq!(grouped(1000), "1 000");
    }

    #[test]
    fn block_row_rules() {
        assert_eq!(block_row("abcdef", 1, 3), Some("bcd".to_string()));
        assert_eq!(block_row("ab", 1, 5), Some("b".to_string()));
        assert_eq!(block_row("ab", 5, 6), Some(String::new()));
        assert_eq!(block_row("ab  ", 0, 3), Some("ab".to_string()));
        assert_eq!(block_row("a\tb", 0, 2), None);
        assert_eq!(block_row("é", 0, 0), None);
    }
}
