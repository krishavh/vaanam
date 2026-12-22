//! Progress 0..=1 of one screen line, or None.
//!
//! Pure module: no GTK, no VTE, no I/O. The window feeds the last few
//! screen lines once a second and moves a small moon across the sky.

/// Progress 0..=1 of one screen line, or None.
#[allow(dead_code)] // public helper, used by tests and future callers
pub fn of_line(line: &str) -> Option<f32> {
    of_line_detail(line).map(|(v, _)| v)
}

/// Follows one command over time. Call once a second with the last
/// (at most 6) non-empty lines, newest last.
#[allow(dead_code)] // public API, wired in by the window and exercised by tests
pub struct Tracker {
    last: Option<f32>,
    pending: Option<f32>,
    trusted: bool,
    idle: u32,
}

#[allow(dead_code)] // public API, wired in by the window and exercised by tests
impl Tracker {
    pub fn new() -> Self {
        Tracker {
            last: None,
            pending: None,
            trusted: false,
            idle: 0,
        }
    }

    /// Returns what the moon should show: None until the reading is trusted.
    pub fn feed(&mut self, lines: &[&str]) -> Option<f32> {
        let mut found: Option<(f32, bool)> = None;
        let mut any_strong = false;
        for line in lines.iter().rev() {
            if let Some((v, strong)) = of_line_detail(line) {
                if strong {
                    any_strong = true;
                }
                if found.is_none() {
                    found = Some((v, strong));
                }
            }
        }
        let Some((v, strong)) = found else {
            self.idle = self.idle.saturating_add(1);
            if self.idle >= 10 {
                self.reset();
                return None;
            }
            return if self.trusted { self.last } else { None };
        };
        let strong = strong || any_strong;
        self.idle = 0;

        if !self.trusted {
            if strong {
                self.trusted = true;
                self.pending = None;
                self.last = Some(v);
                return Some(v);
            }
            if let Some(p) = self.pending {
                if v >= p - 0.02 {
                    self.trusted = true;
                    self.pending = None;
                    self.last = Some(v);
                    return Some(v);
                }
            }
            self.pending = Some(v);
            return None;
        }

        let last = self.last.unwrap_or(v);
        if v >= last - 0.02 {
            self.last = Some(v);
            return Some(v);
        }
        if v < last - 0.2 {
            // New phase: follow at once.
            self.last = Some(v);
            return Some(v);
        }
        // Small drop: keep the last value.
        Some(last)
    }

    pub fn reset(&mut self) {
        self.last = None;
        self.pending = None;
        self.trusted = false;
        self.idle = 0;
    }
}

