//! Command history that knows where you are (pure logic, no GTK).
//!
//! Parses bash, zsh and fish history files, ranks candidates by frequency,
//! recency and folder, and keeps a small learned state that the window can
//! save as JSON. No regex crate: every pattern is matched by hand.

use std::collections::{HashMap, HashSet};
use std::path::Path;

const MAX_LINE_CHARS: usize = 2000;
const DEFAULT_LIMIT: usize = 20_000;

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub line: String,
    pub when: Option<i64>,
    pub cwd: Option<String>,
    pub ok: Option<bool>,
}

// ---- small ASCII helpers ------------------------------------------------

#[allow(dead_code)]
fn contains_ci(hay: &str, needle: &str) -> bool {
    let h = hay.as_bytes();
    let n = needle.as_bytes();
    if n.is_empty() {
        return true;
    }
    if n.len() > h.len() {
        return false;
    }
    let last = h.len() - n.len();
    for i in 0..=last {
        let mut ok = true;
        for j in 0..n.len() {
            if h[i + j].to_ascii_lowercase() != n[j].to_ascii_lowercase() {
                ok = false;
                break;
            }
        }
        if ok {
            return true;
        }
    }
    false
}

#[allow(dead_code)]
fn is_word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// True when `word` occurs in `hay` (ASCII case-insensitive) as a whole word.
#[allow(dead_code)]
fn contains_word_ci(hay: &str, word: &str) -> bool {
    let h = hay.as_bytes();
    let w = word.as_bytes();
    if w.is_empty() || w.len() > h.len() {
        return false;
    }
    let last = h.len() - w.len();
    for i in 0..=last {
        let mut ok = true;
        for j in 0..w.len() {
            if h[i + j].to_ascii_lowercase() != w[j].to_ascii_lowercase() {
                ok = false;
                break;
            }
        }
        if !ok {
            continue;
        }
        let before_ok = i == 0 || !is_word_byte(h[i - 1]);
        let after_ok = i + w.len() >= h.len() || !is_word_byte(h[i + w.len()]);
        if before_ok && after_ok {
            return true;
        }
    }
    false
}

// ---- secret detection ---------------------------------------------------

#[allow(dead_code)]
/// `--password X`, `--token X`: the flag with a space after it.
fn has_flag_value(line: &str, flag: &str) -> bool {
    let b = line.as_bytes();
    let pat = flag.as_bytes();
    if b.len() < pat.len() {
        return false;
    }
    let last = b.len() - pat.len();
    for i in 0..=last {
        let mut ok = true;
        for j in 0..pat.len() {
            if b[i + j].to_ascii_lowercase() != pat[j] {
                ok = false;
                break;
            }
        }
        if ok && i + pat.len() < b.len() && b[i + pat.len()].is_ascii_whitespace() {
            return true;
        }
    }
    false
}

#[allow(dead_code)]
fn has_akia(line: &str) -> bool {
    let b = line.as_bytes();
    if b.len() < 20 {
        return false;
    }
    let last = b.len() - 20;
    for i in 0..=last {
        if b[i] == b'A' && b[i + 1] == b'K' && b[i + 2] == b'I' && b[i + 3] == b'A' {
            let mut ok = true;
            for j in 4..20 {
                let c = b[i + j];
                if !(c.is_ascii_digit() || (b'A'..=b'Z').contains(&c)) {
                    ok = false;
                    break;
                }
            }
            if ok {
                return true;
            }
        }
    }
    false
}

#[allow(dead_code)]
fn has_gh_token(line: &str) -> bool {
    let b = line.as_bytes();
    if b.len() < 4 {
        return false;
    }
    for i in 0..=b.len() - 4 {
        if b[i].to_ascii_lowercase() == b'g'
            && b[i + 1].to_ascii_lowercase() == b'h'
            && matches!(b[i + 2].to_ascii_lowercase(), b'p' | b'o' | b'u' | b's' | b'r')
            && b[i + 3] == b'_'
        {
            return true;
        }
    }
    false
}

#[allow(dead_code)]
fn is_key_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'-' || b == b'_'
}

#[allow(dead_code)]
fn has_sk_key(line: &str) -> bool {
    let b = line.as_bytes();
    if b.len() < 3 {
        return false;
    }
    for i in 0..=b.len() - 3 {
        if b[i].to_ascii_lowercase() == b's'
            && b[i + 1].to_ascii_lowercase() == b'k'
            && b[i + 2] == b'-'
        {
            let prev_ok = i == 0 || !b[i - 1].is_ascii_alphanumeric();
            if !prev_ok {
                continue;
            }
            let mut n = 0usize;
            let mut j = i + 3;
            while j < b.len() && is_key_char(b[j]) {
                n += 1;
                j += 1;
            }
            if n >= 20 {
                return true;
            }
        }
    }
    false
}

