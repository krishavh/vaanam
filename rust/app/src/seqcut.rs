//! Where a stream of terminal bytes can be cut.

/// `bytes` = the last bytes that went to a terminal (they can begin in the middle of something).
/// The index where an escape sequence or a UTF-8 letter begins that is NOT complete at the end; `bytes.len()` when all is complete.
pub fn cut(bytes: &[u8]) -> usize {
    let len = bytes.len();
    let mut e = None;
    let mut i = len;
    while i > 0 {
        i -= 1;
        if bytes[i] == 0x1b {
            e = Some(i);
            break;
        }
    }
    let e = match e {
        Some(v) => v,
        None => return utf8_cut(bytes, 0),
    };

    // Bytes after the ESC.
    if e + 1 >= len {
        // ESC at the very end: maybe the first half of ESC \ ending a string.
        if let Some(d) = prev_esc(bytes, e) {
            if is_string_opener(bytes.get(d + 1).copied()) && !string_ended(bytes, d + 2, e) {
                return d;
            }
        }
        return e;
    }

    let b = bytes[e + 1];
    match b {
        b'[' => {
            let mut j = e + 2;
            while j < len {
                let c = bytes[j];
                if (0x20..=0x3f).contains(&c) {
                    j += 1;
                } else {
                    // 0x40..=0x7e ends it; any other byte also counts as complete.
                    return utf8_cut(bytes, j + 1);
                }
            }
            e
        }
        b']' | b'P' | b'_' | b'^' | b'X' => {
            let bel_ok = b == b']';
            let mut j = e + 2;
            while j < len {
                let c = bytes[j];
                if (bel_ok && c == 0x07) || c == 0x18 || c == 0x1a {
                    return utf8_cut(bytes, j + 1);
                }
                if c == 0xc2 && j + 1 < len && bytes[j + 1] == 0x9c {
                    return utf8_cut(bytes, j + 2);
                }
                j += 1;
            }
            e
        }
        0x20..=0x2f => {
            let mut j = e + 1;
            while j < len && (0x20..=0x2f).contains(&bytes[j]) {
                j += 1;
            }
            if j < len {
                utf8_cut(bytes, j + 1)
            } else {
                e
            }
        }
        _ => utf8_cut(bytes, e + 2),
    }
}

fn prev_esc(bytes: &[u8], before: usize) -> Option<usize> {
    let mut i = before;
    while i > 0 {
        i -= 1;
        if bytes[i] == 0x1b {
            return Some(i);
        }
    }
    None
}

fn is_string_opener(b: Option<u8>) -> bool {
    matches!(b, Some(b']' | b'P' | b'_' | b'^' | b'X'))
}

fn string_ended(bytes: &[u8], start: usize, end: usize) -> bool {
    let mut j = start;
    while j < end {
        let c = bytes[j];
        if c == 0x07 || c == 0x18 || c == 0x1a {
            return true;
        }
        if c == 0xc2 && j + 1 < end && bytes[j + 1] == 0x9c {
            return true;
        }
        j += 1;
    }
    false
}

fn utf8_cut(bytes: &[u8], start: usize) -> usize {
    let len = bytes.len();
    if start >= len {
        return len;
    }
    // Look at the last 1 to 3 bytes.
    let mut lead = len - 1;
    let mut back = 0usize;
    while back < 3 && lead > start {
        let c = bytes[lead];
        if (0x80..=0xbf).contains(&c) {
            lead -= 1;
            back += 1;
        } else {
            break;
        }
    }
    let c = bytes[lead];
    let need = match c {
        0xc2..=0xdf => 2,
        0xe0..=0xef => 3,
        0xf0..=0xf4 => 4,
        _ => return len,
    };
    let have = len - lead;
    if have >= need {
        return len;
    }
    // All bytes behind the lead must be continuation bytes.
    let mut k = lead + 1;
    while k < len {
        if !(0x80..=0xbf).contains(&bytes[k]) {
            return len;
        }
        k += 1;
    }
    lead
}

#[cfg(test)]
mod tests {
    use super::cut;

    #[test]
    fn table() {
        let cases: &[(&[u8], usize)] = &[
            (b"", 0),
            (b"abc", 3),
            (b"abc\x1b", 3),
            (b"abc\x1b[", 3),
            (b"ab\x1b[38;2;1", 2),
            (b"ab\x1b[0m", 6),
            (b"ab\x1b[0mcd", 8),
            (b"a\x1b]0;title", 1),
            (b"a\x1b]0;title\x1b", 1),
            (b"a\x1b]0;t\x07", 7),
            (b"a\x1b]0;t\x1b\\", 8),
            (b"a\x1bP1;2qxx", 1),
            (b"a\x1b(", 1),
            (b"a\x1b(B", 4),
            (b"a\x1b7", 3),
            (&[0x61, 0xc3], 1),
            (&[0x61, 0xc3, 0xa9], 3),
            (&[0x61, 0xe2, 0x82], 1),
            (&[0x61, 0xf0, 0x9f, 0x98], 1),
            (&[0x61, 0xf0, 0x9f, 0x98, 0x80], 5),
            (&[0x61, 0x1b, b'[', b'0', b'm', 0xe2, 0x82], 5),
            (&[0x82, 0x82], 2),
            (b"x;5mabc", 7),
        ];
        let mut wrong = Vec::new();
        for (bytes, want) in cases {
            let got = cut(bytes);
            if got != *want {
                wrong.push(format!("{:?}: got {}, want {}", bytes, got, want));
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    #[test]
    fn every_cut_joins() {
        let parts: &[&[u8]] = &[
            b"ab",
            b"\x1b[1;31m",
            "e\u{00e9}".as_bytes(),
            b"\x1b]0;hi\x07",
            "euro\u{20ac}".as_bytes(),
            b"\x1b(B",
            "emoji\u{1f600}".as_bytes(),
            b"\x1b]8;;http://x\x1b\\",
            b"z",
        ];
        let mut stream = Vec::new();
        let mut borders = Vec::new();
        for p in parts {
            stream.extend_from_slice(p);
            borders.push(stream.len());
        }
        for n in 0..=stream.len() {
            let got = cut(&stream[..n]);
            assert!(got <= n, "n={} got={}", n, got);
            let is_border = borders.contains(&n) || (n <= 2);
            if is_border {
                assert_eq!(got, n, "n={} got={}", n, got);
            }
        }
    }
}
