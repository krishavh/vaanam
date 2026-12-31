//! Completion candidates for the terminal line (pure logic, no GTK, no process start).
//!
//! The window calls `complete` with the text from the prompt to the cursor and a
//! `World` that supplies folders, files, commands, hosts, tables and history.
//! Nothing here starts a program. Names read from disk are quoted before they
//! reach `insert`; control characters are never offered.

use std::cmp::Ordering;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::fuzzy;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum What {
    Command,
    Sub,
    Flag,
    Folder,
    File,
    Branch,
    Tag,
    Host,
    Target,
    Script,
    Var,
    History,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Cand {
    pub what: What,
    pub text: String,
    pub insert: String,
    pub detail: String,
    pub marks: Vec<(usize, usize)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct List {
    pub replace: usize,
    pub items: Vec<Cand>,
}

pub trait World {
    fn cwd(&self) -> String;
    fn home(&self) -> String;
    /// Entries of a folder: (name, is_dir, size in bytes). At most a few thousand. Empty on any error.
    fn list(&self, dir: &str) -> Vec<(String, bool, u64)>;
    /// Text of a small file (at most 256 kB), None when missing.
    fn read(&self, path: &str) -> Option<String>;
    fn commands(&self) -> Vec<String>;
    fn hosts(&self) -> Vec<String>;
    /// Sub-commands (may hold spaces, may end with a space) and flags of a command, and its short description; None = not known.
    fn table(&self, cmd: &str) -> Option<(Vec<String>, Vec<String>, String)>;
    fn vars(&self) -> Vec<String>;
    fn history(&self, prefix: &str) -> Vec<String>;
}

/// The real world, for the window: folder listing, files, environment; commands, hosts, table and history come from closures given by the window.
#[allow(dead_code)] // used by the window in the next step
pub struct RealWorld {
    cwd: String,
    home: String,
    commands: Box<dyn Fn() -> Vec<String>>,
    hosts: Box<dyn Fn() -> Vec<String>>,
    table: Box<dyn Fn(&str) -> Option<(Vec<String>, Vec<String>, String)>>,
    vars: Box<dyn Fn() -> Vec<String>>,
    history: Box<dyn Fn(&str) -> Vec<String>>,
}

#[allow(dead_code)] // used by the window in the next step
impl RealWorld {
    pub fn new(
        cwd: String,
        home: String,
        commands: Box<dyn Fn() -> Vec<String>>,
        hosts: Box<dyn Fn() -> Vec<String>>,
        table: Box<dyn Fn(&str) -> Option<(Vec<String>, Vec<String>, String)>>,
        vars: Box<dyn Fn() -> Vec<String>>,
        history: Box<dyn Fn(&str) -> Vec<String>>,
    ) -> Self {
        Self {
            cwd,
            home,
            commands,
            hosts,
            table,
            vars,
            history,
        }
    }

    fn expand(&self, p: &str) -> PathBuf {
        if p == "~" {
            return PathBuf::from(&self.home);
        }
        if let Some(rest) = p.strip_prefix("~/") {
            return Path::new(&self.home).join(rest);
        }
        let path = Path::new(p);
        if path.is_absolute() {
            path.to_path_buf()
        } else {
            Path::new(&self.cwd).join(path)
        }
    }
}

impl World for RealWorld {
    fn cwd(&self) -> String {
        self.cwd.clone()
    }

    fn home(&self) -> String {
        self.home.clone()
    }

    fn list(&self, dir: &str) -> Vec<(String, bool, u64)> {
        let path = self.expand(dir);
        crate::disk::ask(&path.to_string_lossy(), |dir| {
            let mut out = Vec::new();
            let Ok(rd) = std::fs::read_dir(dir) else { return out };
            for ent in rd.take(5000).flatten() {
                let name = ent.file_name().to_string_lossy().into_owned();
                if name.chars().any(|c| c.is_control()) {
                    continue;
                }
                let Ok(meta) = ent.metadata() else { continue };
                let is_dir = crate::disk::entry_is_dir(&ent); // a link to a folder is a folder
                let size = if is_dir { 0 } else { meta.len() };
                out.push((name, is_dir, size));
            }
            out
        })
        .unwrap_or_default()
    }

    fn read(&self, path: &str) -> Option<String> {
        let p = self.expand(path);
        let meta = std::fs::metadata(&p).ok()?;
        if !meta.is_file() || meta.len() > 256 * 1024 {
            return None;
        }
        let f = std::fs::File::open(&p).ok()?;
        let mut buf = Vec::new();
        use std::io::Read;
        f.take(256 * 1024 + 1).read_to_end(&mut buf).ok()?;
        if buf.len() > 256 * 1024 {
            return None;
        }
        String::from_utf8(buf).ok()
    }

    fn commands(&self) -> Vec<String> {
        (self.commands)()
    }

    fn hosts(&self) -> Vec<String> {
        (self.hosts)()
    }

    fn table(&self, cmd: &str) -> Option<(Vec<String>, Vec<String>, String)> {
        (self.table)(cmd)
    }

    fn vars(&self) -> Vec<String> {
        (self.vars)()
    }

    fn history(&self, prefix: &str) -> Vec<String> {
        (self.history)(prefix)
    }
}

/// Shell quoting of one word: unchanged when it is only [A-Za-z0-9_@%+=:,./-], else backslashes before special characters (so that a person can go on typing), `~/` at the start stays outside of the quoting. A line break or control character: None.
pub fn quote_word(s: &str) -> Option<String> {
    if s.chars().any(|c| c.is_control()) {
        return None;
    }
    if let Some(rest) = s.strip_prefix("~/") {
        let mut out = String::from("~/");
        for c in rest.chars() {
            push_quoted_char(&mut out, c);
        }
        return Some(out);
    }
    let mut out = String::new();
    for c in s.chars() {
        push_quoted_char(&mut out, c);
    }
    Some(out)
}

fn push_quoted_char(out: &mut String, c: char) {
    if c.is_ascii_alphanumeric() || matches!(c, '_' | '@' | '%' | '+' | '=' | ':' | ',' | '.' | '/' | '-') {
        out.push(c);
    } else {
        out.push('\\');
        out.push(c);
    }
}

fn quote_for_open(s: &str, q: char, close: bool) -> Option<String> {
    if s.chars().any(|c| c.is_control()) {
        return None;
    }
    match q {
        '\'' => {
            let mut out = String::from("'");
            for c in s.chars() {
                if c == '\'' {
                    out.push_str("'\\''");
                } else {
                    out.push(c);
                }
            }
            if close {
                out.push('\'');
            }
            Some(out)
        }
        '"' => {
            let mut out = String::from("\"");
            for c in s.chars() {
                match c {
                    '\\' | '"' | '$' | '`' => {
                        out.push('\\');
                        out.push(c);
                    }
                    _ => out.push(c),
                }
            }
            if close {
                out.push('"');
            }
            Some(out)
        }
        _ => quote_word(s),
    }
}

fn insert_words(s: &str) -> Option<String> {
    if s.chars().any(|c| c.is_control()) {
        return None;
    }
    let trailing = s.ends_with(' ');
    let mut out = String::new();
    for part in s.split(' ') {
        if part.is_empty() {
            continue;
        }
        let q = quote_word(part)?;
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(&q);
    }
    if out.is_empty() {
        return None;
    }
    if trailing || !s.contains(' ') {
        out.push(' ');
    } else {
        out.push(' ');
    }
    Some(out)
}

#[derive(Debug, Clone)]
struct Tok {
    text: String,
}

#[derive(Debug, Clone)]
struct Parsed {
    cmd_tokens: Vec<Tok>,
    word: Tok,
    replace: usize,
    open_quote: Option<char>,
}

fn is_sep(c: char) -> bool {
    matches!(c, '|' | ';' | '&' | '(' | ')' | '{' | '}')
}

fn is_space(c: char) -> bool {
    c == ' ' || c == '\t' || c == '\n' || c == '\r'
}

fn parse_line(line: &str) -> Parsed {
    let mut cmd_tokens: Vec<Tok> = Vec::new();
    let mut cur: Option<(usize, String, Option<char>, usize)> = None;
    let mut state = 0u8; // 0 normal, 1 single, 2 double
    let mut brace_depth = 0usize;
    let mut ended_with_space = false;
    let mut ended_with_sep = false;

    let chars: Vec<(usize, char)> = line.char_indices().collect();
    let mut i = 0usize;
    while i < chars.len() {
        let (idx, c) = chars[i];
        let clen = c.len_utf8();
        let next_idx = idx + clen;

        if state == 1 {
            if let Some((_, ref mut text, ref mut oq, ref mut end)) = cur {
                if c == '\'' {
                    state = 0;
                    *oq = None;
                } else {
                    text.push(c);
                }
                *end = next_idx;
            }
            ended_with_space = false;
            ended_with_sep = false;
            i += 1;
            continue;
        }
        if state == 2 {
            if let Some((_, ref mut text, ref mut oq, ref mut end)) = cur {
                if c == '"' {
                    state = 0;
                    *oq = None;
                } else if c == '\\' && i + 1 < chars.len() {
                    let (_, nc) = chars[i + 1];
                    text.push(nc);
                    *end = nc.len_utf8() + chars[i + 1].0;
                    i += 2;
                    ended_with_space = false;
                    ended_with_sep = false;
                    continue;
                } else {
                    text.push(c);
                }
                *end = next_idx;
            }
            ended_with_space = false;
            ended_with_sep = false;
            i += 1;
            continue;
        }

        // normal state
        if is_space(c) {
            if let Some((_, text, _, _)) = cur.take() {
                cmd_tokens.push(Tok { text });
            }
            brace_depth = 0;
            ended_with_space = true;
            ended_with_sep = false;
            i += 1;
            continue;
        }
        // `${...}` is one word: `{` after `$` and the matching `}` are not separators.
        if c == '{' {
            let is_var = brace_depth > 0
                || match &cur {
                    Some((_, text, _, _)) => text.ends_with('$'),
                    None => false,
                };
            if is_var {
                brace_depth += 1;
                if let Some((_, ref mut text, _, ref mut end)) = cur {
                    text.push(c);
                    *end = next_idx;
                }
                ended_with_space = false;
                ended_with_sep = false;
                i += 1;
                continue;
            }
        }
        if c == '}' && brace_depth > 0 {
            brace_depth -= 1;
            if let Some((_, ref mut text, _, ref mut end)) = cur {
                text.push(c);
                *end = next_idx;
            }
            ended_with_space = false;
            ended_with_sep = false;
            i += 1;
            continue;
        }
        if is_sep(c) {
            if let Some((_, text, _, _)) = cur.take() {
                cmd_tokens.push(Tok { text });
            }
            cmd_tokens.clear();
            brace_depth = 0;
            ended_with_space = false;
            ended_with_sep = true;
            i += 1;
            continue;
        }
        if c == '!' && cur.is_none() {
            cmd_tokens.clear();
            ended_with_space = false;
            ended_with_sep = true;
            i += 1;
            continue;
        }
        if c == '\'' || c == '"' {
            if cur.is_none() {
                cur = Some((idx, String::new(), Some(c), next_idx));
            } else if let Some((_, _, ref mut oq, ref mut end)) = cur {
                *oq = Some(c);
                *end = next_idx;
            }
            state = if c == '\'' { 1 } else { 2 };
            ended_with_space = false;
            ended_with_sep = false;
            i += 1;
            continue;
        }
        if c == '\\' {
            if cur.is_none() {
                cur = Some((idx, String::new(), None, next_idx));
            }
            if i + 1 < chars.len() {
                let (nidx, nc) = chars[i + 1];
                if let Some((_, ref mut text, _, ref mut end)) = cur {
                    text.push(nc);
                    *end = nidx + nc.len_utf8();
                }
                i += 2;
            } else {
                if let Some((_, _, _, ref mut end)) = cur {
                    *end = next_idx;
                }
                i += 1;
            }
            ended_with_space = false;
            ended_with_sep = false;
            continue;
        }
        if cur.is_none() {
            cur = Some((idx, String::new(), None, next_idx));
        }
        if let Some((_, ref mut text, _, ref mut end)) = cur {
            text.push(c);
            *end = next_idx;
        }
        ended_with_space = false;
        ended_with_sep = false;
        i += 1;
    }

    let mut word = Tok { text: String::new() };
    let mut open_quote = None;
    let mut replace = 0usize;

    if let Some((start, text, oq, end)) = cur.take() {
        if ended_with_space || ended_with_sep {
            cmd_tokens.push(Tok { text });
        } else {
            word = Tok { text };
            open_quote = oq;
            replace = line[start..end].chars().count();
        }
    } else if !ended_with_space && !ended_with_sep && !line.is_empty() {
        // trailing backslash or quote already handled; no word
    }

    if ended_with_sep {
        cmd_tokens.clear();
    }

    Parsed {
        cmd_tokens,
        word,
        replace,
        open_quote,
    }
}

fn is_assignment(s: &str) -> bool {
    let mut chars = s.chars();
    let first = match chars.next() {
        Some(c) => c,
        None => return false,
    };
    if !(first.is_ascii_alphabetic() || first == '_') {
        return false;
    }
    for c in chars {
        if c == '=' {
            return true;
        }
        if !(c.is_ascii_alphanumeric() || c == '_') {
            return false;
        }
    }
    false
}

fn is_wrapper(s: &str) -> bool {
    matches!(s, "sudo" | "time" | "env" | "nohup" | "xargs" | "watch" | "exec")
}

fn wrapper_takes_value(wrapper: &str, opt: &str) -> bool {
    match wrapper {
        "sudo" => matches!(opt, "-u" | "-g" | "-C" | "-p" | "-r" | "-t" | "-U" | "-T" | "-h" | "-D" | "-R" | "-a" | "-c"),
        "env" => matches!(opt, "-u" | "-C" | "-S"),
        "xargs" => matches!(opt, "-I" | "-n" | "-P" | "-L" | "-s" | "-d" | "-E" | "-a"),
        "watch" => matches!(opt, "-n" | "--interval" | "-d" | "--differences"),
        _ => false,
    }
}

struct Resolved {
    cmd: String,
    args: Vec<String>,
}

fn resolve_command(tokens: &[Tok]) -> Option<Resolved> {
    let mut i = 0usize;
    while i < tokens.len() {
        let t = &tokens[i].text;
        if matches!(t.as_str(), "then" | "do" | "else" | "if" | "while" | "until") {
            i += 1;
            continue;
        }
        if is_assignment(t) {
            i += 1;
            continue;
        }
        if is_wrapper(t) {
            let wrapper = t.clone();
            i += 1;
            while i < tokens.len() {
                let a = &tokens[i].text;
                if a.starts_with('-') {
                    if wrapper_takes_value(&wrapper, a) && i + 1 < tokens.len() {
                        i += 2;
                    } else {
                        i += 1;
                    }
                } else if wrapper == "env" && is_assignment(a) {
                    i += 1;
                } else {
                    break;
                }
            }
            continue;
        }
        break;
    }
    if i >= tokens.len() {
        return None;
    }
    let cmd = tokens[i].text.clone();
    let args = tokens[i + 1..].iter().map(|t| t.text.clone()).collect();
    Some(Resolved { cmd, args })
}

fn has_control(s: &str) -> bool {
    s.chars().any(|c| c.is_control())
}

fn human_size(n: u64) -> String {
    if n < 1000 {
        return format!("{} B", n);
    }
    let f = n as f64;
    if f < 1_000_000.0 {
        format!("{:.1} kB", f / 1000.0)
    } else if f < 1_000_000_000.0 {
        format!("{:.1} MB", f / 1_000_000.0)
    } else {
        format!("{:.1} GB", f / 1_000_000_000.0)
    }
}

fn natural_cmp(a: &str, b: &str) -> Ordering {
    let mut ai = a.chars().peekable();
    let mut bi = b.chars().peekable();
    loop {
        match (ai.peek().copied(), bi.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(ca), Some(cb)) => {
                if ca.is_ascii_digit() && cb.is_ascii_digit() {
                    let mut da = String::new();
                    while let Some(c) = ai.peek().copied() {
                        if c.is_ascii_digit() {
                            da.push(c);
                            ai.next();
                        } else {
                            break;
                        }
                    }
                    let mut db = String::new();
                    while let Some(c) = bi.peek().copied() {
                        if c.is_ascii_digit() {
                            db.push(c);
                            bi.next();
                        } else {
                            break;
                        }
                    }
                    let ta = da.trim_start_matches('0');
                    let tb = db.trim_start_matches('0');
                    let ord = ta.len().cmp(&tb.len()).then_with(|| ta.cmp(tb)).then_with(|| da.len().cmp(&db.len()));
                    if ord != Ordering::Equal {
                        return ord;
                    }
                } else {
                    let ord = ca.cmp(&cb);
                    if ord != Ordering::Equal {
                        return ord;
                    }
                    ai.next();
                    bi.next();
                }
            }
        }
    }
}

fn prefix_marks(query: &str, text: &str, shift: usize) -> Vec<(usize, usize)> {
    if query.is_empty() {
        return Vec::new();
    }
    if text.starts_with(query) {
        return vec![(shift, shift + query.len())];
    }
    let ql = query.to_lowercase();
    let tl = text.to_lowercase();
    if tl.starts_with(&ql) {
        let n = query.chars().count();
        let end = text.char_indices().nth(n).map(|(i, _)| i).unwrap_or(text.len());
        return vec![(shift, shift + end)];
    }
    Vec::new()
}

fn match_rank(query: &str, text: &str) -> Option<(u8, i32, Vec<(usize, usize)>)> {
    if query.is_empty() {
        return Some((0, 0, Vec::new()));
    }
    if text.starts_with(query) {
        return Some((0, 0, vec![(0, query.len())]));
    }
    if text.to_lowercase().starts_with(&query.to_lowercase()) {
        let n = query.chars().count();
        let end = text.char_indices().nth(n).map(|(i, _)| i).unwrap_or(text.len());
        return Some((1, 0, vec![(0, end)]));
    }
    if let Some(score) = fuzzy::score(query, text) {
        let marks = fuzzy::highlight(query, text);
        return Some((2, score, marks));
    }
    None
}

fn shift_marks(mut marks: Vec<(usize, usize)>, shift: usize) -> Vec<(usize, usize)> {
    for m in &mut marks {
        m.0 += shift;
        m.1 += shift;
    }
    marks
}

fn push_cand(out: &mut Vec<(u8, i32, usize, Cand)>, what: What, text: String, insert: String, detail: String, marks: Vec<(usize, usize)>, rank: u8, score: i32, order: usize) {
    out.push((rank, score, order, Cand { what, text, insert, detail, marks }));
}

fn finish(mut scored: Vec<(u8, i32, usize, Cand)>, limit: usize) -> Vec<Cand> {
    // $HOME before $HOMEBREW_PREFIX. Files, branches and sub-commands keep their given order.
    let short = |x: &(u8, i32, usize, Cand)| if x.3.what == What::Var { x.3.text.chars().count() } else { 0 };
    scored.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| b.1.cmp(&a.1))
            .then_with(|| short(a).cmp(&short(b)))
            .then_with(|| a.2.cmp(&b.2))
    });
    let mut out: Vec<Cand> = Vec::new();
    for (_, _, _, c) in scored {
        if out.len() >= limit {
            break;
        }
        if let Some(existing) = out.iter_mut().find(|e| e.insert == c.insert && e.what == c.what) {
            if existing.detail.is_empty() && !c.detail.is_empty() {
                existing.detail = c.detail;
            }
            continue;
        }
        out.push(c);
    }
    out
}