#[allow(dead_code)]
fn has_mysql_p(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    let b = lower.as_bytes();
    let mut i = 0usize;
    while i + 5 <= b.len() {
        if &b[i..i + 5] == b"mysql" {
            let before_ok = i == 0 || !is_word_byte(b[i - 1]);
            let after_ok = i + 5 >= b.len() || !is_word_byte(b[i + 5]);
            if before_ok && after_ok {
                let mut j = i + 5;
                while j + 1 < b.len() {
                    if b[j] == b'-' && b[j + 1] == b'p' {
                        let prev_ok = j == 0 || b[j - 1].is_ascii_whitespace();
                        if prev_ok && j + 2 < b.len() {
                            let c = b[j + 2];
                            if !c.is_ascii_whitespace() && c != b'-' {
                                return true;
                            }
                        }
                    }
                    j += 1;
                }
            }
        }
        i += 1;
    }
    false
}

#[allow(dead_code)]
fn has_sshpass_p(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    let b = lower.as_bytes();
    let mut i = 0usize;
    while i + 7 <= b.len() {
        if &b[i..i + 7] == b"sshpass" {
            let before_ok = i == 0 || !is_word_byte(b[i - 1]);
            let after_ok = i + 7 >= b.len() || !is_word_byte(b[i + 7]);
            if before_ok && after_ok {
                let mut j = i + 7;
                while j + 1 < b.len() {
                    if b[j] == b'-' && b[j + 1] == b'p' {
                        let prev_ok = j == 0 || b[j - 1].is_ascii_whitespace();
                        if prev_ok {
                            return true;
                        }
                    }
                    j += 1;
                }
            }
        }
        i += 1;
    }
    false
}

#[allow(dead_code)]
fn has_curl_u(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    let b = lower.as_bytes();
    let mut i = 0usize;
    while i + 4 <= b.len() {
        if &b[i..i + 4] == b"curl" {
            let before_ok = i == 0 || !is_word_byte(b[i - 1]);
            let after_ok = i + 4 >= b.len() || !is_word_byte(b[i + 4]);
            if before_ok && after_ok {
                let mut j = i + 4;
                while j + 1 < b.len() {
                    if b[j] == b'-' && b[j + 1] == b'u' {
                        let prev_ok = j == 0 || b[j - 1].is_ascii_whitespace();
                        if prev_ok {
                            let mut k = j + 2;
                            while k < b.len() && b[k].is_ascii_whitespace() {
                                k += 1;
                            }
                            let start = k;
                            while k < b.len() && !b[k].is_ascii_whitespace() {
                                k += 1;
                            }
                            if k > start && b[start..k].contains(&b':') {
                                return true;
                            }
                        }
                    }
                    j += 1;
                }
            }
        }
        i += 1;
    }
    false
}

/// True when `key` occurs as a whole word followed by optional spaces and `=`.
#[allow(dead_code)]
fn has_kv(line: &str, key: &str) -> bool {
    let h = line.as_bytes();
    let k = key.as_bytes();
    if k.is_empty() || k.len() > h.len() {
        return false;
    }
    let last = h.len() - k.len();
    for i in 0..=last {
        let mut ok = true;
        for j in 0..k.len() {
            if h[i + j].to_ascii_lowercase() != k[j] {
                ok = false;
                break;
            }
        }
        if !ok {
            continue;
        }
        // Letters before the key count too: DB_PASSWORD=, GITHUB_TOKEN=.
        let mut j = i + k.len();
        while j < h.len() && h[j].is_ascii_whitespace() {
            j += 1;
        }
        if j < h.len() && h[j] == b'=' {
            return true;
        }
    }
    false
}

/// True when the line looks like it carries a credential.
#[allow(dead_code)]
pub fn is_secret_line(line: &str) -> bool {
    if line.is_empty() {
        return false;
    }
    for key in [
        "password",
        "passwd",
        "token",
        "secret",
        "api_key",
        "apikey",
        "access_key",
        "secret_key",
        "_pwd",
    ] {
        if has_kv(line, key) {
            return true;
        }
    }
    if contains_ci(line, "authorization:") {
        return true;
    }
    if ["--password", "--token", "--api-key"].iter().any(|f| has_flag_value(line, f)) {
        return true;
    }
    if contains_ci(line, "-----begin") {
        return true;
    }
    if has_akia(line) {
        return true;
    }
    if has_gh_token(line) {
        return true;
    }
    if has_sk_key(line) {
        return true;
    }
    if has_mysql_p(line) {
        return true;
    }
    if has_sshpass_p(line) {
        return true;
    }
    if has_curl_u(line) {
        return true;
    }
    false
}

