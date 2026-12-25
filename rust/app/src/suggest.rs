//! Type-ahead suggestions for the shell line (pure logic, no GTK).
//!
//! Port of `vaanam/suggest.py`. Same rule order, same limits, same safety
//! checks. No regex crate: the few patterns are written by hand.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Instant;

const CMDTABLE_JSON: &str = include_str!("../data/cmdtable.json");

const MAX_LINE: usize = 400;
const MAX_PATH_ENTRIES: usize = 2000;
const MAX_SESSION: usize = 200;

const BUILTINS: &[&str] = &[
    "cd", "echo", "export", "source", "alias", "unalias", "history", "exit",
    "type", "which", "eval", "exec", "set", "unset", "pushd", "popd", "jobs",
    "fg", "bg", "kill", "wait", "read", "test", "time", "if", "for", "while",
    "do", "done", "then", "fi", "case", "function",
];

const PREFIX_WORDS: &[&str] = &["sudo", "time", "watch", "nohup", "env"];

const HOST_COMMANDS: &[&str] = &[
    "ssh", "scp", "sftp", "mosh", "ping", "ssh-copy-id",
];

const PATH_COMMANDS: &[&str] = &[
    "cd", "ls", "cat", "less", "vim", "vi", "nano", "code", "rm", "cp", "mv",
    "mkdir", "rmdir", "touch", "source", "bash", "sh", "python", "python3",
    "tar", "unzip", "head", "tail", "grep", "chmod", "chown", "du", "file",
    "open", "xdg-open",
];

const DIR_ONLY: &[&str] = &["cd", "pushd", "rmdir"];

#[derive(Debug, Clone, PartialEq)]
pub struct Suggestion {
    pub text: String,
    pub suffix: String,
    pub source: Source,
    pub hint: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Session,
    History,
    Command,
    Host,
    Sub,
    Path,
}

#[derive(Debug, Clone)]
struct CmdInfo {
    desc: String,
    subs: Vec<String>,
    flags: Vec<String>,
}

/// Parse the compiled-in command table once.
fn cmdtable() -> &'static HashMap<String, CmdInfo> {
    static TABLE: OnceLock<HashMap<String, CmdInfo>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut map = HashMap::new();
        let val: serde_json::Value = match serde_json::from_str(CMDTABLE_JSON) {
            Ok(v) => v,
            Err(_) => return map,
        };
        if let Some(obj) = val.as_object() {
            for (k, v) in obj {
                let desc = v
                    .get("desc")
                    .and_then(|d| d.as_str())
                    .unwrap_or("")
                    .to_string();
                let subs = v
                    .get("subs")
                    .and_then(|s| s.as_array())
                    .map(|a| {
                        a.iter()
                            .filter_map(|x| x.as_str().map(|s| s.to_string()))
                            .collect()
                    })
                    .unwrap_or_default();
                let flags = v
                    .get("flags")
                    .and_then(|s| s.as_array())
                    .map(|a| {
                        a.iter()
                            .filter_map(|x| x.as_str().map(|s| s.to_string()))
                            .collect()
                    })
                    .unwrap_or_default();
                map.insert(k.clone(), CmdInfo { desc, subs, flags });
            }
        }
        map
    })
}

// ---- helpers (same names as the Python) --------------------------------

/// Read up to the last `max_lines` lines of a file, tail-limited to 2 MB.
fn tail_lines(path: &Path, max_lines: usize) -> Vec<String> {
    let size = match std::fs::metadata(path) {
        Ok(m) => m.len(),
        Err(_) => return Vec::new(),
    };
    if size == 0 {
        return Vec::new();
    }
    let limit: u64 = 2 * 1024 * 1024;
    let start = size.saturating_sub(limit);
    let mut file = match std::fs::File::open(path) {
        Ok(f) => f,
        Err(_) => return Vec::new(),
    };
    use std::io::{Read, Seek, SeekFrom};
    if file.seek(SeekFrom::Start(start)).is_err() {
        return Vec::new();
    }
    let mut data = Vec::new();
    if file.read_to_end(&mut data).is_err() {
        return Vec::new();
    }
    if start > 0 {
        if let Some(nl) = data.iter().position(|&b| b == b'\n') {
            data.drain(..=nl);
        }
    }
    let text = String::from_utf8_lossy(&data);
    let mut lines: Vec<String> = text.lines().map(|s| s.to_string()).collect();
    if lines.len() > max_lines {
        let skip = lines.len() - max_lines;
        lines.drain(..skip);
    }
    lines
}

/// True when the string holds a control character (ord < 32 or 127).
fn has_control(s: &str) -> bool {
    s.chars().any(|c| (c as u32) < 32 || (c as u32) == 127)
}

/// Expand a leading `~` or `~/` against `home`.
fn expand_home(path: &str, home: &str) -> String {
    if path == "~" {
        return home.to_string();
    }
    if let Some(rest) = path.strip_prefix("~/") {
        return format!("{}/{}", home, rest);
    }
    if path.starts_with('~') {
        return path.to_string();
    }
    path.to_string()
}

/// Split off the last shell word, respecting quotes and backslashes.
fn last_word(typed: &str) -> (String, String) {
    if typed.is_empty() {
        return (String::new(), String::new());
    }
    let chars: Vec<char> = typed.chars().collect();
    let n = chars.len();
    let mut start = 0usize;
    let mut i = 0usize;
    let mut quote: Option<char> = None;
    while i < n {
        let ch = chars[i];
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        if ch == '\\' {
            i += 2;
            continue;
        }
        if ch == '\'' || ch == '"' {
            quote = Some(ch);
            i += 1;
            continue;
        }
        if ch.is_whitespace() {
            start = i + 1;
            i += 1;
            continue;
        }
        i += 1;
    }
    let s = start.min(n);
    let prefix: String = chars[..s].iter().collect();
    let last: String = chars[s..].iter().collect();
    (prefix, last)
}

/// Remove shell backslash escapes from a single word.
fn unescape_word(word: &str) -> String {
    let chars: Vec<char> = word.chars().collect();
    let n = chars.len();
    let mut out = String::new();
    let mut i = 0usize;
    while i < n {
        let ch = chars[i];
        if ch == '\\' && i + 1 < n {
            out.push(chars[i + 1]);
            i += 2;
            continue;
        }
        out.push(ch);
        i += 1;
    }
    out
}

/// First whitespace-delimited token, or "".
fn first_word(typed: &str) -> String {
    typed.split_whitespace().next().unwrap_or("").to_string()
}

/// Strip leading `sudo`/`time`/`watch`/`nohup`/`env` prefixes.
fn strip_prefixes(typed: &str) -> (String, String) {
    let mut prefix = String::new();
    let mut rest = typed.to_string();
    loop {
        let mut matched = false;
        for word in PREFIX_WORDS {
            if let Some(after) = rest.strip_prefix(word) {
                if let Some(first) = after.chars().next() {
                    if first.is_whitespace() {
                        let ws_len = after
                            .chars()
                            .take_while(|c| c.is_whitespace())
                            .count();
                        let ws_bytes: usize = after
                            .chars()
                            .take(ws_len)
                            .map(|c| c.len_utf8())
                            .sum();
                        prefix.push_str(word);
                        prefix.push_str(&after[..ws_bytes]);
                        rest = after[ws_bytes..].to_string();
                        matched = true;
                        break;
                    }
                }
            }
        }
        if !matched {
            break;
        }
    }
    (prefix, rest)
}

/// Longest common prefix of a list of names.
fn common_prefix(names: &[String]) -> String {
    if names.is_empty() {
        return String::new();
    }
    let mut p = names[0].clone();
    for n in &names[1..] {
        while !p.is_empty() && !n.starts_with(&p) {
            p.pop();
        }
        if p.is_empty() {
            break;
        }
    }
    p
}

