//! Pick a text from the screen with one or two letters (pure, no GTK).
//! Finds links, paths, hashes, IPs, emails, UUIDs, container IDs, ports,
//! quoted strings and meaningful numbers, then assigns prefix-free labels.

use regex::Regex;
use std::sync::OnceLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Url,
    Path,
    Hash,
    Ip,
    Email,
    Uuid,
    Container,
    Port,
    Quoted,
    Number,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    pub row: usize,
    pub col: usize,
    pub cells: usize,
    pub text: String,
    pub kind: Kind,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Typed {
    Keep(Vec<usize>),
    Done(usize),
    None,
}

const MAX_HITS: usize = 200;
const COMFORT: &[u8] = b"asdfghjklqwertyuiopzxcvbnm";

fn url_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r#"(?:https?|ssh|ftp|file|git)://[^\s"'<>`]+"#).expect("url regex")
    })
}

fn email_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r#"[A-Za-z0-9._%+\-]+@[A-Za-z0-9.\-]+\.[A-Za-z]{2,}"#).expect("email regex")
    })
}

fn port_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r#"(?:\b(?:localhost|127\.0\.0\.1|0\.0\.0\.0):\d{1,5}\b|\[::1\]:\d{1,5}\b)"#,
        )
        .expect("port regex")
    })
}

fn ip_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r#"\b(?:\d{1,3}\.){3}\d{1,3}\b"#).expect("ip regex"))
}

fn uuid_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r#"\b[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}\b"#,
        )
        .expect("uuid regex")
    })
}

fn hash_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r#"\b[0-9a-fA-F]{7,40}\b"#).expect("hash regex"))
}

fn container_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r#"^[0-9a-fA-F]{12}\b"#).expect("container regex"))
}

fn quoted_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r#"'([^']{2,120})'|"([^"]{2,120})"|`([^`]{2,120})`"#).expect("quoted regex")
    })
}

fn number_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r#"\b\d{4,}\b"#).expect("number regex"))
}

/// Same rule as `is_wide` in badges.rs: CJK / full-width / emoji ranges.
fn is_wide(c: char) -> bool {
    let u = c as u32;
    if u < 0x1100 {
        return false;
    }
    matches!(
        u,
        0x1100..=0x115F
            | 0x2E80..=0xA4CF
            | 0xAC00..=0xD7A3
            | 0xF900..=0xFAFF
            | 0xFE30..=0xFE4F
            | 0xFF00..=0xFF60
            | 0xFFE0..=0xFFE6
            | 0x1F300..=0x1FAFF
            | 0x20000..=0x3FFFD
    )
}

fn cell_width(c: char) -> usize {
    if is_wide(c) {
        2
    } else {
        1
    }
}

fn kind_priority(k: Kind) -> u8 {
    match k {
        Kind::Url => 0,
        Kind::Email => 1,
        Kind::Port => 2,
        Kind::Ip => 3,
        Kind::Uuid => 4,
        Kind::Path => 5,
        Kind::Container => 6,
        Kind::Hash => 7,
        Kind::Quoted => 8,
        Kind::Number => 9,
    }
}

fn is_path_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '.' | '_' | '-' | '/' | '~' | '+' | '@' | '%')
}

fn known_ext(ext: &str) -> bool {
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "rs" | "py"
            | "js"
            | "ts"
            | "tsx"
            | "jsx"
            | "json"
            | "toml"
            | "yaml"
            | "yml"
            | "md"
            | "txt"
            | "sh"
            | "go"
            | "c"
            | "h"
            | "cpp"
            | "hpp"
            | "java"
            | "rb"
            | "php"
            | "html"
            | "css"
            | "sql"
            | "log"
            | "conf"
            | "cfg"
            | "ini"
            | "lock"
            | "png"
            | "jpg"
            | "svg"
            | "pdf"
            | "csv"
            | "xml"
            | "env"
            | "gz"
            | "zip"
            | "tar"
    )
}

fn extension_of(path: &str) -> Option<&str> {
    let base = match path.rfind('/') {
        Some(i) => &path[i + 1..],
        None => path,
    };
    let dot = base.rfind('.')?;
    if dot == 0 && base.len() <= 1 {
        return None;
    }
    Some(&base[dot + 1..])
}

