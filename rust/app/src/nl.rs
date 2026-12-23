//! Plain-English requests at the shell prompt: fast decision layer (no model, no GTK).
//! Port of vaanam/nl.py rule and recipe tier.

use std::cell::Cell;
use std::collections::HashMap;
use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::sync::OnceLock;
use std::thread;
use std::time::{Duration, Instant};

use regex::Regex;
use serde_json::Value;

// ------------------------------------------------------------------ data

const RECIPES_JSON: &str = include_str!("../data/recipes.json");

#[derive(Debug, Clone)]
pub(crate) struct Method {
    need: String,
    cmd: String,
}

#[derive(Debug, Clone)]
struct Recipe {
    #[allow(dead_code)]
    names: Vec<String>,
    desc: String,
    check: String,
    methods: Vec<Method>,
    uninstall: Vec<Method>,
    update: Vec<Method>,
    note: String,
}

#[derive(Debug, Clone)]
struct Pattern {
    id: String,
    #[allow(dead_code)]
    re: String,
    cmd: String,
    mac: Option<String>,
    desc: String,
    compiled: Option<Regex>,
}

struct Data {
    recipes: HashMap<String, Recipe>,
    #[allow(dead_code)]
    recipe_order: Vec<String>,
    index: HashMap<String, String>,
    index_key: HashMap<String, String>,
    patterns: Vec<Pattern>,
}

static DATA: OnceLock<Data> = OnceLock::new();

fn norm_name(s: &str) -> String {
    let mut out = String::new();
    let mut prev_space = false;
    for c in s.trim().to_lowercase().chars() {
        if c.is_whitespace() {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(c);
            prev_space = false;
        }
    }
    out
}

fn key_of(s: &str) -> String {
    let mut out = String::new();
    for c in s.trim().to_lowercase().chars() {
        if c == ' ' || c == '-' {
            continue;
        }
        out.push(c);
    }
    out
}

fn parse_methods(v: &Value) -> Vec<Method> {
    let mut out = Vec::new();
    if let Some(arr) = v.as_array() {
        for item in arr {
            let need = item.get("need").and_then(|x| x.as_str()).unwrap_or("").to_string();
            let cmd = item.get("cmd").and_then(|x| x.as_str()).unwrap_or("").to_string();
            out.push(Method { need, cmd });
        }
    }
    out
}

fn load_data() -> Data {
    let mut recipes = HashMap::new();
    let mut recipe_order = Vec::new();
    let mut index = HashMap::new();
    let mut index_key = HashMap::new();
    let mut patterns = Vec::new();

    let root: Value = match serde_json::from_str(RECIPES_JSON) {
        Ok(v) => v,
        Err(_) => {
            return Data { recipes, recipe_order, index, index_key, patterns };
        }
    };

    if let Some(recs) = root.get("recipes").and_then(|v| v.as_object()) {
        for (rk, rv) in recs {
            let names: Vec<String> = rv
                .get("names")
                .and_then(|v| v.as_array())
                .map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect())
                .unwrap_or_default();
            let desc = rv.get("desc").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let check = rv.get("check").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let note = rv.get("note").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let methods = rv.get("methods").map(parse_methods).unwrap_or_default();
            let uninstall = rv.get("uninstall").map(parse_methods).unwrap_or_default();
            let update = rv.get("update").map(parse_methods).unwrap_or_default();
            for nm in &names {
                let n = norm_name(nm);
                if !n.is_empty() {
                    index.entry(n).or_insert_with(|| rk.clone());
                }
                let k = key_of(nm);
                if !k.is_empty() {
                    index_key.entry(k).or_insert_with(|| rk.clone());
                }
            }
            let n = norm_name(rk);
            if !n.is_empty() {
                index.entry(n).or_insert_with(|| rk.clone());
            }
            let k = key_of(rk);
            if !k.is_empty() {
                index_key.entry(k).or_insert_with(|| rk.clone());
            }
            recipe_order.push(rk.clone());
            recipes.insert(rk.clone(), Recipe {
                names, desc, check, methods, uninstall, update, note,
            });
        }
    }

    if let Some(pats) = root.get("patterns").and_then(|v| v.as_array()) {
        for pv in pats {
            let id = pv.get("id").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let re = pv.get("re").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let cmd = pv.get("cmd").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let mac = pv.get("mac").and_then(|v| v.as_str()).map(|s| s.to_string());
            let desc = pv.get("desc").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let compiled = if re.is_empty() {
                None
            } else {
                Regex::new(&format!("^(?:{})$", re)).ok()
            };
            patterns.push(Pattern { id, re, cmd, mac, desc, compiled });
        }
    }

    Data { recipes, recipe_order, index, index_key, patterns }
}

fn data() -> &'static Data {
    DATA.get_or_init(load_data)
}

pub fn pattern_count() -> usize {
    data().patterns.len()
}

pub fn recipe_count() -> usize {
    data().recipes.len()
}

// ------------------------------------------------------------------ types