/// Strip a zsh extended-history prefix `: 1700000000:0;`.
fn strip_zsh_prefix(line: &str) -> String {
    let bytes = line.as_bytes();
    if bytes.len() < 4 || bytes[0] != b':' || bytes[1] != b' ' {
        return line.to_string();
    }
    let mut i = 2usize;
    let start_digits = i;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if i == start_digits {
        return line.to_string();
    }
    if i >= bytes.len() || bytes[i] != b':' {
        return line.to_string();
    }
    i += 1;
    let start_digits2 = i;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if i == start_digits2 {
        return line.to_string();
    }
    if i >= bytes.len() || bytes[i] != b';' {
        return line.to_string();
    }
    i += 1;
    line[i..].to_string()
}

/// Join zsh history continuation lines: a line ending with a backslash
/// continues on the next line.
fn join_zsh_continuations(lines: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut cur: Option<String> = None;
    for raw in lines {
        let line = raw.trim_end_matches(|c| c == '\r' || c == '\n').to_string();
        match cur.take() {
            Some(mut prev) => {
                if prev.ends_with('\\') {
                    prev.pop();
                }
                prev.push_str(&line);
                if line.ends_with('\\') {
                    cur = Some(prev);
                } else {
                    out.push(prev);
                }
            }
            None => {
                if line.ends_with('\\') {
                    cur = Some(line);
                } else {
                    out.push(line);
                }
            }
        }
    }
    if let Some(prev) = cur {
        out.push(prev);
    }
    out
}

/// Match `^\s*alias\s+([^\s=]+)=` and return the alias name.
fn match_alias(line: &str) -> Option<String> {
    let mut chars = line.chars().peekable();
    while let Some(&c) = chars.peek() {
        if c.is_whitespace() {
            chars.next();
        } else {
            break;
        }
    }
    let rest: String = chars.collect();
    let rest = rest.strip_prefix("alias")?;
    let mut chars2 = rest.chars().peekable();
    let first = chars2.peek()?;
    if !first.is_whitespace() {
        return None;
    }
    loop {
        while let Some(&c) = chars2.peek() {
            if c.is_whitespace() {
                chars2.next();
            } else {
                break;
            }
        }
        if chars2.peek() == Some(&'-') {
            while let Some(&c) = chars2.peek() {
                if c.is_whitespace() {
                    break;
                }
                chars2.next();
            }
            continue;
        }
        break;
    }
    let mut name = String::new();
    while let Some(&c) = chars2.peek() {
        if c.is_whitespace() || c == '=' {
            break;
        }
        name.push(c);
        chars2.next();
    }
    if name.is_empty() {
        return None;
    }
    if chars2.peek() != Some(&'=') {
        return None;
    }
    Some(name)
}

/// True when the name matches `^[A-Za-z0-9._+@%,:=\- ]+$`.
fn is_safe_name(s: &str) -> bool {
    if s.is_empty() {
        return false;
    }
    for c in s.chars() {
        let ok = c.is_ascii_alphanumeric()
            || c == '.'
            || c == '_'
            || c == '+'
            || c == '@'
            || c == '%'
            || c == ','
            || c == ':'
            || c == '='
            || c == '-'
            || c == ' ';
        if !ok {
            return false;
        }
    }
    true
}

// ---- engine ------------------------------------------------------------

pub struct SuggestEngine {
    history_file: Option<PathBuf>,
    max_history: usize,
    path_env: Option<String>,
    path_read: Option<Instant>,
    home: PathBuf,
    history: Vec<String>,
    hist_counts: HashMap<String, usize>,
    commands: HashSet<String>,
    aliases: HashSet<String>,
    hosts: Vec<String>,
    session: Vec<(String, Option<String>)>,
    last_load: Instant,
    last_check: Instant,
    hist_sig: Vec<(PathBuf, u64, u64)>,
}

impl SuggestEngine {
    /// Build an engine. `history_file` None = `$HISTFILE` or `~/.bash_history`.
    /// `path_env` is the PATH string; `home` None = `$HOME`.
    pub fn new(
        history_file: Option<&Path>,
        max_history: usize,
        path_env: Option<&str>,
        home: Option<&Path>,
    ) -> SuggestEngine {
        let home_path = match home {
            Some(h) => h.to_path_buf(),
            None => std::env::var("HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|_| PathBuf::from("/")),
        };
        let hf = match history_file {
            Some(p) => Some(p.to_path_buf()),
            None => {
                let histfile = std::env::var("HISTFILE")
                    .ok()
                    .filter(|s| !s.is_empty())
                    .map(PathBuf::from);
                Some(histfile.unwrap_or_else(|| home_path.join(".bash_history")))
            }
        };
        SuggestEngine {
            history_file: hf,
            max_history,
            path_env: path_env.map(|s| s.to_string()),
            path_read: None,
            home: home_path,
            history: Vec::new(),
            hist_counts: HashMap::new(),
            commands: HashSet::new(),
            aliases: HashSet::new(),
            hosts: Vec::new(),
            session: Vec::new(),
            last_load: Instant::now(),
            last_check: Instant::now(),
            hist_sig: Vec::new(),
        }
    }

    // ---- loading -------------------------------------------------------

    fn history_paths(&self) -> Vec<PathBuf> {
        let mut paths = Vec::new();
        if let Some(ref hf) = self.history_file {
            paths.push(hf.clone());
        }
        let zsh = self.home.join(".zsh_history");
        if zsh.is_file() {
            let zsh_real = std::fs::canonicalize(&zsh).unwrap_or_else(|_| zsh.clone());
            let hf_real = self
                .history_file
                .as_ref()
                .and_then(|p| std::fs::canonicalize(p).ok())
                .unwrap_or_default();
            if zsh_real != hf_real {
                paths.push(zsh);
            }
        }
        paths
    }

    fn history_signature(&self) -> Vec<(PathBuf, u64, u64)> {
        let mut sig = Vec::new();
        for p in self.history_paths() {
            match std::fs::metadata(&p) {
                Ok(st) => {
                    let mtime = st
                        .modified()
                        .ok()
                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                        .map(|d| d.as_nanos() as u64)
                        .unwrap_or(0);
                    sig.push((p, mtime, st.len()));
                }
                Err(_) => sig.push((p, 0, 0)),
            }
        }
        sig
    }

    fn read_history(&self) -> Vec<String> {
        let mut paths = self.history_paths();
        paths.sort_by_key(|p| {
            std::fs::metadata(p)
                .ok()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_nanos() as u64)
                .unwrap_or(0)
        });
        paths.reverse();
        let mut seen: HashSet<String> = HashSet::new();
        let mut out: Vec<String> = Vec::new();
        for p in &paths {
            let is_zsh = p
                .file_name()
                .and_then(|n| n.to_str())
                .map(|n| n == ".zsh_history")
                .unwrap_or(false);
            let lines = tail_lines(p, self.max_history);
            let lines = if is_zsh {
                join_zsh_continuations(&lines)
            } else {
                lines
            };
            for raw in lines.iter().rev() {
                let mut line = raw
                    .trim_end_matches(|c| c == '\r' || c == '\n')
                    .to_string();
                line = strip_zsh_prefix(&line);
                if line.trim().is_empty() {
                    continue;
                }
                if line.len() > MAX_LINE {
                    continue;
                }
                if has_control(&line) {
                    continue;
                }
                if seen.contains(&line) {
                    continue;
                }
                seen.insert(line.clone());
                out.push(line);
                if out.len() >= self.max_history {
                    break;
                }
            }
            if out.len() >= self.max_history {
                break;
            }
        }
        out
    }