fn expand_tilde(s: &str, home: &str) -> String {
    if s == "~" {
        return home.to_string();
    }
    if let Some(rest) = s.strip_prefix("~/") {
        return format!("{}/{}", home.trim_end_matches('/'), rest);
    }
    s.to_string()
}

fn join_dir(dir: &str, name: &str) -> String {
    if dir.is_empty() || dir == "." {
        name.to_string()
    } else if dir.ends_with('/') {
        format!("{}{}", dir, name)
    } else {
        format!("{}/{}", dir, name)
    }
}

fn split_path_word(word: &str) -> (&str, &str) {
    if let Some(pos) = word.rfind('/') {
        (&word[..pos + 1], &word[pos + 1..])
    } else {
        ("", word)
    }
}

fn normalize_dir(p: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for part in p.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        parts.push(part);
    }
    if parts.is_empty() {
        return "/".to_string();
    }
    format!("/{}", parts.join("/"))
}

fn list_dir_for(w: &dyn World, dir_part: &str) -> String {
    let home = w.home();
    let cwd = w.cwd();
    if dir_part.is_empty() {
        return cwd;
    }
    let expanded = expand_tilde(dir_part, &home);
    if expanded.starts_with('/') {
        normalize_dir(&expanded)
    } else {
        let base = if cwd.ends_with('/') { cwd } else { format!("{}/", cwd) };
        normalize_dir(&format!("{}{}", base, expanded))
    }
}

fn path_candidates(
    w: &dyn World,
    word: &str,
    open_quote: Option<char>,
    only_folders: bool,
    prefer: Option<&str>,
    add_dotdot_dash: bool,
    _limit: usize,
    order_base: usize,
) -> Vec<(u8, i32, usize, Cand)> {
    let (dir_part, base) = split_path_word(word);
    let list_dir = list_dir_for(w, dir_part);
    let mut entries = w.list(&list_dir);
    entries.sort_by(|a, b| natural_cmp(&a.0, &b.0));

    let mut out = Vec::new();
    let mut order = order_base;
    let show_hidden = base.starts_with('.');
    let mut seen = HashSet::new();

    if add_dotdot_dash && base.is_empty() {
        for (name, detail, is_dir) in [("..", "folder", true), ("-", "previous folder", false)] {
            let text = name.to_string();
            let insert = if open_quote.is_some() {
                if is_dir {
                    quote_for_open(&format!("{}/", name), open_quote.unwrap(), false).unwrap_or_default()
                } else {
                    quote_for_open(name, open_quote.unwrap(), true).unwrap_or_default() + " "
                }
            } else if is_dir {
                format!("{}/", name)
            } else {
                format!("{} ", name)
            };
            if insert.is_empty() {
                continue;
            }
            let marks = prefix_marks(base, name, 0);
            push_cand(&mut out, What::Folder, text, insert, detail.to_string(), marks, 0, 0, order);
            order += 1;
        }
    }

    for (name, is_dir, size) in entries {
        if has_control(&name) {
            continue;
        }
        if !show_hidden && name.starts_with('.') {
            continue;
        }
        if only_folders && !is_dir {
            continue;
        }
        if !seen.insert(name.clone()) {
            continue;
        }
        let mut display_name = name.clone();
        let mut prefix = String::new();
        if name.starts_with('-') && dir_part.is_empty() {
            prefix.push_str("./");
            display_name = format!("./{}", name);
        }
        let text = if is_dir {
            format!("{}{}/", dir_part, display_name)
        } else {
            format!("{}{}", dir_part, display_name)
        };
        let insert_path = if is_dir {
            format!("{}{}/", dir_part, display_name)
        } else {
            format!("{}{}", dir_part, display_name)
        };
        let insert = if let Some(q) = open_quote {
            if is_dir {
                match quote_for_open(&insert_path, q, false) {
                    Some(s) => s,
                    None => continue,
                }
            } else {
                match quote_for_open(&insert_path, q, true) {
                    Some(s) => format!("{} ", s),
                    None => continue,
                }
            }
        } else {
            let q = match quote_word(&insert_path) {
                Some(q) => q,
                None => continue,
            };
            if is_dir {
                q
            } else {
                format!("{} ", q)
            }
        };
        let detail = if is_dir {
            "folder".to_string()
        } else {
            human_size(size)
        };
        let (rank, mut score, marks) = match match_rank(base, &name) {
            Some((r, s, m)) => (r, s, shift_marks(m, dir_part.len() + prefix.len())),
            None => continue,
        };
        if let Some(pref) = prefer {
            if !is_dir && !pref.is_empty() {
                let lower = name.to_lowercase();
                let ok = match pref {
                    "archive" => is_archive(&lower),
                    "zip" => lower.ends_with(".zip"),
                    "py" => lower.ends_with(".py"),
                    "js" => lower.ends_with(".js"),
                    "text" => is_text_name(&lower),
                    _ => true,
                };
                if ok {
                    score = score.saturating_add(1000);
                }
            }
        }
        push_cand(&mut out, if is_dir { What::Folder } else { What::File }, text, insert, detail, marks, rank, score, order);
        order += 1;
    }
    out
}

fn is_text_name(lower: &str) -> bool {
    if lower.ends_with(".txt") || lower.ends_with(".md") || lower.ends_with(".rs") || lower.ends_with(".py") || lower.ends_with(".js") || lower.ends_with(".json") || lower.ends_with(".toml") || lower.ends_with(".yaml") || lower.ends_with(".yml") || lower.ends_with(".sh") || lower.ends_with(".c") || lower.ends_with(".h") || lower.ends_with(".log") || lower.ends_with(".conf") || lower.ends_with(".ini") || lower.ends_with(".cfg") || lower.ends_with(".xml") || lower.ends_with(".html") || lower.ends_with(".css") || lower.ends_with(".sql") || lower.ends_with(".csv") {
        return true;
    }
    !lower.contains('.')
}

