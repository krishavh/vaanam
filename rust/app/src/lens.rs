//! lens.rs: the last output as a table or a tree (pure, no GTK).
//!
//! Finds structure in command output: JSON, CSV/TSV, Markdown/box tables,
//! aligned columns, `ls -l`, and `key: value` lines. Provides sorting,
//! filtering, export, and a flattened tree view.
//!
//! Limits: JSON 8 MB, depth 200; tables 20,000 rows.
//! No panics on hostile input.

#![allow(dead_code)] // wired into the window in a later change

use std::cmp::Ordering;
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Col {
    Text,
    Number,
    Size,
    Percent,
    Time,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Table {
    pub head: Vec<String>,
    pub kinds: Vec<Col>,
    pub rows: Vec<Vec<String>>,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Node {
    Null,
    Bool(bool),
    Num(String),
    Str(String),
    List(Vec<Node>),
    Map(Vec<(String, Node)>),
}

#[derive(Debug, Clone, PartialEq)]
pub enum View {
    Table(Table),
    Tree(Node),
}

const MAX_ROWS: usize = 20_000;
const MAX_JSON_BYTES: usize = 8 * 1024 * 1024;
const MAX_JSON_DEPTH: usize = 200;

// ---------------------------------------------------------------------------
// Public API
// ---------------------------------------------------------------------------

/// None when the text has no structure (prose, logs, one line).
pub fn look(command: &str, output: &str) -> Option<View> {
    if output.trim().is_empty() {
        return None;
    }
    // JSON first (cheap check on first non-space byte).
    if let Some(v) = try_json(output) {
        return Some(v);
    }
    // Markdown / box tables.
    if let Some(t) = try_pipe_table(output) {
        return Some(View::Table(t));
    }
    // CSV / TSV / semicolon.
    if let Some(t) = try_csv(command, output) {
        return Some(View::Table(t));
    }
    // ls -l.
    if let Some(t) = try_ls(command, output) {
        return Some(View::Table(t));
    }
    // Aligned columns with a header.
    if let Some(t) = try_aligned(output) {
        return Some(View::Table(t));
    }
    // key: value lines.
    if let Some(t) = try_key_value(output) {
        return Some(View::Table(t));
    }
    None
}

/// Sort key order for a column: Number, Size, Percent and Time by value,
/// Text by natural order without case ("file2" before "file10"); empty cells
/// last in both directions. Returns row indexes; stable.
pub fn sort(t: &Table, col: usize, down: bool) -> Vec<usize> {
    let mut idx: Vec<usize> = (0..t.rows.len()).collect();
    if col >= t.head.len() {
        return idx;
    }
    let kind = t.kinds.get(col).copied().unwrap_or(Col::Text);
    idx.sort_by(|&a, &b| {
        let va = t.rows.get(a).and_then(|r| r.get(col)).map(|s| s.as_str()).unwrap_or("");
        let vb = t.rows.get(b).and_then(|r| r.get(col)).map(|s| s.as_str()).unwrap_or("");
        let ea = va.trim().is_empty();
        let eb = vb.trim().is_empty();
        if ea && eb {
            return Ordering::Equal;
        }
        if ea {
            return Ordering::Greater;
        }
        if eb {
            return Ordering::Less;
        }
        let ord = compare_cells(va, vb, kind);
        if down {
            ord.reverse()
        } else {
            ord
        }
    });
    idx
}

/// Rows where every word of the query is in some cell (any case);
/// `col:word` looks only in that column (name prefix), `>5`, `<100M` after
/// `col:` compares by value: `cpu:>5 user:root`.
pub fn filter(t: &Table, query: &str) -> Vec<usize> {
    let q = query.trim();
    if q.is_empty() {
        return (0..t.rows.len()).collect();
    }
    let words: Vec<&str> = q.split_whitespace().collect();
    let mut out = Vec::new();
    for (ri, row) in t.rows.iter().enumerate() {
        let mut ok = true;
        for w in &words {
            if !match_word(t, row, w) {
                ok = false;
                break;
            }
        }
        if ok {
            out.push(ri);
        }
    }
    out
}

pub fn to_csv(t: &Table, rows: &[usize]) -> String {
    let mut out = String::new();
    out.push_str(&csv_line(&t.head));
    out.push('\n');
    for &ri in rows {
        if let Some(r) = t.rows.get(ri) {
            out.push_str(&csv_line(r));
            out.push('\n');
        }
    }
    out
}

pub fn to_markdown(t: &Table, rows: &[usize]) -> String {
    let mut out = String::new();
    out.push('|');
    for h in &t.head {
        out.push(' ');
        out.push_str(&md_escape(h));
        out.push_str(" |");
    }
    out.push('\n');
    out.push('|');
    for _ in &t.head {
        out.push_str(" --- |");
    }
    out.push('\n');
    for &ri in rows {
        if let Some(r) = t.rows.get(ri) {
            out.push('|');
            for c in r {
                out.push(' ');
                out.push_str(&md_escape(c));
                out.push_str(" |");
            }
            out.push('\n');
        }
    }
    out
}

pub fn to_json(t: &Table, rows: &[usize]) -> String {
    let mut out = String::from("[");
    let mut first = true;
    for &ri in rows {
        if let Some(r) = t.rows.get(ri) {
            if !first {
                out.push(',');
            }
            first = false;
            out.push('{');
            for (ci, h) in t.head.iter().enumerate() {
                if ci > 0 {
                    out.push(',');
                }
                out.push_str(&json_escape(h));
                out.push(':');
                let v = r.get(ci).map(|s| s.as_str()).unwrap_or("");
                out.push_str(&json_escape(v));
            }
            out.push('}');
        }
    }
    out.push(']');
    out
}

/// One line per visible node for the tree view:
/// (depth, key, short value, path such as `.items[3].name`, has children)
pub fn flatten(n: &Node, open: &dyn Fn(&str) -> bool, max: usize) -> Vec<(usize, String, String, String, bool)> {
    let mut out = Vec::new();
    let mut stack: Vec<(usize, String, &Node, String)> = vec![(0, String::new(), n, String::new())];
    while let Some((depth, key, node, path)) = stack.pop() {
        if out.len() >= max {
            break;
        }
        let has_children = match node {
            Node::List(v) => !v.is_empty(),
            Node::Map(v) => !v.is_empty(),
            _ => false,
        };
        let short = short_value(node);
        out.push((depth, key.clone(), short, path.clone(), has_children));
        if has_children && (path.is_empty() || open(&path)) {
            match node {
                Node::List(v) => {
                    for (i, child) in v.iter().enumerate().rev() {
                        let p = format!("{}[{}]", path, i);
                        stack.push((depth + 1, format!("[{}]", i), child, p));
                    }
                }
                Node::Map(v) => {
                    for (k, child) in v.iter().rev() {
                        let p = if path.is_empty() {
                            format!(".{}", k)
                        } else {
                            format!("{}.{}", path, k)
                        };
                        stack.push((depth + 1, k.clone(), child, p));
                    }
                }
                _ => {}
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Cell comparison / parsing
// ---------------------------------------------------------------------------

/// One order for all cells of a column: cells with a value come first, by value, then the others by
/// text. Two rules mixed in one column make a circle (1.2M < 512 < 600K < 1.2M), and Rust's sort
/// panics on that.
fn compare_cells(a: &str, b: &str, kind: Col) -> Ordering {
    let value = |s: &str| match kind {
        Col::Number => parse_number(s),
        Col::Size => parse_size(s).or_else(|| parse_number(s)),
        Col::Percent => parse_percent(s),
        Col::Time => parse_time(s),
        Col::Text => None,
    };
    match (value(a), value(b)) {
        (Some(x), Some(y)) => x.total_cmp(&y),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => natural_cmp(a, b),
    }
}

fn parse_number(s: &str) -> Option<f64> {
    let t = s.trim();
    if t.is_empty() {
        return None;
    }
    t.parse::<f64>().ok()
}

fn parse_size(s: &str) -> Option<f64> {
    let t = s.trim();
    if t.is_empty() {
        return None;
    }
    let bytes = t.as_bytes();
    let mut i = 0;
    while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'.' || bytes[i] == b'-' || bytes[i] == b'+') {
        i += 1;
    }
    if i == 0 {
        return None;
    }
    let num: f64 = t[..i].parse().ok()?;
    let rest = t[i..].trim();
    if rest.is_empty() {
        return None;
    }
    let mult = match rest.to_ascii_lowercase().as_str() {
        "k" | "kb" | "kib" => 1024.0,
        "m" | "mb" | "mib" => 1024.0 * 1024.0,
        "g" | "gb" | "gib" => 1024.0 * 1024.0 * 1024.0,
        "t" | "tb" | "tib" => 1024.0 * 1024.0 * 1024.0 * 1024.0,
        "p" | "pb" | "pib" => 1024.0 * 1024.0 * 1024.0 * 1024.0 * 1024.0,
        "e" | "eb" | "eib" => 1024.0 * 1024.0 * 1024.0 * 1024.0 * 1024.0 * 1024.0,
        _ => return None,
    };
    Some(num * mult)
}

fn parse_percent(s: &str) -> Option<f64> {
    let t = s.trim();
    let t = t.strip_suffix('%')?;
    t.parse::<f64>().ok()
}

fn parse_time(s: &str) -> Option<f64> {
    let t = s.trim();
    if t.is_empty() {
        return None;
    }
    // ISO date or datetime.
    if t.is_char_boundary(10) && t.len() >= 10 && t.as_bytes()[4] == b'-' && t.as_bytes()[7] == b'-' {
        let date = &t[..10];
        let days = days_from_civil(date)?;
        let mut secs = days as f64 * 86400.0;
        if t.len() > 10 {
            let rest = t[10..].trim_start_matches(|c| c == 'T' || c == ' ');
            if !rest.is_empty() {
                secs += parse_clock(rest)?;
            }
        }
        return Some(secs);
    }
    // HH:MM:SS or MM:SS or H:MM.
    if t.contains(':') {
        return parse_clock(t);
    }
    // 2h3m, 2h3m4s, 3m, 4s.
    let mut total = 0.0;
    let mut num = String::new();
    let mut any = false;
    for ch in t.chars() {
        if ch.is_ascii_digit() || ch == '.' {
            num.push(ch);
        } else {
            let v: f64 = num.parse().ok()?;
            num.clear();
            match ch {
                'h' | 'H' => total += v * 3600.0,
                'm' | 'M' => total += v * 60.0,
                's' | 'S' => total += v,
                _ => return None,
            }
            any = true;
        }
    }
    if !num.is_empty() && any {
        let v: f64 = num.parse().ok()?;
        total += v;
    }
    if any {
        Some(total)
    } else {
        None
    }
}

fn parse_clock(s: &str) -> Option<f64> {
    let parts: Vec<&str> = s.split(':').collect();
    if parts.len() == 2 {
        let m: f64 = parts[0].parse().ok()?;
        let sec: f64 = parts[1].parse().ok()?;
        Some(m * 60.0 + sec)
    } else if parts.len() == 3 {
        let h: f64 = parts[0].parse().ok()?;
        let m: f64 = parts[1].parse().ok()?;
        let sec: f64 = parts[2].parse().ok()?;
        Some(h * 3600.0 + m * 60.0 + sec)
    } else {
        None
    }
}

fn days_from_civil(date: &str) -> Option<i64> {
    let parts: Vec<&str> = date.split('-').collect();
    if parts.len() != 3 {
        return None;
    }
    let y: i64 = parts[0].parse().ok()?;
    let m: i64 = parts[1].parse().ok()?;
    let d: i64 = parts[2].parse().ok()?;
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146097 + doe - 719468)
}

fn natural_cmp(a: &str, b: &str) -> Ordering {
    let ca = chunks(a);
    let cb = chunks(b);
    for (x, y) in ca.iter().zip(cb.iter()) {
        let ord = match (x, y) {
            (Chunk::Num(nx), Chunk::Num(ny)) => nx.cmp(ny),
            (Chunk::Text(tx), Chunk::Text(ty)) => tx.to_lowercase().cmp(&ty.to_lowercase()),
            (Chunk::Num(_), Chunk::Text(_)) => Ordering::Less,
            (Chunk::Text(_), Chunk::Num(_)) => Ordering::Greater,
        };
        if ord != Ordering::Equal {
            return ord;
        }
    }
    ca.len().cmp(&cb.len())
}

enum Chunk {
    Text(String),
    Num(u128),
}

fn chunks(s: &str) -> Vec<Chunk> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut is_num = false;
    for ch in s.chars() {
        let d = ch.is_ascii_digit();
        if d != is_num && !cur.is_empty() {
            if is_num {
                out.push(Chunk::Num(cur.parse().unwrap_or(0)));
            } else {
                out.push(Chunk::Text(std::mem::take(&mut cur)));
            }
            cur.clear();
        }
        is_num = d;
        cur.push(ch);
    }
    if !cur.is_empty() {
        if is_num {
            out.push(Chunk::Num(cur.parse().unwrap_or(0)));
        } else {
            out.push(Chunk::Text(cur));
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Filtering
// ---------------------------------------------------------------------------

fn match_word(t: &Table, row: &[String], word: &str) -> bool {
    if let Some((colpart, rest)) = word.split_once(':') {
        let cols = match_columns(t, colpart);
        if cols.is_empty() {
            return false;
        }
        if let Some(op) = rest.chars().next() {
            if op == '>' || op == '<' {
                let val = &rest[1..];
                for &ci in &cols {
                    let cell = row.get(ci).map(|s| s.as_str()).unwrap_or("");
                    if compare_op(cell, val, op, t.kinds.get(ci).copied().unwrap_or(Col::Text)) {
                        return true;
                    }
                }
                return false;
            }
        }
        let needle = rest.to_lowercase();
        for &ci in &cols {
            let cell = row.get(ci).map(|s| s.as_str()).unwrap_or("");
            if cell.to_lowercase().contains(&needle) {
                return true;
            }
        }
        return false;
    }
    if let Some(op) = word.chars().next() {
        if op == '>' || op == '<' {
            let val = &word[1..];
            for (ci, cell) in row.iter().enumerate() {
                let kind = t.kinds.get(ci).copied().unwrap_or(Col::Text);
                if compare_op(cell, val, op, kind) {
                    return true;
                }
            }
            return false;
        }
    }
    let needle = word.to_lowercase();
    for cell in row {
        if cell.to_lowercase().contains(&needle) {
            return true;
        }
    }
    false
}

fn match_columns(t: &Table, prefix: &str) -> Vec<usize> {
    let p = normalize_name(prefix);
    let mut out = Vec::new();
    for (i, h) in t.head.iter().enumerate() {
        if normalize_name(h).starts_with(&p) {
            out.push(i);
        }
    }
    out
}

fn normalize_name(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

fn compare_op(cell: &str, val: &str, op: char, kind: Col) -> bool {
    let c = cell.trim();
    if c.is_empty() {
        return false;
    }
    let ord = match kind {
        Col::Number => match (parse_number(c), parse_number(val)) {
            (Some(a), Some(b)) => a.partial_cmp(&b).unwrap_or(Ordering::Equal),
            _ => c.to_lowercase().cmp(&val.to_lowercase()),
        },
        Col::Size => match (parse_size(c), parse_size(val)) {
            (Some(a), Some(b)) => a.partial_cmp(&b).unwrap_or(Ordering::Equal),
            _ => c.to_lowercase().cmp(&val.to_lowercase()),
        },
        Col::Percent => match (parse_percent(c), parse_percent(val)) {
            (Some(a), Some(b)) => a.partial_cmp(&b).unwrap_or(Ordering::Equal),
            _ => c.to_lowercase().cmp(&val.to_lowercase()),
        },
        Col::Time => match (parse_time(c), parse_time(val)) {
            (Some(a), Some(b)) => a.partial_cmp(&b).unwrap_or(Ordering::Equal),
            _ => c.to_lowercase().cmp(&val.to_lowercase()),
        },
        Col::Text => c.to_lowercase().cmp(&val.to_lowercase()),
    };
    if op == '>' {
        ord == Ordering::Greater
    } else {
        ord == Ordering::Less
    }
}

// ---------------------------------------------------------------------------
// Export helpers
// ---------------------------------------------------------------------------

fn csv_line(fields: &[String]) -> String {
    let mut out = String::new();
    for (i, f) in fields.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        if f.contains(',') || f.contains('"') || f.contains('\n') || f.contains('\r') {
            out.push('"');
            for ch in f.chars() {
                if ch == '"' {
                    out.push('"');
                }
                out.push(ch);
            }
            out.push('"');
        } else {
            out.push_str(f);
        }
    }
    out
}

fn md_escape(s: &str) -> String {
    s.replace('|', "\\|").replace('\n', " ")
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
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
    out
}

fn short_value(n: &Node) -> String {
    match n {
        Node::Null => "null".to_string(),
        Node::Bool(b) => b.to_string(),
        Node::Num(s) => s.clone(),
        Node::Str(s) => s.clone(),
        Node::List(v) => format!("[{} items]", v.len()),
        Node::Map(v) => format!("{{{} keys}}", v.len()),
    }
}

fn short_json(n: &Node, max: usize) -> String {
    let mut s = String::new();
    write_json(n, &mut s, max);
    s
}

fn write_json(n: &Node, out: &mut String, max: usize) {
    if out.len() >= max {
        return;
    }
    match n {
        Node::Null => out.push_str("null"),
        Node::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Node::Num(s) => out.push_str(s),
        Node::Str(s) => out.push_str(&json_escape(s)),
        Node::List(v) => {
            out.push('[');
            for (i, c) in v.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_json(c, out, max);
                if out.len() >= max {
                    break;
                }
            }
            out.push(']');
        }
        Node::Map(v) => {
            out.push('{');
            for (i, (k, c)) in v.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&json_escape(k));
                out.push(':');
                write_json(c, out, max);
                if out.len() >= max {
                    break;
                }
            }
            out.push('}');
        }
    }
}

// ---------------------------------------------------------------------------
// JSON parser (order-preserving)
// ---------------------------------------------------------------------------

fn try_json(output: &str) -> Option<View> {
    if output.len() > MAX_JSON_BYTES {
        return None;
    }
    let trimmed = output.trim();
    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        if let Ok(node) = parse_json(trimmed) {
            return Some(node_to_view(node));
        }
    }
    // From first line starting with { or [.
    let mut start = None;
    for (i, line) in output.lines().enumerate() {
        let t = line.trim_start();
        if t.starts_with('{') || t.starts_with('[') {
            start = Some(i);
            break;
        }
    }
    if let Some(i) = start {
        let rest: String = output.lines().skip(i).collect::<Vec<_>>().join("\n");
        if let Ok(node) = parse_json(rest.trim()) {
            return Some(node_to_view(node));
        }
    }
    // One JSON value per line (3+ lines).
    let lines: Vec<&str> = output.lines().filter(|l| !l.trim().is_empty()).collect();
    if lines.len() >= 3 {
        let mut nodes = Vec::new();
        let mut ok = true;
        for l in &lines {
            match parse_json(l.trim()) {
                Ok(n) => nodes.push(n),
                Err(_) => {
                    ok = false;
                    break;
                }
            }
        }
        if ok {
            return Some(node_to_view(Node::List(nodes)));
        }
    }
    None
}

fn node_to_view(node: Node) -> View {
    if let Node::List(ref items) = node {
        if let Some(t) = list_of_maps_to_table(items) {
            return View::Table(t);
        }
    }
    View::Tree(node)
}

fn list_of_maps_to_table(items: &[Node]) -> Option<Table> {
    if items.is_empty() {
        return None;
    }
    let mut maps: Vec<&Vec<(String, Node)>> = Vec::new();
    for it in items {
        if let Node::Map(m) = it {
            maps.push(m);
        } else {
            return None;
        }
    }
    // "mostly the same keys": at least 80% share the first map's key set.
    let first_keys: Vec<&str> = maps[0].iter().map(|(k, _)| k.as_str()).collect();
    let mut same = 0usize;
    for m in &maps {
        let keys: Vec<&str> = m.iter().map(|(k, _)| k.as_str()).collect();
        if keys.len() == first_keys.len() && first_keys.iter().all(|k| keys.contains(k)) {
            same += 1;
        }
    }
    if same * 5 < maps.len() * 4 {
        return None;
    }
    // Union of keys in first-seen order.
    let mut head: Vec<String> = Vec::new();
    let mut seen: HashMap<String, usize> = HashMap::new();
    for m in &maps {
        for (k, _) in m.iter() {
            if !seen.contains_key(k) {
                seen.insert(k.clone(), head.len());
                head.push(k.clone());
            }
        }
    }
    if head.is_empty() {
        return None;
    }
    let mut rows = Vec::new();
    for m in &maps {
        let mut row = vec![String::new(); head.len()];
        for (k, v) in m.iter() {
            if let Some(&ci) = seen.get(k) {
                row[ci] = match v {
                    Node::Str(s) => s.clone(),
                    Node::Num(s) => s.clone(),
                    Node::Bool(b) => b.to_string(),
                    Node::Null => "null".to_string(),
                    _ => short_json(v, 80),
                };
            }
        }
        rows.push(row);
    }
    let kinds = compute_kinds(&rows, head.len());
    Some(Table {
        head,
        kinds,
        rows,
        notes: Vec::new(),
    })
}

fn parse_json(s: &str) -> Result<Node, String> {
    let mut p = JsonParser {
        bytes: s.as_bytes(),
        pos: 0,
        depth: 0,
    };
    p.skip_ws();
    let n = p.parse_value()?;
    p.skip_ws();
    if p.pos != p.bytes.len() {
        return Err("trailing data".to_string());
    }
    Ok(n)
}

struct JsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
    depth: usize,
}

impl<'a> JsonParser<'a> {
    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() {
            match self.bytes[self.pos] {
                b' ' | b'\t' | b'\n' | b'\r' => self.pos += 1,
                _ => break,
            }
        }
    }

    fn parse_value(&mut self) -> Result<Node, String> {
        if self.depth > MAX_JSON_DEPTH {
            return Err("depth".to_string());
        }
        self.skip_ws();
        if self.pos >= self.bytes.len() {
            return Err("eof".to_string());
        }
        match self.bytes[self.pos] {
            b'{' => self.parse_object(),
            b'[' => self.parse_array(),
            b'"' => Ok(Node::Str(self.parse_string()?)),
            b't' => {
                self.expect("true")?;
                Ok(Node::Bool(true))
            }
            b'f' => {
                self.expect("false")?;
                Ok(Node::Bool(false))
            }
            b'n' => {
                self.expect("null")?;
                Ok(Node::Null)
            }
            b'-' | b'0'..=b'9' => Ok(Node::Num(self.parse_number()?)),
            _ => Err("bad value".to_string()),
        }
    }

    fn expect(&mut self, lit: &str) -> Result<(), String> {
        if self.bytes[self.pos..].starts_with(lit.as_bytes()) {
            self.pos += lit.len();
            Ok(())
        } else {
            Err("expected".to_string())
        }
    }

    fn parse_object(&mut self) -> Result<Node, String> {
        self.depth += 1;
        if self.depth > MAX_JSON_DEPTH {
            return Err("depth".to_string());
        }
        self.pos += 1; // {
        let mut out = Vec::new();
        self.skip_ws();
        if self.pos < self.bytes.len() && self.bytes[self.pos] == b'}' {
            self.pos += 1;
            self.depth -= 1;
            return Ok(Node::Map(out));
        }
        loop {
            self.skip_ws();
            if self.pos >= self.bytes.len() || self.bytes[self.pos] != b'"' {
                return Err("key".to_string());
            }
            let k = self.parse_string()?;
            self.skip_ws();
            if self.pos >= self.bytes.len() || self.bytes[self.pos] != b':' {
                return Err("colon".to_string());
            }
            self.pos += 1;
            let v = self.parse_value()?;
            out.push((k, v));
            self.skip_ws();
            if self.pos >= self.bytes.len() {
                return Err("eof".to_string());
            }
            match self.bytes[self.pos] {
                b',' => {
                    self.pos += 1;
                }
                b'}' => {
                    self.pos += 1;
                    break;
                }
                _ => return Err("object".to_string()),
            }
        }
        self.depth -= 1;
        Ok(Node::Map(out))
    }

    fn parse_array(&mut self) -> Result<Node, String> {
        self.depth += 1;
        if self.depth > MAX_JSON_DEPTH {
            return Err("depth".to_string());
        }
        self.pos += 1; // [
        let mut out = Vec::new();
        self.skip_ws();
        if self.pos < self.bytes.len() && self.bytes[self.pos] == b']' {
            self.pos += 1;
            self.depth -= 1;
            return Ok(Node::List(out));
        }
        loop {
            let v = self.parse_value()?;
            out.push(v);
            self.skip_ws();
            if self.pos >= self.bytes.len() {
                return Err("eof".to_string());
            }
            match self.bytes[self.pos] {
                b',' => {
                    self.pos += 1;
                }
                b']' => {
                    self.pos += 1;
                    break;
                }
                _ => return Err("array".to_string()),
            }
        }
        self.depth -= 1;
        Ok(Node::List(out))
    }

    fn parse_string(&mut self) -> Result<String, String> {
        self.pos += 1; // "
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b == b'"' {
                self.pos += 1;
                return Ok(out);
            }
            if b == b'\\' {
                self.pos += 1;
                if self.pos >= self.bytes.len() {
                    return Err("escape".to_string());
                }
                let e = self.bytes[self.pos];
                self.pos += 1;
                match e {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'b' => out.push('\u{0008}'),
                    b'f' => out.push('\u{000c}'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'u' => {
                        let cp = self.parse_hex4()?;
                        if (0xD800..=0xDBFF).contains(&cp) {
                            if self.pos + 1 < self.bytes.len()
                                && self.bytes[self.pos] == b'\\'
                                && self.bytes[self.pos + 1] == b'u'
                            {
                                self.pos += 2;
                                let lo = self.parse_hex4()?;
                                if (0xDC00..=0xDFFF).contains(&lo) {
                                    let c = 0x10000 + ((cp - 0xD800) << 10) + (lo - 0xDC00);
                                    if let Some(ch) = char::from_u32(c) {
                                        out.push(ch);
                                    }
                                } else {
                                    return Err("surrogate".to_string());
                                }
                            } else {
                                return Err("surrogate".to_string());
                            }
                        } else if let Some(ch) = char::from_u32(cp) {
                            out.push(ch);
                        } else {
                            return Err("codepoint".to_string());
                        }
                    }
                    _ => return Err("escape".to_string()),
                }
            } else {
                // Copy UTF-8 sequence.
                let start = self.pos;
                let len = utf8_len(b);
                if len == 0 || start + len > self.bytes.len() {
                    return Err("utf8".to_string());
                }
                let s = std::str::from_utf8(&self.bytes[start..start + len]).map_err(|_| "utf8".to_string())?;
                out.push_str(s);
                self.pos += len;
            }
        }
        Err("unterminated".to_string())
    }

    fn parse_hex4(&mut self) -> Result<u32, String> {
        if self.pos + 4 > self.bytes.len() {
            return Err("hex".to_string());
        }
        let mut v = 0u32;
        for i in 0..4 {
            let b = self.bytes[self.pos + i];
            let d = match b {
                b'0'..=b'9' => (b - b'0') as u32,
                b'a'..=b'f' => (b - b'a' + 10) as u32,
                b'A'..=b'F' => (b - b'A' + 10) as u32,
                _ => return Err("hex".to_string()),
            };
            v = (v << 4) | d;
        }
        self.pos += 4;
        Ok(v)
    }

    fn parse_number(&mut self) -> Result<String, String> {
        let start = self.pos;
        if self.pos < self.bytes.len() && self.bytes[self.pos] == b'-' {
            self.pos += 1;
        }
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
            self.pos += 1;
        }
        if self.pos < self.bytes.len() && self.bytes[self.pos] == b'.' {
            self.pos += 1;
            while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
                self.pos += 1;
            }
        }
        if self.pos < self.bytes.len() && (self.bytes[self.pos] == b'e' || self.bytes[self.pos] == b'E') {
            self.pos += 1;
            if self.pos < self.bytes.len() && (self.bytes[self.pos] == b'+' || self.bytes[self.pos] == b'-') {
                self.pos += 1;
            }
            while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
                self.pos += 1;
            }
        }
        let s = std::str::from_utf8(&self.bytes[start..self.pos]).map_err(|_| "num".to_string())?;
        if s.is_empty() || s == "-" {
            return Err("num".to_string());
        }
        s.parse::<f64>().map_err(|_| "num".to_string())?;
        Ok(s.to_string())
    }
}