#[derive(Debug, Clone, PartialEq)]
pub struct Intent {
    pub name: String,
    pub query: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Answer {
    pub command: String,
    pub title: String,
    pub note: String,
    pub source: String,
    pub confident: bool,
    pub alternatives: Vec<String>,
    pub intent: Option<Intent>,
}

impl Answer {
    pub(crate) fn new(command: &str, title: &str, note: &str, source: &str, confident: bool, alternatives: Vec<String>) -> Answer {
        Answer {
            command: command.to_string(),
            title: title.to_string(),
            note: note.to_string(),
            source: source.to_string(),
            confident,
            alternatives,
            intent: None,
        }
    }
}

pub type WhichFn = Box<dyn Fn(&str) -> Option<String>>;
pub type RunFn = Box<dyn Fn(&[&str], f64) -> (i32, String)>;

// ------------------------------------------------------------------ helpers

const POLITE: &[&str] = &[
    "please", "can you", "could you", "i want to", "i need to",
    "how do i", "how to", "let's", "hey", "ok",
];

const RAW_BAD: &str = "|&;<>$(){}`\\!*\"\n";

const SHELL_CHARS: &str = "|&;<>$(){}`=";

const REQUEST_WORDS: &[&str] = &[
    "how", "what", "why", "where", "which", "who", "show", "list", "find",
    "tell", "give", "make", "create", "check", "is", "are", "can", "do", "does",
];

const BUILTINS: &[&str] = &[
    "cd", "export", "source", "alias", "unset", "set", "exit", "echo", "eval",
    "exec", "fg", "bg", "jobs", "history", "type", "time", "wait", "kill",
    "test", "read", "printf", "pwd", "pushd", "popd", "umask", "ulimit",
    "trap", "return", "break", "continue", "shift", "local", "declare", "let",
    "if", "for", "while", "do", "done", "then", "fi", "case", "function",
];

const ENGLISH_WORDS: &[&str] = &[
    "is", "are", "the", "on", "my", "me", "what", "whatever", "which", "who",
    "all", "to", "of", "for", "named", "called", "please", "that", "this",
    "in", "with", "from", "running", "using", "how", "much", "many", "any",
    "every", "it", "its", "i", "do", "does", "can", "you", "show", "give",
    "tell", "list", "check",
];

const SHORTCUT_ALL: &[&str] = &[
    "shortcuts", "shortcut", "keyboard shortcuts",
    "show shortcuts", "show keyboard shortcuts", "show me the shortcuts",
    "show the shortcuts", "list shortcuts", "what are the shortcuts",
    "what are the keyboard shortcuts", "hotkeys", "show hotkeys",
    "keybindings", "key bindings", "show keys", "show the keys",
    "what are the keys", "what can i press", "help keys",
    "vaanam help", "vaanam keys",
];

const SHORTCUT_DROP: &[&str] = &["a", "an", "the", "my", "this"];

fn raw_ok(line: &str) -> bool {
    let chars: Vec<char> = line.chars().collect();
    for (i, &ch) in chars.iter().enumerate() {
        if ch == '\'' {
            if i == 0 || i + 1 >= chars.len() {
                return false;
            }
            if !(chars[i - 1].is_alphabetic() && chars[i + 1].is_alphabetic()) {
                return false;
            }
            continue;
        }
        if RAW_BAD.contains(ch) {
            return false;
        }
    }
    for w in line.split_whitespace() {
        if w.starts_with('-') {
            return false;
        }
    }
    true
}

fn normalize(line: &str) -> String {
    let mut s: String = line.trim().to_lowercase();
    // Collapse whitespace
    let mut collapsed = String::with_capacity(s.len());
    let mut prev_space = false;
    for c in s.chars() {
        if c.is_whitespace() {
            if !prev_space {
                collapsed.push(' ');
                prev_space = true;
            }
        } else {
            collapsed.push(c);
            prev_space = false;
        }
    }
    s = collapsed;
    while s.ends_with('?') || s.ends_with('.') || s.ends_with('!') {
        s.pop();
    }
    let mut changed = true;
    while changed && !s.is_empty() {
        changed = false;
        for p in POLITE {
            if s == *p {
                s.clear();
                changed = true;
                break;
            }
            if let Some(rest) = s.strip_prefix(p) {
                if rest.starts_with(' ') {
                    s = rest.trim().to_string();
                    changed = true;
                    break;
                }
            }
        }
    }
    s
}

fn orig_slot(line: &str, value: &str) -> String {
    if value.is_empty() || line.is_empty() {
        return value.to_string();
    }
    let val_tokens: Vec<&str> = value.split_whitespace().collect();
    if val_tokens.is_empty() {
        return value.to_string();
    }
    let mut orig: Vec<(usize, usize, &str)> = Vec::new();
    let mut start: Option<usize> = None;
    for (i, c) in line.char_indices() {
        if c.is_whitespace() {
            if let Some(s) = start.take() {
                orig.push((s, i, &line[s..i]));
            }
        } else if start.is_none() {
            start = Some(i);
        }
    }
    if let Some(s) = start {
        orig.push((s, line.len(), &line[s..]));
    }
    if orig.is_empty() {
        return value.to_string();
    }
    let n = val_tokens.len();
    if orig.len() < n {
        return value.to_string();
    }
    for i in 0..=(orig.len() - n) {
        let mut ok = true;
        let mut end = orig[i + n - 1].1;
        for j in 0..n {
            let ot = orig[i + j].2;
            let vt = val_tokens[j];
            let ol = ot.to_lowercase();
            let vl = vt.to_lowercase();
            if ol == vl {
                continue;
            }
            if j == n - 1 && i + n == orig.len() {
                let stripped = ot.trim_end_matches(|c| c == '?' || c == '.' || c == '!');
                if stripped.to_lowercase() == vl {
                    end = orig[i + j].0 + stripped.len();
                    continue;
                }
            }
            ok = false;
            break;
        }
        if ok {
            return line[orig[i].0..end].to_string();
        }
    }
    value.to_string()
}

pub(crate) fn shell_quote(s: &str) -> String {
    let safe = !s.is_empty()
        && s.chars().all(|c| c.is_ascii_alphanumeric() || "._-+/=:@%".contains(c));
    if safe {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len() + 2);
    out.push('\'');
    for c in s.chars() {
        if c == '\'' {
            out.push_str("'\\''");
        } else {
            out.push(c);
        }
    }
    out.push('\'');
    out
}

pub(crate) fn quote_path(p: &str) -> String {
    if let Some(rest) = p.strip_prefix("~/") {
        format!("~/{}", shell_quote(rest))
    } else {
        shell_quote(p)
    }
}

fn is_linux_only(m: &Method) -> bool {
    let need = m.need.as_str();
    if matches!(
        need,
        "apt" | "apt-get" | "snap" | "dpkg" | "dnf" | "yum" | "pacman" | "zypper" | "systemctl"
    ) {
        return true;
    }
    let cmd = m.cmd.trim_start();
    let prefixes = [
        "sudo apt", "sudo snap", "sudo dpkg", "sudo dnf", "sudo yum", "sudo pacman",
        "sudo zypper", "apt ", "apt-get ", "snap ", "dpkg ", "dnf ", "yum ", "pacman ",
        "zypper ", "systemctl ",
    ];
    prefixes.iter().any(|p| cmd.starts_with(p))
}

fn tool_of(m: &Method) -> String {
    if !m.need.is_empty() {
        return m.need.clone();
    }
    let parts: Vec<&str> = m.cmd.split_whitespace().collect();
    if let Some(first) = parts.first() {
        first.to_string()
    } else {
        "shell".to_string()
    }
}

pub(crate) fn pattern_cmd_by_id(id: &str, mac: bool) -> Option<String> {
    let d = data();
    for pat in &d.patterns {
        if pat.id == id {
            return pattern_cmd(pat, mac).map(|s| s.to_string());
        }
    }
    None
}

fn pattern_cmd(pat: &Pattern, mac: bool) -> Option<&str> {
    if mac {
        if let Some(m) = &pat.mac {
            if !m.is_empty() {
                return Some(m.as_str());
            }
        }
    }
    if pat.cmd.is_empty() {
        None
    } else {
        Some(pat.cmd.as_str())
    }
}

const MAX_OUTPUT: u64 = 8 * 1024 * 1024;

fn run_command(argv: &[&str], timeout: f64) -> (i32, String) {
    if argv.is_empty() {
        return (1, String::new());
    }
    let mut cmd = Command::new(argv[0]);
    for a in &argv[1..] {
        cmd.arg(a);
    }
    cmd.env("LC_ALL", "C");
    cmd.stdin(Stdio::null());
    cmd.stderr(Stdio::null());
    cmd.stdout(Stdio::piped());
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(_) => return (1, String::new()),
    };
    let stdout = child.stdout.take();
    let (tx, rx) = mpsc::channel::<Vec<u8>>();
    if let Some(mut out) = stdout {
        // The reader may block if a grandchild keeps the pipe open, so never join it.
        let _ = thread::Builder::new()
            .name("nl-run-reader".to_string())
            .spawn(move || {
                let mut buf = Vec::new();
                let mut limited = (&mut out).take(MAX_OUTPUT);
                let _ = limited.read_to_end(&mut buf);
                let _ = tx.send(buf);
            });
    } else {
        let _ = tx.send(Vec::new());
    }
    let deadline = Instant::now() + Duration::from_secs_f64(timeout.max(0.0));
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return (1, String::new());
                }
                thread::sleep(Duration::from_millis(20));
            }
            Err(_) => return (1, String::new()),
        }
    };
    let left = deadline.saturating_duration_since(Instant::now());
    let wait = left + Duration::from_millis(200);
    let bytes = match rx.recv_timeout(wait) {
        Ok(b) => b,
        Err(_) => Vec::new(),
    };
    let code = status.code().unwrap_or(1);
    let stdout = String::from_utf8_lossy(&bytes).to_string();
    (code, stdout)
}

// ------------------------------------------------------------------ shortcut_request

fn shortcut_topic_regexes() -> &'static [Regex] {
    static RES: OnceLock<Vec<Regex>> = OnceLock::new();
    RES.get_or_init(|| {
        let pats = [
            r"^(?:shortcut|shortcuts|key|keys) for (?P<x>.+)$",
            r"^what(?:'s| is) the (?:shortcut|key) for (?P<x>.+)$",
            r"^whats the (?:shortcut|key) for (?P<x>.+)$",
            r"^how (?:do i|to|can i) (?P<x>.+)$",
        ];
        pats.iter().filter_map(|p| Regex::new(p).ok()).collect()
    })
}

