//! Search in terminal text: pure logic, no GTK.

use std::sync::OnceLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Opts {
    pub regex: bool,
    pub case: bool,
    pub word: bool,
}

/// A place in the text: row, and byte in the text of this row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Mark {
    pub row: i64,
    pub byte: usize,
}

/// One hit: `start` is inside, `end` is the first byte after it
/// (in the row where the hit ends; byte > 0 there).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hit {
    pub start: Mark,
    pub end: Mark,
}

pub const MAX_HITS: usize = 50_000;

fn word_re() -> &'static regex::Regex {
    static RE: OnceLock<regex::Regex> = OnceLock::new();
    RE.get_or_init(|| regex::Regex::new(r"^\w$").expect("word regex"))
}

fn is_word_char(c: char) -> bool {
    let mut buf = [0u8; 4];
    let s = c.encode_utf8(&mut buf);
    word_re().is_match(s)
}

fn has_upper(text: &str, regex_mode: bool) -> bool {
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if regex_mode && c == '\\' {
            // The letter after a backslash does not count.
            let _ = chars.next();
            continue;
        }
        if c.is_uppercase() {
            return true;
        }
    }
    false
}

fn short_error(e: &regex::Error) -> String {
    let s = e.to_string();
    let line = s
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("bad pattern")
        .trim();
    let line = line.strip_prefix("error: ").unwrap_or(line);
    let mut out = String::new();
    for (i, ch) in line.chars().enumerate() {
        if i >= 60 {
            break;
        }
        out.push(ch);
    }
    out
}

pub fn compile(text: &str, o: Opts) -> Result<Option<regex::Regex>, String> {
    if text.is_empty() {
        return Ok(None);
    }
    let body = if o.regex {
        text.to_string()
    } else {
        regex::escape(text)
    };
    let case_insensitive = if o.case {
        false
    } else {
        !has_upper(text, o.regex)
    };
    let mut pat = String::new();
    let wrap_start = o.word
        && (o.regex || text.chars().next().map(is_word_char).unwrap_or(false));
    let wrap_end = o.word
        && (o.regex || text.chars().next_back().map(is_word_char).unwrap_or(false));
    if wrap_start {
        pat.push_str(r"\b(?:");
    } else if wrap_end {
        pat.push_str("(?:");
    }
    pat.push_str(&body);
    if wrap_end {
        pat.push_str(r")\b");
    } else if wrap_start {
        pat.push(')');
    }
    let re = regex::RegexBuilder::new(&pat)
        .multi_line(true)
        .case_insensitive(case_insensitive)
        .size_limit(4 << 20)
        .dfa_size_limit(8 << 20)
        .build()
        .map_err(|e| short_error(&e))?;
    Ok(Some(re))
}

struct Seg {
    row: i64,
    start: usize,
    len: usize,
}

fn map_start(segs: &[Seg], offset: usize) -> Option<Mark> {
    let idx = segs.partition_point(|s| s.start + s.len <= offset);
    let seg = segs.get(idx)?;
    if offset >= seg.start && offset < seg.start + seg.len {
        Some(Mark {
            row: seg.row,
            byte: offset - seg.start,
        })
    } else {
        None
    }
}

fn map_end(segs: &[Seg], offset: usize) -> Option<Mark> {
    if offset == 0 {
        return None;
    }
    let last = offset - 1;
    let idx = segs.partition_point(|s| s.start + s.len <= last);
    let seg = segs.get(idx)?;
    if last >= seg.start && last < seg.start + seg.len {
        Some(Mark {
            row: seg.row,
            byte: offset - seg.start,
        })
    } else {
        None
    }
}

pub fn find(rows: &[(String, bool)], first: i64, re: &regex::Regex) -> Vec<Hit> {
    let mut hits = Vec::new();
    let mut i = 0usize;
    while i < rows.len() && hits.len() < MAX_HITS {
        let group_start = i;
        let mut group_end = i;
        while group_end + 1 < rows.len() && rows[group_end].1 {
            group_end += 1;
        }
        let mut line = String::new();
        let mut segs = Vec::with_capacity(group_end - group_start + 1);
        for (k, (text, _)) in rows[group_start..=group_end].iter().enumerate() {
            let start = line.len();
            line.push_str(text);
            segs.push(Seg {
                row: first + (group_start + k) as i64,
                start,
                len: text.len(),
            });
        }
        for m in re.find_iter(&line) {
            if m.start() == m.end() {
                continue;
            }
            if let (Some(start), Some(end)) = (map_start(&segs, m.start()), map_end(&segs, m.end())) {
                hits.push(Hit { start, end });
                if hits.len() >= MAX_HITS {
                    break;
                }
            }
        }
        i = group_end + 1;
    }
    hits
}