    fn read_aliases(&self) -> HashSet<String> {
        let mut names = HashSet::new();
        for fn_name in &[".bashrc", ".bash_aliases", ".zshrc"] {
            let path = self.home.join(fn_name);
            let content = match std::fs::read_to_string(&path) {
                Ok(c) => c,
                Err(_) => continue,
            };
            for line in content.lines() {
                if let Some(name) = match_alias(line) {
                    names.insert(name);
                }
            }
        }
        names
    }

    fn read_path_commands(&self) -> HashSet<String> {
        let mut names = HashSet::new();
        let path = match &self.path_env {
            Some(p) => p.as_str(),
            None => return names,
        };
        for d in path.split(':').filter(|d| !d.is_empty()) {
            // Each folder with a time limit: a dead network folder in PATH must not stop the start.
            let found = crate::disk::ask(d, |d| {
                use std::os::unix::fs::PermissionsExt;
                let mut found = Vec::new();
                let Ok(entries) = std::fs::read_dir(d) else { return found };
                for entry in entries.flatten() {
                    // Follow links: all of Homebrew and half of /usr/bin are links.
                    let Ok(meta) = std::fs::metadata(entry.path()) else { continue };
                    if meta.is_file() && meta.permissions().mode() & 0o111 != 0 {
                        found.extend(entry.file_name().to_str().map(|n| n.to_string()));
                    }
                }
                found
            });
            names.extend(found.unwrap_or_default());
        }
        names
    }

    /// Read history, aliases and PATH commands into the caches.
    pub fn load(&mut self) {
        let hist = self.read_history();
        let mut counts: HashMap<String, usize> = HashMap::new();
        for line in &hist {
            let w = first_word(line);
            if !w.is_empty() {
                *counts.entry(w).or_insert(0) += 1;
            }
        }
        if self.path_read.is_none_or(|t| t.elapsed().as_secs() >= 120) {
            self.commands = self.read_path_commands();
            self.path_read = Some(Instant::now());
        }
        let aliases = self.read_aliases();
        self.history = hist;
        self.hist_counts = counts;
        self.aliases = aliases;
        self.last_load = Instant::now();
        self.hist_sig = self.history_signature();
    }

    /// Reload when the history signature changed, at most once per second.
    fn maybe_reload(&mut self) {
        let now = Instant::now();
        if now.duration_since(self.last_check).as_secs_f64() < 1.0 {
            return;
        }
        self.last_check = now;
        let sig = self.history_signature();
        let stale = sig != self.hist_sig
            || now.duration_since(self.last_load).as_secs_f64() > 120.0;
        if stale {
            self.load();
        }
    }

    // ---- public helpers ------------------------------------------------

    /// Add a line to the session list (newest first, deduplicated).
    pub fn remember(&mut self, line: &str, cwd: Option<&str>) {
        if line.is_empty() || line.trim().is_empty() || line.len() > MAX_LINE {
            return;
        }
        if has_control(line) {
            return;
        }
        let cwd_owned = cwd.map(|s| s.to_string());
        let mut new_session: Vec<(String, Option<String>)> =
            vec![(line.to_string(), cwd_owned)];
        for (l, c) in self.session.drain(..) {
            if l != line {
                new_session.push((l, c));
            }
        }
        if new_session.len() > MAX_SESSION {
            new_session.truncate(MAX_SESSION);
        }
        self.session = new_session;
    }

    /// True when the word is a PATH command, a builtin or an alias.
    pub fn is_command(&self, word: &str) -> bool {
        if word.is_empty() {
            return false;
        }
        self.commands.contains(word)
            || BUILTINS.contains(&word)
            || self.aliases.contains(word)
    }

    /// Every command name the engine knows: PATH commands, aliases,
    /// builtins and the compiled-in table. Used by the fix-it rules to
    /// tell a typo from a command that ran and failed.
    pub fn known_commands(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        for c in &self.commands {
            if seen.insert(c.clone()) {
                out.push(c.clone());
            }
        }
        for c in &self.aliases {
            if seen.insert(c.clone()) {
                out.push(c.clone());
            }
        }
        for c in BUILTINS {
            let s = (*c).to_string();
            if seen.insert(s.clone()) {
                out.push(s);
            }
        }
        for k in cmdtable().keys() {
            if seen.insert(k.clone()) {
                out.push(k.clone());
            }
        }
        out
    }

    /// Number of commands in the compiled-in table.
    pub fn table_len() -> usize {
        cmdtable().len()
    }

    /// The newest `n` history lines, newest first.
    pub fn recent_history(&self, n: usize) -> Vec<String> {
        self.history.iter().take(n).cloned().collect()
    }

    /// Short description from the command table, if any.
    pub fn describe(&self, word: &str) -> Option<String> {
        if word.is_empty() {
            return None;
        }
        let table = cmdtable();
        table.get(word).map(|info| info.desc.clone())
    }

    /// Subcommands, flags and description of a command from the built-in
    /// table. None when the command is not in the table.
    #[allow(dead_code)]
    pub fn table_for(&self, cmd: &str) -> Option<(Vec<String>, Vec<String>, String)> {
        if cmd.is_empty() {
            return None;
        }
        let table = cmdtable();
        table
            .get(cmd)
            .map(|info| (info.subs.clone(), info.flags.clone(), info.desc.clone()))
    }

    /// The next word of a suffix (used for Ctrl+Right accept).
    pub fn next_word(&self, suffix: &str) -> String {
        if suffix.is_empty() {
            return String::new();
        }
        let chars: Vec<char> = suffix.chars().collect();
        let mut i = 0usize;
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        let start_nonspace = i;
        while i < chars.len() && !chars[i].is_whitespace() {
            i += 1;
        }
        if i == start_nonspace {
            return suffix.to_string();
        }
        if i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        chars[..i].iter().collect()
    }

    // ---- suggestion rules ----------------------------------------------

    fn hint_for(&self, line: &str) -> String {
        let (_, rest) = strip_prefixes(line);
        let w = first_word(&rest);
        self.describe(&w).unwrap_or_default()
    }

    fn rule_session(&self, typed: &str, cwd: Option<&str>) -> Option<Suggestion> {
        let mut ordered: Vec<&str> = Vec::new();
        if let Some(c) = cwd {
            for (l, cc) in &self.session {
                if cc.as_deref() == Some(c) {
                    ordered.push(l.as_str());
                }
            }
            for (l, cc) in &self.session {
                if cc.as_deref() != Some(c) {
                    ordered.push(l.as_str());
                }
            }
        } else {
            for (l, _) in &self.session {
                ordered.push(l.as_str());
            }
        }
        for line in ordered {
            if line.len() <= typed.len() {
                continue;
            }
            if !line.starts_with(typed) {
                continue;
            }
            if line.len() == typed.len() + 1 && line.ends_with(' ') {
                continue;
            }
            if line.len() > 120 && typed.len() < 12 {
                continue;
            }
            let suffix = line[typed.len()..].to_string();
            return Some(Suggestion {
                text: line.to_string(),
                suffix,
                source: Source::Session,
                hint: self.hint_for(line),
            });
        }
        None
    }

    fn rule_history(&self, typed: &str) -> Option<Suggestion> {
        if typed.len() < 2 {
            return None;
        }
        for line in &self.history {
            if line.len() <= typed.len() {
                continue;
            }
            if !line.starts_with(typed) {
                continue;
            }
            if line.len() == typed.len() + 1 && line.ends_with(' ') {
                continue;
            }
            if line.len() > 120 && typed.len() < 12 {
                continue;
            }
            let suffix = line[typed.len()..].to_string();
            return Some(Suggestion {
                text: line.clone(),
                suffix,
                source: Source::History,
                hint: self.hint_for(line),
            });
        }
        None
    }