fn is_date_token(tok: &str) -> bool {
    let parts: Vec<&str> = tok.split('/').collect();
    if parts.len() < 2 || parts.len() > 3 {
        return false;
    }
    parts.iter().all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
}

fn valid_path(tok: &str) -> bool {
    if tok.is_empty() {
        return false;
    }
    if tok == "/" || tok == "//" {
        return false;
    }
    if tok.chars().all(|c| c == '/') {
        return false;
    }
    if is_date_token(tok) {
        return false;
    }
    if tok.starts_with('/') || tok.starts_with("~/") || tok.starts_with("./") || tok.starts_with("../") {
        return true;
    }
    if tok.contains('/') {
        if let Some(ext) = extension_of(tok) {
            if known_ext(ext) {
                return true;
            }
        }
        return false;
    }
    if let Some(ext) = extension_of(tok) {
        if known_ext(ext) {
            return true;
        }
    }
    false
}

fn trim_url_tail(mut s: &str) -> &str {
    loop {
        let mut changed = false;
        if let Some(last) = s.chars().last() {
            if matches!(last, '.' | ',' | ';' | ':' | '!' | '?') {
                s = &s[..s.len() - last.len_utf8()];
                changed = true;
            } else if last == ')' {
                let opens = s.chars().filter(|&c| c == '(').count();
                let closes = s.chars().filter(|&c| c == ')').count();
                if closes > opens {
                    s = &s[..s.len() - 1];
                    changed = true;
                }
            } else if last == ']' {
                let opens = s.chars().filter(|&c| c == '[').count();
                let closes = s.chars().filter(|&c| c == ']').count();
                if closes > opens {
                    s = &s[..s.len() - 1];
                    changed = true;
                }
            } else if last == '}' {
                let opens = s.chars().filter(|&c| c == '{').count();
                let closes = s.chars().filter(|&c| c == '}').count();
                if closes > opens {
                    s = &s[..s.len() - 1];
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }
    s
}

fn valid_ipv4(s: &str) -> bool {
    let parts: Vec<&str> = s.split('.').collect();
    if parts.len() != 4 {
        return false;
    }
    for p in parts {
        if p.is_empty() || p.len() > 3 {
            return false;
        }
        if !p.chars().all(|c| c.is_ascii_digit()) {
            return false;
        }
        if let Ok(n) = p.parse::<u16>() {
            if n > 255 {
                return false;
            }
        } else {
            return false;
        }
    }
    true
}

fn valid_hash(s: &str) -> bool {
    if s.len() < 7 || s.len() > 40 {
        return false;
    }
    let mut has_digit = false;
    let mut has_letter = false;
    for c in s.chars() {
        if c.is_ascii_digit() {
            has_digit = true;
        } else if c.is_ascii_hexdigit() {
            has_letter = true;
        } else {
            return false;
        }
    }
    has_digit && has_letter
}

fn is_year(n: u64) -> bool {
    (1900..=2100).contains(&n)
}

fn in_date_or_time(line: &str, start: usize, end: usize) -> bool {
    let bytes = line.as_bytes();
    // Check for time: digit:digits or digits:digit
    if end < bytes.len() && bytes[end] == b':' {
        let mut p = end + 1;
        let s = p;
        while p < bytes.len() && bytes[p].is_ascii_digit() {
            p += 1;
        }
        if p > s {
            return true;
        }
    }
    if start > 0 && bytes[start - 1] == b':' {
        let p = start - 1;
        let mut s = p;
        while s > 0 && bytes[s - 1].is_ascii_digit() {
            s -= 1;
        }
        if s < p {
            return true;
        }
    }
    // Check for date: digits[-/]digits[-/]digits
    let is_date_sep = |b: u8| b == b'-' || b == b'/';
    if end < bytes.len() && is_date_sep(bytes[end]) {
        let mut p = end + 1;
        let s = p;
        while p < bytes.len() && bytes[p].is_ascii_digit() {
            p += 1;
        }
        if p > s && p < bytes.len() && is_date_sep(bytes[p]) {
            let mut q = p + 1;
            let t = q;
            while q < bytes.len() && bytes[q].is_ascii_digit() {
                q += 1;
            }
            if q > t {
                return true;
            }
        }
    }
    if start > 0 && is_date_sep(bytes[start - 1]) {
        let p = start - 1;
        let mut s = p;
        while s > 0 && bytes[s - 1].is_ascii_digit() {
            s -= 1;
        }
        if s < p && s > 0 && is_date_sep(bytes[s - 1]) {
            let q = s - 1;
            let mut t = q;
            while t > 0 && bytes[t - 1].is_ascii_digit() {
                t -= 1;
            }
            if t < q {
                return true;
            }
        }
    }
    false
}

fn in_size(line: &str, _start: usize, end: usize) -> bool {
    let bytes = line.as_bytes();
    if end < bytes.len() && bytes[end] == b'.' {
        let mut p = end + 1;
        let s = p;
        while p < bytes.len() && bytes[p].is_ascii_digit() {
            p += 1;
        }
        if p > s && p < bytes.len() && bytes[p].is_ascii_alphabetic() {
            return true;
        }
    }
    false
}

fn build_cell_cols(line: &str) -> Vec<usize> {
    let mut cols = vec![0usize; line.len() + 1];
    let mut col = 0usize;
    for (i, c) in line.char_indices() {
        let w = cell_width(c);
        let l = c.len_utf8();
        for j in 0..l {
            cols[i + j] = col;
        }
        col += w;
    }
    cols[line.len()] = col;
    cols
}

fn push_hit(
    out: &mut Vec<(usize, usize, Kind, String)>,
    start: usize,
    end: usize,
    kind: Kind,
    text: String,
) {
    if start < end {
        out.push((start, end, kind, text));
    }
}

fn scan_paths(line: &str, out: &mut Vec<(usize, usize, Kind, String)>) {
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let ch = line[i..].chars().next().unwrap();
        if !is_path_char(ch) {
            i += ch.len_utf8();
            continue;
        }
        let start = i;
        let mut j = i;
        while j < bytes.len() {
            let c = line[j..].chars().next().unwrap();
            if is_path_char(c) {
                j += c.len_utf8();
            } else {
                break;
            }
        }
        let mut end = j;
        while end > start && line[start..end].ends_with('.') {
            end -= 1;
        }
        if end > start {
            let tok = &line[start..end];
            if valid_path(tok) {
                let mut final_end = end;
                // Optional :line or :line:col suffix.
                if final_end < bytes.len() && bytes[final_end] == b':' {
                    let mut p = final_end + 1;
                    let s = p;
                    while p < bytes.len() && bytes[p].is_ascii_digit() {
                        p += 1;
                    }
                    if p > s {
                        final_end = p;
                        if final_end < bytes.len() && bytes[final_end] == b':' {
                            let mut q = final_end + 1;
                            let t = q;
                            while q < bytes.len() && bytes[q].is_ascii_digit() {
                                q += 1;
                            }
                            if q > t {
                                final_end = q;
                            }
                        }
                    }
                }
                let text = line[start..final_end].to_string();
                push_hit(out, start, final_end, Kind::Path, text);
            }
        }
        i = j;
    }
}

fn scan_line(line: &str, row: usize, out: &mut Vec<Hit>) {
    let cell_cols = build_cell_cols(line);
    let mut cands: Vec<(usize, usize, Kind, String)> = Vec::new();

    for m in url_re().find_iter(line) {
        let trimmed = trim_url_tail(m.as_str());
        if trimmed.is_empty() {
            continue;
        }
        let start = m.start();
        let end = start + trimmed.len();
        push_hit(&mut cands, start, end, Kind::Url, trimmed.to_string());
    }

    for m in email_re().find_iter(line) {
        push_hit(&mut cands, m.start(), m.end(), Kind::Email, m.as_str().to_string());
    }

    for m in port_re().find_iter(line) {
        push_hit(&mut cands, m.start(), m.end(), Kind::Port, m.as_str().to_string());
    }

    for m in ip_re().find_iter(line) {
        if valid_ipv4(m.as_str()) {
            push_hit(&mut cands, m.start(), m.end(), Kind::Ip, m.as_str().to_string());
        }
    }

    for m in uuid_re().find_iter(line) {
        push_hit(&mut cands, m.start(), m.end(), Kind::Uuid, m.as_str().to_string());
    }

    for m in hash_re().find_iter(line) {
        if valid_hash(m.as_str()) {
            push_hit(&mut cands, m.start(), m.end(), Kind::Hash, m.as_str().to_string());
        }
    }

    for m in container_re().find_iter(line) {
        push_hit(&mut cands, m.start(), m.end(), Kind::Container, m.as_str().to_string());
    }

    for caps in quoted_re().captures_iter(line) {
        let inner = caps.get(1).or_else(|| caps.get(2)).or_else(|| caps.get(3));
        if let Some(m) = inner {
            let s = m.as_str();
            if s.contains(' ') || s.contains('-') {
                push_hit(&mut cands, m.start(), m.end(), Kind::Quoted, s.to_string());
            }
        }
    }

    for m in number_re().find_iter(line) {
        let s = m.as_str();
        if s.len() < 4 {
            continue;
        }
        if let Ok(n) = s.parse::<u64>() {
            if is_year(n) {
                continue;
            }
        }
        if in_date_or_time(line, m.start(), m.end()) {
            continue;
        }
        if in_size(line, m.start(), m.end()) {
            continue;
        }
        push_hit(&mut cands, m.start(), m.end(), Kind::Number, s.to_string());
    }

    scan_paths(line, &mut cands);

    // Resolve overlaps: longer wins, then kind priority, then earlier start.
    cands.sort_by(|a, b| {
        let wa = cell_cols[a.1] - cell_cols[a.0];
        let wb = cell_cols[b.1] - cell_cols[b.0];
        wb.cmp(&wa)
            .then_with(|| kind_priority(a.2).cmp(&kind_priority(b.2)))
            .then_with(|| a.0.cmp(&b.0))
    });

    let mut chosen: Vec<(usize, usize, Kind, String)> = Vec::new();
    for c in cands {
        // A port inside a URL (http://localhost:3000/api) is still worth
        // picking, so ports never block and are never blocked.
        if c.2 == Kind::Port {
            chosen.push(c);
            continue;
        }
        let overlaps = chosen
            .iter()
            .any(|x| x.2 != Kind::Port && c.0 < x.1 && x.0 < c.1);
        if !overlaps {
            chosen.push(c);
        }
    }

    chosen.sort_by_key(|c| c.0);
    for (start, end, kind, text) in chosen {
        let col = cell_cols[start];
        let cells = cell_cols[end] - cell_cols[start];
        out.push(Hit {
            row,
            col,
            cells,
            text,
            kind,
        });
    }
}

/// All hits in screen order. The same text twice: both are listed, and both get the same label later.
pub fn find(lines: &[&str]) -> Vec<Hit> {
    let mut hits = Vec::new();
    for (row, line) in lines.iter().enumerate() {
        scan_line(line, row, &mut hits);
    }
    hits.sort_by_key(|h| (h.row, h.col));
    if hits.len() > MAX_HITS {
        // Keep the bottom-most (lowest on screen) rows: they are the freshest.
        let start = hits.len() - MAX_HITS;
        hits.drain(0..start);
    }
    hits
}

fn label_for_index(idx: usize, expanded: &[u8]) -> String {
    let n = expanded.len();
    if idx < 26 - n {
        // One-letter label from the non-expanded letters in comfort order.
        let mut k = 0usize;
        for &c in COMFORT {
            if !expanded.contains(&c) {
                if k == idx {
                    return (c as char).to_string();
                }
                k += 1;
            }
        }
        return String::new();
    }
    let rem = idx - (26 - n);
    let first_idx = rem / 26;
    let second_idx = rem % 26;
    let first = expanded[first_idx] as char;
    let second = COMFORT[second_idx] as char;
    format!("{}{}", first, second)
}

/// One label per DIFFERENT text, best labels to the hits nearest to the bottom.
/// Letters by comfort: a s d f g h j k l q w e r t y u i o p z x c v b n m.
/// Prefix free: when there are more texts than letters, some letters become
/// two-letter prefixes; as many one-letter labels as possible stay.
pub fn labels(hits: &[Hit]) -> Vec<String> {
    if hits.is_empty() {
        return Vec::new();
    }
    // Distinct texts with their bottom-most row and first occurrence.
    let mut distinct: Vec<(String, usize, usize)> = Vec::new();
    for (i, h) in hits.iter().enumerate() {
        if let Some(entry) = distinct.iter_mut().find(|e| e.0 == h.text) {
            if h.row > entry.1 {
                entry.1 = h.row;
            }
        } else {
            distinct.push((h.text.clone(), h.row, i));
        }
    }
    // Sort by bottom-most row descending, then first occurrence ascending.
    distinct.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.2.cmp(&b.2)));

    let n = distinct.len();
    let mut expanded: Vec<u8> = Vec::new();
    if n > 26 {
        let mut k = 1usize;
        while 26 + 25 * k < n {
            k += 1;
        }
        // Expand the least comfortable letters (end of COMFORT).
        for i in 0..k {
            expanded.push(COMFORT[25 - i]);
        }
        expanded.reverse(); // most comfortable expanded first
    }

    let mut text_to_label: Vec<(String, String)> = Vec::new();
    for (i, (text, _, _)) in distinct.iter().enumerate() {
        let lab = label_for_index(i, &expanded);
        text_to_label.push((text.clone(), lab));
    }

    let mut out = Vec::with_capacity(hits.len());
    for h in hits {
        let lab = text_to_label
            .iter()
            .find(|(t, _)| t == &h.text)
            .map(|(_, l)| l.clone())
            .unwrap_or_default();
        out.push(lab);
    }
    out
}