fn find_git_dir(w: &dyn World, start: &str) -> Option<String> {
    let mut dir = start.to_string();
    for _ in 0..64 {
        let entries = w.list(&dir);
        if let Some((_, is_dir, _)) = entries.iter().find(|(n, _, _)| n == ".git") {
            let dot = join_dir(&dir, ".git");
            if *is_dir {
                return Some(dot);
            }
            if let Some(text) = w.read(&dot) {
                if let Some(rest) = text.trim().strip_prefix("gitdir:") {
                    let p = rest.trim();
                    let path = if p.starts_with('/') {
                        p.to_string()
                    } else {
                        join_dir(&dir, p)
                    };
                    return Some(path);
                }
            }
            return None;
        }
        let dot = join_dir(&dir, ".git");
        if !w.list(&dot).is_empty() {
            return Some(dot);
        }
        let parent = Path::new(&dir).parent().map(|p| p.to_string_lossy().into_owned());
        match parent {
            Some(p) if p != dir && !p.is_empty() => dir = p,
            _ => break,
        }
    }
    None
}

fn git_common_dir(w: &dyn World, git_dir: &str) -> String {
    if let Some(text) = w.read(&join_dir(git_dir, "commondir")) {
        let p = text.trim();
        if !p.is_empty() {
            if p.starts_with('/') {
                return p.to_string();
            }
            return join_dir(git_dir, p);
        }
    }
    git_dir.to_string()
}

fn walk_refs(w: &dyn World, root: &str, prefix: &str, out: &mut Vec<String>, depth: usize) {
    if depth > 8 {
        return;
    }
    let dir = if prefix.is_empty() { root.to_string() } else { join_dir(root, prefix) };
    let mut entries = w.list(&dir);
    entries.sort_by(|a, b| natural_cmp(&a.0, &b.0));
    for (name, is_dir, _) in entries {
        if has_control(&name) {
            continue;
        }
        let rel = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{}/{}", prefix, name)
        };
        if is_dir {
            walk_refs(w, root, &rel, out, depth + 1);
        } else {
            out.push(rel);
        }
    }
}

fn git_refs(w: &dyn World, cwd: &str) -> (Vec<String>, Vec<String>, Option<String>) {
    let git_dir = match find_git_dir(w, cwd) {
        Some(d) => d,
        None => return (Vec::new(), Vec::new(), None),
    };
    let common = git_common_dir(w, &git_dir);
    let mut branches = Vec::new();
    let mut tags = Vec::new();
    let mut current = None;
    if let Some(head) = w.read(&join_dir(&git_dir, "HEAD")) {
        let h = head.trim();
        if let Some(rest) = h.strip_prefix("ref: refs/heads/") {
            current = Some(rest.to_string());
        }
    }
    walk_refs(w, &join_dir(&common, "refs/heads"), "", &mut branches, 0);
    walk_refs(w, &join_dir(&common, "refs/tags"), "", &mut tags, 0);
    if let Some(packed) = w.read(&join_dir(&common, "packed-refs")) {
        for line in packed.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with('^') {
                continue;
            }
            if let Some((_, r)) = line.split_once(' ') {
                if let Some(b) = r.strip_prefix("refs/heads/") {
                    if !branches.iter().any(|x| x == b) {
                        branches.push(b.to_string());
                    }
                } else if let Some(t) = r.strip_prefix("refs/tags/") {
                    if !tags.iter().any(|x| x == t) {
                        tags.push(t.to_string());
                    }
                }
            }
        }
    }
    let mut remotes = Vec::new();
    walk_refs(w, &join_dir(&common, "refs/remotes"), "", &mut remotes, 0);
    for r in remotes {
        if !branches.iter().any(|x| x == &r) {
            branches.push(r);
        }
    }
    if let Some(cur) = &current {
        branches.retain(|b| b != cur);
        branches.push(cur.clone());
    }
    (branches, tags, current)
}

fn parse_make_targets(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines() {
        if line.starts_with('\t') || line.starts_with(' ') || line.starts_with('#') {
            continue;
        }
        let line = line.trim();
        if line.is_empty() || line.starts_with('.') || line.contains(":=") || line.contains("%") || line.contains('$') {
            continue;
        }
        if let Some(pos) = line.find(':') {
            let name = line[..pos].trim();
            if name.is_empty() || name.contains(' ') || name.contains('\t') {
                continue;
            }
            if name == ".PHONY" {
                continue;
            }
            if !out.iter().any(|x| x == name) {
                out.push(name.to_string());
            }
        }
    }
    out
}

fn parse_just_recipes(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines() {
        if line.starts_with(' ') || line.starts_with('\t') || line.starts_with('#') {
            continue;
        }
        let line = line.trim();
        if line.is_empty() || line.starts_with('[') || line.starts_with("set ") || line.starts_with("alias ") {
            continue;
        }
        if let Some(pos) = line.find(':') {
            let name = line[..pos].trim();
            if name.is_empty() || name.contains(' ') || name.contains('$') {
                continue;
            }
            if !out.iter().any(|x| x == name) {
                out.push(name.to_string());
            }
        }
    }
    out
}

fn parse_package_scripts(text: &str) -> Vec<(String, String)> {
    let v: serde_json::Value = match serde_json::from_str(text) {
        Ok(v) => v,
        Err(_) => return Vec::new(),
    };
    let mut out = Vec::new();
    if let Some(obj) = v.get("scripts").and_then(|s| s.as_object()) {
        for (k, val) in obj {
            if let Some(s) = val.as_str() {
                if !has_control(k) && !has_control(s) {
                    out.push((k.clone(), s.to_string()));
                }
            }
        }
    }
    out
}

fn parse_cargo_names(text: &str) -> (Vec<String>, Vec<String>) {
    let mut bins = Vec::new();
    let mut pkgs = Vec::new();
    let mut section = String::new();
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with('[') && t.ends_with(']') {
            section = t.to_string();
            continue;
        }
        if let Some(rest) = t.strip_prefix("name") {
            if let Some(eq) = rest.find('=') {
                let val = rest[eq + 1..].trim().trim_matches('"').trim_matches('\'');
                if !val.is_empty() && !has_control(val) {
                    if section == "[package]" {
                        pkgs.push(val.to_string());
                    } else if section == "[[bin]]" {
                        bins.push(val.to_string());
                    }
                }
            }
        }
    }
    (bins, pkgs)
}

fn builtin_subcommands(cmd: &str) -> &'static [&'static str] {
    match cmd {
        "git" => &["add", "am", "archive", "bisect", "blame", "branch", "bundle", "checkout", "cherry-pick", "clean", "clone", "commit", "config", "describe", "diff", "fetch", "format-patch", "fsck", "gc", "grep", "gui", "init", "log", "merge", "mv", "notes", "pull", "push", "range-diff", "rebase", "reflog", "remote", "reset", "restore", "revert", "rm", "shortlog", "show", "sparse-checkout", "stash", "status", "submodule", "switch", "tag", "worktree"],
        "cargo" => &["build", "check", "clean", "doc", "fetch", "fix", "generate-lockfile", "install", "metadata", "new", "package", "publish", "remove", "run", "rustc", "rustdoc", "search", "test", "tree", "uninstall", "update", "vendor", "version", "yank"],
        "docker" => &["attach", "build", "commit", "compose", "container", "cp", "create", "diff", "events", "exec", "export", "history", "images", "import", "info", "inspect", "kill", "load", "login", "logout", "logs", "network", "pause", "plugin", "port", "ps", "pull", "push", "rename", "restart", "rm", "rmi", "run", "save", "search", "start", "stats", "stop", "swarm", "system", "tag", "top", "unpause", "version", "volume", "wait"],
        "npm" => &["access", "adduser", "audit", "bin", "cache", "ci", "completion", "config", "dedupe", "deprecate", "diff", "dist-tag", "doctor", "edit", "exec", "explain", "explore", "fund", "help", "hook", "init", "install", "link", "login", "logout", "ls", "outdated", "owner", "pack", "ping", "prefix", "profile", "prune", "publish", "query", "rebuild", "repo", "restart", "root", "run", "search", "set-script", "shrinkwrap", "star", "stars", "start", "stop", "team", "test", "token", "uninstall", "unpublish", "update", "version", "view", "whoami"],
        "systemctl" => &["list-units", "list-unit-files", "list-sockets", "list-timers", "list-jobs", "list-dependencies", "status", "show", "cat", "start", "stop", "restart", "reload", "try-restart", "reload-or-restart", "isolate", "kill", "clean", "freeze", "thaw", "reset-failed", "is-active", "is-enabled", "is-failed", "is-system-running", "enable", "disable", "reenable", "preset", "mask", "unmask", "link", "revert", "set-property", "bind", "mount", "edit", "get-default", "set-default", "poweroff", "reboot", "suspend", "hibernate", "hybrid-sleep", "default", "rescue", "emergency", "halt", "kexec", "exit", "switch-root"],
        "kubectl" => &["annotate", "api-resources", "api-versions", "apply", "attach", "auth", "autoscale", "certificate", "cluster-info", "completion", "config", "cordon", "cp", "create", "delete", "describe", "diff", "drain", "edit", "exec", "explain", "expose", "get", "kustomize", "label", "logs", "options", "patch", "plugin", "port-forward", "proxy", "replace", "rollout", "run", "scale", "set", "taint", "top", "uncordon", "version", "wait"],
        _ => &[],
    }
}

const GIT_COMMIT_FLAGS: &[(&str, &str)] = &[
    ("--amend", "replace the last commit"),
    ("-m", "message"),
    ("--no-edit", "keep the old message"),
    ("--signoff", "add a sign-off line"),
    ("--allow-empty", "commit without changes"),
    ("--no-verify", "skip hooks"),
    ("--fixup", "make a fixup commit"),
    ("--squash", "make a squash commit"),
    ("--date", "set author date"),
    ("--author", "set author"),
    ("--gpg-sign", "sign the commit"),
    ("--dry-run", "show what would be committed"),
];

const GIT_PUSH_FLAGS: &[(&str, &str)] = &[
    ("--force-with-lease", "push, but only if nobody else pushed"),
    ("--force", "push even if it rewrites history"),
    ("-u", "set upstream"),
    ("--set-upstream", "set upstream"),
    ("--tags", "push tags"),
    ("--delete", "delete a remote branch"),
    ("--dry-run", "show what would be pushed"),
    ("--all", "push all branches"),
    ("--follow-tags", "push annotated tags"),
    ("--atomic", "all or nothing"),
    ("--no-verify", "skip hooks"),
    ("--progress", "show progress"),
];

const GIT_LOG_FLAGS: &[(&str, &str)] = &[
    ("--oneline", "one line per commit"),
    ("--graph", "draw the commit graph"),
    ("--decorate", "show ref names"),
    ("--all", "all branches"),
    ("-n", "limit the number of commits"),
    ("--stat", "show changed files"),
    ("--author", "filter by author"),
    ("--since", "filter by date"),
    ("--grep", "filter by message"),
    ("--reverse", "oldest first"),
    ("--first-parent", "follow only the first parent"),
    ("--no-merges", "hide merge commits"),
];

const GIT_CHECKOUT_FLAGS: &[(&str, &str)] = &[
    ("-b", "create a new branch"),
    ("-B", "create or reset a branch"),
    ("--detach", "detach HEAD"),
    ("--orphan", "new orphan branch"),
    ("-f", "force checkout"),
    ("--ours", "keep our version"),
    ("--theirs", "keep their version"),
    ("--track", "set upstream"),
    ("--no-track", "do not set upstream"),
    ("-q", "quiet"),
    ("--recurse-submodules", "update submodules"),
    ("--conflict", "conflict style"),
];

const GIT_COMMON_FLAGS: &[(&str, &str)] = &[
    ("--help", "show help"),
    ("-C", "run as if started in this folder"),
    ("--git-dir", "git folder"),
    ("--work-tree", "work tree"),
    ("--no-pager", "do not pipe through a pager"),
    ("--version", "show version"),
    ("--bare", "use a bare repository"),
    ("--no-replace-objects", "ignore replace refs"),
    ("--literal-pathspecs", "treat pathspecs literally"),
    ("--glob-pathspecs", "treat pathspecs as globs"),
    ("--icase-pathspecs", "case-insensitive pathspecs"),
    ("--no-optional-locks", "do not take optional locks"),
];