pub fn shortcut_request(line: &str) -> Option<String> {
    if line.len() > 80 {
        return None;
    }
    for ch in line.chars() {
        if SHELL_CHARS.contains(ch) {
            return None;
        }
    }
    let mut s: String = line.trim().to_lowercase();
    // Collapse whitespace
    let mut collapsed = String::with_capacity(s.len());
    let mut prev_space = false;
    for c in s.chars() {
        if c.is_whitespace() {
            if !prev_space {
                collapsed.push(' ');
                prev_space = true;
            }
        } else {
            collapsed.push(c);
            prev_space = false;
        }
    }
    s = collapsed;
    while s.ends_with('?') || s.ends_with('.') || s.ends_with('!') {
        s.pop();
    }
    s = s.trim().to_string();
    if s.is_empty() {
        return None;
    }
    if SHORTCUT_ALL.contains(&s.as_str()) {
        return Some(String::new());
    }
    for rx in shortcut_topic_regexes() {
        if let Some(caps) = rx.captures(&s) {
            if let Some(m) = caps.name("x") {
                let x = m.as_str().trim();
                let words: Vec<&str> = x
                    .split_whitespace()
                    .filter(|w| !SHORTCUT_DROP.contains(w))
                    .collect();
                let x = words.join(" ");
                if x.is_empty() {
                    continue;
                }
                // keymap.search(x) is not ported yet; assume any non-empty topic matches.
                return Some(x);
            }
        }
    }
    None
}

// ------------------------------------------------------------------ Router

pub struct Router {
    which: WhichFn,
    pub(crate) run: RunFn,
    pub(crate) mac: bool,
    pub(crate) timeout: f64,
    model: Cell<Option<&'static crate::routermodel::ModelRouter>>,
    model_checked: Cell<bool>,
}

impl Router {
    pub fn new() -> Router {
        let which: WhichFn = Box::new(|name: &str| {
            if name.is_empty() || name.contains('/') {
                return None;
            }
            let path = std::env::var_os("PATH")?;
            for dir in std::env::split_paths(&path) {
                let candidate = dir.join(name);
                if let Ok(meta) = std::fs::metadata(&candidate) {
                    if meta.is_file() {
                        use std::os::unix::fs::PermissionsExt;
                        if meta.permissions().mode() & 0o111 != 0 {
                            return Some(candidate.to_string_lossy().to_string());
                        }
                    }
                }
            }
            None
        });
        let run: RunFn = Box::new(run_command);
        Router {
            which,
            run,
            mac: crate::os::is_mac(),
            timeout: 2.5,
            model: Cell::new(None),
            model_checked: Cell::new(false),
        }
    }

    #[cfg(test)]
    pub fn with(which: WhichFn, run: RunFn, mac: bool) -> Router {
        Router {
            which,
            run,
            mac,
            timeout: 2.5,
            model: Cell::new(None),
            model_checked: Cell::new(true),
        }
    }