pub fn count_text(current: Option<usize>, total: usize, elsewhere: usize) -> String {
    if total == 0 {
        if elsewhere == 0 {
            return "no match".to_string();
        }
        return format!("{} in other tabs", elsewhere);
    }
    let total_str = if total >= MAX_HITS {
        format!("{}+", MAX_HITS)
    } else {
        total.to_string()
    };
    let base = match current {
        Some(i) => format!("{} of {}", i + 1, total_str),
        None => total_str,
    };
    if elsewhere > 0 {
        format!("{}, {} in other tabs", base, elsewhere)
    } else {
        base
    }
}

pub fn at_or_before(hits: &[Hit], m: Mark) -> Option<usize> {
    let idx = hits.partition_point(|h| h.start <= m);
    if idx == 0 {
        None
    } else {
        Some(idx - 1)
    }
}

pub fn after(hits: &[Hit], m: Mark) -> Option<usize> {
    let idx = hits.partition_point(|h| h.start <= m);
    if idx < hits.len() {
        Some(idx)
    } else {
        None
    }
}

pub fn before(hits: &[Hit], m: Mark) -> Option<usize> {
    let idx = hits.partition_point(|h| h.start < m);
    if idx == 0 {
        None
    } else {
        Some(idx - 1)
    }
}

pub fn rows_between(hits: &[Hit], first: i64, last: i64) -> std::ops::Range<usize> {
    if first > last {
        return 0..0;
    }
    let hi = hits.partition_point(|h| h.start.row <= last);
    let mut lo = hits.partition_point(|h| h.start.row < first);
    while lo > 0 && hits[lo - 1].end.row >= first {
        lo -= 1;
    }
    if lo > hi {
        hi..hi
    } else {
        lo..hi
    }
}

