//! Placeholder characters of the kitty graphics protocol (pure).

/// The placeholder character U+10EEEE.
pub const MARK: char = '\u{10EEEE}';

/// UTF-8 bytes of `MARK`.
pub const MARK_BYTES: [u8; 4] = [0xF4, 0x8E, 0xBB, 0xAE];

/// Sorted diacritics used by the kitty graphics protocol.
const DIACRITICS: [u32; 297] = [
    0x0305, 0x030D, 0x030E, 0x0310, 0x0312, 0x033D, 0x033E, 0x033F, 0x0346, 0x034A, 0x034B, 0x034C,
    0x0350, 0x0351, 0x0352, 0x0357, 0x035B, 0x0363, 0x0364, 0x0365, 0x0366, 0x0367, 0x0368, 0x0369,
    0x036A, 0x036B, 0x036C, 0x036D, 0x036E, 0x036F, 0x0483, 0x0484, 0x0485, 0x0486, 0x0487, 0x0592,
    0x0593, 0x0594, 0x0595, 0x0597, 0x0598, 0x0599, 0x059C, 0x059D, 0x059E, 0x059F, 0x05A0, 0x05A1,
    0x05A8, 0x05A9, 0x05AB, 0x05AC, 0x05AF, 0x05C4, 0x0610, 0x0611, 0x0612, 0x0613, 0x0614, 0x0615,
    0x0616, 0x0617, 0x0657, 0x0658, 0x0659, 0x065A, 0x065B, 0x065D, 0x065E, 0x06D6, 0x06D7, 0x06D8,
    0x06D9, 0x06DA, 0x06DB, 0x06DC, 0x06DF, 0x06E0, 0x06E1, 0x06E2, 0x06E4, 0x06E7, 0x06E8, 0x06EB,
    0x06EC, 0x0730, 0x0732, 0x0733, 0x0735, 0x0736, 0x073A, 0x073D, 0x073F, 0x0740, 0x0741, 0x0743,
    0x0745, 0x0747, 0x0749, 0x074A, 0x07EB, 0x07EC, 0x07ED, 0x07EE, 0x07EF, 0x07F0, 0x07F1, 0x07F3,
    0x0816, 0x0817, 0x0818, 0x0819, 0x081B, 0x081C, 0x081D, 0x081E, 0x081F, 0x0820, 0x0821, 0x0822,
    0x0823, 0x0825, 0x0826, 0x0827, 0x0829, 0x082A, 0x082B, 0x082C, 0x082D, 0x0951, 0x0953, 0x0954,
    0x0F82, 0x0F83, 0x0F86, 0x0F87, 0x135D, 0x135E, 0x135F, 0x17DD, 0x193A, 0x1A17, 0x1A75, 0x1A76,
    0x1A77, 0x1A78, 0x1A79, 0x1A7A, 0x1A7B, 0x1A7C, 0x1B6B, 0x1B6D, 0x1B6E, 0x1B6F, 0x1B70, 0x1B71,
    0x1B72, 0x1B73, 0x1CD0, 0x1CD1, 0x1CD2, 0x1CDA, 0x1CDB, 0x1CE0, 0x1DC0, 0x1DC1, 0x1DC3, 0x1DC4,
    0x1DC5, 0x1DC6, 0x1DC7, 0x1DC8, 0x1DC9, 0x1DCB, 0x1DCC, 0x1DD1, 0x1DD2, 0x1DD3, 0x1DD4, 0x1DD5,
    0x1DD6, 0x1DD7, 0x1DD8, 0x1DD9, 0x1DDA, 0x1DDB, 0x1DDC, 0x1DDD, 0x1DDE, 0x1DDF, 0x1DE0, 0x1DE1,
    0x1DE2, 0x1DE3, 0x1DE4, 0x1DE5, 0x1DE6, 0x1DFE, 0x20D0, 0x20D1, 0x20D4, 0x20D5, 0x20D6, 0x20D7,
    0x20DB, 0x20DC, 0x20E1, 0x20E7, 0x20E9, 0x20F0, 0x2CEF, 0x2CF0, 0x2CF1, 0x2DE0, 0x2DE1, 0x2DE2,
    0x2DE3, 0x2DE4, 0x2DE5, 0x2DE6, 0x2DE7, 0x2DE8, 0x2DE9, 0x2DEA, 0x2DEB, 0x2DEC, 0x2DED, 0x2DEE,
    0x2DEF, 0x2DF0, 0x2DF1, 0x2DF2, 0x2DF3, 0x2DF4, 0x2DF5, 0x2DF6, 0x2DF7, 0x2DF8, 0x2DF9, 0x2DFA,
    0x2DFB, 0x2DFC, 0x2DFD, 0x2DFE, 0x2DFF, 0xA66F, 0xA67C, 0xA67D, 0xA6F0, 0xA6F1, 0xA8E0, 0xA8E1,
    0xA8E2, 0xA8E3, 0xA8E4, 0xA8E5, 0xA8E6, 0xA8E7, 0xA8E8, 0xA8E9, 0xA8EA, 0xA8EB, 0xA8EC, 0xA8ED,
    0xA8EE, 0xA8EF, 0xA8F0, 0xA8F1, 0xAAB0, 0xAAB2, 0xAAB3, 0xAAB7, 0xAAB8, 0xAABE, 0xAABF, 0xAAC1,
    0xFE20, 0xFE21, 0xFE22, 0xFE23, 0xFE24, 0xFE25, 0xFE26, 0x10A0F, 0x10A38, 0x1D185, 0x1D186,
    0x1D187, 0x1D188, 0x1D189, 0x1D1AA, 0x1D1AB, 0x1D1AC, 0x1D1AD, 0x1D242, 0x1D243, 0x1D244,
];