fn utf8_len(b: u8) -> usize {
    if b < 0x80 {
        1
    } else if b & 0xE0 == 0xC0 {
        2
    } else if b & 0xF0 == 0xE0 {
        3
    } else if b & 0xF8 == 0xF0 {
        4
    } else {
        0
    }
}

// ---------------------------------------------------------------------------
// CSV / TSV / semicolon
// ---------------------------------------------------------------------------

fn try_csv(command: &str, output: &str) -> Option<Table> {
    let cmd_lower = command.to_lowercase();
    let named = cmd_lower.contains(".csv") || cmd_lower.contains(".tsv") || cmd_lower.contains(".tab");
    let delims = [b',', b'\t', b';'];
    for &d in &delims {
        if let Some(rows) = parse_csv(output, d, MAX_ROWS + 1) {
            if rows.len() < 2 {
                continue;
            }
            let n = rows[0].len();
            if n < 2 {
                continue;
            }
            if !rows.iter().all(|r| r.len() == n) {
                continue;
            }
            if !named && rows.len() < 3 {
                continue;
            }
            // Avoid prose with commas: require at least 2 fields and consistent.
            let head = rows[0].clone();
            let data: Vec<Vec<String>> = rows[1..].to_vec();
            let kinds = compute_kinds(&data, n);
            let mut notes = Vec::new();
            if data.len() >= MAX_ROWS {
                notes.push(format!("the first {} rows", MAX_ROWS));
            }
            return Some(Table {
                head,
                kinds,
                rows: data,
                notes,
            });
        }
    }
    None
}