    fn rule_command(&self, typed: &str, remote: bool) -> Option<Suggestion> {
        if typed.len() < 2 || typed.contains(' ') {
            return None;
        }
        let table = cmdtable();
        let mut cands: Vec<String> = Vec::new();
        if remote {
            for k in table.keys() {
                if k.starts_with(typed) && k.len() > typed.len() {
                    cands.push(k.clone());
                }
            }
        } else {
            let mut pool: HashSet<String> = HashSet::new();
            for k in &self.commands {
                pool.insert(k.clone());
            }
            for k in &self.aliases {
                pool.insert(k.clone());
            }
            for k in BUILTINS {
                pool.insert((*k).to_string());
            }
            for k in table.keys() {
                pool.insert(k.clone());
            }
            for k in pool {
                if k.starts_with(typed) && k.len() > typed.len() {
                    cands.push(k);
                }
            }
        }
        if cands.is_empty() {
            return None;
        }
        let best = cands.into_iter().min_by(|a, b| {
            let ca = self.hist_counts.get(a).copied().unwrap_or(0);
            let cb = self.hist_counts.get(b).copied().unwrap_or(0);
            let ra = (
                !ca,
                if table.contains_key(a) { 0 } else { 1 },
                a.len(),
                a.as_str(),
            );
            let rb = (
                !cb,
                if table.contains_key(b) { 0 } else { 1 },
                b.len(),
                b.as_str(),
            );
            ra.cmp(&rb)
        })?;
        let suffix = best[typed.len()..].to_string();
        let hint = self.describe(&best).unwrap_or_default();
        Some(Suggestion {
            text: best,
            suffix,
            source: Source::Command,
            hint,
        })
    }

    fn rule_host(&self, typed: &str) -> Option<Suggestion> {
        let first = first_word(typed);
        if !HOST_COMMANDS.contains(&first.as_str()) {
            return None;
        }
        let (prefix, last) = last_word(typed);
        if last.is_empty() || last.starts_with('-') {
            return None;
        }
        if self.hosts.is_empty() {
            return None;
        }
        if self.hosts.contains(&last) && first != "scp" {
            let text = format!("{} ", typed);
            let hint = self.hint_for(&text);
            return Some(Suggestion {
                text,
                suffix: " ".to_string(),
                source: Source::Host,
                hint,
            });
        }
        let cands: Vec<&String> = self
            .hosts
            .iter()
            .filter(|h| h.starts_with(&last))
            .collect();
        if cands.is_empty() {
            return None;
        }
        let comp = if cands.len() == 1 {
            let mut c = cands[0].clone();
            if first != "scp" && c == last {
                c.push(' ');
            }
            c
        } else {
            let names: Vec<String> = cands.iter().map(|s| (*s).clone()).collect();
            let c = common_prefix(&names);
            if c.len() <= last.len() {
                return None;
            }
            c
        };
        let text = format!("{}{}", prefix, comp);
        if text.len() <= typed.len() {
            return None;
        }
        let suffix = text[typed.len()..].to_string();
        let hint = self.hint_for(&text);
        Some(Suggestion {
            text,
            suffix,
            source: Source::Host,
            hint,
        })
    }

    fn rule_sub(&self, typed: &str) -> Option<Suggestion> {
        let first = first_word(typed);
        let table = cmdtable();
        let entry = table.get(&first)?;
        let rest = if typed.len() > first.len() {
            typed[first.len()..].trim_start()
        } else {
            ""
        };
        let subs = &entry.subs;
        let flags = &entry.flags;
        if rest.is_empty() {
            if subs.is_empty() {
                return None;
            }
            let sub = subs[0].trim_end();
            let text = format!("{} {}", first, sub);
            if text.len() <= typed.len() {
                return None;
            }
            let suffix = sub.to_string();
            let hint = self.describe(&first).unwrap_or_default();
            return Some(Suggestion {
                text,
                suffix,
                source: Source::Sub,
                hint,
            });
        }
        if rest.starts_with('-') {
            for f in flags {
                if f.starts_with(rest) && f.len() > rest.len() {
                    let text = format!("{} {}", first, f.trim_end());
                    let suffix = f[rest.len()..].trim_end().to_string();
                    let hint = self.describe(&first).unwrap_or_default();
                    return Some(Suggestion {
                        text,
                        suffix,
                        source: Source::Sub,
                        hint,
                    });
                }
            }
            return None;
        }
        for s in subs {
            if s.starts_with(rest) && s.len() > rest.len() {
                let text = format!("{} {}", first, s.trim_end());
                let suffix = s[rest.len()..].trim_end().to_string();
                let hint = self.describe(&first).unwrap_or_default();
                return Some(Suggestion {
                    text,
                    suffix,
                    source: Source::Sub,
                    hint,
                });
            }
        }
        None
    }

    fn rule_path(&self, typed: &str, cwd: Option<&str>) -> Option<Suggestion> {
        self.rule_path_with(typed, cwd, crate::os::is_mac())
    }

    fn rule_path_with(
        &self,
        typed: &str,
        cwd: Option<&str>,
        ci: bool,
    ) -> Option<Suggestion> {
        let cwd = cwd?;
        let first = first_word(typed);
        let (prefix, last) = last_word(typed);
        if last.is_empty() {
            return None;
        }
        if !(last.contains('/')
            || last.starts_with('.')
            || last.starts_with('~')
            || PATH_COMMANDS.contains(&first.as_str()))
        {
            return None;
        }
        let (dir_part, name_part_raw) = if let Some(idx) = last.rfind('/') {
            let dp = format!("{}/", &last[..idx]);
            let np = &last[idx + 1..];
            (dp, np.to_string())
        } else {
            (String::new(), last.clone())
        };
        if name_part_raw.is_empty() {
            return None;
        }
        let name_part = unescape_word(&name_part_raw);
        let lookup_dir = unescape_word(&dir_part);
        let expanded = if lookup_dir.starts_with('~') {
            expand_home(&lookup_dir, &self.home.to_string_lossy())
        } else if lookup_dir.starts_with('/') {
            lookup_dir.clone()
        } else if !lookup_dir.is_empty() {
            format!("{}/{}", cwd, lookup_dir)
        } else {
            cwd.to_string()
        };
        let dirs_only = DIR_ONLY.contains(&first.as_str());
        let part_cmp = if ci {
            name_part.to_lowercase()
        } else {
            name_part.clone()
        };
        let (part, hidden) = (part_cmp.clone(), name_part.starts_with('.'));
        let cands: Vec<(String, bool)> = crate::disk::ask(&expanded, move |dir| {
            let mut cands: Vec<(String, bool)> = Vec::new();
            let Ok(entries) = std::fs::read_dir(dir) else { return cands };
            for entry in entries.take(MAX_PATH_ENTRIES).flatten() {
                let Ok(name) = entry.file_name().into_string() else { continue };
                if name.is_empty() || name.starts_with('-') || !is_safe_name(&name) {
                    continue;
                }
                if name.starts_with('.') && !hidden {
                    continue;
                }
                let fits = if ci { name.to_lowercase().starts_with(&part) } else { name.starts_with(&part) };
                if !fits {
                    continue;
                }
                let is_dir = crate::disk::entry_is_dir(&entry);
                if dirs_only && !is_dir {
                    continue;
                }
                cands.push((name, is_dir));
            }
            cands
        })?;
        if cands.is_empty() {
            return None;
        }
        let comp = if cands.len() == 1 {
            let (name, is_dir) = &cands[0];
            let same = if ci {
                name.to_lowercase() == part_cmp
            } else {
                name == &name_part
            };
            if same && !is_dir {
                return None;
            }
            let mut c = name.clone();
            if *is_dir {
                c.push('/');
            }
            c
        } else {
            let names: Vec<String> = cands.iter().map(|(n, _)| n.clone()).collect();
            let lcp = if ci {
                let lower: Vec<String> = names.iter().map(|n| n.to_lowercase()).collect();
                let l = common_prefix(&lower);
                let n_chars = l.chars().count();
                names[0].chars().take(n_chars).collect::<String>()
            } else {
                common_prefix(&names)
            };
            if lcp.chars().count() <= name_part.chars().count() {
                return None;
            }
            lcp
        };
        let comp = comp.replace(' ', "\\ ");
        let full = format!("{}{}", dir_part, comp);
        let text = format!("{}{}", prefix, full);
        if text.len() <= typed.len() {
            return None;
        }
        let suffix = if ci {
            let typed_chars = name_part_raw.chars().count();
            let skip_bytes: usize = comp
                .chars()
                .take(typed_chars)
                .map(|c| c.len_utf8())
                .sum();
            let skip_bytes = skip_bytes.min(comp.len());
            comp[skip_bytes..].to_string()
        } else {
            text[typed.len()..].to_string()
        };
        let hint = self.hint_for(&text);
        Some(Suggestion {
            text,
            suffix,
            source: Source::Path,
            hint,
        })
    }

