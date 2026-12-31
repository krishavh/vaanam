//! Read many terminal rows fast, with the information which rows were wrapped.
//! Pure: no GTK, no VTE.

/// Text of one row without '\n', and "the line goes on in the next row".
pub type Row = (String, bool);

/// `text` is the block of `n` rows. Some(rows) when each of the n rows has its own '\n' (no wrap inside):
/// that is, `text` ends with '\n' and holds exactly n of them. Else None. n == 0 -> Some(empty) only for empty text.
pub fn split_block(text: &str, n: usize) -> Option<Vec<Row>> {
    if n == 0 {
        return if text.is_empty() { Some(Vec::new()) } else { None };
    }
    if !text.ends_with('\n') {
        return None;
    }
    let count = text.bytes().filter(|&b| b == b'\n').count();
    if count != n {
        return None;
    }
    let mut rows = Vec::with_capacity(n);
    let mut parts = text.split('\n');
    for _ in 0..n {
        match parts.next() {
            Some(p) => rows.push((p.to_string(), false)),
            None => return None,
        }
    }
    Some(rows)
}

/// One row: text without its '\n'; wrapped = no '\n' at its end.
fn single_row(mut text: String) -> Row {
    if text.ends_with('\n') {
        text.pop();
        (text, false)
    } else {
        (text, true)
    }
}

/// Rows from..to (to not included), oldest first. `read(a, b)` gives the text of rows a..b.
/// Reads blocks of at most `block` rows (0 counts as 1). A block that `split_block` refuses is cut in two halves, each is read again,
/// down to one row. One row: text without its '\n'; wrapped = no '\n' at its end. No recursion deeper than 40, no endless loop.
pub fn rows<F: FnMut(i64, i64) -> String>(from: i64, to: i64, block: usize, read: &mut F) -> Vec<Row> {
    let mut out: Vec<Row> = Vec::new();
    if to <= from {
        return out;
    }
    let block = if block == 0 { 1 } else { block };
    let b = if block > i64::MAX as usize { i64::MAX } else { block as i64 };

    // Initial blocks, pushed in reverse so the stack pops them in ascending order.
    let mut stack: Vec<(i64, i64, u32)> = Vec::new();
    let mut end = to;
    while end > from {
        let span = end.saturating_sub(from);
        let start = if span > b { end - b } else { from };
        stack.push((start, end, 0));
        end = start;
    }

    while let Some((start, end, depth)) = stack.pop() {
        let span = end.saturating_sub(start);
        if span <= 1 {
            let text = read(start, end);
            out.push(single_row(text));
            continue;
        }
        if depth >= 40 {
            // Too deep: read row by row, no further halving.
            let mut r = start;
            while r < end {
                let text = read(r, r + 1);
                out.push(single_row(text));
                r += 1;
            }
            continue;
        }
        let n = span as usize;
        let text = read(start, end);
        match split_block(&text, n) {
            Some(rows) => out.extend(rows),
            None => {
                let mid = start + span / 2;
                // Push right first so the left half is popped first.
                stack.push((mid, end, depth + 1));
                stack.push((start, mid, depth + 1));
            }
        }
    }
    out
}

/// The portions of a long way backwards: the next piece before `hi`, at most `n` rows, not before `lo`. None when hi <= lo.
pub fn piece_before(lo: i64, hi: i64, n: i64) -> Option<(i64, i64)> {
    if hi <= lo {
        return None;
    }
    let n = if n < 1 { 1 } else { n };
    let from = if hi.saturating_sub(lo) > n { hi - n } else { lo };
    Some((from, hi))
}