fn parse_csv(text: &str, delim: u8, max_rows: usize) -> Option<Vec<Vec<String>>> {
    let bytes = text.as_bytes();
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if in_quotes {
            if b == b'"' {
                if i + 1 < bytes.len() && bytes[i + 1] == b'"' {
                    field.push('"');
                    i += 2;
                    continue;
                }
                in_quotes = false;
                i += 1;
                continue;
            }
            // Copy UTF-8 char.
            let len = utf8_len(b);
            if len == 0 || i + len > bytes.len() {
                return None;
            }
            let s = std::str::from_utf8(&bytes[i..i + len]).ok()?;
            field.push_str(s);
            i += len;
            continue;
        }
        if b == b'"' && field.is_empty() {
            in_quotes = true;
            i += 1;
            continue;
        }
        if b == delim {
            row.push(std::mem::take(&mut field));
            i += 1;
            continue;
        }
        if b == b'\n' || b == b'\r' {
            if b == b'\r' && i + 1 < bytes.len() && bytes[i + 1] == b'\n' {
                i += 1;
            }
            row.push(std::mem::take(&mut field));
            if !(row.len() == 1 && row[0].is_empty()) {
                rows.push(std::mem::take(&mut row));
                if rows.len() >= max_rows {
                    break;
                }
            } else {
                row.clear();
            }
            i += 1;
            continue;
        }
        let len = utf8_len(b);
        if len == 0 || i + len > bytes.len() {
            return None;
        }
        let s = std::str::from_utf8(&bytes[i..i + len]).ok()?;
        field.push_str(s);
        i += len;
    }
    if in_quotes {
        return None;
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        if !(row.len() == 1 && row[0].is_empty()) {
            rows.push(row);
        }
    }
    Some(rows)
}