const CARGO_BUILD_FLAGS: &[(&str, &str)] = &[
    ("--release", "optimized build"),
    ("--target", "target triple"),
    ("--features", "enable features"),
    ("--all-features", "enable all features"),
    ("--no-default-features", "disable default features"),
    ("--jobs", "parallel jobs"),
    ("--offline", "do not use the network"),
    ("--locked", "use Cargo.lock exactly"),
    ("--verbose", "more output"),
    ("-p", "package"),
    ("--bin", "binary"),
    ("--example", "example"),
    ("--manifest-path", "path to Cargo.toml"),
];

const CARGO_TEST_FLAGS: &[(&str, &str)] = &[
    ("--release", "optimized test"),
    ("--no-run", "compile but do not run"),
    ("--lib", "library tests"),
    ("--bins", "binary tests"),
    ("--tests", "integration tests"),
    ("--doc", "documentation tests"),
    ("--features", "enable features"),
    ("--all-features", "enable all features"),
    ("--no-default-features", "disable default features"),
    ("--ignored", "run ignored tests"),
    ("--exact", "exact test name"),
    ("--nocapture", "show test output"),
];

const CARGO_RUN_FLAGS: &[(&str, &str)] = &[
    ("--bin", "binary"),
    ("-p", "package"),
    ("--release", "optimized build"),
    ("--features", "enable features"),
    ("--all-features", "enable all features"),
    ("--no-default-features", "disable default features"),
    ("--target", "target triple"),
    ("--jobs", "parallel jobs"),
    ("--offline", "do not use the network"),
    ("--locked", "use Cargo.lock exactly"),
    ("--verbose", "more output"),
    ("--example", "example"),
    ("--manifest-path", "path to Cargo.toml"),
];

const CARGO_COMMON_FLAGS: &[(&str, &str)] = &[
    ("--help", "show help"),
    ("--version", "show version"),
    ("--verbose", "more output"),
    ("--quiet", "less output"),
    ("--color", "color mode"),
    ("--offline", "do not use the network"),
    ("--locked", "use Cargo.lock exactly"),
    ("--frozen", "locked and offline"),
    ("--manifest-path", "path to Cargo.toml"),
    ("-p", "package"),
    ("--workspace", "whole workspace"),
    ("--exclude", "exclude a package"),
];

const DOCKER_RUN_FLAGS: &[(&str, &str)] = &[
    ("-d", "detached"),
    ("-it", "interactive terminal"),
    ("--rm", "remove when done"),
    ("--name", "container name"),
    ("-p", "publish a port"),
    ("-v", "mount a volume"),
    ("-e", "environment variable"),
    ("--network", "network"),
    ("--restart", "restart policy"),
    ("--user", "user"),
    ("--workdir", "working folder"),
    ("--entrypoint", "entrypoint"),
    ("--privileged", "privileged mode"),
    ("--env-file", "environment file"),
];

const DOCKER_COMPOSE_FLAGS: &[(&str, &str)] = &[
    ("-d", "detached"),
    ("--remove-orphans", "remove orphan containers"),
    ("--build", "build before starting"),
    ("--force-recreate", "recreate containers"),
    ("--no-deps", "do not start dependencies"),
    ("--scale", "scale a service"),
    ("-f", "compose file"),
    ("--project-name", "project name"),
    ("--profile", "profile"),
    ("--quiet-pull", "quiet pull"),
    ("--no-build", "do not build"),
    ("--abort-on-container-exit", "stop when a container exits"),
];

const DOCKER_COMMON_FLAGS: &[(&str, &str)] = &[
    ("--help", "show help"),
    ("-H", "daemon host"),
    ("--host", "daemon host"),
    ("--context", "context"),
    ("--config", "config folder"),
    ("-D", "debug"),
    ("--debug", "debug"),
    ("--log-level", "log level"),
    ("--tls", "use TLS"),
    ("--tlsverify", "verify TLS"),
    ("--version", "show version"),
    ("--config-file", "config file"),
];

const NPM_FLAGS: &[(&str, &str)] = &[
    ("--save-dev", "add to devDependencies"),
    ("--save", "add to dependencies"),
    ("--global", "global install"),
    ("--omit=dev", "skip dev dependencies"),
    ("--production", "production install"),
    ("--force", "force"),
    ("--dry-run", "show what would happen"),
    ("--json", "JSON output"),
    ("--silent", "less output"),
    ("--workspace", "workspace"),
    ("--prefix", "prefix folder"),
    ("--no-audit", "skip audit"),
    ("--no-fund", "skip funding"),
    ("--legacy-peer-deps", "old peer dependency rules"),
];

const SYSTEMCTL_FLAGS: &[(&str, &str)] = &[
    ("--now", "start or stop now"),
    ("--user", "user manager"),
    ("--system", "system manager"),
    ("--no-pager", "do not use a pager"),
    ("--all", "all units"),
    ("--failed", "failed units"),
    ("--state", "filter by state"),
    ("--type", "filter by type"),
    ("--quiet", "less output"),
    ("--force", "force"),
    ("--dry-run", "show what would happen"),
    ("--wait", "wait for the job"),
    ("--no-block", "do not wait"),
    ("--full", "full output"),
];

const KUBECTL_FLAGS: &[(&str, &str)] = &[
    ("-n", "namespace"),
    ("--namespace", "namespace"),
    ("-A", "all namespaces"),
    ("--all-namespaces", "all namespaces"),
    ("-o", "output format"),
    ("--output", "output format"),
    ("-l", "label selector"),
    ("--selector", "label selector"),
    ("--context", "kube context"),
    ("--kubeconfig", "kubeconfig file"),
    ("--dry-run", "dry run"),
    ("-f", "file"),
    ("--filename", "file"),
    ("--watch", "watch changes"),
    ("--tail", "tail lines"),
];

const SSH_FLAGS: &[(&str, &str)] = &[
    ("-p", "port"),
    ("-i", "identity file"),
    ("-L", "local forward"),
    ("-R", "remote forward"),
    ("-D", "dynamic forward"),
    ("-N", "no command"),
    ("-T", "no pseudo-terminal"),
    ("-f", "go to background"),
    ("-v", "verbose"),
    ("-o", "option"),
    ("-J", "jump host"),
    ("-C", "compression"),
    ("-q", "quiet"),
    ("-A", "agent forwarding"),
];

const TAR_FLAGS: &[(&str, &str)] = &[
    ("-x", "extract"),
    ("-c", "create"),
    ("-z", "gzip"),
    ("-j", "bzip2"),
    ("-v", "verbose"),
    ("-f", "archive file"),
    ("-C", "change folder"),
    ("--exclude", "exclude a pattern"),
    ("--strip-components", "strip path parts"),
    ("-t", "list"),
    ("-r", "append"),
    ("-u", "update"),
    ("--wildcards", "use wildcards"),
    ("-J", "xz"),
];

const CURL_FLAGS: &[(&str, &str)] = &[
    ("-L", "follow redirects"),
    ("-o", "write to a file"),
    ("-O", "write to the remote name"),
    ("-I", "headers only"),
    ("-s", "silent"),
    ("-S", "show errors"),
    ("-f", "fail on HTTP errors"),
    ("-H", "header"),
    ("-d", "data"),
    ("-X", "method"),
    ("-u", "user"),
    ("-A", "user agent"),
    ("-k", "allow insecure"),
    ("--compressed", "ask for compression"),
];

const RSYNC_FLAGS: &[(&str, &str)] = &[
    ("-a", "archive mode"),
    ("-v", "verbose"),
    ("-z", "compress"),
    ("-P", "progress and partial"),
    ("--delete", "delete extra files"),
    ("--exclude", "exclude a pattern"),
    ("--include", "include a pattern"),
    ("-n", "dry run"),
    ("--dry-run", "dry run"),
    ("-e", "remote shell"),
    ("--progress", "show progress"),
    ("--partial", "keep partial files"),
    ("--checksum", "checksum files"),
    ("--bwlimit", "bandwidth limit"),
];

const GREP_FLAGS: &[(&str, &str)] = &[
    ("-r", "recursive"),
    ("-n", "line numbers"),
    ("-i", "ignore case"),
    ("-v", "invert match"),
    ("-E", "extended regex"),
    ("-F", "fixed strings"),
    ("-l", "files with matches"),
    ("-L", "files without matches"),
    ("-w", "whole words"),
    ("-x", "whole lines"),
    ("-c", "count"),
    ("--include", "include files"),
    ("--exclude", "exclude files"),
    ("--color", "color output"),
];

const FIND_FLAGS: &[(&str, &str)] = &[
    ("-name", "name pattern"),
    ("-iname", "case-insensitive name"),
    ("-type", "file type"),
    ("-maxdepth", "maximum depth"),
    ("-mindepth", "minimum depth"),
    ("-size", "file size"),
    ("-mtime", "modification time"),
    ("-newer", "newer than a file"),
    ("-exec", "run a command"),
    ("-delete", "delete matches"),
    ("-print", "print matches"),
    ("-o", "or"),
    ("-not", "negate"),
    ("-path", "path pattern"),
];

const LS_FLAGS: &[(&str, &str)] = &[
    ("-l", "long format"),
    ("-a", "all files"),
    ("-h", "human sizes"),
    ("-t", "sort by time"),
    ("-r", "reverse"),
    ("-S", "sort by size"),
    ("-d", "list folders themselves"),
    ("-R", "recursive"),
    ("-F", "classify"),
    ("-1", "one per line"),
    ("--color", "color output"),
    ("--group-directories-first", "folders first"),
    ("-i", "inode"),
    ("-s", "size"),
];

fn builtin_flags(cmd: &str, sub: Option<&str>) -> &'static [(&'static str, &'static str)] {
    match cmd {
        "git" => match sub {
            Some("commit") => GIT_COMMIT_FLAGS,
            Some("push") => GIT_PUSH_FLAGS,
            Some("log") => GIT_LOG_FLAGS,
            Some("checkout") => GIT_CHECKOUT_FLAGS,
            _ => GIT_COMMON_FLAGS,
        },
        "cargo" => match sub {
            Some("build") => CARGO_BUILD_FLAGS,
            Some("test") => CARGO_TEST_FLAGS,
            Some("run") => CARGO_RUN_FLAGS,
            _ => CARGO_COMMON_FLAGS,
        },
        "docker" => match sub {
            Some("run") => DOCKER_RUN_FLAGS,
            Some("compose") => DOCKER_COMPOSE_FLAGS,
            _ => DOCKER_COMMON_FLAGS,
        },
        "npm" => NPM_FLAGS,
        "systemctl" => SYSTEMCTL_FLAGS,
        "kubectl" => KUBECTL_FLAGS,
        "ssh" => SSH_FLAGS,
        "tar" => TAR_FLAGS,
        "curl" => CURL_FLAGS,
        "rsync" => RSYNC_FLAGS,
        "grep" => GREP_FLAGS,
        "find" => FIND_FLAGS,
        "ls" => LS_FLAGS,
        _ => &[],
    }
}

fn flag_detail(cmd: &str, sub: Option<&str>, flag: &str) -> Option<&'static str> {
    for (f, d) in builtin_flags(cmd, sub) {
        if *f == flag {
            return Some(d);
        }
    }
    None
}

fn used_flags(args: &[String]) -> HashSet<String> {
    let mut set = HashSet::new();
    for a in args {
        if a.starts_with('-') {
            let f = a.split('=').next().unwrap_or(a);
            set.insert(f.to_string());
        }
    }
    set
}

fn add_flags(
    out: &mut Vec<(u8, i32, usize, Cand)>,
    w: &dyn World,
    cmd: &str,
    sub: Option<&str>,
    query: &str,
    args: &[String],
    order_base: usize,
) -> usize {
    let used = used_flags(args);
    let mut order = order_base;
    let mut seen = HashSet::new();
    let mut add = |flag: &str, detail: &str, order: &mut usize| {
        if used.contains(flag) || !seen.insert(flag.to_string()) {
            return;
        }
        if let Some((r, s, m)) = match_rank(query, flag) {
            if let Some(ins) = quote_word(flag) {
                push_cand(out, What::Flag, flag.to_string(), format!("{} ", ins), detail.to_string(), m, r, s, *order);
                *order += 1;
            }
        }
    };
    for (f, d) in builtin_flags(cmd, sub) {
        add(f, d, &mut order);
    }
    if let Some((_, flags, _)) = w.table(cmd) {
        for f in flags {
            if has_control(&f) {
                continue;
            }
            let d = flag_detail(cmd, sub, &f).unwrap_or("flag");
            add(&f, d, &mut order);
        }
    }
    order
}