/// The same forwards.
pub fn piece_after(lo: i64, hi: i64, n: i64) -> Option<(i64, i64)> {
    if hi <= lo {
        return None;
    }
    let n = if n < 1 { 1 } else { n };
    let to = if hi.saturating_sub(lo) > n { lo + n } else { hi };
    Some((lo, to))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fake terminal: rows with a wrap flag; joins rows a..b with the '\n' rule.
    fn fake(rows: &[(&str, bool)], a: i64, b: i64) -> String {
        let mut s = String::new();
        let mut i = a;
        while i < b {
            let idx = i as usize;
            if let Some((text, wrapped)) = rows.get(idx) {
                s.push_str(text);
                if !*wrapped {
                    s.push('\n');
                }
            }
            i += 1;
        }
        s
    }

    fn sample() -> Vec<(&'static str, bool)> {
        vec![
            ("a0", true),
            ("a1", true),
            ("a2", false),
            ("b0", false),
            ("c0", true),
            ("c1", false),
            ("d0", false),
            ("e0", true),
            ("e1", true),
            ("e2", false),
            ("f0", false),
            ("g0", true),
        ]
    }

    fn expected(rows: &[(&str, bool)]) -> Vec<Row> {
        rows.iter().map(|(t, w)| (t.to_string(), *w)).collect()
    }

    #[test]
    fn split_block_accepts_only_exact_blocks() {
        assert_eq!(split_block("", 0), Some(Vec::new()));
        assert_eq!(split_block("x", 0), None);
        assert_eq!(split_block("a\nb\n", 2), Some(vec![
            ("a".to_string(), false),
            ("b".to_string(), false),
        ]));
        assert_eq!(split_block("a\nb\n", 3), None);
        assert_eq!(split_block("a\nb", 2), None);
        assert_eq!(split_block("a\nb\n", 1), None);
        assert_eq!(split_block("a\n\n", 2), Some(vec![
            ("a".to_string(), false),
            ("".to_string(), false),
        ]));
    }

    #[test]
    fn rows_match_for_every_block_size() {
        let list = sample();
        let n = list.len() as i64;
        let want = expected(&list);
        for block in [1usize, 2, 3, 5, 100] {
            let mut read = |a: i64, b: i64| fake(&list, a, b);
            let got = rows(0, n, block, &mut read);
            assert_eq!(got, want, "block {}", block);
        }
    }

    #[test]
    fn empty_rows_are_kept() {
        let list: Vec<(&str, bool)> = vec![
            ("", false),
            ("", true),
            ("x", false),
            ("", false),
        ];
        let n = list.len() as i64;
        let want = expected(&list);
        for block in [1usize, 2, 3, 100] {
            let mut read = |a: i64, b: i64| fake(&list, a, b);
            let got = rows(0, n, block, &mut read);
            assert_eq!(got, want, "block {}", block);
        }
    }

    #[test]
    fn block_of_250_reads_1000_rows_in_four_calls() {
        let list: Vec<(String, bool)> = (0..1000).map(|i| (format!("r{}", i), false)).collect();
        let borrowed: Vec<(&str, bool)> = list.iter().map(|(s, w)| (s.as_str(), *w)).collect();
        let mut calls = 0usize;
        let mut read = |a: i64, b: i64| {
            calls += 1;
            fake(&borrowed, a, b)
        };
        let got = rows(0, 1000, 250, &mut read);
        assert_eq!(calls, 4);
        assert_eq!(got.len(), 1000);
        assert_eq!(got.first().map(|r| r.0.as_str()), Some("r0"));
        assert_eq!(got.last().map(|r| r.0.as_str()), Some("r999"));
        assert!(got.iter().all(|r| !r.1));
    }

    #[test]
    fn pieces_backwards_and_forwards() {
        assert_eq!(piece_before(0, 10, 4), Some((6, 10)));
        assert_eq!(piece_before(8, 10, 4), Some((8, 10)));
        assert_eq!(piece_before(5, 5, 4), None);
        assert_eq!(piece_after(0, 10, 4), Some((0, 4)));
        assert_eq!(piece_after(0, 2, 4), Some((0, 2)));
        assert_eq!(piece_after(5, 5, 4), None);
    }

    #[test]
    fn empty_range_reads_nothing() {
        let list = sample();
        let mut calls = 0usize;
        let mut read = |a: i64, b: i64| {
            calls += 1;
            fake(&list, a, b)
        };
        assert!(rows(3, 3, 5, &mut read).is_empty());
        assert_eq!(calls, 0);
    }
}