    /// Main entry: return the best suggestion for the typed line.
    pub fn suggest(
        &mut self,
        typed: &str,
        cwd: Option<&str>,
        remote: bool,
    ) -> Option<Suggestion> {
        self.maybe_reload();
        let res = self.suggest_inner(typed, cwd, remote);
        if let Some(ref s) = res {
            if has_control(&s.text) {
                return None;
            }
        }
        res
    }

    fn suggest_inner(
        &self,
        typed: &str,
        cwd: Option<&str>,
        remote: bool,
    ) -> Option<Suggestion> {
        if typed.is_empty() || typed.trim().is_empty() {
            return None;
        }
        if typed.starts_with(char::is_whitespace) {
            return None;
        }
        if typed.len() > 300 {
            return None;
        }
        if typed.contains('\n') || typed.contains('\r') {
            return None;
        }

        if let Some(s) = self.rule_session(typed, cwd) {
            return Some(s);
        }
        if let Some(s) = self.rule_history(typed) {
            return Some(s);
        }

        let (prefix, rest) = strip_prefixes(typed);
        if !prefix.is_empty() {
            if rest.is_empty() {
                return None;
            }
            let mut s = self.rule_command(&rest, remote);
            if s.is_none() {
                s = self.rule_host(&rest);
            }
            if s.is_none() {
                s = self.rule_sub(&rest);
            }
            if s.is_none() && !remote {
                s = self.rule_path(&rest, cwd);
            }
            let s = s?;
            let text = format!("{}{}", prefix, s.text);
            let suffix = if s.text.starts_with(&rest) {
                s.text[rest.len()..].to_string()
            } else {
                s.suffix.clone()
            };
            return Some(Suggestion {
                text,
                suffix,
                source: s.source,
                hint: s.hint,
            });
        }

        if let Some(s) = self.rule_command(typed, remote) {
            return Some(s);
        }
        if let Some(s) = self.rule_host(typed) {
            return Some(s);
        }
        if let Some(s) = self.rule_sub(typed) {
            return Some(s);
        }
        if !remote {
            if let Some(s) = self.rule_path(typed, cwd) {
                return Some(s);
            }
        }
        None
    }
}