/// Returns the index of `c` in the diacritic table.
pub fn number_of(c: char) -> Option<u32> {
    let v = c as u32;
    DIACRITICS.binary_search(&v).ok().map(|i| i as u32)
}

/// Copies `input` to `out`, wrapping each `MARK_BYTES` in SGR 8 and SGR 28.
pub fn hide(input: &[u8], out: &mut Vec<u8>) {
    if !input.contains(&0xF4) {
        out.extend_from_slice(input);
        return;
    }
    let mut i = 0;
    while i < input.len() {
        if input[i..].starts_with(&MARK_BYTES) {
            out.extend_from_slice(b"\x1b[8m");
            out.extend_from_slice(&MARK_BYTES);
            out.extend_from_slice(b"\x1b[28m");
            i += MARK_BYTES.len();
        } else {
            out.push(input[i]);
            i += 1;
        }
    }
}

/// One placeholder mark read from a terminal row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mark {
    pub cell: i64,
    pub colour: u32,
    pub row: Option<u32>,
    pub col: Option<u32>,
    pub high: Option<u32>,
}

fn hex_val(b: u8) -> Option<u32> {
    match b {
        b'0'..=b'9' => Some((b - b'0') as u32),
        b'a'..=b'f' => Some((b - b'a' + 10) as u32),
        b'A'..=b'F' => Some((b - b'A' + 10) as u32),
        _ => None,
    }
}

fn parse_hex6(bytes: &[u8]) -> Option<u32> {
    if bytes.len() < 6 {
        return None;
    }
    let mut v = 0u32;
    for &b in &bytes[..6] {
        v = (v << 4) | hex_val(b)?;
    }
    Some(v)
}

fn find_ci(hay: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || hay.len() < needle.len() {
        return None;
    }
    let last = hay.len() - needle.len();
    let mut i = 0;
    while i <= last {
        let mut ok = true;
        let mut j = 0;
        while j < needle.len() {
            if !hay[i + j].eq_ignore_ascii_case(&needle[j]) {
                ok = false;
                break;
            }
            j += 1;
        }
        if ok {
            return Some(i);
        }
        i += 1;
    }
    None
}

fn parse_font_color(tag: &str) -> Option<u32> {
    let bytes = tag.as_bytes();
    let pos = find_ci(bytes, b"color=\"#")?;
    let start = pos + b"color=\"#".len();
    parse_hex6(bytes.get(start..)?)
}

fn parse_span_color(tag: &str) -> Option<u32> {
    let bytes = tag.as_bytes();
    let mut from = 0;
    while from < bytes.len() {
        let pos = find_ci(bytes.get(from..)?, b"color:#")? + from;
        let before_ok = pos == 0 || bytes.get(pos - 1).copied() != Some(b'-');
        if before_ok {
            let start = pos + b"color:#".len();
            if let Some(v) = parse_hex6(bytes.get(start..)?) {
                return Some(v);
            }
        }
        from = pos + 1;
    }
    None
}

fn current_colour(colours: &[u32]) -> u32 {
    colours.last().copied().unwrap_or(0)
}