    fn get_model(&self) -> Option<&'static crate::routermodel::ModelRouter> {
        if let Some(m) = self.model.get() {
            return Some(m);
        }
        if self.model_checked.get() {
            return None;
        }
        self.model_checked.set(true);
        let mode = std::env::var("VAANAM_ROUTER").unwrap_or_else(|_| "auto".to_string());
        let m = crate::routermodel::shared(&mode, 10.0);
        self.model.set(m);
        m
    }

    pub fn model_line(&self) -> String {
        if let Some(m) = self.get_model() {
            return format!("MODEL on {}", m.stats_line());
        }
        let mode = std::env::var("VAANAM_ROUTER").unwrap_or_else(|_| "auto".to_string());
        if mode == "off" {
            "MODEL off (VAANAM_ROUTER=off)".to_string()
        } else {
            "MODEL off (helper or model not found)".to_string()
        }
    }

    pub(crate) fn has(&self, exe: &str) -> bool {
        if exe.is_empty() {
            return true;
        }
        (self.which)(exe).is_some()
    }

    pub(crate) fn path_of(&self, exe: &str) -> Option<String> {
        if exe.is_empty() {
            return None;
        }
        (self.which)(exe)
    }

    pub(crate) fn usable(&self, methods: &[Method]) -> Vec<Method> {
        let mut out = Vec::new();
        for m in methods {
            if self.mac && is_linux_only(m) {
                continue;
            }
            if self.has(&m.need) {
                out.push(m.clone());
            }
        }
        if !self.mac {
            let non_brew: Vec<Method> = out.iter().filter(|m| m.need != "brew").cloned().collect();
            if !non_brew.is_empty() {
                out = non_brew;
            }
        }
        out
    }

    pub(crate) fn recipe_lookup(&self, name: &str) -> Option<String> {
        let d = data();
        let n = norm_name(name);
        if let Some(rk) = d.index.get(&n) {
            return Some(rk.clone());
        }
        let k = key_of(name);
        if let Some(rk) = d.index_key.get(&k) {
            return Some(rk.clone());
        }
        None
    }

    pub(crate) fn recipe_answer(&self, rk: &str, kind: &str, confident: bool) -> Option<Answer> {
        let d = data();
        let rec = d.recipes.get(rk)?;
        let desc = if rec.desc.is_empty() { rk } else { rec.desc.as_str() };
        let check = rec.check.as_str();
        let rnote = rec.note.as_str();
        if kind == "install" {
            let usable = self.usable(&rec.methods);
            let path = if !check.is_empty() { self.path_of(check) } else { None };
            if let Some(p) = path {
                let ups = self.usable(&rec.update);
                if !ups.is_empty() {
                    let m = &ups[0];
                    let alts: Vec<String> = ups[1..].iter().filter(|x| !x.cmd.is_empty()).map(|x| x.cmd.clone()).collect();
                    return Some(Answer::new(
                        &m.cmd,
                        &format!("{}: already installed, update", desc),
                        &format!("already installed: {}", p),
                        "recipe",
                        confident,
                        alts,
                    ));
                }
                return Some(Answer::new(
                    "",
                    &format!("{}: already installed", desc),
                    &format!("already installed: {}", p),
                    "recipe",
                    confident,
                    Vec::new(),
                ));
            }
            if !usable.is_empty() {
                let m = &usable[0];
                let alts: Vec<String> = usable[1..].iter().filter(|x| !x.cmd.is_empty()).map(|x| x.cmd.clone()).collect();
                return Some(Answer::new(
                    &m.cmd,
                    &format!("{}: install with {}", desc, tool_of(m)),
                    rnote,
                    "recipe",
                    confident,
                    alts,
                ));
            }
            let fallback = if self.mac {
                rec.methods.iter().find(|m| !is_linux_only(m))
            } else {
                rec.methods.first()
            };
            if let Some(m) = fallback {
                let note = if !m.need.is_empty() {
                    format!("needs {} first", m.need)
                } else {
                    rnote.to_string()
                };
                return Some(Answer::new(
                    &m.cmd,
                    &format!("{}: install with {}", desc, tool_of(m)),
                    &note,
                    "recipe",
                    confident,
                    Vec::new(),
                ));
            }
            if self.mac {
                return None;
            }
            return Some(Answer::new(
                "",
                &format!("{}: no install method", desc),
                rnote,
                "recipe",
                confident,
                Vec::new(),
            ));
        }
        if kind == "uninstall" {
            let usable = self.usable(&rec.uninstall);
            if !usable.is_empty() {
                let m = &usable[0];
                let alts: Vec<String> = usable[1..].iter().filter(|x| !x.cmd.is_empty()).map(|x| x.cmd.clone()).collect();
                return Some(Answer::new(
                    &m.cmd,
                    &format!("{}: uninstall with {}", desc, tool_of(m)),
                    "",
                    "recipe",
                    confident,
                    alts,
                ));
            }
            let fallback = if self.mac {
                rec.uninstall.iter().find(|m| !is_linux_only(m))
            } else {
                rec.uninstall.first()
            };
            if let Some(m) = fallback {
                let note = if !m.need.is_empty() {
                    format!("needs {} first", m.need)
                } else {
                    String::new()
                };
                return Some(Answer::new(
                    &m.cmd,
                    &format!("{}: uninstall with {}", desc, tool_of(m)),
                    &note,
                    "recipe",
                    confident,
                    Vec::new(),
                ));
            }
            if self.mac {
                return None;
            }
            return Some(Answer::new(
                "",
                &format!("{}: no uninstall method", desc),
                "",
                "recipe",
                confident,
                Vec::new(),
            ));
        }
        if kind == "update" {
            let usable = self.usable(&rec.update);
            if !usable.is_empty() {
                let m = &usable[0];
                let alts: Vec<String> = usable[1..].iter().filter(|x| !x.cmd.is_empty()).map(|x| x.cmd.clone()).collect();
                return Some(Answer::new(
                    &m.cmd,
                    &format!("{}: update with {}", desc, tool_of(m)),
                    rnote,
                    "recipe",
                    confident,
                    alts,
                ));
            }
            let fallback = if self.mac {
                rec.update.iter().find(|m| !is_linux_only(m))
            } else {
                rec.update.first()
            };
            if let Some(m) = fallback {
                let note = if !m.need.is_empty() {
                    format!("needs {} first", m.need)
                } else {
                    rnote.to_string()
                };
                return Some(Answer::new(
                    &m.cmd,
                    &format!("{}: update with {}", desc, tool_of(m)),
                    &note,
                    "recipe",
                    confident,
                    Vec::new(),
                ));
            }
            if self.mac {
                return None;
            }
            return Some(Answer::new(
                "",
                &format!("{}: no update method", desc),
                rnote,
                "recipe",
                confident,
                Vec::new(),
            ));
        }
        None
    }

    pub(crate) fn multi_recipe(&self, name: &str, kind: &str, confident: bool) -> Option<Answer> {
        let split_re = Regex::new(r"\s+(?:and|or)\s+|,\s*").ok()?;
        let parts: Vec<&str> = split_re.split(name).map(|p| p.trim()).filter(|p| !p.is_empty()).collect();
        if parts.len() < 2 {
            return None;
        }
        let mut rks = Vec::new();
        for p in &parts {
            match self.recipe_lookup(p) {
                Some(rk) => rks.push(rk),
                None => return None,
            }
        }
        let mut answers = Vec::new();
        for rk in &rks {
            match self.recipe_answer(rk, kind, confident) {
                Some(a) => answers.push(a),
                None => return None,
            }
        }
        let cmds: Vec<&str> = answers.iter().filter(|a| !a.command.is_empty()).map(|a| a.command.as_str()).collect();
        let titles: Vec<&str> = answers.iter().filter(|a| !a.title.is_empty()).map(|a| a.title.as_str()).collect();
        let notes: Vec<&str> = answers.iter().filter(|a| !a.note.is_empty()).map(|a| a.note.as_str()).collect();
        let all_conf = answers.iter().all(|a| a.confident);
        Some(Answer::new(
            &cmds.join(" && "),
            &titles.join(" + "),
            &notes.join("; "),
            "recipe",
            all_conf,
            Vec::new(),
        ))
    }

    pub(crate) fn install(&self, name: &str, confident: bool) -> Option<Answer> {
        if let Some(rk) = self.recipe_lookup(name) {
            return self.recipe_answer(&rk, "install", confident);
        }
        self.multi_recipe(name, "install", confident)
    }

    pub(crate) fn uninstall(&self, name: &str, confident: bool) -> Option<Answer> {
        if let Some(rk) = self.recipe_lookup(name) {
            return self.recipe_answer(&rk, "uninstall", confident);
        }
        self.multi_recipe(name, "uninstall", confident)
    }

    pub(crate) fn update(&self, name: &str, confident: bool) -> Option<Answer> {
        if let Some(rk) = self.recipe_lookup(name) {
            return self.recipe_answer(&rk, "update", confident);
        }
        self.multi_recipe(name, "update", confident)
    }

    pub(crate) fn check_installed(&self, name: &str) -> Option<Answer> {
        let d = data();
        if let Some(rk) = self.recipe_lookup(name) {
            if let Some(rec) = d.recipes.get(&rk) {
                let check = rec.check.as_str();
                let desc = if rec.desc.is_empty() { rk.as_str() } else { rec.desc.as_str() };
                if !check.is_empty() && check_re().is_match(check) {
                    let path = self.path_of(check);
                    let note = match path {
                        Some(p) => format!("already installed: {}", p),
                        None => String::new(),
                    };
                    return Some(Answer::new(
                        &format!("command -v {} && {} --version", check, check),
                        &format!("{}: check installation", desc),
                        &note,
                        "recipe",
                        true,
                        Vec::new(),
                    ));
                }
                if name_re().is_match(name) {
                    return Some(Answer::new(
                        &format!("command -v {}", name),
                        &format!("{}: check installation", desc),
                        "",
                        "recipe",
                        true,
                        Vec::new(),
                    ));
                }
                return None;
            }
        }
        if name_re().is_match(name) {
            return Some(Answer::new(
                &format!("command -v {}", name),
                &format!("{}: check installation", name),
                "",
                "pattern",
                true,
                Vec::new(),
            ));
        }
        None
    }

    fn patterns(&self, norm: &str, line: &str) -> Option<Answer> {
        let d = data();
        for pat in &d.patterns {
            let rx = match &pat.compiled {
                Some(r) => r,
                None => continue,
            };
            let caps = match rx.captures(norm) {
                Some(c) => c,
                None => continue,
            };
            let mut groups: HashMap<String, String> = HashMap::new();
            let mut ok = true;
            for name in rx.capture_names().flatten() {
                let v = match caps.name(name) {
                    Some(m) => m.as_str(),
                    None => {
                        ok = false;
                        break;
                    }
                };
                let cv = match check_group(name, v) {
                    Some(c) => c,
                    None => {
                        ok = false;
                        break;
                    }
                };
                let cv = orig_slot(line, &cv);
                let cv = if name == "file" || name == "path" || name == "dir" || name == "filename" {
                    quote_path(&cv)
                } else {
                    cv
                };
                groups.insert(name.to_string(), cv);
            }
            if !ok {
                continue;
            }
            let tmpl = match pattern_cmd(pat, self.mac) {
                Some(t) => t,
                None => continue,
            };
            let cmd = match format_template(tmpl, &groups) {
                Some(c) => c,
                None => continue,
            };
            if cmd == norm {
                return None;
            }
            let title = if !pat.desc.is_empty() {
                pat.desc.clone()
            } else if !pat.id.is_empty() {
                pat.id.clone()
            } else {
                "command".to_string()
            };
            let confident = norm.split_whitespace().count() > 1;
            return Some(Answer::new(&cmd, &title, "", "pattern", confident, Vec::new()));
        }
        None
    }

    pub fn quick(&self, line: &str) -> Option<Answer> {
        if line.is_empty() {
            return None;
        }
        if !raw_ok(line) {
            return None;
        }
        let norm = normalize(line);
        if norm.is_empty() {
            return None;
        }
        if let Some(caps) = install_re().captures(&norm) {
            let verb = caps.get(1).map(|m| m.as_str()).unwrap_or("");
            let confident = verb == "install" || verb == "setup" || verb == "set up";
            if let Some(name) = caps.name("name") {
                if let Some(a) = self.install(name.as_str(), confident) {
                    return Some(a);
                }
            }
        }
        if let Some(caps) = uninstall_re().captures(&norm) {
            let verb = caps.get(1).map(|m| m.as_str()).unwrap_or("");
            let confident = verb == "uninstall";
            if let Some(name) = caps.name("name") {
                if let Some(a) = self.uninstall(name.as_str(), confident) {
                    return Some(a);
                }
            }
        }
        if let Some(caps) = update_re().captures(&norm) {
            if let Some(name) = caps.name("name") {
                if let Some(a) = self.update(name.as_str(), true) {
                    return Some(a);
                }
            }
        }
        if let Some(caps) = is_installed_re().captures(&norm) {
            if let Some(name) = caps.name("name") {
                if let Some(a) = self.check_installed(name.as_str()) {
                    return Some(a);
                }
            }
        }
        if let Some(caps) = do_i_have_re().captures(&norm) {
            if let Some(name) = caps.name("name") {
                if let Some(a) = self.check_installed(name.as_str()) {
                    return Some(a);
                }
            }
        }
        if let Some(caps) = where_is_re().captures(&norm) {
            if let Some(name) = caps.name("name") {
                if let Some(a) = self.check_installed(name.as_str()) {
                    return Some(a);
                }
            }
        }
        if let Some(a) = self.patterns(&norm, line) {
            return Some(a);
        }
        None
    }

    pub(crate) fn apt_lookup(&self, name: &str) -> Option<Answer> {
        if !self.has("apt-cache") {
            return None;
        }
        let (code, out) = (self.run)(&["apt-cache", "policy", name], self.timeout);
        if code != 0 {
            return None;
        }
        let mut candidate: Option<String> = None;
        for line in out.lines() {
            let l = line.trim();
            if let Some(rest) = l.strip_prefix("Candidate:") {
                candidate = Some(rest.trim().to_string());
            }
        }
        let cand = candidate?;
        if cand.is_empty() || cand == "(none)" {
            return None;
        }
        Some(Answer::new(
            &format!("sudo apt install {}", name),
            &format!("{}: install with apt", name),
            "",
            "apt",
            true,
            Vec::new(),
        ))
    }

    pub(crate) fn snap_lookup(&self, name: &str) -> Option<Answer> {
        if !self.has("snap") {
            return None;
        }
        let (code, out) = (self.run)(&["snap", "info", name], self.timeout);
        if code != 0 {
            return None;
        }
        let mut verified = false;
        for line in out.lines() {
            let l = line.trim();
            if let Some(rest) = l.strip_prefix("publisher:") {
                let p = rest.trim();
                if p.contains("Canonical") || p.contains('\u{2713}') {
                    verified = true;
                }
            }
        }
        if !verified {
            return None;
        }
        Some(Answer::new(
            &format!("sudo snap install {}", name),
            &format!("{}: install with snap", name),
            "",
            "snap",
            true,
            Vec::new(),
        ))
    }

    pub(crate) fn brew_lookup(&self, name: &str) -> Option<Answer> {
        if !self.has("brew") {
            return None;
        }
        let (code, out) = (self.run)(&["brew", "info", name], self.timeout);
        if code != 0 {
            return None;
        }
        if out.trim().is_empty() {
            return None;
        }
        Some(Answer::new(
            &format!("brew install {}", name),
            &format!("{}: install with brew", name),
            "",
            "brew",
            true,
            Vec::new(),
        ))
    }

    pub fn resolve(&self, line: &str) -> Option<Answer> {
        if line.is_empty() {
            return None;
        }
        if !raw_ok(line) {
            return None;
        }
        if let Some(q) = shortcut_request(line) {
            let mut a = Answer::new("", "shortcuts", "Show the keyboard shortcuts", "rule-intent", true, Vec::new());
            a.intent = Some(Intent { name: "shortcuts".to_string(), query: q });
            return Some(a);
        }
        let mut fallback: Option<Answer> = None;
        match self.quick(line) {
            Some(a) => {
                if a.confident {
                    return Some(a);
                }
                fallback = Some(a);
            }
            None => {
                let norm = normalize(line);
                if !norm.is_empty() {
                    if let Some(caps) = install_re().captures(&norm) {
                        if let Some(name) = caps.name("name") {
                            let nm = name.as_str();
                            if name_re().is_match(nm) {
                                if self.mac {
                                    if let Some(a2) = self.brew_lookup(nm) {
                                        return Some(a2);
                                    }
                                } else {
                                    if let Some(a2) = self.apt_lookup(nm) {
                                        return Some(a2);
                                    }
                                    if let Some(a2) = self.snap_lookup(nm) {
                                        return Some(a2);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        if self.looks_like_request(line, None) {
            if let Some(model) = self.get_model() {
                if let Some((name, args)) = model.ask(line, Duration::from_secs(4)) {
                    if let Some(ans) = crate::routermap::to_answer(self, &name, &args, line) {
                        return Some(ans);
                    }
                    if let Some(intent) = crate::routermap::to_intent(&name, &args, line) {
                        let mut a = Answer::new("", &name, "picked by the on-device model", "model-intent", false, Vec::new());
                        a.intent = Some(intent);
                        return Some(a);
                    }
                }
            }
        }
        fallback
    }

    pub(crate) fn uninstall_lookup(&self, name: &str) -> Option<Answer> {
        if !pkg_re().is_match(name) {
            return None;
        }
        if self.mac {
            let brew = match self.path_of("brew") {
                Some(p) => p,
                None => return None,
            };
            let (code, out) = (self.run)(&[brew.as_str(), "list", "--versions", name], 6.0);
            if code == 0 && !out.trim().is_empty() {
                return Some(Answer::new(
                    &format!("brew uninstall {}", name),
                    &format!("{}: remove the Homebrew package", name),
                    "",
                    "brew",
                    false,
                    Vec::new(),
                ));
            }
            return None;
        }
        let (code, out) = (self.run)(&["dpkg-query", "-W", "-f=${Status}", name], 2.0);
        if code == 0 && out.contains("install ok installed") {
            return Some(Answer::new(
                &format!("sudo apt remove {}", name),
                &format!("{}: remove the Ubuntu package", name),
                "",
                "apt",
                false,
                Vec::new(),
            ));
        }
        let (code, out) = (self.run)(&["snap", "list", name], 3.0);
        if code == 0 && !out.trim().is_empty() {
            return Some(Answer::new(
                &format!("sudo snap remove {}", name),
                &format!("{}: remove the snap package", name),
                "",
                "snap",
                false,
                Vec::new(),
            ));
        }
        None
    }

    pub fn looks_like_request(&self, line: &str, is_command: Option<&dyn Fn(&str) -> bool>) -> bool {
        if line.is_empty() {
            return false;
        }
        let s = line.trim();
        if s.is_empty() {
            return false;
        }
        let words: Vec<&str> = s.split_whitespace().collect();
        if words.is_empty() {
            return false;
        }
        for ch in s.chars() {
            if SHELL_CHARS.contains(ch) {
                return false;
            }
        }
        let first = words[0].to_lowercase();
        let first_is_cmd = match is_command {
            Some(f) => f(&first),
            None => (self.which)(&first).is_some(),
        };
        let mut first_is_cmd = first_is_cmd;
        if BUILTINS.contains(&first.as_str()) {
            first_is_cmd = true;
        }
        if shortcut_request(line).is_some() && !first_is_cmd {
            return true;
        }
        for w in &words {
            if w.starts_with('-') {
                return false;
            }
        }
        for (i, w) in words.iter().enumerate() {
            if w.starts_with('/') || w.starts_with("./") || w.starts_with('~') {
                if i == words.len() - 1 && !first_is_cmd {
                    continue;
                }
                return false;
            }
        }
        if s.ends_with('?') {
            return true;
        }
        if REQUEST_WORDS.contains(&first.as_str()) {
            return true;
        }
        if words.len() == 1 {
            return false;
        }
        if words.len() == 2 {
            if first_is_cmd {
                return false;
            }
            return true;
        }
        if !first_is_cmd {
            return true;
        }
        if words.len() >= 4 {
            let eng = words.iter().filter(|w| ENGLISH_WORDS.contains(&w.to_lowercase().as_str())).count();
            if eng >= 2 {
                return true;
            }
        }
        false
    }
}

// ------------------------------------------------------------------ regexes

fn name_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"^[a-z0-9][a-z0-9._+-]{0,40}$").expect("valid regex"))
}

fn check_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"^[A-Za-z0-9][A-Za-z0-9._+-]*$").expect("valid regex"))
}

fn pkg_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"^[a-z0-9][a-z0-9.+-]{1,40}$").expect("valid regex"))
}