fn add_subcommands(
    out: &mut Vec<(u8, i32, usize, Cand)>,
    w: &dyn World,
    cmd: &str,
    query: &str,
    order_base: usize,
) -> usize {
    let mut order = order_base;
    let mut seen = HashSet::new();
    let mut subs: Vec<String> = Vec::new();
    if let Some((s, _, _)) = w.table(cmd) {
        subs.extend(s);
    }
    for s in builtin_subcommands(cmd) {
        subs.push((*s).to_string());
    }
    for s in subs {
        if has_control(&s) || !seen.insert(s.clone()) {
            continue;
        }
        if let Some((r, sc, m)) = match_rank(query, &s) {
            if let Some(ins) = insert_words(&s) {
                push_cand(out, What::Sub, s, ins, "sub-command".to_string(), m, r, sc, order);
                order += 1;
            }
        }
    }
    order
}

fn add_hosts(
    out: &mut Vec<(u8, i32, usize, Cand)>,
    w: &dyn World,
    query: &str,
    colon: bool,
    order_base: usize,
) -> usize {
    let mut order = order_base;
    for h in w.hosts() {
        if has_control(&h) {
            continue;
        }
        let text = if colon { format!("{}:", h) } else { h.clone() };
        let insert = if colon {
            match quote_word(&format!("{}:", h)) {
                Some(q) => q,
                None => continue,
            }
        } else {
            match quote_word(&h) {
                Some(q) => format!("{} ", q),
                None => continue,
            }
        };
        if let Some((r, s, m)) = match_rank(query, &text) {
            push_cand(out, What::Host, text, insert, "host".to_string(), m, r, s, order);
            order += 1;
        }
    }
    order
}

/// Split a word into (prefix, variable part, braced) when it ends with a variable reference.
/// Returns None when the word has no variable part at the end.
fn split_var_word(word: &str) -> Option<(&str, &str, bool)> {
    let mut end = word.len();
    if word.ends_with('}') {
        end -= 1;
    }
    let bytes = word.as_bytes();
    let mut i = end;
    while i > 0 {
        let c = bytes[i - 1] as char;
        if c.is_ascii_alphanumeric() || c == '_' {
            i -= 1;
        } else {
            break;
        }
    }
    let mut braced = false;
    if i > 0 && bytes[i - 1] == b'{' {
        braced = true;
        i -= 1;
    }
    if i == 0 || bytes[i - 1] != b'$' {
        return None;
    }
    let start = i - 1;
    Some((&word[..start], &word[start..], braced))
}

/// Build the text to insert for a variable name, without escaping the leading `$`.
fn var_insert(name: &str, braced: bool) -> Option<String> {
    if name.chars().any(|c| c.is_control()) {
        return None;
    }
    let mut out = String::new();
    if braced {
        out.push_str("${");
    } else {
        out.push('$');
    }
    for c in name.chars() {
        if c.is_ascii_alphanumeric() || c == '_' {
            out.push(c);
        } else {
            out.push('\\');
            out.push(c);
        }
    }
    if braced {
        out.push('}');
    }
    Some(out)
}

fn add_vars(
    out: &mut Vec<(u8, i32, usize, Cand)>,
    w: &dyn World,
    var_part: &str,
    braced: bool,
    order_base: usize,
) -> usize {
    let mut order = order_base;
    let q = if braced {
        var_part.strip_prefix("${").unwrap_or(var_part)
    } else {
        var_part.strip_prefix('$').unwrap_or(var_part)
    };
    let q = q.strip_suffix('}').unwrap_or(q);
    for v in w.vars() {
        if has_control(&v) || v.is_empty() {
            continue;
        }
        let text = if braced {
            format!("${{{}}}", v)
        } else {
            format!("${}", v)
        };
        if let Some((r, s, m)) = match_rank(q, &v) {
            let marks = shift_marks(m, if braced { 2 } else { 1 });
            if let Some(ins) = var_insert(&v, braced) {
                push_cand(out, What::Var, text, format!("{} ", ins), "variable".to_string(), marks, r, s, order);
                order += 1;
            }
        }
    }
    order
}

fn add_history(
    out: &mut Vec<(u8, i32, usize, Cand)>,
    w: &dyn World,
    prefix: &str,
    order_base: usize,
) -> usize {
    let mut order = order_base;
    for line in w.history(prefix).into_iter().take(8) {
        if has_control(&line) || line.is_empty() {
            continue;
        }
        push_cand(out, What::History, line.clone(), line, "history".to_string(), Vec::new(), 0, 0, order);
        order += 1;
    }
    order
}

fn add_branches(
    out: &mut Vec<(u8, i32, usize, Cand)>,
    w: &dyn World,
    query: &str,
    order_base: usize,
) -> usize {
    let (branches, _, _) = git_refs(w, &w.cwd());
    let mut order = order_base;
    for b in branches {
        if has_control(&b) {
            continue;
        }
        if let Some((r, s, m)) = match_rank(query, &b) {
            if let Some(ins) = quote_word(&b) {
                push_cand(out, What::Branch, b, format!("{} ", ins), "branch".to_string(), m, r, s, order);
                order += 1;
            }
        }
    }
    order
}

fn add_tags(
    out: &mut Vec<(u8, i32, usize, Cand)>,
    w: &dyn World,
    query: &str,
    order_base: usize,
) -> usize {
    let (_, tags, _) = git_refs(w, &w.cwd());
    let mut order = order_base;
    for t in tags {
        if has_control(&t) {
            continue;
        }
        if let Some((r, s, m)) = match_rank(query, &t) {
            if let Some(ins) = quote_word(&t) {
                push_cand(out, What::Tag, t, format!("{} ", ins), "tag".to_string(), m, r, s, order);
                order += 1;
            }
        }
    }
    order
}

fn add_targets(
    out: &mut Vec<(u8, i32, usize, Cand)>,
    w: &dyn World,
    query: &str,
    order_base: usize,
) -> usize {
    let cwd = w.cwd();
    let mut names = Vec::new();
    for f in ["Makefile", "makefile", "GNUmakefile"] {
        if let Some(text) = w.read(&join_dir(&cwd, f)) {
            names = parse_make_targets(&text);
            if !names.is_empty() {
                break;
            }
        }
    }
    let mut order = order_base;
    for n in names {
        if has_control(&n) {
            continue;
        }
        if let Some((r, s, m)) = match_rank(query, &n) {
            if let Some(ins) = quote_word(&n) {
                push_cand(out, What::Target, n, format!("{} ", ins), "target".to_string(), m, r, s, order);
                order += 1;
            }
        }
    }
    order
}

fn add_just(
    out: &mut Vec<(u8, i32, usize, Cand)>,
    w: &dyn World,
    query: &str,
    order_base: usize,
) -> usize {
    let cwd = w.cwd();
    let mut names = Vec::new();
    for f in ["justfile", "Justfile", ".justfile"] {
        if let Some(text) = w.read(&join_dir(&cwd, f)) {
            names = parse_just_recipes(&text);
            if !names.is_empty() {
                break;
            }
        }
    }
    let mut order = order_base;
    for n in names {
        if has_control(&n) {
            continue;
        }
        if let Some((r, s, m)) = match_rank(query, &n) {
            if let Some(ins) = quote_word(&n) {
                push_cand(out, What::Target, n, format!("{} ", ins), "recipe".to_string(), m, r, s, order);
                order += 1;
            }
        }
    }
    order
}

fn add_scripts(
    out: &mut Vec<(u8, i32, usize, Cand)>,
    w: &dyn World,
    query: &str,
    order_base: usize,
) -> usize {
    let cwd = w.cwd();
    let text = match w.read(&join_dir(&cwd, "package.json")) {
        Some(t) => t,
        None => return order_base,
    };
    let mut order = order_base;
    for (name, script) in parse_package_scripts(&text) {
        if has_control(&name) {
            continue;
        }
        if let Some((r, s, m)) = match_rank(query, &name) {
            if let Some(ins) = quote_word(&name) {
                push_cand(out, What::Script, name, format!("{} ", ins), script, m, r, s, order);
                order += 1;
            }
        }
    }
    order
}

fn add_cargo_names(
    out: &mut Vec<(u8, i32, usize, Cand)>,
    w: &dyn World,
    query: &str,
    want_bins: bool,
    order_base: usize,
) -> usize {
    let cwd = w.cwd();
    let text = match w.read(&join_dir(&cwd, "Cargo.toml")) {
        Some(t) => t,
        None => return order_base,
    };
    let (bins, pkgs) = parse_cargo_names(&text);
    let names = if want_bins { bins } else { pkgs };
    let mut order = order_base;
    for n in names {
        if has_control(&n) {
            continue;
        }
        if let Some((r, s, m)) = match_rank(query, &n) {
            if let Some(ins) = quote_word(&n) {
                push_cand(out, What::Target, n, format!("{} ", ins), if want_bins { "binary".to_string() } else { "package".to_string() }, m, r, s, order);
                order += 1;
            }
        }
    }
    order
}

fn is_archive(name: &str) -> bool {
    let l = name.to_lowercase();
    l.ends_with(".tar") || l.ends_with(".tar.gz") || l.ends_with(".tgz") || l.ends_with(".tar.bz2") || l.ends_with(".tbz2") || l.ends_with(".tar.xz") || l.ends_with(".txz") || l.ends_with(".zip") || l.ends_with(".gz") || l.ends_with(".bz2") || l.ends_with(".xz") || l.ends_with(".7z") || l.ends_with(".rar")
}

fn tar_extract(args: &[String]) -> bool {
    for a in args {
        if a == "--extract" || a == "-x" {
            return true;
        }
        if a.starts_with('-') && !a.starts_with("--") && a.contains('x') {
            return true;
        }
    }
    false
}

fn is_ls_d(args: &[String]) -> bool {
    args.iter().any(|a| a == "-d" || a == "--directory")
}

/// Index of the git sub-command, skipping global options and their values.
fn git_sub_index(args: &[String]) -> Option<usize> {
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        if a == "--" {
            return Some(i + 1);
        }
        if a.starts_with('-') {
            if matches!(a, "-C" | "--git-dir" | "--work-tree" | "-c" | "--namespace" | "--config-env" | "--super-prefix") {
                i += 2;
                continue;
            }
            i += 1;
            continue;
        }
        return Some(i);
    }
    None
}

fn git_sub(args: &[String]) -> Option<&str> {
    git_sub_index(args).and_then(|i| args.get(i).map(|s| s.as_str()))
}

/// True when the word is the new branch name of `git checkout -b/-B` or `git switch -c/-C`.
fn git_new_branch_position(args: &[String]) -> bool {
    let mut i = 1;
    while i < args.len() {
        let a = args[i].as_str();
        if matches!(a, "-b" | "-B" | "-c" | "-C") {
            return i + 1 == args.len();
        }
        i += 1;
    }
    false
}

/// What to offer after ssh/scp arguments.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SshOffer {
    Hosts,
    Files,
    Nothing,
}

fn ssh_offer(args: &[String]) -> SshOffer {
    let takes_value = |a: &str| {
        matches!(
            a,
            "-p" | "-i" | "-F" | "-l" | "-o" | "-J" | "-L" | "-R" | "-D" | "-b" | "-c" | "-E" | "-e" | "-I" | "-m" | "-O" | "-Q" | "-S" | "-W" | "-w"
        )
    };
    let mut i = 0;
    let mut seen_host = false;
    while i < args.len() {
        let a = args[i].as_str();
        if a.starts_with('-') {
            if takes_value(a) {
                if i + 1 < args.len() {
                    i += 2;
                    continue;
                }
                return match a {
                    "-i" | "-F" => SshOffer::Files,
                    "-J" => SshOffer::Hosts,
                    _ => SshOffer::Nothing,
                };
            }
            i += 1;
            continue;
        }
        seen_host = true;
        i += 1;
    }
    if seen_host {
        SshOffer::Nothing
    } else {
        SshOffer::Hosts
    }
}