/// Incremental label matching.
pub fn step(labels: &[String], typed: &str) -> Typed {
    if labels.is_empty() {
        return Typed::None;
    }
    if typed.is_empty() {
        return Typed::Keep((0..labels.len()).collect());
    }
    let matches: Vec<usize> = labels
        .iter()
        .enumerate()
        .filter(|(_, l)| l.starts_with(typed))
        .map(|(i, _)| i)
        .collect();
    if matches.is_empty() {
        return Typed::None;
    }
    if matches.len() == 1 && labels[matches[0]] == typed {
        return Typed::Done(matches[0]);
    }
    // If typed exactly equals a label that appears multiple times, pick the
    // last occurrence (bottom-most in screen order).
    let exact: Vec<usize> = matches
        .iter()
        .copied()
        .filter(|&i| labels[i] == typed)
        .collect();
    if !exact.is_empty() {
        return Typed::Done(*exact.last().unwrap());
    }
    Typed::Keep(matches)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_url_basic() {
        let lines = vec!["see https://example.com/a?b=1, ok"];
        let hits = find(&lines);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].kind, Kind::Url);
        assert_eq!(hits[0].text, "https://example.com/a?b=1");
    }

    #[test]
    fn test_url_parens() {
        let lines = vec!["(see https://a.b/c)."];
        let hits = find(&lines);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].text, "https://a.b/c");
    }

    #[test]
    fn test_url_parens_kept() {
        let lines = vec!["https://en.wikipedia.org/wiki/Rust_(language)"];
        let hits = find(&lines);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].text, "https://en.wikipedia.org/wiki/Rust_(language)");
    }

    #[test]
    fn test_email() {
        let lines = vec!["mail me at foo.bar@example.com please"];
        let hits = find(&lines);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].kind, Kind::Email);
        assert_eq!(hits[0].text, "foo.bar@example.com");
    }

    #[test]
    fn test_port_localhost() {
        let lines = vec!["curl http://localhost:3000/api"];
        let hits = find(&lines);
        assert!(hits.iter().any(|h| h.kind == Kind::Port && h.text == "localhost:3000"));
    }

    #[test]
    fn test_port_ip() {
        let lines = vec!["listen 127.0.0.1:8080"];
        let hits = find(&lines);
        assert!(hits.iter().any(|h| h.kind == Kind::Port && h.text == "127.0.0.1:8080"));
    }

    #[test]
    fn test_ip() {
        let lines = vec!["ping 192.0.2.10 now"];
        let hits = find(&lines);
        assert!(hits.iter().any(|h| h.kind == Kind::Ip && h.text == "192.0.2.10"));
    }

    #[test]
    fn test_uuid() {
        let lines = vec!["id 550e8400-e29b-41d4-a716-446655440000 done"];
        let hits = find(&lines);
        assert!(hits.iter().any(|h| h.kind == Kind::Uuid));
    }

    #[test]
    fn test_hash() {
        let lines = vec!["commit a1b2c3d4e5f6"];
        let hits = find(&lines);
        assert!(hits.iter().any(|h| h.kind == Kind::Hash && h.text == "a1b2c3d4e5f6"));
    }

    #[test]
    fn test_hash_needs_digit_and_letter() {
        let lines = vec!["deadbeef 1234567"];
        let hits = find(&lines);
        assert!(hits.iter().all(|h| h.kind != Kind::Hash));
    }

    #[test]
    fn test_container() {
        let lines = vec!["a1b2c3d4e5f6   nginx   Up 2 hours"];
        let hits = find(&lines);
        assert!(hits.iter().any(|h| h.kind == Kind::Container && h.text == "a1b2c3d4e5f6"));
    }

    #[test]
    fn test_path_relative() {
        let lines = vec!["open src/main.rs now"];
        let hits = find(&lines);
        assert!(hits.iter().any(|h| h.kind == Kind::Path && h.text == "src/main.rs"));
    }

    #[test]
    fn test_path_with_line_col() {
        let lines = vec!["--> src/main.rs:12:5"];
        let hits = find(&lines);
        assert!(hits.iter().any(|h| h.kind == Kind::Path && h.text == "src/main.rs:12:5"));
    }

    #[test]
    fn test_path_git_status() {
        let lines = vec!["modified:   src/a.rs"];
        let hits = find(&lines);
        assert!(hits.iter().any(|h| h.kind == Kind::Path && h.text == "src/a.rs"));
    }

    #[test]
    fn test_path_not_date() {
        let lines = vec!["12/24/2026"];
        let hits = find(&lines);
        assert!(hits.iter().all(|h| h.kind != Kind::Path));
    }

    #[test]
    fn test_path_not_and_or() {
        let lines = vec!["and/or km/h"];
        let hits = find(&lines);
        assert!(hits.iter().all(|h| h.kind != Kind::Path));
    }

    #[test]
    fn test_path_lone_slash() {
        let lines = vec!["/ //"];
        let hits = find(&lines);
        assert!(hits.iter().all(|h| h.kind != Kind::Path));
    }

    #[test]
    fn test_quoted_with_space() {
        let lines = vec!["echo \"hello world\""];
        let hits = find(&lines);
        assert!(hits.iter().any(|h| h.kind == Kind::Quoted && h.text == "hello world"));
    }

    #[test]
    fn test_quoted_without_space_or_dash() {
        let lines = vec!["echo \"hello\""];
        let hits = find(&lines);
        assert!(hits.iter().all(|h| h.kind != Kind::Quoted));
    }

    #[test]
    fn test_number() {
        let lines = vec!["pid 12345"];
        let hits = find(&lines);
        assert!(hits.iter().any(|h| h.kind == Kind::Number && h.text == "12345"));
    }

    #[test]
    fn test_number_not_year() {
        let lines = vec!["2026 1999 2100"];
        let hits = find(&lines);
        assert!(hits.iter().all(|h| h.kind != Kind::Number));
    }

    #[test]
    fn test_number_not_size() {
        let lines = vec!["10240K 10240.5K"];
        let hits = find(&lines);
        assert!(hits.iter().all(|h| h.kind != Kind::Number));
    }

    #[test]
    fn test_number_not_time() {
        let lines = vec!["12:3456 3456:12"];
        let hits = find(&lines);
        assert!(hits.iter().all(|h| h.kind != Kind::Number));
    }

    #[test]
    fn test_overlap_url_wins() {
        let lines = vec!["https://example.com/a.rs"];
        let hits = find(&lines);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].kind, Kind::Url);
    }

    #[test]
    fn test_overlap_longer_wins() {
        let lines = vec!["\"https://x y\""];
        let hits = find(&lines);
        assert!(hits.iter().any(|h| h.kind == Kind::Quoted && h.text == "https://x y"));
    }

    #[test]
    fn test_labels_basic() {
        let hits = vec![
            Hit { row: 0, col: 0, cells: 3, text: "foo".into(), kind: Kind::Number },
            Hit { row: 1, col: 0, cells: 3, text: "bar".into(), kind: Kind::Number },
        ];
        let labs = labels(&hits);
        assert_eq!(labs, vec!["s".to_string(), "a".to_string()]);
    }

    #[test]
    fn test_labels_same_text() {
        let hits = vec![
            Hit { row: 0, col: 0, cells: 3, text: "foo".into(), kind: Kind::Number },
            Hit { row: 1, col: 0, cells: 3, text: "foo".into(), kind: Kind::Number },
        ];
        let labs = labels(&hits);
        assert_eq!(labs[0], labs[1]);
    }

    #[test]
    fn test_labels_more_than_26() {
        let mut hits = Vec::new();
        for i in 0..27 {
            hits.push(Hit {
                row: i,
                col: 0,
                cells: 3,
                text: format!("t{}", i),
                kind: Kind::Number,
            });
        }
        let labs = labels(&hits);
        assert_eq!(labs.len(), 27);
        // 25 one-letter labels and 2 two-letter labels.
        let one = labs.iter().filter(|l| l.len() == 1).count();
        let two = labs.iter().filter(|l| l.len() == 2).count();
        assert_eq!(one, 25);
        assert_eq!(two, 2);
        // Prefix free.
        for i in 0..labs.len() {
            for j in 0..labs.len() {
                if i != j {
                    assert!(!labs[j].starts_with(&labs[i]) || labs[i] == labs[j]);
                }
            }
        }
    }

    #[test]
    fn test_step_empty() {
        let labs = vec!["a".to_string(), "s".to_string()];
        assert_eq!(step(&labs, ""), Typed::Keep(vec![0, 1]));
    }

    #[test]
    fn test_step_done() {
        let labs = vec!["a".to_string(), "s".to_string()];
        assert_eq!(step(&labs, "a"), Typed::Done(0));
    }

    #[test]
    fn test_step_keep() {
        let labs = vec!["aa".to_string(), "as".to_string()];
        assert_eq!(step(&labs, "a"), Typed::Keep(vec![0, 1]));
    }

    #[test]
    fn test_step_none() {
        let labs = vec!["a".to_string()];
        assert_eq!(step(&labs, "z"), Typed::None);
    }

    #[test]
    fn test_step_same_label_twice() {
        let labs = vec!["a".to_string(), "a".to_string()];
        assert_eq!(step(&labs, "a"), Typed::Done(1));
    }

    #[test]
    fn test_wide_chars() {
        let lines = vec!["\u{65e5}\u{672c} https://example.com"];
        let hits = find(&lines);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].col, 5);
    }

    #[test]
    fn test_no_panic_arbitrary() {
        let lines = vec!["\u{0}\u{1}\u{2} \u{0301}\u{0302} \u{1F600}"];
        let _ = find(&lines);
    }

    #[test]
    fn test_max_hits() {
        let mut lines = Vec::new();
        for i in 0..250 {
            lines.push(format!("12345{}", i));
        }
        let refs: Vec<&str> = lines.iter().map(|s| s.as_str()).collect();
        let hits = find(&refs);
        assert_eq!(hits.len(), 200);
        assert_eq!(hits[0].row, 50);
    }

    /// Any text may be on the screen: nothing of it may stop the program.
    #[test]
    fn random_text_never_panics() {
        let bits = [
            "a", "7", "12", " ", "  ", "/", "~", ".", ":", "@", "-", "\"", "'", "(", ")", "[", "]", "http://", "https://", "a.rs", "e4f1a2b", "\u{e9}",
            "\u{0ba4}\u{0bae}\u{0bbf}", "\u{1f600}", "\u{20ac}", "e\u{301}", "192.0.2.7", "8080", "2026-12-22", "&", "&#", ";", "<", ">", "<b>", "</b>",
            "<font color=\"#ff0000\">", "</font>", "&amp;", "&#8364;", "\n",
        ];
        let mut x: u64 = 88172645463325252;
        let mut next = |n: usize| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x % n as u64) as usize
        };
        for _ in 0..20_000 {
            let len = next(40);
            let s: String = (0..len).map(|_| bits[next(bits.len())]).collect();
            let lines: Vec<&str> = s.split('\n').collect();
            let hits = super::find(&lines);
            assert_eq!(super::labels(&hits).len(), hits.len());
        }
    }
}