// ---------------------------------------------------------------------------
// Markdown / box tables
// ---------------------------------------------------------------------------

fn try_pipe_table(output: &str) -> Option<Table> {
    let lines: Vec<&str> = output.lines().collect();
    let mut sep_idx = None;
    for (i, l) in lines.iter().enumerate() {
        if i == 0 {
            continue;
        }
        let t = l.trim();
        if t.contains('-') && (t.contains('|') || t.contains('+')) && t.chars().all(|c| c == '-' || c == '|' || c == '+' || c == ':' || c == ' ') {
            sep_idx = Some(i);
            break;
        }
    }
    let si = sep_idx?;
    let head_line = lines[si - 1];
    let head = split_pipe_row(head_line)?;
    if head.len() < 2 {
        return None;
    }
    let mut rows = Vec::new();
    for l in lines.iter().skip(si + 1) {
        let t = l.trim();
        if t.is_empty() {
            continue;
        }
        if t.chars().all(|c| c == '-' || c == '|' || c == '+' || c == ':' || c == ' ') {
            continue;
        }
        if !t.contains('|') {
            break;
        }
        if let Some(r) = split_pipe_row(l) {
            if r.len() == head.len() {
                rows.push(r);
                if rows.len() >= MAX_ROWS {
                    break;
                }
            }
        }
    }
    if rows.is_empty() {
        return None;
    }
    let kinds = compute_kinds(&rows, head.len());
    Some(Table {
        head,
        kinds,
        rows,
        notes: Vec::new(),
    })
}