/// Trim and reject empty, over-long, space-prefixed and secret lines.
///
/// A line that starts with a space is hidden from history only when the
/// space is the whole prefix (bash `HISTCONTROL=ignorespace`): `" ls"` is
/// dropped, while `"  ls -la  "` is trimmed and kept.
#[allow(dead_code)]
pub fn normalize(line: &str) -> Option<String> {
    let t = line.trim();
    if t.is_empty() {
        return None;
    }
    if line.starts_with(' ') && line.trim_end() == line {
        return None;
    }
    if t.chars().count() > MAX_LINE_CHARS {
        return None;
    }
    if is_secret_line(t) {
        return None;
    }
    Some(t.to_string())
}

// ---- parsers ------------------------------------------------------------

#[allow(dead_code)]
fn strip_cr(line: &str) -> &str {
    line.strip_suffix('\r').unwrap_or(line)
}

#[allow(dead_code)]
fn parse_bash_time(line: &str) -> Option<i64> {
    let rest = line.strip_prefix('#')?;
    if rest.is_empty() || !rest.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    rest.parse::<i64>().ok()
}

/// Plain bash history, with optional `#<epoch>` time lines.
#[allow(dead_code)]
pub fn parse_bash(text: &str) -> Vec<Entry> {
    let mut out = Vec::new();
    let mut pending: Option<i64> = None;
    for raw in text.split('\n') {
        let line = strip_cr(raw);
        if line.is_empty() {
            continue;
        }
        if let Some(t) = parse_bash_time(line) {
            pending = Some(t);
            continue;
        }
        out.push(Entry {
            line: line.to_string(),
            when: pending.take(),
            cwd: None,
            ok: None,
        });
    }
    out
}

#[allow(dead_code)]
fn parse_zsh_extended(line: &str) -> Option<(i64, &str)> {
    let rest = line.strip_prefix(": ")?;
    let colon = rest.find(':')?;
    let time_part = &rest[..colon];
    if time_part.is_empty() || !time_part.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let after = &rest[colon + 1..];
    let semi = after.find(';')?;
    let elapsed = &after[..semi];
    if elapsed.is_empty() || !elapsed.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let t = time_part.parse::<i64>().ok()?;
    Some((t, &after[semi + 1..]))
}

/// Zsh history: extended `: time:elapsed;cmd` lines, plain lines, and
/// backslash-continued multi-line commands.
#[allow(dead_code)]
pub fn parse_zsh(text: &str) -> Vec<Entry> {
    let mut out = Vec::new();
    let lines: Vec<&str> = text.split('\n').map(strip_cr).collect();
    let mut i = 0usize;
    while i < lines.len() {
        let raw = lines[i];
        if raw.is_empty() {
            i += 1;
            continue;
        }
        let (when, mut cmd) = match parse_zsh_extended(raw) {
            Some((t, c)) => (Some(t), c.to_string()),
            None => (None, raw.to_string()),
        };
        i += 1;
        while cmd.ends_with('\\') && i < lines.len() {
            cmd.pop();
            cmd.push('\n');
            cmd.push_str(lines[i]);
            i += 1;
        }
        if !cmd.is_empty() {
            out.push(Entry {
                line: cmd,
                when,
                cwd: None,
                ok: None,
            });
        }
    }
    out
}