impl Default for Tracker {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------
// Parsing
// ---------------------------------------------------------------------------

fn is_bar_char(c: char) -> bool {
    matches!(
        c,
        '#' | '=' | '>' | '-' | '.' | '█' | '▓' | '▒' | '░' | '━' | '╸' | '▏' | '▎' | '▍' | '▌'
            | '▋' | '▊' | '▉' | '*'
    )
}

fn is_filled_bar_char(c: char) -> bool {
    matches!(
        c,
        '#' | '=' | '>' | '█' | '▓' | '▒' | '━' | '╸' | '▏' | '▎' | '▍' | '▌' | '▋' | '▊' | '▉'
            | '*'
    )
}

#[allow(dead_code)] // kept for the bar parser's empty-cell rule
fn is_empty_bar_char(c: char) -> bool {
    matches!(c, '-' | '.' | '░' | ' ')
}

fn contains_word(lower: &str, word: &str) -> bool {
    let bytes = lower.as_bytes();
    let w = word.as_bytes();
    if w.is_empty() || w.len() > bytes.len() {
        return false;
    }
    let mut i = 0;
    while i + w.len() <= bytes.len() {
        if &bytes[i..i + w.len()] == w {
            let before_ok = i == 0 || !bytes[i - 1].is_ascii_alphanumeric();
            let after_ok = i + w.len() == bytes.len() || !bytes[i + w.len()].is_ascii_alphanumeric();
            if before_ok && after_ok {
                return true;
            }
        }
        i += 1;
    }
    false
}

fn has_keyword(lower: &str) -> bool {
    const WORDS: &[&str] = &[
        "building",
        "compiling",
        "linking",
        "installing",
        "downloading",
        "fetching",
        "copying",
        "testing",
        "step",
        "layer",
        "file",
        "files",
        "objects",
        "receiving",
        "resolving",
        "writing",
        "epoch",
        "progress",
    ];
    for w in WORDS {
        if contains_word(lower, w) {
            return true;
        }
    }
    lower.contains("it/s")
}

fn is_unit_at(s: &str, idx: usize) -> bool {
    let rest = &s[idx..];
    let lower = rest.to_ascii_lowercase();
    for u in &["kib", "mib", "gib", "tib", "kb", "mb", "gb", "tb", "b"] {
        if lower.starts_with(u) {
            let after = idx + u.len();
            if after >= s.len() || !s.as_bytes()[after].is_ascii_alphanumeric() {
                return true;
            }
        }
    }
    false
}

fn parse_number_back(s: &str, end: usize) -> Option<(f32, usize)> {
    let bytes = s.as_bytes();
    let mut i = end;
    while i > 0 && bytes[i - 1] == b' ' {
        i -= 1;
    }
    let num_end = i;
    let mut dot = false;
    while i > 0 {
        let c = bytes[i - 1];
        if c.is_ascii_digit() {
            i -= 1;
        } else if c == b'.' && !dot {
            dot = true;
            i -= 1;
        } else {
            break;
        }
    }
    if i == num_end {
        return None;
    }
    let text = &s[i..num_end];
    let v: f32 = text.parse().ok()?;
    Some((v, i))
}

fn parse_number_fwd(s: &str, start: usize) -> Option<(f32, usize)> {
    let bytes = s.as_bytes();
    let mut i = start;
    while i < bytes.len() && bytes[i] == b' ' {
        i += 1;
    }
    let num_start = i;
    let mut dot = false;
    while i < bytes.len() {
        let c = bytes[i];
        if c.is_ascii_digit() {
            i += 1;
        } else if c == b'.' && !dot {
            dot = true;
            i += 1;
        } else {
            break;
        }
    }
    if i == num_start {
        return None;
    }
    let text = &s[num_start..i];
    let v: f32 = text.parse().ok()?;
    Some((v, i))
}

fn of_line_detail(line: &str) -> Option<(f32, bool)> {
    let lower = line.to_ascii_lowercase();

    // Percentage: search from the end.
    if let Some((v, strong)) = find_percentage(line, &lower) {
        return Some((v, strong));
    }

    // Curl table: first column is the total percent.
    if let Some(v) = find_curl_table(line) {
        return Some((v, false));
    }

    // Fraction a/b or a of b.
    if let Some((v, strong)) = find_fraction(line, &lower) {
        return Some((v, strong));
    }

    // Bar made of bar characters.
    if let Some(v) = find_bar(line) {
        return Some((v, true));
    }

    None
}

fn find_percentage(line: &str, lower: &str) -> Option<(f32, bool)> {
    if lower.contains("packet loss") {
        return None;
    }
    if lower.contains("use%") {
        return None;
    }
    if contains_word(lower, "battery")
        || contains_word(lower, "charge")
        || contains_word(lower, "charging")
        || contains_word(lower, "discharging")
    {
        return None;
    }
    if contains_word(lower, "cpu")
        || contains_word(lower, "load")
        || contains_word(lower, "mem")
        || contains_word(lower, "memory")
        || contains_word(lower, "swap")
    {
        return None;
    }
    let trimmed = lower.trim_start();
    if trimmed.starts_with("total") {
        let nums = line
            .split_whitespace()
            .filter(|t| t.chars().any(|c| c.is_ascii_digit()))
            .count();
        if nums >= 3 {
            return None;
        }
    }

    let bytes = line.as_bytes();
    let mut idx = bytes.len();
    while idx > 0 {
        idx -= 1;
        if bytes[idx] != b'%' {
            continue;
        }
        let Some((v, start)) = parse_number_back(line, idx) else {
            continue;
        };
        if !(0.0..=100.0).contains(&v) {
            continue;
        }
        // "45% used" / "45% free"
        let after = &lower[idx + 1..];
        let next_word: String = after
            .trim_start()
            .chars()
            .take_while(|c| c.is_ascii_alphabetic())
            .collect();
        if next_word == "used" || next_word == "free" {
            continue;
        }
        // "CPU 45%" already excluded by word cpu.
        // "Use% 45%" already excluded by use%.
        let _ = start;
        return Some((v / 100.0, false));
    }
    None
}

fn find_curl_table(line: &str) -> Option<f32> {
    let tokens: Vec<&str> = line.split_whitespace().collect();
    if tokens.len() < 4 {
        return None;
    }
    let first: u32 = tokens[0].parse().ok()?;
    if first > 100 {
        return None;
    }
    let second = tokens[1];
    if !second.chars().any(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    if !second.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(false) {
        return None;
    }
    Some(first as f32 / 100.0)
}

fn find_fraction(line: &str, lower: &str) -> Option<(f32, bool)> {
    let bytes = line.as_bytes();
    let mut idx = bytes.len();
    while idx > 0 {
        idx -= 1;
        if bytes[idx] != b'/' {
            continue;
        }
        let Some((num, num_start)) = parse_number_back(line, idx) else {
            continue;
        };
        // Exclude dates and paths: numerator preceded by '/' or alnum or '.'.
        if num_start > 0 {
            let prev = bytes[num_start - 1];
            if prev == b'/' || prev == b'.' || prev.is_ascii_alphanumeric() {
                continue;
            }
        }
        let Some((den, den_end)) = parse_number_fwd(line, idx + 1) else {
            continue;
        };
        if den <= 1.0 || num > den || num < 0.0 {
            continue;
        }
        // Exclude dates and paths: denominator followed by '/' or alnum (unless unit).
        if den_end < bytes.len() {
            let next = bytes[den_end];
            if next == b'/' {
                continue;
            }
            if next.is_ascii_alphanumeric() && !is_unit_at(line, den_end) {
                continue;
            }
        }
        let progress = num / den;
        if !(0.0..=1.0).contains(&progress) {
            continue;
        }
        let bracketed = is_bracketed(line, num_start, den_end);
        let decimal_unit = (line[num_start..idx].contains('.')
            || line[idx + 1..den_end].contains('.'))
            && is_unit_at(line, den_end);
        let bar_present = line.chars().any(is_filled_bar_char);
        let strong = bracketed || decimal_unit || bar_present;
        if !strong && !has_keyword(lower) {
            continue;
        }
        return Some((progress, strong));
    }

    // "12 of 340"
    let mut search = lower.len();
    while search > 0 {
        let Some(pos) = lower[..search].rfind(" of ") else {
            break;
        };
        let Some((num, num_start)) = parse_number_back(line, pos) else {
            search = pos;
            continue;
        };
        let Some((den, den_end)) = parse_number_fwd(line, pos + 4) else {
            search = pos;
            continue;
        };
        if den <= 1.0 || num > den || num < 0.0 {
            search = pos;
            continue;
        }
        let progress = num / den;
        if !(0.0..=1.0).contains(&progress) {
            search = pos;
            continue;
        }
        let bracketed = is_bracketed(line, num_start, den_end);
        let strong = bracketed;
        if !strong && !has_keyword(lower) {
            search = pos;
            continue;
        }
        return Some((progress, strong));
    }

    None
}

fn is_bracketed(line: &str, start: usize, end: usize) -> bool {
    let bytes = line.as_bytes();
    let mut i = start;
    while i > 0 && bytes[i - 1] == b' ' {
        i -= 1;
    }
    let mut j = end;
    while j < bytes.len() && bytes[j] == b' ' {
        j += 1;
    }
    if i == 0 || j >= bytes.len() {
        return false;
    }
    let open = bytes[i - 1];
    let close = bytes[j];
    matches!((open, close), (b'[', b']') | (b'(', b')') | (b'|', b'|'))
}

fn find_bar(line: &str) -> Option<f32> {
    // Bracketed bar: [====>   ] or |████▌     |
    let chars: Vec<char> = line.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let open = chars[i];
        if open == '[' || open == '|' {
            let close = if open == '[' { ']' } else { '|' };
            if let Some(rel) = chars[i + 1..].iter().position(|&c| c == close) {
                let end = i + 1 + rel;
                let content = &chars[i + 1..end];
                if content.len() >= 8
                    && content.iter().all(|&c| is_bar_char(c) || c == ' ')
                    && content.iter().any(|&c| is_filled_bar_char(c))
                {
                    let filled = content.iter().filter(|&&c| is_filled_bar_char(c)).count();
                    let total = content.len();
                    if total > 0 {
                        return Some(filled as f32 / total as f32);
                    }
                }
            }
        }
        i += 1;
    }

    // Alone: a run of bar chars of length >= 8.
    let mut run_start: Option<usize> = None;
    let mut run_len = 0usize;
    let mut filled = 0usize;
    for (idx, &c) in chars.iter().enumerate() {
        if is_bar_char(c) {
            if run_start.is_none() {
                run_start = Some(idx);
                run_len = 0;
                filled = 0;
            }
            run_len += 1;
            if is_filled_bar_char(c) {
                filled += 1;
            }
        } else if let Some(_) = run_start {
            if run_len >= 8 && filled > 0 {
                return Some(filled as f32 / run_len as f32);
            }
            run_start = None;
        }
    }
    if let Some(_) = run_start {
        if run_len >= 8 && filled > 0 {
            return Some(filled as f32 / run_len as f32);
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table() {
        let cases: &[(&str, Option<f32>)] = &[
            ("45%", Some(0.45)),
            ("45.3 %", Some(0.453)),
            ("[ 45%]", Some(0.45)),
            ("[12/340]", Some(12.0 / 340.0)),
            ("12/340 building", Some(12.0 / 340.0)),
            ("12 of 340 downloading", Some(12.0 / 340.0)),
            ("Receiving objects:  45% (450/1000)", Some(0.45)),
            ("━━━━━╸ 12.3/45.6 MB", Some(12.3 / 45.6)),
            ("45 100M   45 45.0M", Some(0.45)),
            ("file 45%[====>   ]", Some(0.45)),
            ("45%  12.3MB/s", Some(0.45)),
            ("[+] Building 12.3s (5/12)", Some(5.0 / 12.0)),
            ("[ 45%]", Some(0.45)),
            (" 45%|████▌     | 45/100", Some(0.45)),
            ("Building [=====>      ] 45/100: crate", Some(0.45)),
            ("Progress: [ 45%]", Some(0.45)),
            ("[====>   ]", Some(5.0 / 8.0)),
            ("████████░░░░░░░░", Some(0.5)),
            ("100%", Some(1.0)),
            ("0%", Some(0.0)),
            ("2026/12/21", None),
            ("a/b/12/34", None),
            ("v1.2/3.4", None),
            ("CPU 45%", None),
            ("45% used", None),
            ("Use% 45%", None),
            ("Battery 45%", None),
            ("100% packet loss", None),
            ("0% packet loss", None),
            ("TOTAL 1200 45 96%", None),
            ("load 45%", None),
            ("mem 45%", None),
            ("12/340", None),
            ("12 of 340", None),
            ("45% free", None),
            ("2026/12/21 12:00", None),
            ("/usr/lib/12/34", None),
            ("python 3.12/3.13", None),
            ("12/0 building", None),
            ("12/1 building", None),
            ("13/12 building", None),
            ("45.5%", Some(0.455)),
            ("[ 0%]", Some(0.0)),
            ("[100%]", Some(1.0)),
            ("[====>   ] 45%", Some(0.45)),
            ("|████▌     |", Some(0.5)),
            ("==========", Some(1.0)),
            ("----------", None),
            ("..........", None),
            ("12/340: crate", None),
            ("12/340: crate building", Some(12.0 / 340.0)),
            ("45 100M 45 45.0M", Some(0.45)),
            ("45 100M 45 45.0M 100 100M", Some(0.45)),
            ("45 100M 45 45.0M 100 100M 0 0", Some(0.45)),
            ("45 100M 45 45.0M 100 100M 0 0 0", Some(0.45)),
            ("45 100M 45 45.0M 100 100M 0 0 0 0", Some(0.45)),
        ];
        for (line, want) in cases {
            let got = of_line(line);
            match want {
                Some(w) => {
                    let g = got.unwrap_or_else(|| panic!("expected Some for {line:?}"));
                    assert!((g - w).abs() < 1e-4, "line {line:?}: got {g}, want {w}");
                }
                None => assert!(got.is_none(), "line {line:?}: got {got:?}, want None"),
            }
        }
    }

    #[test]
    fn tracker_sequences() {
        // 1: two readings in a row, second >= first - 0.02
        let mut t = Tracker::new();
        assert_eq!(t.feed(&["45%"]), None);
        assert_eq!(t.feed(&["46%"]), Some(0.46));
        assert_eq!(t.feed(&["47%"]), Some(0.47));

        // 2: strong reading trusted at once
        let mut t = Tracker::new();
        assert_eq!(t.feed(&["[====>   ]"]), Some(5.0 / 8.0));

        // 3: small drop keeps last
        let mut t = Tracker::new();
        assert_eq!(t.feed(&["[====>   ]"]), Some(0.625));
        assert_eq!(t.feed(&["[====    ]"]), Some(0.625));

        // 4: big drop is a new phase
        let mut t = Tracker::new();
        assert_eq!(t.feed(&["[====>   ]"]), Some(0.625));
        assert_eq!(t.feed(&["[==      ]"]), Some(0.25));

        // 5: no reading for 10 calls -> None
        let mut t = Tracker::new();
        assert_eq!(t.feed(&["[====>   ]"]), Some(0.625));
        for _ in 0..9 {
            assert_eq!(t.feed(&["no progress here"]), Some(0.625));
        }
        assert_eq!(t.feed(&["no progress here"]), None);

        // 6: reset clears state
        let mut t = Tracker::new();
        assert_eq!(t.feed(&["[====>   ]"]), Some(0.625));
        t.reset();
        assert_eq!(t.feed(&["45%"]), None);

        // 7: never 1.0 before a real 100 percent
        let mut t = Tracker::new();
        assert_eq!(t.feed(&["99%"]), None);
        assert_eq!(t.feed(&["99%"]), Some(0.99));
        assert_eq!(t.feed(&["100%"]), Some(1.0));

        // 8: newest line wins
        let mut t = Tracker::new();
        assert_eq!(t.feed(&["[====>   ]", "45%"]), Some(0.45));
    }
}