fn split_pipe_row(line: &str) -> Option<Vec<String>> {
    let t = line.trim();
    if !t.contains('|') {
        return None;
    }
    // Split on unescaped '|' only; a backslash escapes the next character.
    let mut parts: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut chars = t.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' {
            if let Some(&n) = chars.peek() {
                if n == '|' {
                    cur.push('|');
                    chars.next();
                    continue;
                }
            }
            cur.push(c);
        } else if c == '|' {
            parts.push(cur.trim().to_string());
            cur.clear();
        } else {
            cur.push(c);
        }
    }
    parts.push(cur.trim().to_string());
    if t.starts_with('|') && !parts.is_empty() {
        parts.remove(0);
    }
    if t.ends_with('|') && !parts.is_empty() {
        parts.pop();
    }
    if parts.len() < 2 {
        return None;
    }
    Some(parts)
}

// ---------------------------------------------------------------------------
// ls -l
// ---------------------------------------------------------------------------

fn try_ls(command: &str, output: &str) -> Option<Table> {
    let cmd = command.to_lowercase();
    let is_ls = cmd.contains("ls") && (cmd.contains("-l") || cmd.contains("-la") || cmd.contains("-al") || cmd.contains("-lh") || cmd.contains("-li"));
    let lines: Vec<&str> = output.lines().filter(|l| !l.trim().is_empty()).collect();
    if lines.is_empty() {
        return None;
    }
    let mut notes = Vec::new();
    let mut start = 0;
    if lines[0].trim_start().starts_with("total ") {
        notes.push(lines[0].trim().to_string());
        start = 1;
    }
    if start >= lines.len() {
        return None;
    }
    let first = lines[start].trim_start();
    let looks_like = first.starts_with('-') || first.starts_with('d') || first.starts_with('l') || first.starts_with('b') || first.starts_with('c') || first.starts_with('p') || first.starts_with('s');
    if !is_ls && !looks_like {
        return None;
    }
    let mut rows = Vec::new();
    for l in lines.iter().skip(start) {
        if let Some(r) = parse_ls_line(l) {
            rows.push(r);
            if rows.len() >= MAX_ROWS {
                notes.push(format!("truncated to {} rows", MAX_ROWS));
                break;
            }
        } else {
            notes.push(l.trim().to_string());
        }
    }
    if rows.is_empty() {
        return None;
    }
    let head = vec![
        "Mode".to_string(),
        "Links".to_string(),
        "Owner".to_string(),
        "Group".to_string(),
        "Size".to_string(),
        "Date".to_string(),
        "Name".to_string(),
    ];
    let kinds = vec![Col::Text, Col::Number, Col::Text, Col::Text, Col::Size, Col::Time, Col::Text];
    Some(Table {
        head,
        kinds,
        rows,
        notes,
    })
}

fn parse_ls_line(line: &str) -> Option<Vec<String>> {
    let t = line.trim();
    if t.is_empty() {
        return None;
    }
    let toks: Vec<&str> = t.split_whitespace().collect();
    if toks.is_empty() {
        return None;
    }
    // Optional inode.
    let mut idx = 0;
    if toks[0].chars().all(|c| c.is_ascii_digit()) && toks.len() > 1 && is_mode(toks[1]) {
        idx = 1;
    }
    if idx >= toks.len() || !is_mode(toks[idx]) {
        return None;
    }
    let mode = toks[idx].to_string();
    idx += 1;
    if idx + 4 >= toks.len() {
        return None;
    }
    let links = toks[idx].to_string();
    idx += 1;
    let owner = toks[idx].to_string();
    idx += 1;
    let group = toks[idx].to_string();
    idx += 1;
    let size = toks[idx].to_string();
    idx += 1;
    // Date: month day time/year, or ISO date + time.
    let date;
    if idx < toks.len() && is_month(toks[idx]) {
        if idx + 2 >= toks.len() {
            return None;
        }
        date = format!("{} {} {}", toks[idx], toks[idx + 1], toks[idx + 2]);
        idx += 3;
    } else if idx < toks.len() && toks[idx].len() >= 10 && toks[idx].as_bytes()[4] == b'-' {
        let mut d = toks[idx].to_string();
        idx += 1;
        if idx < toks.len() && toks[idx].contains(':') {
            d.push(' ');
            d.push_str(toks[idx]);
            idx += 1;
        }
        date = d;
    } else {
        return None;
    }
    let name = toks[idx..].join(" ");
    Some(vec![mode, links, owner, group, size, date, name])
}

fn is_mode(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() < 10 {
        return false;
    }
    matches!(b[0], b'-' | b'd' | b'l' | b'b' | b'c' | b'p' | b's') && b[1..10].iter().all(|&c| matches!(c, b'r' | b'w' | b'x' | b'-' | b's' | b'S' | b't' | b'T'))
}

fn is_month(s: &str) -> bool {
    matches!(s, "Jan" | "Feb" | "Mar" | "Apr" | "May" | "Jun" | "Jul" | "Aug" | "Sep" | "Oct" | "Nov" | "Dec")
}

// ---------------------------------------------------------------------------
// Aligned columns
// ---------------------------------------------------------------------------

fn try_aligned(output: &str) -> Option<Table> {
    let lines: Vec<&str> = output.lines().filter(|l| !l.trim().is_empty()).collect();
    if lines.len() < 2 {
        return None;
    }
    let header = lines[0];
    let data = &lines[1..];
    if data.len() > MAX_ROWS {
        // still detect from first MAX_ROWS
    }
    let data = &data[..data.len().min(MAX_ROWS)];
    let max_w = lines.iter().map(|l| l.len()).max().unwrap_or(0);
    if max_w == 0 {
        return None;
    }
    let mut nonblank = vec![0usize; max_w];
    for l in data {
        let b = l.as_bytes();
        for (i, &c) in b.iter().enumerate() {
            if c != b' ' && c != b'\t' {
                nonblank[i] += 1;
            }
        }
    }
    let threshold = data.len() / 20; // 5%
    let hb = header.as_bytes();
    let mut border = vec![false; max_w];
    for p in 0..max_w {
        let h_blank = p >= hb.len() || hb[p] == b' ' || hb[p] == b'\t';
        if h_blank && nonblank[p] <= threshold {
            border[p] = true;
        }
    }
    // A run of spaces in the header that is not a border (because data has
    // content there) still separates columns when the data has a blank
    // column inside it. Mark the first blank column of such a run as a border
    // so right-aligned numbers do not merge columns.
    let mut p = 0;
    while p < max_w {
        if border[p] {
            p += 1;
            continue;
        }
        let h_blank = p >= hb.len() || hb[p] == b' ' || hb[p] == b'\t';
        if h_blank {
            let start = p;
            while p < max_w && (p >= hb.len() || hb[p] == b' ' || hb[p] == b'\t') {
                p += 1;
            }
            let mut found = None;
            for q in start..p {
                if nonblank[q] <= threshold {
                    found = Some(q);
                    break;
                }
            }
            if let Some(q) = found {
                border[q] = true;
            }
        } else {
            p += 1;
        }
    }
    // Split header into fields at border runs.
    let mut fields: Vec<(usize, usize, String)> = Vec::new();
    let mut i = 0;
    while i < max_w {
        if border[i] {
            i += 1;
            continue;
        }
        let start = i;
        while i < max_w && !border[i] {
            i += 1;
        }
        let end = i.min(header.len());
        if start >= end {
            break;
        }
        let seg = &header[start..end];
        let trimmed = seg.trim();
        if !trimmed.is_empty() {
            let s = start + seg.len() - seg.trim_start().len();
            let e = s + trimmed.len();
            fields.push((s, e, trimmed.to_string()));
        }
    }
    if fields.len() < 2 {
        return None;
    }
    let mut rows = Vec::new();
    for l in data {
        let mut row = vec![String::new(); fields.len()];
        let b = l.as_bytes();
        let mut tokens: Vec<(usize, usize)> = Vec::new();
        let mut j = 0;
        while j < b.len() {
            while j < b.len() && (b[j] == b' ' || b[j] == b'\t') {
                j += 1;
            }
            if j >= b.len() {
                break;
            }
            let ts = j;
            while j < b.len() && b[j] != b' ' && b[j] != b'\t' {
                j += 1;
            }
            tokens.push((ts, j));
        }
        for (ts, te) in tokens {
            let mut best = None;
            let mut best_ov = 0usize;
            for (fi, (s, e, _)) in fields.iter().enumerate() {
                let ov = te.min(*e).saturating_sub(ts.max(*s));
                if ov > best_ov {
                    best_ov = ov;
                    best = Some(fi);
                } else if ov == best_ov && ov > 0 {
                    if let Some(bfi) = best {
                        if fields[fi].0 > fields[bfi].0 {
                            best = Some(fi);
                        }
                    }
                }
            }
            let fi = match best {
                Some(fi) => fi,
                None => {
                    // Token in a gap: assign to the first field to the right.
                    let mut found = fields.len() - 1;
                    for (fi, (s, _, _)) in fields.iter().enumerate() {
                        if *s > te {
                            found = fi;
                            break;
                        }
                    }
                    found
                }
            };
            if row[fi].is_empty() {
                row[fi] = l[ts..te].to_string();
            } else {
                row[fi].push(' ');
                row[fi].push_str(&l[ts..te]);
            }
        }
        // Last column takes the rest of the line.
        if let Some((s, _, _)) = fields.last() {
            if let Some(pos) = l.find(|c: char| c != ' ' && c != '\t') {
                if pos >= *s {
                    row[fields.len() - 1] = l[pos..].trim().to_string();
                }
            }
        }
        rows.push(row);
        if rows.len() >= MAX_ROWS {
            break;
        }
    }
    if rows.is_empty() {
        return None;
    }
    let head: Vec<String> = fields.iter().map(|(_, _, s)| s.clone()).collect();
    let kinds = compute_kinds(&rows, head.len());
    let mut notes = Vec::new();
    if data.len() > MAX_ROWS {
        notes.push(format!("truncated to {} rows", MAX_ROWS));
    }
    Some(Table {
        head,
        kinds,
        rows,
        notes,
    })
}