/// Reads the placeholder marks of one HTML row.
pub fn marks_of_html(html: &str, width: &dyn Fn(char) -> usize) -> Vec<Mark> {
    let mut marks: Vec<Mark> = Vec::new();
    let mut colours: Vec<u32> = Vec::new();
    let mut span_pushed: Vec<bool> = Vec::new();
    let mut cell: i64 = 0;
    let mut active: Option<usize> = None;
    let mut diacritic_count: u8 = 0;
    let bytes = html.as_bytes();
    let mut i = 0usize;

    while i < html.len() {
        let b = bytes[i];
        if b == b'<' {
            let rest = &html[i + 1..];
            let Some(rel) = rest.find('>') else {
                break;
            };
            let tag = &rest[..rel];
            i = i + 1 + rel + 1;

            let trimmed = tag.trim();
            let closing = trimmed.starts_with('/');
            let mut t = trimmed;
            if closing {
                t = &t[1..];
            }
            let name_end = t
                .find(|c: char| c.is_ascii_whitespace() || c == '/')
                .unwrap_or(t.len());
            let name = &t[..name_end];

            if closing {
                if name.eq_ignore_ascii_case("font") {
                    let _ = colours.pop();
                } else if name.eq_ignore_ascii_case("span") {
                    if span_pushed.pop() == Some(true) {
                        let _ = colours.pop();
                    }
                }
            } else if name.eq_ignore_ascii_case("font") {
                let col = parse_font_color(tag).unwrap_or_else(|| current_colour(&colours));
                colours.push(col);
            } else if name.eq_ignore_ascii_case("span") {
                if let Some(col) = parse_span_color(tag) {
                    colours.push(col);
                    span_pushed.push(true);
                } else {
                    span_pushed.push(false);
                }
            }
            continue;
        }

        if b == b'&' {
            let tail = bytes.get(i + 1..).unwrap_or(&[]);
            let semi = tail.iter().take(10).position(|&x| x == b';');
            if let Some(k) = semi {
                i += k + 2;
            } else {
                i += 1;
            }
            cell += 1;
            active = None;
            continue;
        }

        let Some(ch) = html[i..].chars().next() else {
            break;
        };
        i += ch.len_utf8();

        if ch == '\n' || ch == '\r' {
            continue;
        }

        if ch == MARK {
            let idx = marks.len();
            marks.push(Mark {
                cell,
                colour: current_colour(&colours),
                row: None,
                col: None,
                high: None,
            });
            active = Some(idx);
            diacritic_count = 0;
            cell += 1;
            continue;
        }

        if let Some(idx) = active {
            if let Some(num) = number_of(ch) {
                if let Some(m) = marks.get_mut(idx) {
                    match diacritic_count {
                        0 => m.row = Some(num),
                        1 => m.col = Some(num),
                        2 => m.high = Some(num),
                        _ => {}
                    }
                }
                if diacritic_count < 3 {
                    diacritic_count += 1;
                }
                continue;
            }
        }

        cell += width(ch) as i64;
        active = None;
    }

    marks
}

/// A run of adjacent placeholder cells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Strip {
    pub cell: i64,
    pub n: i64,
    pub colour: u32,
    pub high: u32,
    pub row: u32,
    pub from: u32,
}

#[derive(Clone, Copy)]
struct Filled {
    cell: i64,
    colour: u32,
    row: u32,
    col: u32,
    high: u32,
}

/// Fills in omitted mark fields and joins adjacent cells.
pub fn strips(marks: &[Mark]) -> Vec<Strip> {
    let mut out: Vec<Strip> = Vec::new();
    let mut prev: Option<Filled> = None;

    for m in marks {
        let left = match prev {
            Some(p) if p.cell == m.cell - 1 && p.colour == m.colour => Some(p),
            _ => None,
        };

        let (row, col, high) = match (m.row, m.col, m.high) {
            (None, _, _) => match left {
                Some(p) => (p.row, p.col + 1, p.high),
                None => (0, 0, 0),
            },
            (Some(r), None, _) => match left {
                Some(p) if p.row == r => (r, p.col + 1, p.high),
                _ => (r, 0, 0),
            },
            (Some(r), Some(c), None) => match left {
                Some(p) if p.row == r && p.col + 1 == c => (r, c, p.high),
                _ => (r, c, 0),
            },
            (Some(r), Some(c), Some(h)) => (r, c, h),
        };

        let filled = Filled {
            cell: m.cell,
            colour: m.colour,
            row,
            col,
            high,
        };

        let joined = match out.last_mut() {
            Some(s)
                if m.cell == s.cell + s.n
                    && s.colour == filled.colour
                    && s.high == filled.high
                    && s.row == filled.row
                    && filled.col == s.from + s.n as u32 =>
            {
                s.n += 1;
                true
            }
            _ => false,
        };

        if !joined {
            out.push(Strip {
                cell: filled.cell,
                n: 1,
                colour: filled.colour,
                high: filled.high,
                row: filled.row,
                from: filled.col,
            });
        }

        prev = Some(filled);
    }

    out
}