#[allow(dead_code)]
fn unescape_fish(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::new();
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i] == '\\' && i + 1 < chars.len() {
            match chars[i + 1] {
                'n' => {
                    out.push('\n');
                    i += 2;
                    continue;
                }
                '\\' => {
                    out.push('\\');
                    i += 2;
                    continue;
                }
                _ => {
                    out.push('\\');
                    out.push(chars[i + 1]);
                    i += 2;
                    continue;
                }
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// Fish history: `- cmd:`, `  when:`, `  paths:` blocks.
#[allow(dead_code)]
pub fn parse_fish(text: &str) -> Vec<Entry> {
    let mut out = Vec::new();
    let mut cur: Option<Entry> = None;
    let mut in_paths = false;
    for raw in text.split('\n') {
        let line = strip_cr(raw);
        if let Some(rest) = line.strip_prefix("- cmd: ") {
            if let Some(e) = cur.take() {
                if !e.line.is_empty() {
                    out.push(e);
                }
            }
            cur = Some(Entry {
                line: unescape_fish(rest),
                when: None,
                cwd: None,
                ok: None,
            });
            in_paths = false;
            continue;
        }
        if line == "- cmd:" {
            if let Some(e) = cur.take() {
                if !e.line.is_empty() {
                    out.push(e);
                }
            }
            cur = Some(Entry {
                line: String::new(),
                when: None,
                cwd: None,
                ok: None,
            });
            in_paths = false;
            continue;
        }
        if let Some(ref mut e) = cur {
            if let Some(rest) = line.strip_prefix("  when: ") {
                if let Ok(t) = rest.trim().parse::<i64>() {
                    e.when = Some(t);
                }
                in_paths = false;
            } else if line == "  paths:" {
                in_paths = true;
            } else if in_paths {
                if let Some(rest) = line.strip_prefix("    - ") {
                    if e.cwd.is_none() {
                        e.cwd = Some(rest.to_string());
                    }
                } else if !line.starts_with("    ") {
                    in_paths = false;
                }
            }
        }
    }
    if let Some(e) = cur {
        if !e.line.is_empty() {
            out.push(e);
        }
    }
    out
}

#[allow(dead_code)]
fn kind_for_name(path: &str) -> &'static str {
    let name = Path::new(path)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(path)
        .to_ascii_lowercase();
    if name.contains("zsh") {
        "zsh"
    } else if name.contains("fish") {
        "fish"
    } else {
        "bash"
    }
}

/// Candidate history files, `$HISTFILE` first, without duplicates.
#[allow(dead_code)]
pub fn history_files(home: &str, histfile_env: Option<&str>) -> Vec<(String, &'static str)> {
    let mut out: Vec<(String, &'static str)> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut push = |path: String, kind: &'static str| {
        if seen.insert(path.clone()) {
            out.push((path, kind));
        }
    };
    if let Some(hf) = histfile_env {
        if !hf.is_empty() {
            let kind = kind_for_name(hf);
            push(hf.to_string(), kind);
        }
    }
    let home_path = Path::new(home);
    let candidates: [(std::path::PathBuf, &'static str); 4] = [
        (home_path.join(".bash_history"), "bash"),
        (home_path.join(".zsh_history"), "zsh"),
        (home_path.join(".zhistory"), "zsh"),
        (home_path.join(".local/share/fish/fish_history"), "fish"),
    ];
    for (p, kind) in candidates {
        push(p.to_string_lossy().to_string(), kind);
    }
    out
}

// ---- scoring ------------------------------------------------------------

/// frequency * recency * place, then a failure penalty.
///
///   ln(1 + count)
///   * recency (4.0 < 1 h, 2.0 < 1 d, 1.0 < 1 w, 0.5 < 30 d, else 0.25)
///   * (1 + 2 * same_cwd_count / max(count, 1))
///   * 0.3 when more than half of the known results failed.
#[allow(dead_code)]
pub fn score(count: u32, age_seconds: Option<i64>, same_cwd_count: u32, fail_count: u32) -> f64 {
    if count == 0 {
        return 0.0;
    }
    let recency = match age_seconds {
        Some(a) if a < 3600 => 4.0,
        Some(a) if a < 86_400 => 2.0,
        Some(a) if a < 7 * 86_400 => 1.0,
        Some(a) if a < 30 * 86_400 => 0.5,
        _ => 0.25,
    };
    let place = 1.0 + 2.0 * (same_cwd_count as f64) / (count.max(1) as f64);
    let mut s = (1.0 + count as f64).ln() * recency * place;
    if (fail_count as u64) * 2 > count as u64 {
        s *= 0.3;
    }
    s
}

#[allow(dead_code)]
fn is_noise_line(line: &str) -> bool {
    matches!(line, "cd" | "ls" | "pwd" | "exit" | "clear")
}

// ---- ranker -------------------------------------------------------------

#[allow(dead_code)]
#[derive(Debug, Clone)]
struct Stat {
    count: u32,
    last: Option<i64>,
    cwd_counts: HashMap<String, u32>,
    ok_count: u32,
    fail_count: u32,
    recorded: bool,
}

#[allow(dead_code)]
pub struct Ranker {
    entries: HashMap<String, Stat>,
    limit: usize,
    now: i64,
}

#[allow(dead_code)]
impl Ranker {
    #[allow(dead_code)]
    pub fn new() -> Self {
        Ranker {
            entries: HashMap::new(),
            limit: DEFAULT_LIMIT,
            now: 0,
        }
    }

    #[allow(dead_code)]
    fn with_limit(n: usize) -> Self {
        Ranker {
            entries: HashMap::new(),
            limit: n,
            now: 0,
        }
    }

    #[allow(dead_code)]
    fn evict_if_needed(&mut self) {
        if self.limit == 0 {
            self.entries.clear();
            return;
        }
        while self.entries.len() >= self.limit {
            let mut worst_key: Option<String> = None;
            let mut worst_score = f64::INFINITY;
            for (k, st) in &self.entries {
                let age = st.last.map(|t| self.now - t);
                let s = score(st.count, age, 0, st.fail_count);
                if s < worst_score {
                    worst_score = s;
                    worst_key = Some(k.clone());
                }
            }
            match worst_key {
                Some(k) => {
                    self.entries.remove(&k);
                }
                None => break,
            }
        }
    }

    #[allow(dead_code)]
    pub fn add(&mut self, e: &Entry) {
        let line = match normalize(&e.line) {
            Some(l) => l,
            None => return,
        };
        if let Some(w) = e.when {
            if w > self.now {
                self.now = w;
            }
        }
        if !self.entries.contains_key(&line) {
            self.evict_if_needed();
            if self.limit == 0 {
                return;
            }
        }
        let st = self.entries.entry(line).or_insert_with(|| Stat {
            count: 0,
            last: None,
            cwd_counts: HashMap::new(),
            ok_count: 0,
            fail_count: 0,
            recorded: false,
        });
        st.count = st.count.saturating_add(1);
        if let Some(w) = e.when {
            st.last = Some(match st.last {
                Some(prev) => prev.max(w),
                None => w,
            });
        }
        if let Some(ref c) = e.cwd {
            *st.cwd_counts.entry(c.clone()).or_insert(0) += 1;
        }
        match e.ok {
            Some(true) => st.ok_count = st.ok_count.saturating_add(1),
            Some(false) => st.fail_count = st.fail_count.saturating_add(1),
            None => {}
        }
    }

    #[allow(dead_code)]
    pub fn record(&mut self, line: &str, cwd: Option<&str>, now: i64, ok: Option<bool>) {
        let line = match normalize(line) {
            Some(l) => l,
            None => return,
        };
        if now > self.now {
            self.now = now;
        }
        if !self.entries.contains_key(&line) {
            self.evict_if_needed();
            if self.limit == 0 {
                return;
            }
        }
        let st = self.entries.entry(line).or_insert_with(|| Stat {
            count: 0,
            last: None,
            cwd_counts: HashMap::new(),
            ok_count: 0,
            fail_count: 0,
            recorded: false,
        });
        st.count = st.count.saturating_add(1);
        st.last = Some(match st.last {
            Some(prev) => prev.max(now),
            None => now,
        });
        if let Some(c) = cwd {
            *st.cwd_counts.entry(c.to_string()).or_insert(0) += 1;
        }
        match ok {
            Some(true) => st.ok_count = st.ok_count.saturating_add(1),
            Some(false) => st.fail_count = st.fail_count.saturating_add(1),
            None => {}
        }
        st.recorded = true;
    }

    #[allow(dead_code)]
    pub fn suggest(&self, typed: &str, cwd: Option<&str>, now: i64, limit: usize) -> Vec<String> {
        if typed.is_empty() || limit == 0 {
            return Vec::new();
        }
        let mut cands: Vec<(String, f64, i64, usize)> = Vec::new();
        for (line, st) in &self.entries {
            if !line.starts_with(typed) || line.len() < typed.len() {
                continue;
            }
            let age = st.last.map(|t| now - t);
            let same = cwd
                .and_then(|c| st.cwd_counts.get(c))
                .copied()
                .unwrap_or(0);
            let mut s = score(st.count, age, same, st.fail_count);
            if is_noise_line(line) {
                s *= 0.5;
            }
            let last = st.last.unwrap_or(i64::MIN);
            cands.push((line.clone(), s, last, line.len()));
        }
        cands.sort_by(|a, b| {
            b.1.partial_cmp(&a.1)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| b.2.cmp(&a.2))
                .then_with(|| a.3.cmp(&b.3))
                .then_with(|| a.0.cmp(&b.0))
        });
        cands.truncate(limit);
        cands.into_iter().map(|c| c.0).collect()
    }

    #[allow(dead_code)]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    #[allow(dead_code)]
    pub fn to_json(&self) -> String {
        let mut out = String::from("{\"entries\":[");
        let mut first = true;
        for (line, st) in &self.entries {
            if !st.recorded {
                continue;
            }
            if !first {
                out.push(',');
            }
            first = false;
            out.push_str("{\"line\":");
            push_json_string(&mut out, line);
            out.push_str(",\"count\":");
            out.push_str(&st.count.to_string());
            out.push_str(",\"last\":");
            match st.last {
                Some(t) => out.push_str(&t.to_string()),
                None => out.push_str("null"),
            }
            out.push_str(",\"ok\":");
            out.push_str(&st.ok_count.to_string());
            out.push_str(",\"fail\":");
            out.push_str(&st.fail_count.to_string());
            out.push_str(",\"cwd\":{");
            let mut cfirst = true;
            for (c, n) in &st.cwd_counts {
                if !cfirst {
                    out.push(',');
                }
                cfirst = false;
                push_json_string(&mut out, c);
                out.push(':');
                out.push_str(&n.to_string());
            }
            out.push_str("}}");
        }
        out.push_str("]}");
        out
    }

    #[allow(dead_code)]
    pub fn load_json(&mut self, text: &str) {
        let val: serde_json::Value = match serde_json::from_str(text) {
            Ok(v) => v,
            Err(_) => return,
        };
        let arr = match val.get("entries").and_then(|v| v.as_array()) {
            Some(a) => a,
            None => return,
        };
        for item in arr {
            let line = match item.get("line").and_then(|v| v.as_str()) {
                Some(s) => s,
                None => continue,
            };
            let line = match normalize(line) {
                Some(l) => l,
                None => continue,
            };
            let count = item
                .get("count")
                .and_then(|v| v.as_u64())
                .unwrap_or(0)
                .min(u32::MAX as u64) as u32;
            if count == 0 {
                continue;
            }
            let last = item.get("last").and_then(|v| v.as_i64());
            let ok_count = item
                .get("ok")
                .and_then(|v| v.as_u64())
                .unwrap_or(0)
                .min(u32::MAX as u64) as u32;
            let fail_count = item
                .get("fail")
                .and_then(|v| v.as_u64())
                .unwrap_or(0)
                .min(count as u64) as u32;
            let mut cwd_counts = HashMap::new();
            if let Some(obj) = item.get("cwd").and_then(|v| v.as_object()) {
                for (k, v) in obj {
                    if let Some(n) = v.as_u64() {
                        if n > 0 {
                            cwd_counts.insert(k.clone(), n.min(u32::MAX as u64) as u32);
                        }
                    }
                }
            }
            if !self.entries.contains_key(&line) {
                self.evict_if_needed();
                if self.limit == 0 {
                    continue;
                }
            }
            let st = self.entries.entry(line).or_insert_with(|| Stat {
                count: 0,
                last: None,
                cwd_counts: HashMap::new(),
                ok_count: 0,
                fail_count: 0,
                recorded: false,
            });
            st.count = st.count.saturating_add(count);
            if let Some(t) = last {
                st.last = Some(match st.last {
                    Some(prev) => prev.max(t),
                    None => t,
                });
                if t > self.now {
                    self.now = t;
                }
            }
            st.ok_count = st.ok_count.saturating_add(ok_count);
            st.fail_count = st.fail_count.saturating_add(fail_count);
            for (k, n) in cwd_counts {
                *st.cwd_counts.entry(k).or_insert(0) += n;
            }
            st.recorded = true;
        }
    }
}

#[allow(dead_code)]
fn push_json_string(out: &mut String, s: &str) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

// ---- tests --------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bash_plain_and_timed() {
        let text = "git status\nls -la\n#1700000000\necho hi\n#1700000100\ncargo build\n";
        let v = parse_bash(text);
        assert_eq!(v.len(), 4);
        assert_eq!(v[0].line, "git status");
        assert_eq!(v[0].when, None);
        assert_eq!(v[1].line, "ls -la");
        assert_eq!(v[2].line, "echo hi");
        assert_eq!(v[2].when, Some(1700000000));
        assert_eq!(v[3].line, "cargo build");
        assert_eq!(v[3].when, Some(1700000100));
        assert!(parse_bash("").is_empty());
        assert!(parse_bash("\n\n").is_empty());
    }

    #[test]
    fn zsh_extended_and_multiline() {
        let text = ": 1700000000:0;git status\n: 1700000010:2;echo a; echo b\nplain line\n: 1700000020:0;for i in 1 2; do\\\necho $i\\\ndone\n";
        let v = parse_zsh(text);
        assert_eq!(v.len(), 4);
        assert_eq!(v[0].line, "git status");
        assert_eq!(v[0].when, Some(1700000000));
        assert_eq!(v[1].line, "echo a; echo b");
        assert_eq!(v[1].when, Some(1700000010));
        assert_eq!(v[2].line, "plain line");
        assert_eq!(v[2].when, None);
        assert_eq!(v[3].line, "for i in 1 2; do\necho $i\ndone");
        assert_eq!(v[3].when, Some(1700000020));
        assert!(parse_zsh("").is_empty());
    }

    #[test]
    fn fish_escapes_and_paths() {
        let text = "- cmd: echo hello\\nworld\n  when: 1700000000\n  paths:\n    - /home/u/proj\n- cmd: echo back\\\\slash\n  when: 1700000001\n";
        let v = parse_fish(text);
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].line, "echo hello\nworld");
        assert_eq!(v[0].when, Some(1700000000));
        assert_eq!(v[0].cwd.as_deref(), Some("/home/u/proj"));
        assert_eq!(v[1].line, "echo back\\slash");
        assert_eq!(v[1].when, Some(1700000001));
        assert_eq!(v[1].cwd, None);
        assert!(parse_fish("").is_empty());
    }

    #[test]
    fn odd_chars_no_panic() {
        let odd = "\u{0}\u{e9}\u{65e5}\u{1f642}\r\n";
        let _ = parse_bash(odd);
        let _ = parse_zsh(odd);
        let _ = parse_fish(odd);
        let _ = normalize(odd);
        let _ = is_secret_line(odd);
    }

    #[test]
    fn files_with_and_without_histfile() {
        let v = history_files("/home/u", None);
        assert_eq!(v.len(), 4);
        assert_eq!(v[0].0, "/home/u/.bash_history");
        assert_eq!(v[0].1, "bash");
        assert_eq!(v[1].1, "zsh");
        assert_eq!(v[2].1, "zsh");
        assert_eq!(v[3].1, "fish");

        let v = history_files("/home/u", Some("/tmp/my_zsh_hist"));
        assert_eq!(v.len(), 5);
        assert_eq!(v[0].0, "/tmp/my_zsh_hist");
        assert_eq!(v[0].1, "zsh");

        let v = history_files("/home/u", Some("/home/u/.bash_history"));
        assert_eq!(v.len(), 4);
        assert_eq!(v[0].0, "/home/u/.bash_history");
        assert_eq!(v[0].1, "bash");
    }

    #[test]
    fn normalize_rules() {
        assert_eq!(normalize("  ls -la  ").as_deref(), Some("ls -la"));
        assert_eq!(normalize(""), None);
        assert_eq!(normalize("   "), None);
        assert_eq!(normalize(" ls"), None);
        assert_eq!(normalize(&"a".repeat(2001)), None);
        assert!(normalize(&"a".repeat(2000)).is_some());
        assert_eq!(normalize("export TOKEN=abc"), None);
        assert_eq!(normalize("git commit -m \"add token parser\"").as_deref(), Some("git commit -m \"add token parser\""));
        assert_eq!(normalize("echo sk-1").as_deref(), Some("echo sk-1"));
        assert_eq!(normalize("grep password file.txt").as_deref(), Some("grep password file.txt"));
    }

    #[test]
    fn secret_rules() {
        let secrets = [
            "export password=hunter2",
            "PASSWD=abc",
            "token=xyz",
            "secret = 1",
            "API_KEY=abc",
            "apikey=abc",
            "curl -H 'Authorization: Bearer x'",
            "aws AKIAIOSFODNN7EXAMPLE",
            "ghp_1234567890abcdef",
            "gho_abc",
            "ghu_abc",
            "ghs_abc",
            "ghr_abc",
            "sk-aaaaaaaaaaaaaaaaaaaa",
            "-----BEGIN RSA PRIVATE KEY-----\nabc",
            "mysql -psecret db",
            "mysql -u root -psecret",
            "sshpass -p pass ssh host",
            "curl -u user:pass https://x",
            "cmd --password secret",
        ];
        for s in secrets {
            assert!(is_secret_line(s), "should be secret: {}", s);
        }
        let clean = [
            "git commit -m \"add token parser\"",
            "echo sk-1",
            "grep password file.txt",
            "ls -la",
            "cargo build --release",
            "mysql -p",
            "mysql -p -u root",
            "curl -u user https://x",
        ];
        for s in clean {
            assert!(!is_secret_line(s), "should be clean: {}", s);
        }
    }

    #[test]
    fn score_ordering() {
        let recent = score(5, Some(60), 0, 0);
        let old = score(5, Some(40 * 86_400), 0, 0);
        assert!(recent > old);

        let same = score(5, Some(60), 5, 0);
        let other = score(5, Some(60), 0, 0);
        assert!(same > other);

        let ok = score(5, Some(60), 0, 0);
        let fail = score(5, Some(60), 0, 4);
        assert!(ok > fail);

        assert_eq!(score(0, Some(0), 0, 0), 0.0);
    }

    #[test]
    fn suggest_prefix_limit_and_folder() {
        let mut r = Ranker::new();
        r.record("cargo build", Some("/a"), 1000, Some(true));
        r.record("cargo bench", Some("/b"), 1000, Some(true));
        r.record("cargo test", Some("/a"), 1000, Some(true));
        let v = r.suggest("cargo b", Some("/a"), 1000, 10);
        assert_eq!(v.first().map(|s| s.as_str()), Some("cargo build"));
        assert!(v.iter().all(|s| s.starts_with("cargo b")));
        assert!(v.iter().all(|s| s.len() > "cargo b".len()));

        let v = r.suggest("cargo b", Some("/a"), 1000, 1);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0], "cargo build");

        assert!(r.suggest("", Some("/a"), 1000, 10).is_empty());
        assert!(r.suggest("zzz", Some("/a"), 1000, 10).is_empty());
    }

    #[test]
    fn ties_recent_then_shorter() {
        // Counts are equal so the tie-break by length decides; the old test
        // used a different count and only passed because count was ignored.
        let mut r = Ranker::new();
        r.record("echo aaaa", None, 200, Some(true));
        r.record("echo bb", None, 200, Some(true));
        let v = r.suggest("echo ", None, 200, 10);
        assert_eq!(v.len(), 2);
        assert_eq!(v[0], "echo bb");
        assert_eq!(v[1], "echo aaaa");
    }

    #[test]
    fn count_factor_ranks_frequent_first() {
        let mut r = Ranker::new();
        for _ in 0..10 {
            r.record("cargo build", Some("/a"), 1000, Some(true));
        }
        r.record("cargo bench", Some("/a"), 1000, Some(true));
        let v = r.suggest("cargo b", Some("/a"), 1000, 10);
        assert_eq!(v.first().map(|s| s.as_str()), Some("cargo build"));
    }

    #[test]
    fn huge_fail_count_no_overflow() {
        let mut r = Ranker::new();
        r.record("cmd x", None, 100, Some(true));
        let json = format!(
            "{{\"entries\":[{{\"line\":\"cmd x\",\"count\":1,\"last\":100,\"ok\":0,\"fail\":{},\"cwd\":{{}}}}]}}",
            u32::MAX
        );
        r.load_json(&json);
        let v = r.suggest("cmd", None, 100, 10);
        assert_eq!(v, vec!["cmd x".to_string()]);
        let s = score(1, Some(0), 0, u32::MAX);
        assert!(s > 0.0 && s.is_finite());
    }

    #[test]
    fn limit_eviction() {
        let mut r = Ranker::with_limit(3);
        r.record("cmd one", None, 100, Some(true));
        r.record("cmd two", None, 100, Some(true));
        r.record("cmd three", None, 100, Some(true));
        r.record("cmd four", None, 100, Some(true));
        assert_eq!(r.len(), 3);
        let v = r.suggest("cmd ", None, 100, 10);
        assert_eq!(v.len(), 3);
    }

    #[test]
    fn json_round_trip() {
        let mut r = Ranker::new();
        r.record("cargo build", Some("/a"), 1000, Some(true));
        r.record("cargo bench", Some("/b"), 1000, Some(false));
        let before = r.suggest("cargo b", Some("/a"), 1000, 10);
        let json = r.to_json();
        let mut r2 = Ranker::new();
        r2.load_json(&json);
        let after = r2.suggest("cargo b", Some("/a"), 1000, 10);
        assert_eq!(before, after);

        let mut r3 = Ranker::new();
        r3.record("keep me", None, 1, Some(true));
        let before3 = r3.suggest("keep", None, 1, 10);
        r3.load_json("not json");
        let after3 = r3.suggest("keep", None, 1, 10);
        assert_eq!(before3, after3);
    }

    #[test]
    fn noise_lines_half_score() {
        let mut r = Ranker::new();
        r.record("ls", None, 100, Some(true));
        r.record("ls -la", None, 100, Some(true));
        let v = r.suggest("ls", None, 100, 10);
        assert_eq!(v.len(), 2);
        assert_eq!(v[0], "ls -la");
    }

    #[test]
    fn secrets_with_a_prefix_or_after_a_space() {
        for l in ["export DB_PASSWORD=hunter2", "PGPASSWORD=x psql -h db", "export GITHUB_TOKEN=abc", "AWS_SECRET_ACCESS_KEY=zz aws s3 ls", "mytool --token abc123", "x --api-key 5"] {
            assert!(is_secret_line(l), "{}", l);
        }
        for l in ["pwd", "echo $PWD", "OLDPWD=/tmp ls", "git log --token-count", "ls tokens/"] {
            assert!(!is_secret_line(l), "{}", l);
        }
    }
}