// ---- tests -------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    fn temp_dir() -> PathBuf {
        let id = COUNTER.fetch_add(1, Ordering::SeqCst);
        let p = std::env::temp_dir().join(format!(
            "vaanam-suggest-test-{}-{}",
            std::process::id(),
            id
        ));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).expect("create temp dir");
        p
    }

    struct Fixture {
        home: PathBuf,
        hist: PathBuf,
        work: PathBuf,
        bindir: PathBuf,
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.home);
        }
    }

    fn setup() -> Fixture {
        let home = temp_dir();
        let hist = home.join(".bash_history");
        let lines = [
            "git status",
            "git commit -m \"one\"",
            "docker ps -a",
            "git status",
            "systemctl status nginx",
            "ls -la /var/log",
            "git push origin main",
        ];
        std::fs::write(&hist, lines.join("\n") + "\n").expect("write history");
        let bindir = home.join("bin");
        std::fs::create_dir_all(&bindir).expect("mkdir bin");
        for name in &["gitk", "grep", "python3", "docker"] {
            let p = bindir.join(name);
            std::fs::write(&p, "#!/bin/sh\n").expect("write bin");
            let mut perms = std::fs::metadata(&p).expect("meta").permissions();
            perms.set_mode(0o755);
            std::fs::set_permissions(&p, perms).expect("chmod");
        }
        let work = home.join("work");
        std::fs::create_dir_all(work.join("reports")).expect("mkdir reports");
        for name in &["README.md", "run.sh", ".hidden", "my file.txt"] {
            std::fs::write(work.join(name), "x\n").expect("write work file");
        }
        Fixture {
            home,
            hist,
            work,
            bindir,
        }
    }

    fn engine(fx: &Fixture) -> SuggestEngine {
        let mut e = SuggestEngine::new(
            Some(&fx.hist),
            4000,
            Some(fx.bindir.to_str().unwrap_or("")),
            Some(&fx.home),
        );
        e.load();
        e
    }

    #[test]
    fn empty_and_limits() {
        let fx = setup();
        let mut e = engine(&fx);
        let work = fx.work.to_str().unwrap();
        assert!(e.suggest("", Some(work), false).is_none());
        assert!(e.suggest("   ", Some(work), false).is_none());
        assert!(e.suggest(" ls", Some(work), false).is_none());
        assert!(e.suggest("ls\n", Some(work), false).is_none());
        assert!(e.suggest(&"a".repeat(301), Some(work), false).is_none());
    }

    #[test]
    fn odd_input_no_panic() {
        let fx = setup();
        let mut e = engine(&fx);
        let work = fx.work.to_str().unwrap();
        for s in &[
            "\u{0}",
            "\u{e9}",
            "\u{65e5}\u{672c}\u{8a9e}",
            "a\tb",
            "\u{1f642} x",
            "$(",
            "'",
            "\\",
        ] {
            let _ = e.suggest(s, Some(work), false);
        }
    }

    #[test]
    fn history_rules() {
        let fx = setup();
        let mut e = engine(&fx);
        let work = fx.work.to_str().unwrap();
        let r = e.suggest("git p", Some(work), false).expect("git p");
        assert_eq!(r.text, "git push origin main");
        assert_eq!(r.source, Source::History);
        assert_eq!(r.suffix, r.text["git p".len()..]);
        assert_eq!(format!("git p{}", r.suffix), r.text);

        let r = e.suggest("git s", Some(work), false).expect("git s");
        assert_eq!(r.text, "git status");
        assert_eq!(r.source, Source::History);

        e.remember("git stash pop", Some(work));
        let r = e.suggest("git s", Some(work), false).expect("git s session");
        assert_eq!(r.text, "git stash pop");
        assert_eq!(r.source, Source::Session);
    }

    #[test]
    fn command_rules() {
        let fx = setup();
        let mut e = engine(&fx);
        let work = fx.work.to_str().unwrap();
        let r = e.suggest("gr", Some(work), false).expect("gr");
        assert_eq!(r.text, "grep");
        assert_eq!(r.source, Source::Command);
        assert_eq!(format!("gr{}", r.suffix), r.text);

        let r = e.suggest("g", Some(work), false);
        assert!(r.is_none() || r.map(|s| s.source) != Some(Source::Command));
    }

    #[test]
    fn sub_rules() {
        let fx = setup();
        let mut e = engine(&fx);
        let work = fx.work.to_str().unwrap();
        let r = e.suggest("systemctl re", Some(work), false).expect("systemctl re");
        assert_eq!(r.source, Source::Sub);
        assert!(r.text.starts_with("systemctl re"));
        assert!(!r.hint.is_empty());
        assert_eq!(format!("systemctl re{}", r.suffix), r.text);

        let r = e
            .suggest("systemctl  re", Some(work), false)
            .expect("systemctl double space re");
        assert_eq!(r.source, Source::Sub);
        assert_eq!(r.text, "systemctl restart");
        assert_eq!(r.suffix, "start");
        assert_eq!(format!("systemctl  re{}", r.suffix), "systemctl  restart");

        let r = e.suggest("sudo systemctl re", Some(work), false)
            .expect("sudo systemctl re");
        assert!(r.text.starts_with("sudo systemctl re"));
        assert_eq!(format!("sudo systemctl re{}", r.suffix), r.text);
    }

    #[test]
    fn path_rules_case_insensitive_on_mac() {
        let fx = setup();
        let e = engine(&fx);
        let work = fx.work.to_str().unwrap();
        // "re" matches both README.md and reports/ (a directory), so the
        // common prefix is "re" and there is nothing to add.
        assert!(e.rule_path_with("cat re", Some(work), true).is_none());
        // "rea" matches only README.md, so case-insensitive completion works.
        let r = e
            .rule_path_with("cat rea", Some(work), true)
            .expect("cat rea ci");
        assert_eq!(r.text, "cat README.md");
        assert_eq!(r.suffix, "DME.md");
        assert_eq!(format!("cat rea{}", r.suffix), "cat reaDME.md");
        let r2 = e
            .rule_path_with("cat REA", Some(work), true)
            .expect("cat REA ci");
        assert_eq!(r2.text, "cat README.md");
        assert_eq!(r2.suffix, "DME.md");
        assert_eq!(format!("cat REA{}", r2.suffix), r2.text);
        let r3 = e
            .rule_path_with("cat readme.md", Some(work), true);
        assert!(r3.is_none());
        // Case-sensitive "cat rea" does not match README.md.
        let r4 = e
            .rule_path_with("cat rea", Some(work), false);
        assert!(r4.is_none());
        // Case-sensitive "cat re" matches the directory reports/.
        let r5 = e
            .rule_path_with("cat re", Some(work), false)
            .expect("cat re cs");
        assert_eq!(r5.text, "cat reports/");
        assert_eq!(format!("cat re{}", r5.suffix), r5.text);
    }

    #[test]
    fn path_rules_ci_suffix_after_typed_chars() {
        let fx = setup();
        let e = engine(&fx);
        let work = fx.work.to_str().unwrap();

        // A folder part before the name (Linux itself cannot find a folder with other case).
        std::fs::create_dir_all(fx.work.join("docs")).expect("mkdir docs");
        std::fs::write(fx.work.join("docs/README.md"), "x\n").expect("write docs readme");
        let r = e
            .rule_path_with("cat docs/rea", Some(work), true)
            .expect("cat docs/rea ci");
        assert_eq!(r.text, "cat docs/README.md");
        assert_eq!(r.suffix, "DME.md");
        assert_eq!(format!("cat docs/rea{}", r.suffix), "cat docs/reaDME.md");
    }

    #[test]
    fn zsh_continuation_and_alias_flags() {
        let fx = setup();
        let zsh = fx.home.join(".zsh_history");
        std::fs::write(
            &zsh,
            ": 1700000000:0;git commit -m \"one \\\ntwo\"\n: 1700000001:0;ls -la\n",
        )
        .expect("write zsh");
        let mut e = SuggestEngine::new(
            Some(&zsh),
            4000,
            Some(fx.bindir.to_str().unwrap_or("")),
            Some(&fx.home),
        );
        e.load();
        assert!(e.history.iter().any(|l| l == "git commit -m \"one two\""));
        assert!(e.history.iter().any(|l| l == "ls -la"));
        assert!(!e.history.iter().any(|l| l == "two\""));
        assert_eq!(match_alias("alias -g foo=bar"), Some("foo".to_string()));
        assert_eq!(match_alias("alias -s txt=cat"), Some("txt".to_string()));
        assert_eq!(match_alias("alias -g -s x=y"), Some("x".to_string()));
    }

    #[test]
    fn path_rules() {
        let fx = setup();
        let mut e = engine(&fx);
        let work = fx.work.to_str().unwrap();
        let r = e.suggest("cat RE", Some(work), false).expect("cat RE");
        assert_eq!(r.text, "cat README.md");
        assert_eq!(format!("cat RE{}", r.suffix), r.text);

        let r = e.suggest("cat rea", Some(work), false);
        if let Some(s) = r {
            assert_eq!(format!("cat rea{}", s.suffix), s.text);
        }

        let r = e.suggest("cd re", Some(work), false).expect("cd re");
        assert_eq!(r.text, "cd reports/");
        assert_eq!(format!("cd re{}", r.suffix), r.text);

        let r = e.suggest("cat my", Some(work), false).expect("cat my");
        assert_eq!(r.text, "cat my\\ file.txt");
        assert_eq!(format!("cat my{}", r.suffix), r.text);

        let r = e.suggest("cat my\\ fi", Some(work), false).expect("cat my\\ fi");
        assert_eq!(r.text, "cat my\\ file.txt");
        assert_eq!(format!("cat my\\ fi{}", r.suffix), r.text);

        let r = e.suggest("ls .h", Some(work), false).expect("ls .h");
        assert_eq!(r.text, "ls .hidden");
        assert_eq!(format!("ls .h{}", r.suffix), r.text);

        assert!(e.suggest("cat zz", Some(work), false).is_none());
        assert!(e.suggest("cat RE", Some(work), true).is_none());
    }

    #[test]
    fn unsafe_names() {
        let fx = setup();
        let mut e = engine(&fx);
        let work = fx.work.to_str().unwrap();
        let bad_names = ["x;rm -rf ~", "a$(id)", "b`c`", "d\"e", "-rf"];
        for nm in &bad_names {
            std::fs::write(fx.work.join(nm), "x\n").expect("write bad");
        }
        std::fs::write(fx.work.join("xylophone.txt"), "x\n").expect("write xy");
        for (typed, bad) in &[
            ("cat x", "x;rm -rf ~"),
            ("cat a", "a$(id)"),
            ("cat b", "b`c`"),
            ("cat d", "d\"e"),
            ("cat -", "-rf"),
        ] {
            let r = e.suggest(typed, Some(work), false);
            if let Some(s) = r {
                assert!(!s.text.contains(bad), "{} contains {}", s.text, bad);
            }
        }
        let r = e.suggest("cat xy", Some(work), false).expect("cat xy");
        assert_eq!(r.text, "cat xylophone.txt");
        assert_eq!(format!("cat xy{}", r.suffix), r.text);
    }

    // exact host name also a prefix of another host
    #[test]
    fn host_exact_name_not_renamed() {
        let fx = setup();
        let mut e = engine(&fx);
        let work = fx.work.to_str().unwrap();
        e.hosts = vec!["nova".to_string(), "nova1".to_string()];
        let r = e.suggest("ssh nova", Some(work), false).expect("ssh nova");
        assert_eq!(r.text, "ssh nova ");
        assert_eq!(r.source, Source::Host);
        assert_eq!(r.suffix, " ");
        assert_eq!(format!("ssh nova{}", r.suffix), r.text);
    }

    // tab separator in subcommand line mis-slices rest
    #[test]
    fn sub_rule_tab_separator() {
        let fx = setup();
        let mut e = engine(&fx);
        let work = fx.work.to_str().unwrap();
        let r = e
            .suggest("systemctl\tre", Some(work), false)
            .expect("systemctl tab re");
        assert_eq!(r.source, Source::Sub);
        assert_eq!(r.text, "systemctl restart");
        assert_eq!(r.suffix, "start");
        assert_eq!(format!("systemctl\tre{}", r.suffix), "systemctl\trestart");
    }

    #[test]
    fn host_rules() {
        let fx = setup();
        let mut e = engine(&fx);
        let work = fx.work.to_str().unwrap();
        e.hosts = vec![
            "orion".to_string(),
            "nova1".to_string(),
            "nova2".to_string(),
        ];
        let r = e.suggest("ssh or", Some(work), false).expect("ssh or");
        assert!(r.text.starts_with("ssh orion"));
        assert_eq!(r.source, Source::Host);
        assert_eq!(format!("ssh or{}", r.suffix), r.text);

        let r = e.suggest("ssh nov", Some(work), false).expect("ssh nov");
        assert_eq!(r.text, "ssh nova");
        assert_eq!(r.source, Source::Host);
        assert_eq!(format!("ssh nov{}", r.suffix), r.text);

        let r = e.suggest("ssh bad", Some(work), false);
        if let Some(s) = r {
            assert!(!s.text.contains("bad;host"));
        }
    }

    #[test]
    fn next_word_and_is_command() {
        let fx = setup();
        let e = engine(&fx);
        assert_eq!(e.next_word("tatus --short"), "tatus ");
        assert_eq!(e.next_word(" --short"), " --short");
        assert!(e.is_command("grep"));
        assert!(e.is_command("cd"));
        assert!(!e.is_command("zzzqqq"));
    }

    #[test]
    fn control_char_history() {
        let fx = setup();
        let hist2 = fx.home.join(".bash_history2");
        std::fs::write(
            &hist2,
            "echo \u{1b}[31mred\u{1b}[0m\necho plain\n",
        )
        .expect("write hist2");
        let mut e = SuggestEngine::new(
            Some(&hist2),
            4000,
            Some(fx.bindir.to_str().unwrap_or("")),
            Some(&fx.home),
        );
        e.load();
        let work = fx.work.to_str().unwrap();
        let r = e.suggest("echo ", Some(work), false);
        if let Some(s) = r {
            assert!(!s.text.contains('\u{1b}'));
        }
    }

    #[test]
    fn big_history_fast() {
        let fx = setup();
        let big = fx.home.join(".bash_history3");
        let mut content = String::new();
        for i in 0..150_000 {
            content.push_str(&format!("echo filler line {}\n", i));
        }
        content.push_str("echo newestline\n");
        std::fs::write(&big, content).expect("write big");
        let t0 = Instant::now();
        let mut e = SuggestEngine::new(
            Some(&big),
            4000,
            Some(fx.bindir.to_str().unwrap_or("")),
            Some(&fx.home),
        );
        e.load();
        let dt = t0.elapsed();
        assert!(dt.as_secs_f64() < 1.0, "load took {:?}", dt);
        let work = fx.work.to_str().unwrap();
        let r = e.suggest("echo newest", Some(work), false).expect("echo newest");
        assert_eq!(r.text, "echo newestline");
        assert_eq!(format!("echo newest{}", r.suffix), r.text);
    }

    #[test]
    fn history_untouched() {
        let fx = setup();
        let mut e = engine(&fx);
        let work = fx.work.to_str().unwrap();
        let st0 = std::fs::metadata(&fx.hist).expect("meta0");
        let len0 = st0.len();
        let mtime0 = st0.modified().ok();
        for _ in 0..300 {
            let _ = e.suggest("git s", Some(work), false);
        }
        let st1 = std::fs::metadata(&fx.hist).expect("meta1");
        assert_eq!(st1.len(), len0);
        assert_eq!(st1.modified().ok(), mtime0);
    }

    #[test]
    fn has_control_edges() {
        assert!(!has_control(""));
        assert!(!has_control("plain text"));
        assert!(has_control("\n"));
        assert!(has_control("\t"));
        assert!(has_control("\u{1b}[31m"));
        assert!(has_control("\u{7f}"));
        assert!(!has_control("\u{e9}"));
        assert!(!has_control("\u{65e5}\u{672c}\u{8a9e}"));
        assert!(!has_control("\u{1f642}"));
        assert!(!has_control("e\u{0301}"));
    }

    #[test]
    fn expand_home_edges() {
        let home = "/home/tester";
        assert_eq!(expand_home("~", home), home);
        assert_eq!(expand_home("~/", home), format!("{}/", home));
        assert_eq!(expand_home("~/a", home), format!("{}/a", home));
        assert_eq!(expand_home("~user", home), "~user");
        assert_eq!(expand_home("abc", home), "abc");
        assert_eq!(expand_home("", home), "");
        assert_eq!(expand_home("~x/y", home), "~x/y");
    }

    #[test]
    fn last_word_edges() {
        assert_eq!(last_word(""), (String::new(), String::new()));
        assert_eq!(last_word("abc"), (String::new(), "abc".to_string()));
        assert_eq!(last_word("abc "), ("abc ".to_string(), String::new()));
        assert_eq!(last_word("a b"), ("a ".to_string(), "b".to_string()));
        assert_eq!(last_word("a  b"), ("a  ".to_string(), "b".to_string()));
        assert_eq!(last_word("a \"b c\""), ("a ".to_string(), "\"b c\"".to_string()));
        assert_eq!(last_word("a 'b c'"), ("a ".to_string(), "'b c'".to_string()));
        assert_eq!(last_word("a b\\ c"), ("a ".to_string(), "b\\ c".to_string()));
        assert_eq!(last_word("a \\"), ("a ".to_string(), "\\".to_string()));
        assert_eq!(last_word("a \"unterminated"), ("a ".to_string(), "\"unterminated".to_string()));
        assert_eq!(last_word("a\tb"), ("a\t".to_string(), "b".to_string()));
    }

    #[test]
    fn unescape_word_edges() {
        assert_eq!(unescape_word(""), "");
        assert_eq!(unescape_word("abc"), "abc");
        assert_eq!(unescape_word("a\\ b"), "a b");
        assert_eq!(unescape_word("a\\\\b"), "a\\b");
        assert_eq!(unescape_word("a\\"), "a\\");
        assert_eq!(unescape_word("\\ "), " ");
        assert_eq!(unescape_word("\\n"), "n");
        assert_eq!(unescape_word("\u{65e5}\\ \u{672c}"), "\u{65e5} \u{672c}");
    }

    #[test]
    fn first_word_edges() {
        assert_eq!(first_word(""), "");
        assert_eq!(first_word("   "), "");
        assert_eq!(first_word("abc"), "abc");
        assert_eq!(first_word("  abc  def"), "abc");
        assert_eq!(first_word("\tabc"), "abc");
        assert_eq!(first_word("\u{65e5}\u{672c}\u{8a9e} x"), "\u{65e5}\u{672c}\u{8a9e}");
        assert_eq!(first_word("\u{1f642} x"), "\u{1f642}");
    }

    #[test]
    fn strip_prefixes_edges() {
        assert_eq!(strip_prefixes("ls"), (String::new(), "ls".to_string()));
        assert_eq!(strip_prefixes("sudo ls"), ("sudo ".to_string(), "ls".to_string()));
        assert_eq!(strip_prefixes("sudo time ls"), ("sudo time ".to_string(), "ls".to_string()));
        assert_eq!(strip_prefixes("sudo\tls"), ("sudo\t".to_string(), "ls".to_string()));
        assert_eq!(strip_prefixes("sudo  ls"), ("sudo  ".to_string(), "ls".to_string()));
        assert_eq!(strip_prefixes("sudo"), (String::new(), "sudo".to_string()));
        assert_eq!(strip_prefixes("sudo "), ("sudo ".to_string(), String::new()));
        assert_eq!(strip_prefixes("sudo\t"), ("sudo\t".to_string(), String::new()));
        assert_eq!(strip_prefixes("sudox ls"), (String::new(), "sudox ls".to_string()));
        assert_eq!(strip_prefixes("env sudo ls"), ("env sudo ".to_string(), "ls".to_string()));
    }

    #[test]
    fn common_prefix_edges() {
        assert_eq!(common_prefix(&[]), "");
        assert_eq!(common_prefix(&["abc".to_string()]), "abc");
        assert_eq!(common_prefix(&["abc".to_string(), "abd".to_string()]), "ab");
        assert_eq!(common_prefix(&["abc".to_string(), "xyz".to_string()]), "");
        assert_eq!(common_prefix(&["abc".to_string(), "abcd".to_string()]), "abc");
        assert_eq!(
            common_prefix(&["\u{65e5}\u{672c}".to_string(), "\u{65e5}\u{672c}\u{8a9e}".to_string()]),
            "\u{65e5}\u{672c}"
        );
        assert_eq!(common_prefix(&["a".to_string(), "b".to_string(), "c".to_string()]), "");
    }

    #[test]
    fn strip_zsh_prefix_edges() {
        assert_eq!(strip_zsh_prefix(": 1700000000:0;ls"), "ls");
        assert_eq!(strip_zsh_prefix(": 1700000000:0;"), "");
        assert_eq!(strip_zsh_prefix(": 1:2;echo hi"), "echo hi");
        assert_eq!(strip_zsh_prefix(": 123:0"), ": 123:0");
        assert_eq!(strip_zsh_prefix(": 123:;ls"), ": 123:;ls");
        assert_eq!(strip_zsh_prefix(": :0;ls"), ": :0;ls");
        assert_eq!(strip_zsh_prefix(": 123:0; ls"), " ls");
        assert_eq!(strip_zsh_prefix(": 123:0;ls\n"), "ls\n");
        assert_eq!(strip_zsh_prefix(": 123:0;ls;echo"), "ls;echo");
        assert_eq!(strip_zsh_prefix(": 123:0;: 456:0;ls"), ": 456:0;ls");
        assert_eq!(strip_zsh_prefix(": 123:0;\u{65e5}"), "\u{65e5}");
    }

    #[test]
    fn match_alias_edges() {
        assert_eq!(match_alias("alias ll='ls -l'"), Some("ll".to_string()));
        assert_eq!(match_alias("  alias foo=bar"), Some("foo".to_string()));
        assert_eq!(match_alias("alias"), None);
        assert_eq!(match_alias("alias "), None);
        assert_eq!(match_alias("alias =x"), None);
        assert_eq!(match_alias("aliasx=1"), None);
        assert_eq!(match_alias("alias foo"), None);
        assert_eq!(match_alias("alias foo =bar"), None);
        assert_eq!(match_alias(""), None);
        assert_eq!(match_alias("alias \u{65e5}=x"), Some("\u{65e5}".to_string()));
    }

    #[test]
    fn is_safe_name_edges() {
        assert!(!is_safe_name(""));
        assert!(is_safe_name("a b"));
        assert!(is_safe_name("a-b"));
        assert!(is_safe_name("a=b"));
        assert!(is_safe_name("a:b"));
        assert!(is_safe_name("a,b"));
        assert!(is_safe_name("a%b"));
        assert!(is_safe_name("a@b"));
        assert!(is_safe_name("a+b"));
        assert!(is_safe_name("a.b"));
        assert!(is_safe_name("a_b"));
        assert!(!is_safe_name("a/b"));
        assert!(!is_safe_name("a;b"));
        assert!(!is_safe_name("a$b"));
        assert!(!is_safe_name("a\"b"));
        assert!(!is_safe_name("a`b`"));
        assert!(!is_safe_name("a\nb"));
        assert!(!is_safe_name("a\tb"));
        assert!(!is_safe_name("a\u{65e5}"));
    }

    #[test]
    fn tail_lines_missing_and_empty() {
        let dir = temp_dir();
        let missing = dir.join("no-such-file");
        assert!(tail_lines(&missing, 10).is_empty());
        let empty = dir.join("empty");
        std::fs::write(&empty, "").expect("write empty");
        assert!(tail_lines(&empty, 10).is_empty());
        let small = dir.join("small");
        std::fs::write(&small, "a\nb\nc\n").expect("write small");
        assert_eq!(tail_lines(&small, 2), vec!["b".to_string(), "c".to_string()]);
        assert_eq!(tail_lines(&small, 0).len(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn next_word_edges() {
        let dir = temp_dir();
        let mut e = SuggestEngine::new(
            Some(&dir.join("hist")),
            10,
            Some(""),
            Some(&dir),
        );
        e.load();
        assert_eq!(e.next_word(""), "");
        assert_eq!(e.next_word("abc"), "abc");
        assert_eq!(e.next_word(" abc"), " abc");
        assert_eq!(e.next_word("tatus --short"), "tatus ");
        assert_eq!(e.next_word(" --short"), " --short");
        assert_eq!(e.next_word("\u{65e5}\u{672c} x"), "\u{65e5}\u{672c} ");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn remember_edges() {
        let dir = temp_dir();
        let mut e = SuggestEngine::new(
            Some(&dir.join("hist")),
            10,
            Some(""),
            Some(&dir),
        );
        e.load();
        e.remember("", None);
        e.remember("   ", None);
        e.remember(&"a".repeat(401), None);
        e.remember("echo \u{1b}[31m", None);
        assert!(e.session.is_empty());
        e.remember("ls -la", Some("/tmp"));
        e.remember("ls -la", Some("/tmp"));
        assert_eq!(e.session.len(), 1);
        e.remember("pwd", None);
        assert_eq!(e.session.len(), 2);
        assert_eq!(e.session[0].0, "pwd");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn table_and_describe_edges() {
        assert!(SuggestEngine::table_len() > 0);
        let dir = temp_dir();
        let e = SuggestEngine::new(
            Some(&dir.join("hist")),
            10,
            Some(""),
            Some(&dir),
        );
        assert_eq!(e.describe(""), None);
        assert_eq!(e.describe("zzzqqq-not-a-command"), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn suggest_non_ascii_and_long() {
        let fx = setup();
        let mut e = engine(&fx);
        let work = fx.work.to_str().unwrap();
        for s in &[
            "\u{65e5}\u{672c}\u{8a9e}",
            "\u{1f642}",
            "e\u{0301}",
            "\u{0b95}\u{0b9a}\u{0bb2}\u{0bc8}",
            "cat \u{65e5}",
        ] {
            let _ = e.suggest(s, Some(work), false);
        }
        let long = format!("cat {}", "x".repeat(400));
        assert!(e.suggest(&long, Some(work), false).is_none());
        let _ = e.suggest(&"a".repeat(300), Some(work), false);
        let _ = e.suggest(&"a".repeat(301), Some(work), false);
    }

    #[test]
    fn a_wide_space_first_gives_no_suggestion() {
        let mut e = SuggestEngine::new(None, 100, None, None);
        assert!(e.suggest("\u{3000}ls", Some("/tmp"), false).is_none());
    }

    #[test]
    fn a_program_behind_a_link_is_known_and_a_linked_folder_is_a_folder() {
        use std::os::unix::fs::{symlink, PermissionsExt};
        let d = std::env::temp_dir().join(format!("vaanam-links-{}", std::process::id()));
        std::fs::create_dir_all(d.join("bin")).unwrap();
        std::fs::create_dir_all(d.join("plainfolder")).unwrap();
        std::fs::write(d.join("real-tool"), "x").unwrap();
        std::fs::set_permissions(d.join("real-tool"), std::fs::Permissions::from_mode(0o755)).unwrap();
        let _ = symlink(d.join("real-tool"), d.join("bin/linked-tool"));
        let _ = symlink(d.join("plainfolder"), d.join("linkfolder"));
        let mut e = SuggestEngine::new(None, 100, d.join("bin").to_str(), None);
        e.load();
        assert!(e.is_command("linked-tool"));
        let s = e.rule_path_with("cd linkf", d.to_str(), false).expect("a link to a folder");
        assert!(s.text.ends_with("linkfolder/") || s.suffix.ends_with("older/"), "{:?}", s.suffix);
        let _ = std::fs::remove_dir_all(&d);
    }
}