fn port_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"^\d{1,5}$").expect("valid regex"))
}

fn install_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(r"^(install|setup|set up|get|add) (me )?(the )?(?P<name>.+?)( cli| app| on this machine| for me| please)*$").expect("valid regex")
    })
}

fn uninstall_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(r"^(uninstall|remove|delete|get rid of) (me )?(the )?(?P<name>.+?)( cli| app| from this machine| for me| please)*$").expect("valid regex")
    })
}

fn update_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(r"^(update|upgrade) (me )?(the )?(?P<name>.+?)( cli| app| please)*$").expect("valid regex")
    })
}

fn is_installed_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"^is (?P<name>.+?) installed$").expect("valid regex"))
}

fn do_i_have_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"^do i have (?P<name>.+)$").expect("valid regex"))
}

fn where_is_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"^where(?:'s| is) (?P<name>.+)$").expect("valid regex"))
}

fn check_group(k: &str, v: &str) -> Option<String> {
    if k == "port" {
        if !port_re().is_match(v) {
            return None;
        }
        match v.parse::<i32>() {
            Ok(n) if n >= 1 && n <= 65535 => Some(v.to_string()),
            _ => None,
        }
    } else if k == "file" || k == "path" || k == "dir" || k == "filename" {
        Some(v.to_string())
    } else if name_re().is_match(v) {
        Some(v.to_string())
    } else {
        None
    }
}