/// Returns candidate image ids for a colour, best first.
pub fn ids_of(colour: u32, high: u32, palette: &[u32]) -> Vec<u32> {
    let mut out: Vec<u32> = Vec::new();
    let h = (high & 0xFF) << 24;
    let first = h | (colour & 0x00FF_FFFF);
    if first != 0 {
        out.push(first);
    }
    for (i, &p) in palette.iter().enumerate() {
        if p == colour {
            let id = h | (i as u32 & 0x00FF_FFFF);
            if id != 0 && !out.contains(&id) {
                out.push(id);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn width_one(_: char) -> usize {
        1
    }

    #[test]
    fn diacritic_numbers() {
        assert_eq!(number_of('\u{0305}'), Some(0));
        assert_eq!(number_of('\u{030D}'), Some(1));
        assert_eq!(number_of('\u{030E}'), Some(2));
        assert_eq!(number_of('\u{1D244}'), Some(296));
        assert_eq!(number_of('a'), None);
        assert!(DIACRITICS.windows(2).all(|w| w[0] < w[1]));
    }

    #[test]
    fn hide_marks() {
        let mut out = Vec::new();
        hide(b"abc", &mut out);
        assert_eq!(out, b"abc");

        let mut input = Vec::new();
        input.extend_from_slice(b"a");
        input.extend_from_slice(&MARK_BYTES);
        input.extend_from_slice(b"b");
        let mut out = Vec::new();
        hide(&input, &mut out);
        let mut want = Vec::new();
        want.extend_from_slice(b"a\x1b[8m");
        want.extend_from_slice(&MARK_BYTES);
        want.extend_from_slice(b"\x1b[28mb");
        assert_eq!(out, want);

        let mut cut = Vec::new();
        cut.extend_from_slice(&MARK_BYTES[..2]);
        let mut out = Vec::new();
        hide(&cut, &mut out);
        assert_eq!(out, cut);
    }

    #[test]
    fn html_marks_and_entities() {
        let html = format!(
            "<pre>ab<font color=\"#00000A\">{}\u{0305}\u{030D}{}</font>c</pre>",
            MARK, MARK
        );
        let ms = marks_of_html(&html, &width_one);
        assert_eq!(ms.len(), 2);
        assert_eq!(ms[0].cell, 2);
        assert_eq!(ms[0].colour, 0x00000A);
        assert_eq!(ms[0].row, Some(0));
        assert_eq!(ms[0].col, Some(1));
        assert_eq!(ms[1].cell, 3);

        let ms = marks_of_html("a&amp;b", &width_one);
        assert!(ms.is_empty());

        let ms = marks_of_html("<pre>a<b", &width_one);
        assert!(ms.is_empty());
    }

    #[test]
    fn strips_inherit_and_break() {
        let ms = vec![
            Mark { cell: 0, colour: 1, row: Some(1), col: Some(0), high: Some(0) },
            Mark { cell: 1, colour: 1, row: None, col: None, high: None },
            Mark { cell: 2, colour: 1, row: None, col: None, high: None },
            Mark { cell: 3, colour: 1, row: None, col: None, high: None },
            Mark { cell: 4, colour: 1, row: None, col: None, high: None },
        ];
        let st = strips(&ms);
        assert_eq!(st.len(), 1);
        assert_eq!(st[0].cell, 0);
        assert_eq!(st[0].n, 5);
        assert_eq!(st[0].from, 0);
        assert_eq!(st[0].row, 1);

        let ms = vec![
            Mark { cell: 0, colour: 1, row: Some(1), col: Some(0), high: Some(0) },
            Mark { cell: 1, colour: 2, row: Some(1), col: Some(1), high: Some(0) },
        ];
        let st = strips(&ms);
        assert_eq!(st.len(), 2);
    }

    #[test]
    fn ids_from_palette() {
        let ids = ids_of(0x112233, 0x01, &[0x112233, 0x445566, 0x112233]);
        assert_eq!(ids, vec![0x01112233, 0x01000000, 0x01000002]);
    }

    #[test]
    fn random_html_does_not_panic() {
        let alphabet: Vec<char> = "<>&;#\"= fontcolrspan0A"
            .chars()
            .chain(std::iter::once(MARK))
            .chain(std::iter::once('\u{0305}'))
            .collect();
        let mut x: u32 = 0x1234_5678;
        for _ in 0..3000 {
            let mut s = String::new();
            let len = (x as usize % 40) + 1;
            for _ in 0..len {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                let idx = (x as usize) % alphabet.len();
                if let Some(&c) = alphabet.get(idx) {
                    s.push(c);
                }
            }
            let _ = marks_of_html(&s, &width_one);
        }
    }
}