/// `line` = the text from the prompt to the cursor.
pub fn complete(line: &str, w: &dyn World, limit: usize) -> List {
    if limit == 0 {
        return List { replace: 0, items: Vec::new() };
    }
    if line.trim().is_empty() {
        let mut out = Vec::new();
        add_history(&mut out, w, "", 0);
        return List { replace: 0, items: finish(out, limit) };
    }

    let parsed = parse_line(line);
    let replace = parsed.replace;
    let word = parsed.word.text.clone();
    let open_quote = parsed.open_quote;
    let resolved = resolve_command(&parsed.cmd_tokens);

    let mut out: Vec<(u8, i32, usize, Cand)> = Vec::new();
    let mut order = 0usize;

    // First word: commands or paths with a slash.
    if resolved.is_none() {
        if let Some((_, var_part, braced)) = split_var_word(&word) {
            add_vars(&mut out, w, var_part, braced, order);
            return List { replace: var_part.chars().count(), items: finish(out, limit) };
        }
        if word.contains('/') || word.starts_with('~') {
            out.extend(path_candidates(w, &word, open_quote, false, None, false, limit, order));
        } else {
            for c in w.commands() {
                if has_control(&c) {
                    continue;
                }
                if let Some((r, s, m)) = match_rank(&word, &c) {
                    if let Some(ins) = quote_word(&c) {
                        push_cand(&mut out, What::Command, c, format!("{} ", ins), "command".to_string(), m, r, s, order);
                        order += 1;
                    }
                }
            }
            if word.is_empty() {
                add_history(&mut out, w, "", order);
            }
        }
        return List { replace, items: finish(out, limit) };
    }

    let res = resolved.unwrap();
    let cmd = res.cmd.as_str();
    let args = res.args;
    let sub = git_sub(&args);

    // Variables anywhere.
    if let Some((_, var_part, braced)) = split_var_word(&word) {
        add_vars(&mut out, w, var_part, braced, order);
        return List { replace: var_part.chars().count(), items: finish(out, limit) };
    }

    // Flags when the word starts with '-', unless the command has no flags at all
    // (then a leading dash is a file name, e.g. `cat -r` -> `./-rf`).
    if word.starts_with('-') {
        add_flags(&mut out, w, cmd, sub, &word, &args, order);
        let has_flags = !builtin_flags(cmd, sub).is_empty()
            || w.table(cmd).map(|(_, f, _)| !f.is_empty()).unwrap_or(false);
        if has_flags || !out.is_empty() {
            return List { replace, items: finish(out, limit) };
        }
    }

    // python -m: skip.
    if (cmd == "python" || cmd == "python3") && args.iter().any(|a| a == "-m") {
        return List { replace, items: Vec::new() };
    }

    // cargo run --bin / -p
    if cmd == "cargo" {
        if let Some(last) = args.last() {
            if last == "--bin" {
                add_cargo_names(&mut out, w, &word, true, order);
                return List { replace, items: finish(out, limit) };
            }
            if last == "-p" || last == "--package" {
                add_cargo_names(&mut out, w, &word, false, order);
                return List { replace, items: finish(out, limit) };
            }
        }
    }

    // git
    if cmd == "git" {
        if args.is_empty() {
            add_subcommands(&mut out, w, "git", &word, order);
            return List { replace, items: finish(out, limit) };
        }
        let s = match git_sub(&args) {
            Some(s) => s,
            None => {
                add_subcommands(&mut out, w, "git", &word, order);
                return List { replace, items: finish(out, limit) };
            }
        };
        let mut want_branches = false;
        let mut want_tags = false;
        let mut want_files = false;
        let mut value_only = false;
        match s {
            "checkout" => {
                if args.iter().any(|a| a == "--") {
                    want_files = true;
                } else if git_new_branch_position(&args) {
                    // New branch name: free text, no branches, no sub-commands.
                    value_only = true;
                } else {
                    want_branches = true;
                    want_tags = true;
                }
            }
            "switch" => {
                if git_new_branch_position(&args) {
                    value_only = true;
                } else {
                    want_branches = true;
                }
            }
            "merge" | "rebase" | "reset" | "cherry-pick" => want_branches = true,
            "branch" => {
                if args.iter().any(|a| a == "-d" || a == "-D" || a == "--delete") {
                    want_branches = true;
                }
            }
            "log" => {
                want_branches = true;
                want_tags = true;
            }
            "diff" => {
                want_branches = true;
                want_tags = true;
                want_files = true;
            }
            "show" => want_tags = true,
            "push" | "pull" => {
                if let Some(idx) = git_sub_index(&args) {
                    if args.len() > idx + 1 && args[idx + 1] == "origin" {
                        want_branches = true;
                    }
                }
            }
            "add" | "restore" => want_files = true,
            _ => {}
        }
        if want_branches {
            order = add_branches(&mut out, w, &word, order);
        }
        if want_tags {
            order = add_tags(&mut out, w, &word, order);
        }
        if want_files {
            out.extend(path_candidates(w, &word, open_quote, false, None, false, limit, order));
        }
        if value_only {
            return List { replace, items: Vec::new() };
        }
        if out.is_empty() {
            add_subcommands(&mut out, w, "git", &word, order);
        }
        return List { replace, items: finish(out, limit) };
    }

    // make / just
    if cmd == "make" {
        add_targets(&mut out, w, &word, order);
        return List { replace, items: finish(out, limit) };
    }
    if cmd == "just" {
        add_just(&mut out, w, &word, order);
        return List { replace, items: finish(out, limit) };
    }

    // npm / pnpm / yarn / bun scripts
    if cmd == "npm" || cmd == "pnpm" {
        if args.first().map(|s| s.as_str()) == Some("run") || args.first().map(|s| s.as_str()) == Some("run-script") {
            add_scripts(&mut out, w, &word, order);
            return List { replace, items: finish(out, limit) };
        }
        if args.is_empty() {
            add_subcommands(&mut out, w, cmd, &word, order);
            return List { replace, items: finish(out, limit) };
        }
    }
    if cmd == "yarn" || cmd == "bun" {
        if args.is_empty() || args.first().map(|s| s.as_str()) == Some("run") {
            add_scripts(&mut out, w, &word, order);
            return List { replace, items: finish(out, limit) };
        }
    }

    // systemctl / docker: only sub-commands and flags
    if cmd == "systemctl" || cmd == "docker" {
        if args.is_empty() {
            add_subcommands(&mut out, w, cmd, &word, order);
        } else {
            add_flags(&mut out, w, cmd, sub, &word, &args, order);
        }
        return List { replace, items: finish(out, limit) };
    }

    // ssh / scp / sftp / mosh / ping
    if matches!(cmd, "ssh" | "scp" | "sftp" | "mosh" | "ping") {
        if cmd == "scp" || cmd == "rsync" {
            order = add_hosts(&mut out, w, &word, true, order);
            out.extend(path_candidates(w, &word, open_quote, false, None, false, limit, order));
        } else {
            match ssh_offer(&args) {
                SshOffer::Hosts => {
                    add_hosts(&mut out, w, &word, false, order);
                }
                SshOffer::Files => {
                    out.extend(path_candidates(w, &word, open_quote, false, None, false, limit, order));
                }
                SshOffer::Nothing => {}
            }
        }
        return List { replace, items: finish(out, limit) };
    }
    if cmd == "rsync" {
        order = add_hosts(&mut out, w, &word, true, order);
        out.extend(path_candidates(w, &word, open_quote, false, None, false, limit, order));
        return List { replace, items: finish(out, limit) };
    }

    // cd / pushd / rmdir / ls -d: only folders
    let only_folders = matches!(cmd, "cd" | "pushd" | "rmdir") || (cmd == "ls" && is_ls_d(&args));
    if only_folders {
        let add_dd = (cmd == "cd" || cmd == "pushd") && word.is_empty();
        out.extend(path_candidates(w, &word, open_quote, true, None, add_dd, limit, order));
        return List { replace, items: finish(out, limit) };
    }

    // Preferred file types.
    let prefer = if cmd == "tar" && tar_extract(&args) {
        Some("archive")
    } else if cmd == "unzip" {
        Some("zip")
    } else if cmd == "python" || cmd == "python3" {
        Some("py")
    } else if cmd == "node" {
        Some("js")
    } else if cmd == "cat" || cmd == "less" {
        Some("text")
    } else {
        None
    };

    // Everything else: files and folders.
    out.extend(path_candidates(w, &word, open_quote, false, prefer, false, limit, order));
    List { replace, items: finish(out, limit) }
}

#[derive(Debug)]
pub struct EmptyWorld;