fn format_template(tmpl: &str, groups: &HashMap<String, String>) -> Option<String> {
    let mut out = String::with_capacity(tmpl.len());
    let mut chars = tmpl.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '{' {
            let mut name = String::new();
            let mut closed = false;
            while let Some(&nc) = chars.peek() {
                chars.next();
                if nc == '}' {
                    closed = true;
                    break;
                }
                name.push(nc);
            }
            if !closed {
                return None;
            }
            match groups.get(&name) {
                Some(v) => out.push_str(v),
                None => return None,
            }
        } else if c == '}' {
            // literal '}' not expected; keep it
            out.push(c);
        } else {
            out.push(c);
        }
    }
    Some(out)
}

// ------------------------------------------------------------------ tests

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn fake_run(argv: &[&str], _timeout: f64) -> (i32, String) {
        if argv.len() >= 3 && argv[0] == "apt-cache" && argv[1] == "policy" {
            let name = argv[2];
            if name == "zzzpkg" {
                return (0, "zzzpkg:\n  Installed: (none)\n  Candidate: 1.2-3\n".to_string());
            }
            if name == "nonepkg" {
                return (0, "nonepkg:\n  Installed: (none)\n  Candidate: (none)\n".to_string());
            }
            return (0, String::new());
        }
        if argv.len() >= 3 && argv[0] == "snap" && argv[1] == "info" {
            let name = argv[2];
            if name == "goodsnap" {
                return (0, "name: goodsnap\npublisher: Canonical\u{2713}\nlatest/stable: 1.0\n".to_string());
            }
            if name == "badsnap" {
                return (0, "name: badsnap\npublisher: Random\nlatest/stable: 1.0\n".to_string());
            }
            return (1, String::new());
        }
        (1, String::new())
    }

    fn mk(mapping: HashMap<&'static str, &'static str>) -> Router {
        let which: WhichFn = Box::new(move |n: &str| mapping.get(n).map(|s| s.to_string()));
        let run: RunFn = Box::new(fake_run);
        Router::with(which, run, false)
    }

    fn base_map() -> HashMap<&'static str, &'static str> {
        let mut m = HashMap::new();
        m.insert("npm", "/usr/bin/npm");
        m.insert("curl", "/usr/bin/curl");
        m.insert("apt-cache", "/usr/bin/apt-cache");
        m.insert("snap", "/usr/bin/snap");
        m
    }

    #[test]
    fn t_install_codex() {
        let r = mk(base_map());
        let a = r.quick("install codex").unwrap();
        assert_eq!(a.command, "npm install -g @openai/codex");
        assert_eq!(a.source, "recipe");
        assert!(a.confident);
    }

    #[test]
    fn t_install_claude() {
        let r = mk(base_map());
        let a = r.quick("Install Claude Code please").unwrap();
        assert!(a.command.contains("claude.ai/install.sh"));
    }

    #[test]
    fn t_claude_already_installed() {
        let mut m = base_map();
        m.insert("claude", "/usr/bin/claude");
        let r = mk(m);
        let a = r.quick("install claude code").unwrap();
        assert!(a.note.contains("already installed"));
    }

    #[test]
    fn t_multi_install() {
        let r = mk(base_map());
        let a = r.quick("install codex and claude").unwrap();
        assert!(a.command.contains("npm install -g @openai/codex"));
        assert!(a.command.contains("claude.ai/install.sh"));
        assert!(a.command.contains(" && "));
    }

    #[test]
    fn t_install_codecs() {
        let r = mk(base_map());
        let a = r.quick("install codecs").unwrap();
        assert_eq!(a.command, "npm install -g @openai/codex");
    }

    #[test]
    fn t_install_cloud_none() {
        let r = mk(base_map());
        assert!(r.quick("install cloud").is_none());
    }

    #[test]
    fn t_missing_tool_note() {
        let r = mk(HashMap::new());
        let a = r.quick("install codex").unwrap();
        assert!(a.note.contains("needs"));
    }

    #[test]
    fn t_uninstall_codex() {
        let r = mk(base_map());
        let a = r.quick("uninstall codex").unwrap();
        assert_eq!(a.command, "npm uninstall -g @openai/codex");
    }

    #[test]
    fn t_port_8080() {
        let r = mk(base_map());
        let a = r.quick("what is using port 8080").unwrap();
        assert!(a.command.contains("8080"));
    }

    #[test]
    fn t_port_99999() {
        let r = mk(base_map());
        if let Some(a) = r.quick("what is using port 99999") {
            assert!(!a.command.contains("rm"));
        }
    }

    #[test]
    fn t_port_injection() {
        let r = mk(base_map());
        if let Some(a) = r.quick("what is using port 80; rm -rf /") {
            assert!(!a.command.contains("rm"));
        }
    }

    #[test]
    fn t_update_system() {
        let r = mk(base_map());
        let a = r.quick("update my system").unwrap();
        assert!(a.command.contains("apt update"));
    }

    #[test]
    fn t_disk_space() {
        let r = mk(base_map());
        let a = r.quick("disk space").unwrap();
        assert_eq!(a.command, "df -h");
    }

    #[test]
    fn t_extract_tar() {
        let r = mk(base_map());
        let a = r.quick("extract backup.tar.gz").unwrap();
        assert!(a.command.contains("tar -xf backup.tar.gz"));
    }

    #[test]
    fn t_unzip() {
        let r = mk(base_map());
        let a = r.quick("extract data.zip").unwrap();
        assert!(a.command.contains("unzip data.zip"));
    }

    #[test]
    fn t_unzip_typed() {
        let r = mk(base_map());
        assert!(r.quick("unzip data.zip").is_none());
    }

    #[test]
    fn t_extract_injection() {
        let r = mk(base_map());
        if let Some(a) = r.quick("extract my file; rm -rf ~") {
            assert!(!a.command.contains(";"));
        }
    }

    #[test]
    fn t_unpack_tilde() {
        let r = mk(base_map());
        let a = r.quick("unpack ~/Downloads/data.tar.gz").unwrap();
        assert_eq!(a.command, "tar -xf ~/Downloads/data.tar.gz");
    }

    #[test]
    fn t_extract_case() {
        let r = mk(base_map());
        let a = r.quick("extract Photos_2025.tar.bz2").unwrap();
        assert_eq!(a.command, "tar -xf Photos_2025.tar.bz2");
    }

    #[test]
    fn t_extract_path_case() {
        let r = mk(base_map());
        let a = r.quick("extract ./dist/App-v3.zip").unwrap();
        assert_eq!(a.command, "unzip ./dist/App-v3.zip");
    }

    #[test]
    fn t_unit_case() {
        let r = mk(base_map());
        let a = r.quick("restart NetworkManager").unwrap();
        assert!(a.command.contains("NetworkManager"));
    }

    #[test]
    fn t_file_with_space_quoted() {
        let r = mk(base_map());
        if let Some(a) = r.quick("extract my file.zip") {
            // shlex-like check: the file name should be one argument
            let cmd = &a.command;
            assert!(cmd.contains("my file.zip") || cmd.contains("'my file.zip'"));
        }
    }

    #[test]
    fn t_quote_path() {
        let q1 = quote_path("my file.zip");
        let q2 = quote_path("it's.zip");
        let q3 = quote_path("~/My Files/a.zip");
        assert_eq!(q1, "'my file.zip'");
        assert_eq!(q2, "'it'\\''s.zip'");
        assert!(q3.starts_with("~/"));
        assert_eq!(&q3[2..], "'My Files/a.zip'");
    }

    #[test]
    fn t_file_with_quote() {
        let r = mk(base_map());
        let a = r.quick("extract it's.zip").unwrap();
        assert!(a.command.contains("it") && a.command.contains("s.zip"));
    }

    #[test]
    fn t_ls_la_none() {
        let r = mk(base_map());
        assert!(r.quick("ls -la").is_none());
    }

    #[test]
    fn t_git_status_none() {
        let r = mk(base_map());
        assert!(r.quick("git status").is_none());
    }

    #[test]
    fn t_normal_commands_none() {
        let r = mk(base_map());
        for line in &[
            "git status", "docker ps", "systemctl status nginx", "ip addr",
            "df -h", "free -h", "ps aux", "git log", "docker system prune",
            "apt update",
        ] {
            assert!(r.quick(line).is_none(), "expected None for {:?}", line);
        }
    }

    #[test]
    fn t_apostrophe() {
        let r = mk(base_map());
        let a = r.quick("what's using port 22?").unwrap();
        assert!(a.command.contains("22"));
    }

    #[test]
    fn t_one_word_not_confident() {
        let r = mk(base_map());
        for word in &["uptime", "gpu", "ram", "who", "reboot", "ls", "top", "git"] {
            if let Some(a) = r.quick(word) {
                assert!(!a.confident, "expected not confident for {:?}", word);
            }
        }
    }

    #[test]
    fn t_empty_none() {
        let r = mk(base_map());
        assert!(r.quick("").is_none());
    }

    #[test]
    fn t_install_alone_none() {
        let r = mk(base_map());
        assert!(r.quick("install").is_none());
    }

    #[test]
    fn t_resolve_htop() {
        let r = mk(base_map());
        let a = r.resolve("install htop").unwrap();
        assert_eq!(a.command, "sudo apt install htop");
        assert_eq!(a.source, "recipe");
    }

    #[test]
    fn t_resolve_apt() {
        let r = mk(base_map());
        let a = r.resolve("install zzzpkg").unwrap();
        assert_eq!(a.command, "sudo apt install zzzpkg");
        assert_eq!(a.source, "apt");
    }

    #[test]
    fn t_resolve_none() {
        let mut m = HashMap::new();
        m.insert("apt-cache", "/usr/bin/apt-cache");
        let r = mk(m);
        assert!(r.resolve("install nonepkg").is_none());
    }

    #[test]
    fn t_resolve_snap() {
        let r = mk(base_map());
        let a = r.resolve("install goodsnap").unwrap();
        assert_eq!(a.command, "sudo snap install goodsnap");
        assert_eq!(a.source, "snap");
    }

    #[test]
    fn t_resolve_bad_snap() {
        let r = mk(base_map());
        assert!(r.resolve("install badsnap").is_none());
    }

    #[test]
    fn t_resolve_random() {
        let r = mk(base_map());
        if let Some(a) = r.resolve("install some-random-npm-thing") {
            assert!(!a.command.contains("npm ") && !a.command.contains("pip ") && !a.command.contains("curl "));
        }
    }

    #[test]
    fn t_bad_name() {
        let r = mk(base_map());
        assert!(r.resolve("install bad;name").is_none());
    }

    #[test]
    fn t_bad_subst() {
        let r = mk(base_map());
        assert!(r.resolve("install $(reboot)").is_none());
    }

    #[test]
    fn t_looks_like_request() {
        let r = mk(base_map());
        let is_cmd = |n: &str| base_map().contains_key(n);
        assert!(r.looks_like_request("how do i see open ports", Some(&is_cmd)));
        assert!(!r.looks_like_request("ls -la /tmp", Some(&is_cmd)));
        assert!(!r.looks_like_request("git commit -m fix", Some(&is_cmd)));
        assert!(r.looks_like_request("show me the biggest files here", Some(&is_cmd)));
        assert!(r.looks_like_request("install codex", Some(&is_cmd)));
        assert!(!r.looks_like_request("cat a | grep b", Some(&is_cmd)));
    }

    #[test]
    fn t_looks_like_request_2() {
        let r = mk(base_map());
        let mut cmd_map = HashMap::new();
        for n in &["git", "ls", "python3", "ssh", "make", "docker", "find", "kill", "echo"] {
            cmd_map.insert(*n, "/usr/bin/x");
        }
        let is_cmd = |n: &str| cmd_map.contains_key(n);
        for line in &[
            "decompress photos.tar.bz2", "wifi scan",
            "kill whatever is on port 3001",
            "unpack ~/Downloads/data.tar.gz", "unpack /tmp/dump.tar",
        ] {
            assert!(r.looks_like_request(line, Some(&is_cmd)), "expected request for {:?}", line);
        }
        for line in &[
            "git status", "ls -la", "cd projects", "echo hello world",
            "make -j8", "python3 app.py", "ssh ops@orion",
            "kill -9 1234", "find . -name x", "docker compose up -d",
        ] {
            assert!(!r.looks_like_request(line, Some(&is_cmd)), "expected not request for {:?}", line);
        }
    }

    #[test]
    fn t_recipes_well_formed() {
        let d = data();
        for (rk, rec) in &d.recipes {
            assert!(!rec.names.is_empty(), "recipe {} has no names", rk);
            assert!(!rec.desc.is_empty(), "recipe {} has no desc", rk);
            for m in &rec.methods {
                assert!(!m.cmd.is_empty() || !m.need.is_empty(), "recipe {} method empty", rk);
            }
            for m in &rec.uninstall {
                assert!(!m.cmd.is_empty() || !m.need.is_empty(), "recipe {} uninstall empty", rk);
            }
            for m in &rec.update {
                assert!(!m.cmd.is_empty() || !m.need.is_empty(), "recipe {} update empty", rk);
            }
        }
        for pat in &d.patterns {
            assert!(pat.compiled.is_some(), "pattern {} failed to compile", pat.id);
        }
    }

    #[test]
    fn t_no_dangerous_commands() {
        let d = data();
        for (rk, rec) in &d.recipes {
            for m in rec.methods.iter().chain(rec.uninstall.iter()).chain(rec.update.iter()) {
                let c = &m.cmd;
                assert!(!c.starts_with("rm "), "recipe {} has rm: {}", rk, c);
                assert!(!c.contains("rm -rf"), "recipe {} has rm -rf: {}", rk, c);
                assert!(!c.contains("mkfs"), "recipe {} has mkfs: {}", rk, c);
                assert!(!c.contains("dd if="), "recipe {} has dd if=: {}", rk, c);
                assert!(!c.contains(":(){"), "recipe {} has fork bomb: {}", rk, c);
            }
        }
        for pat in &d.patterns {
            let c = &pat.cmd;
            assert!(!c.starts_with("rm "), "pattern {} has rm: {}", pat.id, c);
            assert!(!c.contains("rm -rf"), "pattern {} has rm -rf: {}", pat.id, c);
            assert!(!c.contains("mkfs"), "pattern {} has mkfs: {}", pat.id, c);
            assert!(!c.contains("dd if="), "pattern {} has dd if=: {}", pat.id, c);
            assert!(!c.contains(":(){"), "pattern {} has fork bomb: {}", pat.id, c);
        }
    }

    #[test]
    fn t_counts() {
        assert_eq!(recipe_count(), 35);
        assert_eq!(pattern_count(), 56);
    }

    #[test]
    fn t_no_duplicate_names() {
        let d = data();
        let mut seen: HashMap<String, String> = HashMap::new();
        for (rk, rec) in &d.recipes {
            for nm in &rec.names {
                let n = norm_name(nm);
                if let Some(prev) = seen.get(&n) {
                    assert_eq!(prev, rk, "name {:?} appears under {} and {}", n, prev, rk);
                } else {
                    seen.insert(n, rk.clone());
                }
            }
        }
    }

    #[test]
    fn t_mac_update_system() {
        let which: WhichFn = Box::new(|_| None);
        let run: RunFn = Box::new(fake_run);
        let r = Router::with(which, run, true);
        let a = r.quick("update system").unwrap();
        assert_eq!(a.command, "brew update && brew upgrade");
    }

    #[test]
    fn t_linux_update_system() {
        let which: WhichFn = Box::new(|_| None);
        let run: RunFn = Box::new(fake_run);
        let r = Router::with(which, run, false);
        let a = r.quick("update system").unwrap();
        assert_eq!(a.command, "sudo apt update && sudo apt upgrade");
    }

    #[test]
    fn t_who_port_8080() {
        let r = mk(base_map());
        let a = r.quick("who is using port 8080").unwrap();
        assert!(a.command.contains("8080"));
    }

    #[test]
    fn t_long_line_no_panic() {
        let r = mk(base_map());
        let long = "a".repeat(5000);
        let _ = r.quick(&long);
        let emoji = "\u{1F600}\u{1F601}\u{1F602}";
        let _ = r.quick(emoji);
    }

    #[test]
    fn t_shortcut_request() {
        assert_eq!(shortcut_request("shortcuts"), Some(String::new()));
        assert_eq!(shortcut_request("how do i split"), Some("split".to_string()));
        assert_eq!(shortcut_request("ls"), None);
    }

    #[test]
    fn t_new_patterns_linux() {
        let r = mk(base_map());
        let cases = [
            ("battery status", "upower -i \"$(upower -e | grep -m1 BAT)\""),
            ("open this folder", "xdg-open ."),
            ("reveal in finder", "xdg-open ."),
            ("flush dns", "sudo resolvectl flush-caches"),
            ("which dns am i using", "resolvectl dns"),
            ("keep the mac awake", "systemd-inhibit --what=idle:sleep --why=vaanam sleep infinity"),
            ("about this mac", "hostnamectl"),
            ("what is installed", "apt list --installed 2>/dev/null | head -n 50"),
            ("what can be upgraded", "apt list --upgradable"),
            ("remove unused packages", "sudo apt autoremove && sudo apt clean"),
            ("check for updates", "apt list --upgradable"),
            ("copy Notes.TXT to clipboard", "wl-copy < Notes.TXT"),
            ("macos version", "lsb_release -a"),
        ];
        for (line, want) in cases {
            let a = r.quick(line).unwrap_or_else(|| panic!("no answer for {:?}", line));
            assert_eq!(a.command, want, "line {:?}", line);
        }
    }

    #[test]
    fn t_new_patterns_mac() {
        let which: WhichFn = Box::new(|_| None);
        let run: RunFn = Box::new(fake_run);
        let r = Router::with(which, run, true);
        let cases = [
            ("battery status", "pmset -g batt"),
            ("open this folder", "open ."),
            ("reveal in finder", "open ."),
            ("flush dns", "sudo dscacheutil -flushcache; sudo killall -HUP mDNSResponder"),
            ("which dns am i using", "scutil --dns | grep 'nameserver\\[' | sort -u"),
            ("keep the mac awake", "caffeinate -di"),
            ("about this mac", "system_profiler SPHardwareDataType"),
            ("what is installed", "brew list"),
            ("what can be upgraded", "brew outdated"),
            ("remove unused packages", "brew cleanup"),
            ("check for updates", "softwareupdate -l"),
            ("copy Notes.TXT to clipboard", "pbcopy < Notes.TXT"),
            ("macos version", "sw_vers"),
        ];
        for (line, want) in cases {
            let a = r.quick(line).unwrap_or_else(|| panic!("no answer for {:?}", line));
            assert_eq!(a.command, want, "line {:?}", line);
        }
    }

    #[test]
    fn t_new_patterns_no_command() {
        let r = mk(base_map());
        for line in &[
            "copy a;b to clipboard",
            "copy $(reboot) to clipboard",
            "flush",
            "stay",
        ] {
            assert!(r.quick(line).is_none(), "expected no command for {:?}", line);
        }
    }

    #[test]
    fn t_mac_install_no_apt_fallback() {
        let which: WhichFn = Box::new(|_| None);
        let run: RunFn = Box::new(fake_run);
        let r = Router::with(which, run, true);
        for line in &["install htop", "uninstall htop", "update htop"] {
            if let Some(a) = r.quick(line) {
                assert!(!a.command.contains("apt"), "line {:?} got {}", line, a.command);
                assert!(!a.command.contains("snap"), "line {:?} got {}", line, a.command);
                assert!(!a.command.contains("dpkg"), "line {:?} got {}", line, a.command);
                assert!(!a.command.contains("dnf"), "line {:?} got {}", line, a.command);
                assert!(!a.command.contains("systemctl"), "line {:?} got {}", line, a.command);
            }
        }
    }

    #[test]
    fn t_mac_uninstall_lookup_no_brew() {
        let which: WhichFn = Box::new(|_| None);
        let called = std::rc::Rc::new(std::cell::Cell::new(0usize));
        let called_c = called.clone();
        let run: RunFn = Box::new(move |_argv, _t| {
            called_c.set(called_c.get() + 1);
            (1, String::new())
        });
        let r = Router::with(which, run, true);
        assert!(r.uninstall_lookup("htop").is_none());
        assert_eq!(called.get(), 0);
    }

    #[test]
    fn t_mac_uninstall_lookup_uses_brew_path() {
        let which: WhichFn = Box::new(|n: &str| {
            if n == "brew" {
                Some("/opt/homebrew/bin/brew".to_string())
            } else {
                None
            }
        });
        let run: RunFn = Box::new(|argv, _t| {
            if argv.first() == Some(&"/opt/homebrew/bin/brew") {
                return (0, "htop 3.3\n".to_string());
            }
            (1, String::new())
        });
        let r = Router::with(which, run, true);
        let a = r.uninstall_lookup("htop").unwrap();
        assert_eq!(a.command, "brew uninstall htop");
    }

    #[cfg(unix)]
    #[test]
    fn t_run_command_large_output() {
        let (code, out) = run_command(&["sh", "-c", "head -c 200000 /dev/zero"], 5.0);
        assert_eq!(code, 0);
        assert_eq!(out.len(), 200000);
    }

    #[cfg(unix)]
    #[test]
    fn t_run_command_timeout() {
        let start = Instant::now();
        let (code, _out) = run_command(&["sh", "-c", "sleep 5"], 0.3);
        let elapsed = start.elapsed();
        assert_eq!(code, 1);
        assert!(elapsed < Duration::from_secs(2), "took {:?}", elapsed);
    }
}