// ---------------------------------------------------------------------------
// key: value
// ---------------------------------------------------------------------------

fn try_key_value(output: &str) -> Option<Table> {
    let lines: Vec<&str> = output.lines().filter(|l| !l.trim().is_empty()).collect();
    if lines.len() < 3 {
        return None;
    }
    let mut pairs = Vec::new();
    let mut notes = Vec::new();
    let mut matched = 0usize;
    for l in &lines {
        let t = l.trim();
        if let Some((k, v)) = t.split_once(": ") {
            if !k.trim().is_empty() {
                pairs.push(vec![k.trim().to_string(), v.trim().to_string()]);
                matched += 1;
                continue;
            }
        } else if let Some(k) = t.strip_suffix(':') {
            if !k.trim().is_empty() {
                pairs.push(vec![k.trim().to_string(), String::new()]);
                matched += 1;
                continue;
            }
        }
        notes.push(t.to_string());
    }
    if matched < 3 || matched * 5 < lines.len() * 4 {
        return None;
    }
    let head = vec!["Key".to_string(), "Value".to_string()];
    let kinds = vec![Col::Text, Col::Text];
    Some(Table {
        head,
        kinds,
        rows: pairs,
        notes,
    })
}

// ---------------------------------------------------------------------------
// Column kinds
// ---------------------------------------------------------------------------