#[allow(dead_code)] // used by the window in the next step
impl World for EmptyWorld {
    fn cwd(&self) -> String { String::new() }
    fn home(&self) -> String { String::new() }
    fn list(&self, _dir: &str) -> Vec<(String, bool, u64)> { Vec::new() }
    fn read(&self, _path: &str) -> Option<String> { None }
    fn commands(&self) -> Vec<String> { Vec::new() }
    fn hosts(&self) -> Vec<String> { Vec::new() }
    fn table(&self, _cmd: &str) -> Option<(Vec<String>, Vec<String>, String)> { None }
    fn vars(&self) -> Vec<String> { Vec::new() }
    fn history(&self, _prefix: &str) -> Vec<String> { Vec::new() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    struct Fake {
        cwd: String,
        home: String,
        dirs: HashMap<String, Vec<(String, bool, u64)>>,
        files: HashMap<String, String>,
        commands: Vec<String>,
        hosts: Vec<String>,
        tables: HashMap<String, (Vec<String>, Vec<String>, String)>,
        vars: Vec<String>,
        history: Vec<String>,
    }

    impl Fake {
        fn new() -> Self {
            Self {
                cwd: "/work".to_string(),
                home: "/home/u".to_string(),
                dirs: HashMap::new(),
                files: HashMap::new(),
                commands: vec!["git".into(), "cargo".into(), "ls".into(), "cat".into(), "ssh".into(), "make".into(), "npm".into(), "cd".into(), "tar".into(), "unzip".into(), "python".into(), "node".into()],
                hosts: vec!["prod".into(), "box".into()],
                tables: HashMap::new(),
                vars: vec!["HOME".into(), "PATH".into(), "PWD".into()],
                history: vec!["git status".into(), "cargo test".into()],
            }
        }
        fn dir(&mut self, p: &str, entries: Vec<(&str, bool, u64)>) {
            self.dirs.insert(p.to_string(), entries.into_iter().map(|(n, d, s)| (n.to_string(), d, s)).collect());
        }
        fn file(&mut self, p: &str, text: &str) {
            self.files.insert(p.to_string(), text.to_string());
        }
    }

    impl World for Fake {
        fn cwd(&self) -> String { self.cwd.clone() }
        fn home(&self) -> String { self.home.clone() }
        fn list(&self, dir: &str) -> Vec<(String, bool, u64)> {
            self.dirs.get(dir).cloned().unwrap_or_default()
        }
        fn read(&self, path: &str) -> Option<String> {
            self.files.get(path).cloned()
        }
        fn commands(&self) -> Vec<String> { self.commands.clone() }
        fn hosts(&self) -> Vec<String> { self.hosts.clone() }
        fn table(&self, cmd: &str) -> Option<(Vec<String>, Vec<String>, String)> {
            self.tables.get(cmd).cloned()
        }
        fn vars(&self) -> Vec<String> { self.vars.clone() }
        fn history(&self, prefix: &str) -> Vec<String> {
            self.history.iter().filter(|h| h.starts_with(prefix)).cloned().collect()
        }
    }

    #[test]
    fn test_quote_word_plain() {
        assert_eq!(quote_word("abc_1-2/3").unwrap(), "abc_1-2/3");
    }

    #[test]
    fn test_quote_word_space() {
        assert_eq!(quote_word("a b").unwrap(), "a\\ b");
    }

    #[test]
    fn test_quote_word_dollar_paren() {
        assert_eq!(quote_word("$(touch x)").unwrap(), "\\$\\(touch\\ x\\)");
    }

    #[test]
    fn test_quote_word_semicolon() {
        assert_eq!(quote_word("a;b").unwrap(), "a\\;b");
    }

    #[test]
    fn test_quote_word_tilde() {
        assert_eq!(quote_word("~/a b").unwrap(), "~/a\\ b");
    }

    #[test]
    fn test_quote_word_control() {
        assert!(quote_word("a\nb").is_none());
        assert!(quote_word("a\tb").is_none());
    }

    #[test]
    fn test_empty_line_history() {
        let mut f = Fake::new();
        f.history = vec!["git status".into(), "cargo test".into()];
        let l = complete("", &f, 10);
        assert_eq!(l.replace, 0);
        assert_eq!(l.items.len(), 2);
        assert_eq!(l.items[0].what, What::History);
        assert_eq!(l.items[0].insert, "git status");
    }

    #[test]
    fn test_first_word_command_prefix() {
        let f = Fake::new();
        let l = complete("gi", &f, 10);
        assert!(l.items.iter().any(|c| c.text == "git" && c.what == What::Command));
    }

    #[test]
    fn test_first_word_fuzzy() {
        let f = Fake::new();
        let l = complete("gt", &f, 10);
        assert!(l.items.iter().any(|c| c.text == "git"));
    }

    #[test]
    fn test_first_word_path_slash() {
        let mut f = Fake::new();
        f.dir("/work/bin", vec![("run.sh", false, 10), ("sub", true, 0)]);
        let l = complete("./bin/", &f, 10);
        assert!(l.items.iter().any(|c| c.text == "./bin/run.sh"));
        assert!(l.items.iter().any(|c| c.text == "./bin/sub/"));
    }

    #[test]
    fn test_folder_trailing_slash() {
        let mut f = Fake::new();
        f.dir("/work", vec![("src", true, 0)]);
        let l = complete("cd sr", &f, 10);
        let c = l.items.iter().find(|c| c.text == "src/").unwrap();
        assert_eq!(c.insert, "src/");
    }

    #[test]
    fn test_file_trailing_space() {
        let mut f = Fake::new();
        f.dir("/work", vec![("a.txt", false, 12)]);
        let l = complete("cat a", &f, 10);
        let c = l.items.iter().find(|c| c.text == "a.txt").unwrap();
        assert_eq!(c.insert, "a.txt ");
    }

    #[test]
    fn test_hidden_only_with_dot() {
        let mut f = Fake::new();
        f.dir("/work", vec![(".hidden", false, 1), ("shown", false, 1)]);
        let l = complete("cat ", &f, 10);
        assert!(!l.items.iter().any(|c| c.text == ".hidden"));
        let l = complete("cat .", &f, 10);
        assert!(l.items.iter().any(|c| c.text == ".hidden"));
    }

    #[test]
    fn test_file_starting_dash() {
        let mut f = Fake::new();
        f.dir("/work", vec![("-rf", false, 1)]);
        let l = complete("cat -r", &f, 10);
        let c = l.items.iter().find(|c| c.text == "./-rf").unwrap();
        assert_eq!(c.insert, "./-rf ");
    }

    #[test]
    fn test_file_injection_quoted() {
        let mut f = Fake::new();
        f.dir("/work", vec![("$(touch x)", false, 1), ("a;b", false, 1)]);
        let l = complete("cat ", &f, 10);
        let c = l.items.iter().find(|c| c.text == "$(touch x)").unwrap();
        assert_eq!(c.insert, "\\$\\(touch\\ x\\) ");
        let c = l.items.iter().find(|c| c.text == "a;b").unwrap();
        assert_eq!(c.insert, "a\\;b ");
    }

    #[test]
    fn test_control_name_skipped() {
        let mut f = Fake::new();
        f.dir("/work", vec![("a\nb", false, 1), ("ok", false, 1)]);
        let l = complete("cat ", &f, 10);
        assert!(!l.items.iter().any(|c| c.text == "a\nb"));
        assert!(l.items.iter().any(|c| c.text == "ok"));
    }

    #[test]
    fn test_natural_sort() {
        let mut f = Fake::new();
        f.dir("/work", vec![("file10", false, 1), ("file2", false, 1)]);
        let l = complete("cat file", &f, 10);
        let names: Vec<_> = l.items.iter().map(|c| c.text.as_str()).collect();
        assert_eq!(names, vec!["file2", "file10"]);
    }

    #[test]
    fn test_cd_empty_dotdot_dash() {
        let mut f = Fake::new();
        f.dir("/work", vec![("src", true, 0)]);
        let l = complete("cd ", &f, 10);
        assert!(l.items.iter().any(|c| c.text == ".."));
        assert!(l.items.iter().any(|c| c.text == "-"));
        assert!(l.items.iter().any(|c| c.text == "src/"));
    }

    #[test]
    fn test_cd_only_folders() {
        let mut f = Fake::new();
        f.dir("/work", vec![("src", true, 0), ("a.txt", false, 1)]);
        let l = complete("cd ", &f, 10);
        assert!(l.items.iter().any(|c| c.text == "src/"));
        assert!(!l.items.iter().any(|c| c.text == "a.txt"));
    }

    #[test]
    fn test_ls_d_only_folders() {
        let mut f = Fake::new();
        f.dir("/work", vec![("src", true, 0), ("a.txt", false, 1)]);
        let l = complete("ls -d ", &f, 10);
        assert!(l.items.iter().any(|c| c.text == "src/"));
        assert!(!l.items.iter().any(|c| c.text == "a.txt"));
    }

    #[test]
    fn test_var_completion() {
        let f = Fake::new();
        let l = complete("echo $HO", &f, 10);
        let c = l.items.iter().find(|c| c.text == "$HOME" && c.what == What::Var).unwrap();
        assert_eq!(c.insert, "$HOME ");
        assert_eq!(l.replace, 3);
    }

    #[test]
    fn test_var_completion_path() {
        let f = Fake::new();
        let l = complete("echo $PA", &f, 10);
        let c = l.items.iter().find(|c| c.text == "$PATH").unwrap();
        assert_eq!(c.insert, "$PATH ");
    }

    #[test]
    fn test_var_braced() {
        let f = Fake::new();
        let l = complete("echo ${HO", &f, 10);
        let c = l.items.iter().find(|c| c.text == "${HOME}").unwrap();
        assert_eq!(c.insert, "${HOME} ");
        assert_eq!(l.replace, 4);
    }

    #[test]
    fn test_var_after_prefix() {
        let f = Fake::new();
        let l = complete("echo pre$HO", &f, 10);
        let c = l.items.iter().find(|c| c.text == "$HOME").unwrap();
        assert_eq!(c.insert, "$HOME ");
        assert_eq!(l.replace, 3);
    }

    #[test]
    fn test_var_shorter_first() {
        let mut f = Fake::new();
        f.vars = vec!["HOMEBREW_PREFIX".into(), "HOME".into()];
        let l = complete("echo $HO", &f, 10);
        let names: Vec<_> = l.items.iter().filter(|c| c.what == What::Var).map(|c| c.text.as_str()).collect();
        assert_eq!(names.first(), Some(&"$HOME"));
    }

    #[test]
    fn test_git_checkout_new_branch_no_branches() {
        let mut f = Fake::new();
        f.dir("/work/.git", vec![("HEAD", false, 1), ("refs", true, 0)]);
        f.file("/work/.git/HEAD", "ref: refs/heads/main\n");
        f.dir("/work/.git/refs", vec![("heads", true, 0)]);
        f.dir("/work/.git/refs/heads", vec![("main", false, 1), ("dev", false, 1)]);
        let l = complete("git checkout -b ", &f, 20);
        assert!(!l.items.iter().any(|c| c.what == What::Branch));
        assert!(l.items.is_empty(), "expected empty list, got {:?}", l.items);
    }

    #[test]
    fn test_git_checkout_new_branch_partial_name_empty() {
        let mut f = Fake::new();
        f.dir("/work/.git", vec![("HEAD", false, 1), ("refs", true, 0)]);
        f.file("/work/.git/HEAD", "ref: refs/heads/main\n");
        f.dir("/work/.git/refs", vec![("heads", true, 0)]);
        f.dir("/work/.git/refs/heads", vec![("main", false, 1), ("dev", false, 1)]);
        let l = complete("git checkout -b fea", &f, 20);
        assert!(l.items.is_empty(), "expected empty list, got {:?}", l.items);
    }

    #[test]
    fn test_git_switch_new_branch_empty() {
        let mut f = Fake::new();
        f.dir("/work/.git", vec![("HEAD", false, 1), ("refs", true, 0)]);
        f.file("/work/.git/HEAD", "ref: refs/heads/main\n");
        f.dir("/work/.git/refs", vec![("heads", true, 0)]);
        f.dir("/work/.git/refs/heads", vec![("main", false, 1), ("dev", false, 1)]);
        let l = complete("git switch -c ", &f, 20);
        assert!(l.items.is_empty(), "expected empty list, got {:?}", l.items);
    }

    #[test]
    fn test_git_checkout_new_branch_then_start_point_branches() {
        let mut f = Fake::new();
        f.dir("/work/.git", vec![("HEAD", false, 1), ("refs", true, 0)]);
        f.file("/work/.git/HEAD", "ref: refs/heads/main\n");
        f.dir("/work/.git/refs", vec![("heads", true, 0)]);
        f.dir("/work/.git/refs/heads", vec![("main", false, 1), ("dev", false, 1)]);
        let l = complete("git checkout -b new ", &f, 20);
        assert!(l.items.iter().any(|c| c.what == What::Branch && c.text == "dev"));
    }

    #[test]
    fn test_git_bare_subcommands() {
        let f = Fake::new();
        let l = complete("git ", &f, 20);
        assert!(l.items.iter().any(|c| c.what == What::Sub && c.text == "checkout"));
    }

    #[test]
    fn test_ssh_port_value_empty() {
        let mut f = Fake::new();
        f.dir("/work", vec![("a.txt", false, 1)]);
        let l = complete("ssh -p ", &f, 20);
        assert!(l.items.is_empty(), "expected empty list, got {:?}", l.items);
    }

    #[test]
    fn test_ssh_port_then_hosts() {
        let mut f = Fake::new();
        f.dir("/work", vec![("a.txt", false, 1)]);
        let l = complete("ssh -p 22 ", &f, 20);
        assert!(l.items.iter().any(|c| c.text == "prod" && c.what == What::Host));
        assert!(!l.items.iter().any(|c| c.text == "a.txt"));
    }

    #[test]
    fn test_git_checkout_start_point_branches() {
        let mut f = Fake::new();
        f.dir("/work/.git", vec![("HEAD", false, 1), ("refs", true, 0)]);
        f.file("/work/.git/HEAD", "ref: refs/heads/main\n");
        f.dir("/work/.git/refs", vec![("heads", true, 0)]);
        f.dir("/work/.git/refs/heads", vec![("main", false, 1), ("dev", false, 1)]);
        let l = complete("git checkout -b newbranch ", &f, 20);
        assert!(l.items.iter().any(|c| c.what == What::Branch && c.text == "dev"));
    }

    #[test]
    fn test_git_switch_new_branch_no_branches() {
        let mut f = Fake::new();
        f.dir("/work/.git", vec![("HEAD", false, 1), ("refs", true, 0)]);
        f.file("/work/.git/HEAD", "ref: refs/heads/main\n");
        f.dir("/work/.git/refs", vec![("heads", true, 0)]);
        f.dir("/work/.git/refs/heads", vec![("main", false, 1), ("dev", false, 1)]);
        let l = complete("git switch -c ", &f, 20);
        assert!(!l.items.iter().any(|c| c.what == What::Branch));
    }

    #[test]
    fn test_git_global_option_before_sub() {
        let f = Fake::new();
        let l = complete("git -C /repo push --", &f, 20);
        assert!(l.items.iter().any(|c| c.text == "--force-with-lease"));
        assert!(!l.items.iter().any(|c| c.text == "--git-dir"));
    }

    #[test]
    fn test_git_config_option_before_sub() {
        let f = Fake::new();
        let l = complete("git -c user.name=x commit --", &f, 20);
        assert!(l.items.iter().any(|c| c.text == "--amend"));
        assert!(!l.items.iter().any(|c| c.text == "--git-dir"));
    }

    #[test]
    fn test_ssh_option_then_host() {
        let mut f = Fake::new();
        f.dir("/work", vec![("a.txt", false, 1)]);
        let l = complete("ssh -p 22 ", &f, 20);
        assert!(l.items.iter().any(|c| c.text == "prod" && c.what == What::Host));
        assert!(!l.items.iter().any(|c| c.text == "a.txt"));
    }

    #[test]
    fn test_ssh_identity_offers_files() {
        let mut f = Fake::new();
        f.dir("/work", vec![("id_ed25519", false, 1)]);
        let l = complete("ssh -i ", &f, 20);
        assert!(l.items.iter().any(|c| c.text == "id_ed25519"));
    }

    #[test]
    fn test_ssh_config_offers_files() {
        let mut f = Fake::new();
        f.dir("/work", vec![("config", false, 1)]);
        let l = complete("ssh -F ", &f, 20);
        assert!(l.items.iter().any(|c| c.text == "config"));
    }

    #[test]
    fn test_ssh_jump_offers_hosts() {
        let f = Fake::new();
        let l = complete("ssh -J ", &f, 20);
        assert!(l.items.iter().any(|c| c.text == "prod" && c.what == What::Host));
    }

    #[test]
    fn test_ssh_port_offers_nothing() {
        let mut f = Fake::new();
        f.dir("/work", vec![("a.txt", false, 1)]);
        let l = complete("ssh -p ", &f, 20);
        assert!(l.items.is_empty());
    }

    #[test]
    fn test_ssh_after_host_no_files() {
        let mut f = Fake::new();
        f.dir("/work", vec![("a.txt", false, 1)]);
        let l = complete("ssh prod ", &f, 20);
        assert!(!l.items.iter().any(|c| c.text == "a.txt"));
    }

    #[test]
    fn test_flag_completion_git_push() {
        let f = Fake::new();
        let l = complete("git push --force", &f, 20);
        assert!(l.items.iter().any(|c| c.text == "--force-with-lease"));
    }

    #[test]
    fn test_flag_not_repeated() {
        let f = Fake::new();
        let l = complete("git push --force --", &f, 20);
        assert!(!l.items.iter().any(|c| c.text == "--force"));
    }

    #[test]
    fn test_git_subcommands() {
        let f = Fake::new();
        let l = complete("git ch", &f, 20);
        assert!(l.items.iter().any(|c| c.text == "checkout"));
    }

    #[test]
    fn test_git_branch_current_last() {
        let mut f = Fake::new();
        f.dir("/work/.git", vec![("HEAD", false, 1), ("refs", true, 0)]);
        f.file("/work/.git/HEAD", "ref: refs/heads/main\n");
        f.dir("/work/.git/refs", vec![("heads", true, 0)]);
        f.dir("/work/.git/refs/heads", vec![("main", false, 1), ("dev", false, 1)]);
        let l = complete("git checkout ", &f, 20);
        let names: Vec<_> = l.items.iter().filter(|c| c.what == What::Branch).map(|c| c.text.as_str()).collect();
        assert_eq!(names.last(), Some(&"main"));
    }

    #[test]
    fn test_git_branch_injection_quoted() {
        let mut f = Fake::new();
        f.dir("/work/.git", vec![("HEAD", false, 1), ("refs", true, 0)]);
        f.file("/work/.git/HEAD", "ref: refs/heads/main\n");
        f.dir("/work/.git/refs", vec![("heads", true, 0)]);
        f.dir("/work/.git/refs/heads", vec![("$(touch x)", false, 1), ("a;b", false, 1)]);
        let l = complete("git checkout ", &f, 20);
        let c = l.items.iter().find(|c| c.text == "$(touch x)").unwrap();
        assert_eq!(c.insert, "\\$\\(touch\\ x\\) ");
        let c = l.items.iter().find(|c| c.text == "a;b").unwrap();
        assert_eq!(c.insert, "a\\;b ");
    }

    #[test]
    fn test_git_packed_refs() {
        let mut f = Fake::new();
        f.dir("/work/.git", vec![("HEAD", false, 1), ("packed-refs", false, 1)]);
        f.file("/work/.git/HEAD", "ref: refs/heads/main\n");
        f.file("/work/.git/packed-refs", "# pack-refs\nabc refs/heads/old\n");
        let l = complete("git checkout ", &f, 20);
        assert!(l.items.iter().any(|c| c.text == "old"));
    }

    #[test]
    fn test_git_worktree_gitdir_file() {
        let mut f = Fake::new();
        f.dir("/work", vec![(".git", false, 1)]);
        f.file("/work/.git", "gitdir: /repo/.git/worktrees/w\n");
        f.dir("/repo/.git/worktrees/w", vec![("HEAD", false, 1), ("commondir", false, 1)]);
        f.file("/repo/.git/worktrees/w/HEAD", "ref: refs/heads/wt\n");
        f.file("/repo/.git/worktrees/w/commondir", "../..\n");
        f.dir("/repo/.git/worktrees/w/../..", vec![("refs", true, 0)]);
        f.dir("/repo/.git/worktrees/w/../../refs", vec![("heads", true, 0)]);
        f.dir("/repo/.git/worktrees/w/../../refs/heads", vec![("wt", false, 1)]);
        let l = complete("git checkout ", &f, 20);
        assert!(l.items.iter().any(|c| c.text == "wt"));
    }

    #[test]
    fn test_git_tags() {
        let mut f = Fake::new();
        f.dir("/work/.git", vec![("HEAD", false, 1), ("refs", true, 0)]);
        f.file("/work/.git/HEAD", "ref: refs/heads/main\n");
        f.dir("/work/.git/refs", vec![("tags", true, 0)]);
        f.dir("/work/.git/refs/tags", vec![("v1.0", false, 1)]);
        let l = complete("git checkout v", &f, 20);
        assert!(l.items.iter().any(|c| c.text == "v1.0" && c.what == What::Tag));
    }

    #[test]
    fn test_git_add_files() {
        let mut f = Fake::new();
        f.dir("/work", vec![("a.txt", false, 1)]);
        let l = complete("git add a", &f, 20);
        assert!(l.items.iter().any(|c| c.text == "a.txt"));
    }

    #[test]
    fn test_make_targets() {
        let mut f = Fake::new();
        f.file("/work/Makefile", "all: build\nbuild:\n\techo hi\n.PHONY: all\nVAR := x\n");
        let l = complete("make ", &f, 20);
        assert!(l.items.iter().any(|c| c.text == "all"));
        assert!(l.items.iter().any(|c| c.text == "build"));
        assert!(!l.items.iter().any(|c| c.text == "VAR"));
    }

    #[test]
    fn test_just_recipes() {
        let mut f = Fake::new();
        f.file("/work/justfile", "build:\n  echo hi\n");
        let l = complete("just ", &f, 20);
        assert!(l.items.iter().any(|c| c.text == "build"));
    }

    #[test]
    fn test_npm_scripts() {
        let mut f = Fake::new();
        f.file("/work/package.json", r#"{"scripts":{"build":"tsc","test":"jest"}}"#);
        let l = complete("npm run ", &f, 20);
        assert!(l.items.iter().any(|c| c.text == "build" && c.detail == "tsc"));
    }

    #[test]
    fn test_yarn_scripts() {
        let mut f = Fake::new();
        f.file("/work/package.json", r#"{"scripts":{"dev":"vite"}}"#);
        let l = complete("yarn ", &f, 20);
        assert!(l.items.iter().any(|c| c.text == "dev"));
    }

    #[test]
    fn test_cargo_bin() {
        let mut f = Fake::new();
        f.file("/work/Cargo.toml", "[package]\nname = \"app\"\n[[bin]]\nname = \"server\"\n");
        let l = complete("cargo run --bin ", &f, 20);
        assert!(l.items.iter().any(|c| c.text == "server"));
    }

    #[test]
    fn test_cargo_package() {
        let mut f = Fake::new();
        f.file("/work/Cargo.toml", "[package]\nname = \"app\"\n");
        let l = complete("cargo run -p ", &f, 20);
        assert!(l.items.iter().any(|c| c.text == "app"));
    }

    #[test]
    fn test_python_m_skip() {
        let f = Fake::new();
        let l = complete("python -m ", &f, 20);
        assert!(l.items.is_empty());
    }

    #[test]
    fn test_ssh_hosts() {
        let f = Fake::new();
        let l = complete("ssh pr", &f, 20);
        assert!(l.items.iter().any(|c| c.text == "prod" && c.what == What::Host));
    }

    #[test]
    fn test_scp_hosts_colon_and_files() {
        let mut f = Fake::new();
        f.dir("/work", vec![("a.txt", false, 1)]);
        let l = complete("scp ", &f, 20);
        assert!(l.items.iter().any(|c| c.text == "prod:" && c.what == What::Host));
        assert!(l.items.iter().any(|c| c.text == "a.txt"));
    }

    #[test]
    fn test_tar_archive_first() {
        let mut f = Fake::new();
        f.dir("/work", vec![("a.txt", false, 1), ("b.tar.gz", false, 1)]);
        let l = complete("tar -x ", &f, 20);
        assert_eq!(l.items[0].text, "b.tar.gz");
    }

    #[test]
    fn test_unzip_zip_first() {
        let mut f = Fake::new();
        f.dir("/work", vec![("a.txt", false, 1), ("b.zip", false, 1)]);
        let l = complete("unzip ", &f, 20);
        assert_eq!(l.items[0].text, "b.zip");
    }

    #[test]
    fn test_python_py_first() {
        let mut f = Fake::new();
        f.dir("/work", vec![("a.txt", false, 1), ("b.py", false, 1)]);
        let l = complete("python ", &f, 20);
        assert_eq!(l.items[0].text, "b.py");
    }

    #[test]
    fn test_node_js_first() {
        let mut f = Fake::new();
        f.dir("/work", vec![("a.txt", false, 1), ("b.js", false, 1)]);
        let l = complete("node ", &f, 20);
        assert_eq!(l.items[0].text, "b.js");
    }

    #[test]
    fn test_cat_text_first() {
        let mut f = Fake::new();
        f.dir("/work", vec![("a.bin", false, 1), ("b.txt", false, 1)]);
        let l = complete("cat ", &f, 20);
        assert_eq!(l.items[0].text, "b.txt");
    }

    #[test]
    fn test_open_quote_file_closes() {
        let mut f = Fake::new();
        f.dir("/work", vec![("a b.txt", false, 1)]);
        let l = complete("cat 'a b", &f, 20);
        let c = l.items.iter().find(|c| c.text == "a b.txt").unwrap();
        assert_eq!(c.insert, "'a b.txt' ");
    }

    #[test]
    fn test_open_quote_folder_stays_open() {
        let mut f = Fake::new();
        f.dir("/work", vec![("my dir", true, 0)]);
        let l = complete("cd 'my d", &f, 20);
        let c = l.items.iter().find(|c| c.text == "my dir/").unwrap();
        assert_eq!(c.insert, "'my dir/");
    }

    #[test]
    fn test_replace_counts_raw_chars() {
        let mut f = Fake::new();
        f.dir("/work", vec![("abc", false, 1)]);
        let l = complete("cat 'ab", &f, 20);
        assert_eq!(l.replace, 3);
    }

    #[test]
    fn test_wrapper_sudo() {
        let f = Fake::new();
        let l = complete("sudo gi", &f, 20);
        assert!(l.items.iter().any(|c| c.text == "git"));
    }

    #[test]
    fn test_assignment_skipped() {
        let f = Fake::new();
        let l = complete("FOO=1 gi", &f, 20);
        assert!(l.items.iter().any(|c| c.text == "git"));
    }

    #[test]
    fn test_after_pipe() {
        let f = Fake::new();
        let l = complete("echo hi | gi", &f, 20);
        assert!(l.items.iter().any(|c| c.text == "git"));
    }

    #[test]
    fn test_after_then() {
        let f = Fake::new();
        let l = complete("if true; then gi", &f, 20);
        assert!(l.items.iter().any(|c| c.text == "git"));
    }

    #[test]
    fn test_limit() {
        let mut f = Fake::new();
        f.dir("/work", (0..100).map(|i| (format!("f{}", i), false, 1)).collect::<Vec<_>>().iter().map(|(n, d, s)| (n.as_str(), *d, *s)).collect());
        let l = complete("cat f", &f, 5);
        assert_eq!(l.items.len(), 5);
    }

    #[test]
    fn test_systemctl_no_files() {
        let mut f = Fake::new();
        f.dir("/work", vec![("a.txt", false, 1)]);
        let l = complete("systemctl ", &f, 20);
        assert!(l.items.iter().any(|c| c.text == "status"));
        assert!(!l.items.iter().any(|c| c.text == "a.txt"));
    }

    #[test]
    fn test_docker_no_files() {
        let mut f = Fake::new();
        f.dir("/work", vec![("a.txt", false, 1)]);
        // The docker sub-command list is longer than 20 entries, so "run" (index 32)
        // is cut off by the limit; the point of this test is that no files are offered.
        let l = complete("docker ", &f, 60);
        assert!(l.items.iter().any(|c| c.text == "run"));
        assert!(!l.items.iter().any(|c| c.text == "a.txt"));
    }

    #[test]
    fn test_rsync_hosts_and_files() {
        let mut f = Fake::new();
        f.dir("/work", vec![("a.txt", false, 1)]);
        let l = complete("rsync ", &f, 20);
        assert!(l.items.iter().any(|c| c.text == "prod:"));
        assert!(l.items.iter().any(|c| c.text == "a.txt"));
    }

    #[test]
    fn test_fast_5000() {
        let mut f = Fake::new();
        let entries: Vec<(String, bool, u64)> = (0..5000).map(|i| (format!("file{}", i), false, 1)).collect();
        f.dirs.insert("/work".to_string(), entries);
        let mut best = u128::MAX;
        for _ in 0..5 {
            let start = std::time::Instant::now();
            let l = complete("cat file", &f, 20);
            let dt = start.elapsed().as_millis();
            assert!(!l.items.is_empty());
            if dt < best {
                best = dt;
            }
        }
        // The debug build is slow; the real limit is for the release build.
        // Room for a busy computer: alone it takes 2 to 5 ms.
        assert!(best < if cfg!(debug_assertions) { 200 } else { 40 }, "fastest took {} ms", best);
    }

    #[test]
    fn test_subcommands_not_twice() {
        let mut f = Fake::new();
        f.tables.insert(
            "git".to_string(),
            (vec!["checkout".into(), "switch".into()], vec![], "git".to_string()),
        );
        let l = complete("git ch", &f, 20);
        assert_eq!(l.items.iter().filter(|c| c.text == "checkout").count(), 1);
        assert_eq!(l.items.iter().filter(|c| c.text == "switch").count(), 1);
    }
}