pub fn ticks(hits: &[Hit], first: i64, last: i64, height: usize) -> Vec<usize> {
    if height == 0 || first > last {
        return Vec::new();
    }
    let range = rows_between(hits, first, last);
    let mut out = Vec::new();
    let span = last - first;
    for h in &hits[range] {
        let r0 = h.start.row.max(first);
        let r1 = h.end.row.min(last);
        if r0 > r1 {
            continue;
        }
        let mut row = r0;
        while row <= r1 {
            let px = if span <= 0 {
                0
            } else {
                let num = (row - first) * (height as i64 - 1);
                (num / span).clamp(0, height as i64 - 1) as usize
            };
            out.push(px);
            row += 1;
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(items: &[(&str, bool)]) -> Vec<(String, bool)> {
        items.iter().map(|(s, w)| (s.to_string(), *w)).collect()
    }

    fn opts(regex: bool, case: bool, word: bool) -> Opts {
        Opts { regex, case, word }
    }

    #[test]
    fn plain_text_with_regex_signs() {
        let re = compile("a.b(", opts(false, true, false)).unwrap().unwrap();
        let r = rows(&[("xx a.b( yy", false)]);
        let hits = find(&r, 0, &re);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].start, Mark { row: 0, byte: 3 });
        assert_eq!(hits[0].end, Mark { row: 0, byte: 7 });
    }

    #[test]
    fn smart_case_lower_is_insensitive() {
        let re = compile("hello", opts(false, false, false)).unwrap().unwrap();
        let r = rows(&[("HELLO hello", false)]);
        let hits = find(&r, 0, &re);
        assert_eq!(hits.len(), 2);
    }

    #[test]
    fn smart_case_upper_is_exact() {
        let re = compile("Hello", opts(false, false, false)).unwrap().unwrap();
        let r = rows(&[("hello Hello HELLO", false)]);
        let hits = find(&r, 0, &re);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].start.byte, 6);
    }

    #[test]
    fn exact_case_flag() {
        let re = compile("hello", opts(false, true, false)).unwrap().unwrap();
        let r = rows(&[("HELLO hello", false)]);
        let hits = find(&r, 0, &re);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].start.byte, 6);
    }

    #[test]
    fn regex_backslash_upper_does_not_force_case() {
        let re = compile(r"\S+", opts(true, false, false)).unwrap().unwrap();
        let r = rows(&[("abc def", false)]);
        let hits = find(&r, 0, &re);
        assert_eq!(hits.len(), 2);
    }

    #[test]
    fn broken_regex_gives_short_error() {
        let e = compile("(", opts(true, false, false)).unwrap_err();
        assert!(!e.is_empty());
        assert!(e.chars().count() <= 60);
        assert!(!e.contains('\n'));
    }

    #[test]
    fn whole_word_ascii() {
        let re = compile("cat", opts(false, false, true)).unwrap().unwrap();
        let r = rows(&[("cat catalog cat", false)]);
        let hits = find(&r, 0, &re);
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].start.byte, 0);
        assert_eq!(hits[1].start.byte, 12);
    }

    #[test]
    fn whole_word_tamil() {
        let re = compile("கோலம்", opts(false, false, true)).unwrap().unwrap();
        let r = rows(&[("ஒரு கோலம் இது", false)]);
        let hits = find(&r, 0, &re);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].start.byte, 10);
    }

    #[test]
    fn whole_word_starts_with_sign() {
        let re = compile("--all", opts(false, false, true)).unwrap().unwrap();
        let r = rows(&[("x --all y", false)]);
        let hits = find(&r, 0, &re);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].start.byte, 2);
    }

    #[test]
    fn hit_over_wrapped_edge() {
        let re = compile("bc", opts(false, true, false)).unwrap().unwrap();
        let r = rows(&[("ab", true), ("cd", false)]);
        let hits = find(&r, 0, &re);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].start, Mark { row: 0, byte: 1 });
        assert_eq!(hits[0].end, Mark { row: 1, byte: 1 });
    }

    #[test]
    fn hit_ends_at_edge() {
        let re = compile("ab", opts(false, true, false)).unwrap().unwrap();
        let r = rows(&[("ab", true), ("cd", false)]);
        let hits = find(&r, 0, &re);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].end, Mark { row: 0, byte: 2 });
    }

    #[test]
    fn hit_starts_at_edge() {
        let re = compile("cd", opts(false, true, false)).unwrap().unwrap();
        let r = rows(&[("ab", true), ("cd", false)]);
        let hits = find(&r, 0, &re);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].start, Mark { row: 1, byte: 0 });
    }

    #[test]
    fn two_hits_in_one_line() {
        let re = compile("ab", opts(false, true, false)).unwrap().unwrap();
        let r = rows(&[("abxxab", false)]);
        let hits = find(&r, 0, &re);
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].start.byte, 0);
        assert_eq!(hits[1].start.byte, 4);
    }

    #[test]
    fn empty_matches_are_skipped() {
        let re = compile("a*", opts(true, true, false)).unwrap().unwrap();
        let r = rows(&[("bbb", false)]);
        let hits = find(&r, 0, &re);
        assert!(hits.is_empty());
    }

    #[test]
    fn count_text_forms() {
        assert_eq!(count_text(None, 0, 0), "no match");
        assert_eq!(count_text(None, 17, 0), "17");
        assert_eq!(count_text(Some(2), 17, 0), "3 of 17");
        assert_eq!(count_text(Some(2), MAX_HITS, 0), "3 of 50000+");
        assert_eq!(count_text(Some(2), 17, 5), "3 of 17, 5 in other tabs");
        assert_eq!(count_text(None, 0, 5), "5 in other tabs");
        assert_eq!(count_text(None, 17, 5), "17, 5 in other tabs");
    }

    #[test]
    fn rows_between_over_three_rows() {
        let re = compile("abcdef", opts(false, true, false)).unwrap().unwrap();
        let r = rows(&[("ab", true), ("cd", true), ("ef", false)]);
        let hits = find(&r, 10, &re);
        assert_eq!(hits.len(), 1);
        assert_eq!(rows_between(&hits, 10, 10), 0..1);
        assert_eq!(rows_between(&hits, 11, 11), 0..1);
        assert_eq!(rows_between(&hits, 12, 12), 0..1);
        assert!(rows_between(&hits, 13, 13).is_empty());
        assert!(rows_between(&hits, 9, 9).is_empty());
    }

    #[test]
    fn ticks_marks_rows() {
        let re = compile("ab", opts(false, true, false)).unwrap().unwrap();
        let r = rows(&[("ab", false), ("xx", false), ("ab", false)]);
        let hits = find(&r, 0, &re);
        assert_eq!(ticks(&hits, 0, 2, 3), vec![0, 2]);
        assert_eq!(ticks(&hits, 0, 2, 1), vec![0]);
        assert!(ticks(&hits, 0, 2, 0).is_empty());
    }

    #[test]
    fn empty_wrapped_rows_do_not_break() {
        let re = compile("cd", opts(false, true, false)).unwrap().unwrap();
        let r = rows(&[("ab", true), ("", true), ("cd", false)]);
        let hits = find(&r, 0, &re);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].start, Mark { row: 2, byte: 0 });
    }

    #[test]
    fn twenty_thousand_rows_count() {
        let re = compile("needle", opts(false, true, false)).unwrap().unwrap();
        let mut r = Vec::with_capacity(20_000);
        for i in 0..20_000 {
            if i % 100 == 0 {
                r.push(("a needle here".to_string(), false));
            } else {
                r.push(("nothing".to_string(), false));
            }
        }
        let hits = find(&r, 0, &re);
        assert_eq!(hits.len(), 200);
    }
}