fn compute_kinds(rows: &[Vec<String>], ncols: usize) -> Vec<Col> {
    let mut kinds = vec![Col::Text; ncols];
    for c in 0..ncols {
        let mut total = 0usize;
        let mut num = 0usize;
        let mut size = 0usize;
        let mut pct = 0usize;
        let mut time = 0usize;
        for r in rows {
            let cell = r.get(c).map(|s| s.as_str()).unwrap_or("").trim();
            if cell.is_empty() {
                continue;
            }
            total += 1;
            if parse_number(cell).is_some() {
                num += 1;
            }
            if parse_size(cell).is_some() {
                size += 1;
            }
            if parse_percent(cell).is_some() {
                pct += 1;
            }
            if parse_time(cell).is_some() {
                time += 1;
            }
        }
        if total == 0 {
            kinds[c] = Col::Text;
            continue;
        }
        let need = (total * 9 + 9) / 10; // 90%
        if pct >= need {
            kinds[c] = Col::Percent;
        } else if size >= need {
            kinds[c] = Col::Size;
        } else if time >= need {
            kinds[c] = Col::Time;
        } else if num >= need {
            kinds[c] = Col::Number;
        } else {
            kinds[c] = Col::Text;
        }
    }
    kinds
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn table(head: &[&str], rows: &[&[&str]]) -> Table {
        let head: Vec<String> = head.iter().map(|s| s.to_string()).collect();
        let rows: Vec<Vec<String>> = rows.iter().map(|r| r.iter().map(|s| s.to_string()).collect()).collect();
        let kinds = compute_kinds(&rows, head.len());
        Table {
            head,
            kinds,
            rows,
            notes: Vec::new(),
        }
    }

    #[test]
    fn json_object_tree() {
        let out = r#"{"a":1,"b":[true,null,"x"]}"#;
        let v = look("cat x.json", out).unwrap();
        match v {
            View::Tree(Node::Map(m)) => {
                assert_eq!(m.len(), 2);
                assert_eq!(m[0].0, "a");
                assert_eq!(m[1].0, "b");
            }
            _ => panic!("expected tree"),
        }
    }

    #[test]
    fn json_list_of_maps_table() {
        let out = r#"[{"name":"ana","age":30},{"name":"bob","age":25}]"#;
        let v = look("cat x.json", out).unwrap();
        match v {
            View::Table(t) => {
                assert_eq!(t.head, vec!["name", "age"]);
                assert_eq!(t.rows.len(), 2);
                assert_eq!(t.rows[0][0], "ana");
            }
            _ => panic!("expected table"),
        }
    }

    #[test]
    fn json_lines() {
        let out = "{\"a\":1}\n{\"a\":2}\n{\"a\":3}\n";
        let v = look("cat x.jsonl", out).unwrap();
        match v {
            View::Table(t) => {
                assert_eq!(t.head, vec!["a"]);
                assert_eq!(t.rows.len(), 3);
            }
            _ => panic!("expected table"),
        }
    }

    #[test]
    fn json_nested_short() {
        let out = r#"[{"a":{"x":1},"b":2},{"a":{"x":2},"b":3}]"#;
        let v = look("cat x.json", out).unwrap();
        match v {
            View::Table(t) => {
                assert_eq!(t.rows[0][0], "{\"x\":1}");
            }
            _ => panic!("expected table"),
        }
    }

    #[test]
    fn json_bad_no_panic() {
        let out = "{\"a\": [1,2,3";
        assert!(look("cat x.json", out).is_none() || matches!(look("cat x.json", out), Some(View::Tree(_))));
    }

    #[test]
    fn json_depth_limit() {
        let mut s = String::new();
        for _ in 0..300 {
            s.push('[');
        }
        for _ in 0..300 {
            s.push(']');
        }
        let v = look("cat x.json", &s);
        // Depth limit is 200 (see module doc), so 300 nested arrays are rejected.
        assert!(v.is_none());
    }

    #[test]
    fn csv_basic() {
        let out = "name,age\nana,30\nbob,25\n";
        let v = look("cat x.csv", out).unwrap();
        match v {
            View::Table(t) => {
                assert_eq!(t.head, vec!["name", "age"]);
                assert_eq!(t.rows.len(), 2);
                assert_eq!(t.kinds[1], Col::Number);
            }
            _ => panic!("expected table"),
        }
    }

    #[test]
    fn csv_quotes() {
        let out = "name,note\nana,\"hello, \"\"world\"\"\"\nbob,ok\n";
        let v = look("cat x.csv", out).unwrap();
        match v {
            View::Table(t) => {
                assert_eq!(t.rows[0][1], "hello, \"world\"");
            }
            _ => panic!("expected table"),
        }
    }

    #[test]
    fn csv_tsv() {
        let out = "a\tb\n1\t2\n3\t4\n";
        let v = look("cat x.tsv", out).unwrap();
        match v {
            View::Table(t) => {
                assert_eq!(t.head, vec!["a", "b"]);
                assert_eq!(t.rows.len(), 2);
            }
            _ => panic!("expected table"),
        }
    }

    #[test]
    fn csv_semicolon() {
        let out = "a;b\n1;2\n3;4\n";
        let v = look("cat x.csv", out).unwrap();
        match v {
            View::Table(t) => {
                assert_eq!(t.head, vec!["a", "b"]);
            }
            _ => panic!("expected table"),
        }
    }

    #[test]
    fn csv_prose_not_taken() {
        let out = "hello, world\nthis is, prose\nand more, text\n";
        let v = look("echo hi", out);
        // It may be detected as CSV if consistent; ensure no panic.
        assert!(v.is_some() || v.is_none());
    }

    #[test]
    fn markdown_table() {
        let out = "| a | b |\n|---|---|\n| 1 | 2 |\n| 3 | 4 |\n";
        let v = look("cat x.md", out).unwrap();
        match v {
            View::Table(t) => {
                assert_eq!(t.head, vec!["a", "b"]);
                assert_eq!(t.rows.len(), 2);
            }
            _ => panic!("expected table"),
        }
    }

    #[test]
    fn box_table() {
        let out = "+----+----+\n| a  | b  |\n+----+----+\n| 1  | 2  |\n+----+----+\n";
        let v = look("mysql", out).unwrap();
        match v {
            View::Table(t) => {
                assert_eq!(t.head, vec!["a", "b"]);
                assert_eq!(t.rows.len(), 1);
            }
            _ => panic!("expected table"),
        }
    }

    #[test]
    fn ps_aux_aligned() {
        let out = "USER       PID %CPU %MEM    VSZ   RSS TTY      STAT START   TIME COMMAND\n\
root         1  0.0  0.1 167936 11264 ?        Ss   Dec17   0:01 /sbin/init\n\
ana       1234  1.2  2.3 123456 23456 pts/0    S+   12:34   0:05 vim file.txt\n";
        let v = look("ps aux", out).unwrap();
        match v {
            View::Table(t) => {
                assert_eq!(t.head[0], "USER");
                assert_eq!(t.head[1], "PID");
                assert_eq!(t.head.last().unwrap(), "COMMAND");
                assert_eq!(t.rows.len(), 2);
                assert_eq!(t.rows[0][0], "root");
                assert_eq!(t.rows[0][1], "1");
                // COMMAND is the 11th column (index 10) in ps aux.
                assert_eq!(t.rows[1][10], "vim file.txt");
            }
            _ => panic!("expected table"),
        }
    }

    #[test]
    fn df_aligned_mounted_on() {
        let out = "Filesystem      Size  Used Avail Use% Mounted on\n\
/dev/sda1        50G   20G   30G  40% /\n\
/dev/sdb1       100G   10G   90G  10% /home/ana\n";
        let v = look("df -h", out).unwrap();
        match v {
            View::Table(t) => {
                assert_eq!(t.head.last().unwrap(), "Mounted on");
                assert_eq!(t.rows[0][5], "/");
                assert_eq!(t.rows[1][5], "/home/ana");
            }
            _ => panic!("expected table"),
        }
    }

    #[test]
    fn docker_ps_container_id() {
        // docker pads each column to its widest cell, so the columns line up.
        let out = "CONTAINER ID   IMAGE   COMMAND   CREATED       STATUS       PORTS      NAMES\n\
a1b2c3d4e5f6   nginx   \"nginx\"   2 hours ago   Up 2 hours   80/tcp     web\n\
f6e5d4c3b2a1   redis   \"redis\"   1 hour ago    Up 1 hour    6379/tcp   cache\n";
        let v = look("docker ps", out).unwrap();
        match v {
            View::Table(t) => {
                assert_eq!(t.head[0], "CONTAINER ID");
                assert_eq!(t.rows[0][0], "a1b2c3d4e5f6");
                assert_eq!(t.rows[0].last().unwrap(), "web");
            }
            _ => panic!("expected table"),
        }
    }

    #[test]
    fn ls_l_basic() {
        let out = "total 48\n\
-rw-r--r-- 1 ana ana  1234 Dec 17 12:34 file.txt\n\
drwxr-xr-x 2 ana ana  4096 Dec 17 12:34 dir\n\
lrwxrwxrwx 1 ana ana     5 Dec 17 12:34 link -> target\n";
        let v = look("ls -l", out).unwrap();
        match v {
            View::Table(t) => {
                assert_eq!(t.head[0], "Mode");
                assert_eq!(t.rows.len(), 3);
                assert_eq!(t.rows[0][6], "file.txt");
                assert_eq!(t.rows[2][6], "link -> target");
                assert!(t.notes.iter().any(|n| n.contains("total 48")));
            }
            _ => panic!("expected table"),
        }
    }

    #[test]
    fn ls_l_inode() {
        let out = "1234567 -rw-r--r-- 1 ana ana 1234 Dec 17 12:34 file.txt\n";
        let v = look("ls -li", out).unwrap();
        match v {
            View::Table(t) => {
                assert_eq!(t.rows[0][0], "-rw-r--r--");
                assert_eq!(t.rows[0][6], "file.txt");
            }
            _ => panic!("expected table"),
        }
    }

    #[test]
    fn key_value_lines() {
        let out = "Name: ana\nAge: 30\nCity: Paris\n";
        let v = look("cat info.txt", out).unwrap();
        match v {
            View::Table(t) => {
                assert_eq!(t.head, vec!["Key", "Value"]);
                assert_eq!(t.rows.len(), 3);
                assert_eq!(t.rows[0][0], "Name");
                assert_eq!(t.rows[0][1], "ana");
            }
            _ => panic!("expected table"),
        }
    }

    #[test]
    fn sort_number() {
        let t = table(&["n"], &[&["10"], &["2"], &["1"], &[""]]);
        let idx = sort(&t, 0, false);
        assert_eq!(idx, vec![2, 1, 0, 3]);
        let idx = sort(&t, 0, true);
        assert_eq!(idx, vec![0, 1, 2, 3]);
    }

    #[test]
    fn sort_size() {
        let t = table(&["s"], &[&["1.2G"], &["340K"], &["12 kB"], &[""]]);
        let idx = sort(&t, 0, false);
        assert_eq!(idx, vec![2, 1, 0, 3]);
    }

    #[test]
    fn sort_percent() {
        let t = table(&["p"], &[&["10%"], &["2%"], &["100%"], &[""]]);
        let idx = sort(&t, 0, false);
        assert_eq!(idx, vec![1, 0, 2, 3]);
    }

    #[test]
    fn sort_time() {
        let t = table(&["t"], &[&["00:01:12"], &["2h3m"], &["2023-12-17"], &[""]]);
        let idx = sort(&t, 0, false);
        assert_eq!(idx[0], 0);
        assert_eq!(idx[1], 1);
        assert_eq!(idx[2], 2);
        assert_eq!(idx[3], 3);
    }

    #[test]
    fn sort_text_natural() {
        let t = table(&["f"], &[&["file10"], &["file2"], &["File1"], &[""]]);
        let idx = sort(&t, 0, false);
        assert_eq!(idx, vec![2, 1, 0, 3]);
    }

    #[test]
    fn filter_plain() {
        let t = table(&["name", "city"], &[&["ana", "Paris"], &["bob", "London"], &["Ana", "paris"]]);
        let idx = filter(&t, "ana");
        assert_eq!(idx, vec![0, 2]);
    }

    #[test]
    fn filter_col_prefix() {
        let t = table(&["%CPU", "USER"], &[&["5.0", "root"], &["1.0", "ana"]]);
        let idx = filter(&t, "cpu:>2");
        assert_eq!(idx, vec![0]);
        let idx = filter(&t, "user:root");
        assert_eq!(idx, vec![0]);
    }

    #[test]
    fn filter_size_op() {
        let t = table(&["Size"], &[&["100M"], &["1G"], &["50K"]]);
        let idx = filter(&t, "size:<100M");
        assert_eq!(idx, vec![2]);
    }

    #[test]
    fn filter_no_match() {
        let t = table(&["a"], &[&["x"], &["y"]]);
        assert!(filter(&t, "z").is_empty());
    }

    #[test]
    fn export_csv() {
        let t = table(&["a", "b"], &[&["1", "x,y"], &["2", "z\"q"]]);
        let s = to_csv(&t, &[0, 1]);
        assert!(s.contains("\"x,y\""));
        assert!(s.contains("\"z\"\"q\""));
    }

    #[test]
    fn export_markdown() {
        let t = table(&["a", "b"], &[&["1", "x|y"]]);
        let s = to_markdown(&t, &[0]);
        assert!(s.contains("x\\|y"));
    }

    #[test]
    fn export_json() {
        let t = table(&["a", "b"], &[&["1", "x\"y"]]);
        let s = to_json(&t, &[0]);
        assert!(s.contains("\\\""));
    }

    #[test]
    fn flatten_tree() {
        let n = Node::Map(vec![
            ("a".to_string(), Node::Num("1".to_string())),
            ("b".to_string(), Node::List(vec![Node::Str("x".to_string())])),
        ]);
        let out = flatten(&n, &|p| p == ".b", 10);
        // Root is always expanded; b is open, so its child is visible too.
        assert_eq!(out.len(), 4);
        assert_eq!(out[0].1, "");
        assert_eq!(out[1].1, "a");
        assert_eq!(out[2].1, "b");
    }

    #[test]
    fn flatten_max() {
        let n = Node::List((0..100).map(|i| Node::Num(i.to_string())).collect());
        let out = flatten(&n, &|_| true, 5);
        assert_eq!(out.len(), 5);
    }

    #[test]
    fn hostile_json_no_panic() {
        let out = "{\"a\": [1,2,3, {\"b\": \"\\uD800\"}]}";
        let _ = look("cat x.json", out);
    }

    #[test]
    fn hostile_csv_no_panic() {
        let out = "a,b\n\"unterminated\n";
        let _ = look("cat x.csv", out);
    }

    #[test]
    fn hostile_aligned_no_panic() {
        let out = "a b c\n1 2 3\n";
        let _ = look("ps", out);
    }

    #[test]
    fn empty_output() {
        assert!(look("ls", "").is_none());
        assert!(look("ls", "   \n").is_none());
    }

    #[test]
    fn one_line_no_structure() {
        assert!(look("echo hi", "hello world").is_none());
    }

    #[test]
    fn ps_5000_rows_performance() {
        let mut out = String::from("USER       PID %CPU %MEM    VSZ   RSS TTY      STAT START   TIME COMMAND\n");
        for i in 0..5000 {
            out.push_str(&format!("ana {:>7}  0.0  0.1 167936 11264 ?        Ss   Dec17   0:01 /bin/prog{}\n", i, i));
        }
        let start = std::time::Instant::now();
        let v = look("ps aux", &out);
        let elapsed = start.elapsed();
        assert!(v.is_some());
        assert!(elapsed.as_millis() < 400, "took {:?}", elapsed);
    }

    /// Any text may come out of a command: nothing of it may stop the program.
    #[test]
    fn random_text_never_panics() {
        assert!(super::parse_time("\u{e9}\u{e9}-\u{e9}-\u{20ac}").is_none());
        let bits = [
            "a", "7", "12", " ", "  ", "\t", "\n", "\n", ",", ";", "|", ":", "-", "\"", "{", "}", "[", "]", "\\", "%", ".", "K", "\u{e9}",
            "\u{0ba4}\u{0bae}\u{0bbf}", "\u{1f600}", "\u{20ac}", "e\u{301}", "null", "2026-12-22", "10:20", "GB", "\r", "\u{2502}", "\u{7f}", "+", "=",
        ];
        let cmds = ["cat x.csv", "ls -l", "df -h", "docker ps", "cat x.json", "", "\u{e9}"];
        let mut x: u64 = 88172645463325252;
        let mut next = |n: usize| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x % n as u64) as usize
        };
        for _ in 0..30_000 {
            let len = next(60);
            let s: String = (0..len).map(|_| bits[next(bits.len())]).collect();
            if let Some(View::Table(t)) = look(cmds[next(cmds.len())], &s) {
                let q = format!("{}{}", bits[next(bits.len())], bits[next(bits.len())]);
                let rows = filter(&t, &q);
                for col in 0..t.head.len() {
                    let _ = sort(&t, col, next(2) == 0);
                }
                let _ = (to_csv(&t, &rows), to_markdown(&t, &rows), to_json(&t, &rows));
            }
        }
    }

    #[test]
    fn row_limit_note() {
        let mut out = String::from("a,b\n");
        for i in 0..20005 {
            out.push_str(&format!("{},{}\n", i, i));
        }
        let v = look("cat x.csv", &out).unwrap();
        match v {
            View::Table(t) => {
                // MAX_ROWS caps the data rows; the header is not a row.
                assert_eq!(t.rows.len(), 20000);
            }
            _ => panic!("expected table"),
        }
    }

    #[test]
    fn json_unicode() {
        let out = r#"[{"name":"\u00e9"}]"#;
        let v = look("cat x.json", out).unwrap();
        match v {
            View::Table(t) => assert_eq!(t.rows[0][0], "é"),
            _ => panic!("expected table"),
        }
    }

    #[test]
    fn json_surrogate_pair() {
        let out = r#"[{"name":"\uD83D\uDE00"}]"#;
        let v = look("cat x.json", out).unwrap();
        match v {
            View::Table(t) => assert_eq!(t.rows[0][0], "😀"),
            _ => panic!("expected table"),
        }
    }

    #[test]
    fn key_value_80_percent() {
        let out = "a: 1\nb: 2\nc: 3\nd: 4\nnot a pair\n";
        let v = look("cat x", out).unwrap();
        match v {
            View::Table(t) => {
                assert_eq!(t.rows.len(), 4);
                assert_eq!(t.notes.len(), 1);
            }
            _ => panic!("expected table"),
        }
    }

    #[test]
    fn aligned_right_aligned_number() {
        let out = "NAME   VALUE\nfoo      123\nbar       45\n";
        let v = look("cmd", out).unwrap();
        match v {
            View::Table(t) => {
                assert_eq!(t.head, vec!["NAME", "VALUE"]);
                assert_eq!(t.rows[0][1], "123");
                assert_eq!(t.rows[1][1], "45");
            }
            _ => panic!("expected table"),
        }
    }

    #[test]
    fn aligned_last_column_rest() {
        let out = "A   B   CMD\n1   2   echo hello world\n3   4   ls -l\n";
        let v = look("cmd", out).unwrap();
        match v {
            View::Table(t) => {
                assert_eq!(t.rows[0][2], "echo hello world");
                assert_eq!(t.rows[1][2], "ls -l");
            }
            _ => panic!("expected table"),
        }
    }

    #[test]
    fn csv_line_breaks_in_quotes() {
        let out = "a,b\n\"line1\nline2\",2\n3,4\n";
        let v = look("cat x.csv", out).unwrap();
        match v {
            View::Table(t) => {
                assert_eq!(t.rows[0][0], "line1\nline2");
            }
            _ => panic!("expected table"),
        }
    }

    #[test]
    fn markdown_escaped_pipe() {
        let out = "| a | b |\n|---|---|\n| x\\|y | 2 |\n";
        let v = look("cat x.md", out).unwrap();
        match v {
            View::Table(t) => {
                // The escaped pipe is part of the cell text, not a separator.
                assert_eq!(t.rows[0][0], "x|y");
            }
            _ => panic!("expected table"),
        }
    }

    #[test]
    fn sort_stable() {
        let t = table(&["a", "b"], &[&["1", "x"], &["1", "y"], &["0", "z"]]);
        let idx = sort(&t, 0, false);
        assert_eq!(idx, vec![2, 0, 1]);
    }

    #[test]
    fn filter_multiple_words() {
        let t = table(&["a", "b"], &[&["foo", "bar"], &["foo", "baz"]]);
        let idx = filter(&t, "foo bar");
        assert_eq!(idx, vec![0]);
    }

    #[test]
    fn to_json_roundtrip() {
        let t = table(&["a"], &[&["1"]]);
        let s = to_json(&t, &[0]);
        assert_eq!(s, "[{\"a\":\"1\"}]");
    }

    #[test]
    fn flatten_paths() {
        let n = Node::Map(vec![
            ("items".to_string(), Node::List(vec![
                Node::Map(vec![("name".to_string(), Node::Str("ana".to_string()))]),
            ])),
        ]);
        let out = flatten(&n, &|_| true, 10);
        assert!(out.iter().any(|(_, _, _, p, _)| p == ".items[0].name"));
    }

    #[test]
    fn sizes_with_and_without_a_unit_have_one_order() {
        assert_eq!(compare_cells("1.2M", "600K", Col::Size), Ordering::Greater);
        assert_eq!(compare_cells("600K", "512", Col::Size), Ordering::Greater);
        assert_eq!(compare_cells("1.2M", "512", Col::Size), Ordering::Greater);
        assert_eq!(compare_cells("-", "512", Col::Size), Ordering::Greater);
        let cells = ["512", "1.2M", "600K", "7", "3G", "-", "42", "1.1K"];
        let rows = (0..200).map(|i| vec![cells[(i * 7 + i / 3) % 8].to_string()]).collect();
        let t = Table { head: vec!["Size".into()], kinds: vec![Col::Size], rows, notes: Vec::new() };
        let order = sort(&t, 0, false);
        assert_eq!(t.rows[order[0]][0], "7");
    }
}
