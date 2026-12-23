//! Vaanam command router: loads the fine-tuned FunctionGemma 270M and turns one
//! line of plain English into one function call, in-process on the CPU.

use std::collections::HashMap;
use std::path::Path;
use std::time::Instant;

use anyhow::{anyhow, Context, Result};
use candle_core::safetensors::MmapedSafetensors;
use candle_core::{DType, Device, Tensor};
use candle_nn::VarBuilder;
use safetensors::Dtype as SfDtype;
use tokenizers::Tokenizer;

mod gemma3;
use crate::gemma3::{Config, Model};

#[cfg(all(target_os = "linux", target_env = "gnu"))]
fn trim_heap() {
    unsafe extern "C" {
        fn malloc_trim(pad: usize) -> i32;
    }
    unsafe {
        let _ = malloc_trim(0);
    }
}

#[cfg(not(all(target_os = "linux", target_env = "gnu")))]
fn trim_heap() {}

/// Decoding mode: grammar-locked (default) or the old loose restricted pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Grammar,
    Loose,
}

/// Normalize text for the substring rule: lower-case, collapse runs of white
/// space to one space, drop a leading space.
pub fn norm(s: &str) -> String {
    let mut out = String::new();
    let mut prev_space = true;
    for c in s.chars() {
        let lc = c.to_lowercase().next().unwrap_or(c);
        if lc.is_whitespace() {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(lc);
            prev_space = false;
        }
    }
    out
}

/// Token text with the SentencePiece space mark turned into a space.
fn token_text(tokenizer: &Tokenizer, id: u32) -> String {
    match tokenizer.id_to_token(id) {
        Some(t) => t.replace('\u{2581}', " "),
        None => String::new(),
    }
}

/// Find the part of `request` whose normalized form equals `value_norm`.
/// Returns the original-case slice, or None when it is not present.
fn find_original(request: &str, value_norm: &str) -> Option<String> {
    if value_norm.is_empty() {
        return Some(String::new());
    }
    let mut req_norm = String::new();
    let mut map: Vec<usize> = Vec::new();
    let mut prev_space = true;
    for (byte_idx, c) in request.char_indices() {
        let lc = c.to_lowercase().next().unwrap_or(c);
        if lc.is_whitespace() {
            if !prev_space {
                req_norm.push(' ');
                map.push(byte_idx);
                prev_space = true;
            }
        } else {
            req_norm.push(lc);
            map.push(byte_idx);
            prev_space = false;
        }
    }
    let pos = req_norm.find(value_norm)?;
    let start_char = req_norm[..pos].chars().count();
    let end_char = start_char + value_norm.chars().count();
    let start_byte = *map.get(start_char)?;
    let end_byte = if end_char < map.len() {
        map[end_char]
    } else {
        request.len()
    };
    Some(request[start_byte..end_byte].to_string())
}

/// Clean a final value: trim, drop trailing punctuation, lower-case tool names.
fn clean_value(raw: &str, func: &str, arg: &str) -> String {
    let mut v = raw.trim().to_string();
    while let Some(last) = v.chars().last() {
        if matches!(last, '.' | ',' | '?' | '!' | ';' | ':') {
            v.pop();
        } else {
            break;
        }
    }
    let v = v.trim().to_string();
    if arg == "name"
        && matches!(func, "install" | "uninstall" | "update_tool" | "is_installed")
    {
        v.to_lowercase()
    } else {
        v
    }
}

/// Trie over the fixed function-head token sequences.
#[derive(Debug, Clone)]
struct TrieNode {
    children: HashMap<u32, usize>,
    leaf: Option<usize>,
}

#[derive(Debug, Clone)]
struct HeadTrie {
    nodes: Vec<TrieNode>,
}

impl HeadTrie {
    fn new() -> Self {
        Self {
            nodes: vec![TrieNode {
                children: HashMap::new(),
                leaf: None,
            }],
        }
    }

    fn insert(&mut self, seq: &[u32], func_idx: usize) {
        let mut cur = 0usize;
        for &tok in seq {
            let next = match self.nodes[cur].children.get(&tok) {
                Some(&n) => n,
                None => {
                    let n = self.nodes.len();
                    self.nodes.push(TrieNode {
                        children: HashMap::new(),
                        leaf: None,
                    });
                    self.nodes[cur].children.insert(tok, n);
                    n
                }
            };
            cur = next;
        }
        self.nodes[cur].leaf = Some(func_idx);
    }

    fn children(&self, node: usize) -> Vec<(u32, usize)> {
        let mut v: Vec<(u32, usize)> = self.nodes[node]
            .children
            .iter()
            .map(|(&t, &n)| (t, n))
            .collect();
        v.sort_unstable_by_key(|(t, _)| *t);
        v
    }

    fn leaf(&self, node: usize) -> Option<usize> {
        self.nodes[node].leaf
    }
}

/// Memory-mapped token embedding table. Rows are read on demand from the
/// safetensors file; the whole table is never copied into the heap.
pub struct EmbeddingTable {
    mmap: MmapedSafetensors,
    dtype: SfDtype,
    vocab: usize,
    hidden: usize,
}

impl EmbeddingTable {
    pub fn open(path: &Path) -> Result<Self> {
        let mmap = unsafe { MmapedSafetensors::new(path) }
            .with_context(|| format!("cannot mmap {}", path.display()))?;
        let (dtype, vocab, hidden) = {
            let view = mmap
                .get("model.embed_tokens.weight")
                .with_context(|| "missing model.embed_tokens.weight")?;
            let shape = view.shape();
            if shape.len() != 2 {
                return Err(anyhow!("model.embed_tokens.weight is not 2-D"));
            }
            let dtype = view.dtype();
            match dtype {
                SfDtype::F32 | SfDtype::F16 | SfDtype::BF16 => {}
                other => return Err(anyhow!("unsupported embedding dtype {:?}", other)),
            }
            (dtype, shape[0], shape[1])
        };
        Ok(Self {
            mmap,
            dtype,
            vocab,
            hidden,
        })
    }

    pub fn vocab(&self) -> usize {
        self.vocab
    }

    pub fn hidden(&self) -> usize {
        self.hidden
    }

    fn row_f32(data: &[u8], dtype: SfDtype, row: usize, hidden: usize) -> Vec<f32> {
        let elem = match dtype {
            SfDtype::F32 => 4,
            _ => 2,
        };
        let start = row * hidden * elem;
        let slice = &data[start..start + hidden * elem];
        let mut out = Vec::with_capacity(hidden);
        match dtype {
            SfDtype::F32 => {
                for c in slice.chunks_exact(4) {
                    out.push(f32::from_le_bytes([c[0], c[1], c[2], c[3]]));
                }
            }
            SfDtype::F16 => {
                for c in slice.chunks_exact(2) {
                    out.push(half::f16::from_le_bytes([c[0], c[1]]).to_f32());
                }
            }
            SfDtype::BF16 => {
                for c in slice.chunks_exact(2) {
                    out.push(half::bf16::from_le_bytes([c[0], c[1]]).to_f32());
                }
            }
            _ => {}
        }
        out
    }

    /// Read the given token ids as an (n, hidden) F32 tensor on the CPU.
    pub fn rows(&self, ids: &[u32]) -> Result<Tensor> {
        let view = self
            .mmap
            .get("model.embed_tokens.weight")
            .with_context(|| "missing model.embed_tokens.weight")?;
        let data = view.data();
        let mut flat: Vec<f32> = Vec::with_capacity(ids.len() * self.hidden);
        for &id in ids {
            let r = id as usize;
            if r >= self.vocab {
                return Err(anyhow!(
                    "token id {} out of range (vocab {})",
                    id,
                    self.vocab
                ));
            }
            flat.extend_from_slice(&Self::row_f32(data, self.dtype, r, self.hidden));
        }
        Tensor::from_vec(flat, (ids.len(), self.hidden), &Device::Cpu)
            .with_context(|| "cannot build embedding tensor")
    }

    /// Arg-max of the full tied head against `hv`, in chunks of 16,384 rows.
    pub fn argmax_full(&self, hv: &[f32]) -> Result<u32> {
        let chunk = 16384usize;
        let hv_t = Tensor::from_vec(hv.to_vec(), (self.hidden, 1), &Device::Cpu)
            .with_context(|| "cannot build hidden tensor")?;
        let mut best_id = 0u32;
        let mut best_val = f32::NEG_INFINITY;
        let mut start = 0usize;
        while start < self.vocab {
            let end = (start + chunk).min(self.vocab);
            let ids: Vec<u32> = (start..end).map(|i| i as u32).collect();
            let rows = self.rows(&ids)?;
            let scores = rows
                .matmul(&hv_t)
                .with_context(|| "matmul failed")?
                .squeeze(1)
                .with_context(|| "squeeze failed")?
                .to_dtype(DType::F32)
                .with_context(|| "dtype failed")?;
            let vals: Vec<f32> = scores.to_vec1().with_context(|| "to_vec1 failed")?;
            for (i, &v) in vals.iter().enumerate() {
                if v > best_val {
                    best_val = v;
                    best_id = (start + i) as u32;
                }
            }
            start = end;
        }
        Ok(best_id)
    }
}

/// Developer instruction, identical to router/schema.py.
pub const DEV: &str = "You are the command router of a Linux terminal. Answer with one function call.";

/// All 57 functions in the order of the schema spec: (name, argument names).
pub const FUNCTIONS: &[(&str, &[&str])] = &[
    ("install", &["name"]),
    ("uninstall", &["name"]),
    ("update_tool", &["name"]),
    ("is_installed", &["name"]),
    ("update_system", &[]),
    ("reboot", &[]),
    ("port_user", &["port"]),
    ("kill_port", &["port"]),
    ("open_ports", &[]),
    ("my_ip", &[]),
    ("public_ip", &[]),
    ("default_route", &[]),
    ("wifi_networks", &[]),
    ("ping_host", &["host"]),
    ("disk_space", &[]),
    ("biggest_files", &[]),
    ("folder_sizes", &[]),
    ("memory_usage", &[]),
    ("cpu_info", &[]),
    ("gpu_status", &[]),
    ("temperature", &[]),
    ("uptime", &[]),
    ("kernel_version", &[]),
    ("os_version", &[]),
    ("top_mem", &[]),
    ("top_cpu", &[]),
    ("extract", &["file"]),
    ("unit_status", &["unit"]),
    ("unit_restart", &["unit"]),
    ("unit_logs", &["unit"]),
    ("failed_services", &[]),
    ("list_services", &[]),
    ("who", &[]),
    ("list_usb", &[]),
    ("list_disks", &[]),
    ("show_path", &[]),
    ("git_undo_commit", &[]),
    ("git_changes", &[]),
    ("git_log", &["n"]),
    ("find_files", &["name"]),
    ("grep_files", &["name"]),
    ("docker_ps", &[]),
    ("docker_ps_all", &[]),
    ("docker_cleanup", &[]),
    ("python_venv", &[]),
    ("focus_start", &["goal"]),
    ("focus_break", &[]),
    ("focus_skip", &[]),
    ("focus_stop", &[]),
    ("focus_where", &[]),
    ("focus_jot", &["text"]),
    ("focus_next", &[]),
    ("theme", &["name"]),
    ("ssh", &["host"]),
    ("ping_clusters", &["target"]),
    ("shell", &[]),
    ("ask", &[]),
];

const BOS_ID: u32 = 2;
const MAX_REQUEST_CHARS: usize = 400;
const MAX_NEW_TOKENS: usize = 48;

/// One parsed function call. Arguments keep the order in which they were found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Call {
    pub name: String,
    pub args: Vec<(String, String)>,
}

/// Result of routing one request.
#[derive(Debug, Clone)]
pub struct Answer {
    pub call: Option<Call>,
    pub raw: String,
    pub tokens: usize,
    pub ms: f64,
    pub decisions: usize,
    pub forwards: usize,
    pub value_rule: bool,
}

/// Kind of value an argument slot holds. Fixed by the schema.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArgKind {
    Port,
    N,
    Theme,
    Tool,
    Unit,
    Host,
    File,
    Word,
    Goal,
    Text,
    Target,
}

/// The kind of every (function, argument) pair in the schema.
pub fn arg_kind(func: &str, arg: &str) -> ArgKind {
    match (func, arg) {
        ("port_user", "port") | ("kill_port", "port") => ArgKind::Port,
        ("git_log", "n") => ArgKind::N,
        ("theme", "name") => ArgKind::Theme,
        ("install", "name")
        | ("uninstall", "name")
        | ("update_tool", "name")
        | ("is_installed", "name") => ArgKind::Tool,
        ("unit_status", "unit") | ("unit_restart", "unit") | ("unit_logs", "unit") => {
            ArgKind::Unit
        }
        ("ping_host", "host") | ("ssh", "host") => ArgKind::Host,
        ("extract", "file") => ArgKind::File,
        ("find_files", "name") | ("grep_files", "name") => ArgKind::Word,
        ("focus_start", "goal") => ArgKind::Goal,
        ("focus_jot", "text") => ArgKind::Text,
        ("ping_clusters", "target") => ArgKind::Target,
        _ => ArgKind::Word,
    }
}

const THEMES: &[&str] = &[
    "ursid", "sky", "aurora", "nebula", "horizon", "abyss", "ember", "void",
    "mecha", "singularity", "monsoon", "kolam",
    "karthigai", "kurinji", "mullai", "marutham", "neithal",
    "paalai", "margazhi", "koodal", "vizha",
];

const STOP_WORDS: &[&str] = &[
    "the", "a", "an", "my", "this", "that", "it", "on", "of", "for", "to", "in", "is", "up",
    "me", "here", "there", "please", "pls", "service", "daemon", "server", "machine", "box",
    "host", "file", "archive", "output", "log", "logs", "status",
];

const UNIT_HOST_STOP: &[&str] = &[
    "tail", "show", "check", "restart", "start", "stop", "status", "logs", "journal", "print",
    "see", "get", "give", "tell", "what", "did", "does", "why", "how", "about", "say", "says",
    "from", "with", "and", "running", "alive", "online", "reachable", "connect", "login", "log",
    "into", "onto", "open", "hop", "ssh", "ping", "mind", "checking", "recent", "messages",
    "look", "please", "yo", "hey", "can", "you", "could", "would", "i", "need", "want", "some",
    "any", "been", "being", "acting",
];

const MULTIWORD_TOOLS: &[&str] = &[
    "claude code",
    "visual studio code",
    "vs code",
    "github cli",
    "google chrome",
    "android studio",
    "docker compose",
    "docker desktop",
    "sublime text",
    "intellij idea",
    "node js",
    "open code",
    "gemini cli",
    "codex cli",
    "obs studio",
    "libre office",
    "vlc media player",
    "tailscale ssh",
];

const TARGET_STOP: &[&str] = &[
    "cluster", "clusters", "check", "health", "ping", "status", "alive", "reachable", "up",
    "down", "are", "my", "all", "the", "every", "each", "both", "responds", "respond",
    "answer", "answers", "ok", "okay", "healthy", "test", "working", "work", "now", "again",
    "today", "still", "quick",
];



/// One word of the normalized request: byte span and edge-trimmed form.
/// `trimmed` keeps a trailing possessive; `trimmed_no_poss` strips a trailing
/// `'s` / `’s` (or bare apostrophe) before the other trailing punctuation.
#[derive(Debug, Clone)]
pub struct WordInfo {
    pub start: usize,
    pub end: usize,
    pub trimmed_start: usize,
    pub trimmed_end: usize,
    pub trimmed: String,
    pub trimmed_no_poss_start: usize,
    pub trimmed_no_poss_end: usize,
    pub trimmed_no_poss: String,
}

fn is_lead_punct(c: char) -> bool {
    matches!(c, '"' | '\'' | '(' | '[')
}

fn is_trail_punct(c: char) -> bool {
    matches!(c, '.' | ',' | ';' | ':' | '!' | '?' | ')' | '"' | '\'' | ']')
}

/// Split the normalized request into words with byte spans and trimmed forms.
pub fn word_spans(req_norm: &str) -> Vec<WordInfo> {
    let mut out = Vec::new();
    let bytes = req_norm.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b' ' {
            i += 1;
            continue;
        }
        let start = i;
        while i < bytes.len() && bytes[i] != b' ' {
            i += 1;
        }
        let end = i;
        let word = &req_norm[start..end];
        let mut ts = start;
        let mut te = end;
        loop {
            let mut changed = false;
            if ts < te {
                let c = req_norm[ts..].chars().next().unwrap_or('\0');
                if is_lead_punct(c) {
                    ts += c.len_utf8();
                    changed = true;
                }
            }
            if ts < te {
                let c = req_norm[..te].chars().last().unwrap_or('\0');
                if is_trail_punct(c) {
                    te -= c.len_utf8();
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        let trimmed = req_norm[ts..te].to_string();

        // Possessive-stripped variant: strip trailing 's / ’s (or a bare
        // apostrophe) before the other trailing punctuation rules.
        let mut ts2 = start;
        let mut te2 = end;
        loop {
            let mut changed = false;
            if ts2 < te2 {
                let c = req_norm[ts2..].chars().next().unwrap_or('\0');
                if is_lead_punct(c) {
                    ts2 += c.len_utf8();
                    changed = true;
                }
            }
            if ts2 < te2 {
                let slice = &req_norm[ts2..te2];
                if slice.ends_with("'s") {
                    te2 -= 2;
                    changed = true;
                } else if slice.ends_with("’s") {
                    te2 -= "’s".len();
                    changed = true;
                } else if slice.ends_with('\'') {
                    te2 -= 1;
                    changed = true;
                } else if slice.ends_with('’') {
                    te2 -= '’'.len_utf8();
                    changed = true;
                }
            }
            if ts2 < te2 {
                let c = req_norm[..te2].chars().last().unwrap_or('\0');
                if is_trail_punct(c) {
                    te2 -= c.len_utf8();
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        let trimmed_no_poss = req_norm[ts2..te2].to_string();

        out.push(WordInfo {
            start,
            end,
            trimmed_start: ts,
            trimmed_end: te,
            trimmed,
            trimmed_no_poss_start: ts2,
            trimmed_no_poss_end: te2,
            trimmed_no_poss,
        });
    }
    out
}

/// Number of space-separated words in a normalized value.
fn word_count(n: &str) -> usize {
    n.split(' ').filter(|s| !s.is_empty()).count()
}

/// True when `n` occurs in `req_norm` starting at a word start (rule 1).
fn placement_start_ok(req_norm: &str, words: &[WordInfo], n: &str) -> bool {
    if n.is_empty() {
        return true;
    }
    for w in words {
        let ts = w.trimmed_start;
        if req_norm[ts..].starts_with(n) {
            return true;
        }
    }
    false
}

/// True when `n` occurs in `req_norm` starting at a word start and ending at a
/// word end or trimmed word end (rules 1 and 2). When `no_poss` is true the
/// possessive-stripped word end is also accepted.
fn placement_end_ok(req_norm: &str, words: &[WordInfo], n: &str, no_poss: bool) -> bool {
    if n.is_empty() {
        return true;
    }
    for w in words {
        let ts = w.trimmed_start;
        if req_norm[ts..].starts_with(n) {
            let end = ts + n.len();
            if words.iter().any(|w2| {
                w2.end == end
                    || if no_poss {
                        w2.trimmed_no_poss_end == end
                    } else {
                        w2.trimmed_end == end
                    }
            }) {
                return true;
            }
        }
    }
    false
}

/// True when `n` is a valid value for `kind` (rules 3), ignoring placement.
fn kind_value_ok(kind: ArgKind, n: &str) -> bool {
    if n.is_empty() {
        return matches!(kind, ArgKind::Goal);
    }
    let wc = word_count(n);
    match kind {
        ArgKind::Port | ArgKind::N => {
            wc == 1 && n.chars().all(|c| c.is_ascii_digit())
        }
        ArgKind::Theme => wc == 1 && THEMES.contains(&n),
        ArgKind::Tool => wc >= 1 && wc <= 3,
        ArgKind::Unit | ArgKind::Host => {
            wc == 1 && !STOP_WORDS.contains(&n) && !UNIT_HOST_STOP.contains(&n)
        }
        ArgKind::File => wc == 1 && !STOP_WORDS.contains(&n),
        ArgKind::Word => wc >= 1 && wc <= 4,
        ArgKind::Goal | ArgKind::Text => wc >= 1 && wc <= 16,
        ArgKind::Target => {
            if n == "all" {
                true
            } else {
                wc == 1 && !STOP_WORDS.contains(&n) && !TARGET_STOP.contains(&n)
            }
        }
    }
}

/// True when a word looks like a file name (contains '.', '/' or starts with '~').
fn looks_like_file(w: &str) -> bool {
    w.contains('.') || w.contains('/') || w.starts_with('~')
}

/// True when the request has at least one file-like word.
fn has_file_like(words: &[WordInfo]) -> bool {
    words.iter().any(|w| looks_like_file(&w.trimmed_no_poss))
}

/// True when `n` is a valid value for `kind` and has a valid placement.
fn value_ok(req_norm: &str, words: &[WordInfo], kind: ArgKind, n: &str) -> bool {
    if !kind_value_ok(kind, n) {
        return false;
    }
    if n.is_empty() {
        return true;
    }
    if kind == ArgKind::File && has_file_like(words) && !looks_like_file(n) {
        return false;
    }
    if kind == ArgKind::Theme && n == "sky" {
        let other_theme = words
            .iter()
            .any(|w| w.trimmed_no_poss != "sky" && THEMES.contains(&w.trimmed_no_poss.as_str()));
        if other_theme {
            return false;
        }
    }
    if kind == ArgKind::Target && n == "all" {
        return true;
    }
    placement_start_ok(req_norm, words, n)
}

/// True when `n` may end (escape) for `kind`.
fn value_end_ok(req_norm: &str, words: &[WordInfo], kind: ArgKind, n: &str) -> bool {
    if !kind_value_ok(kind, n) {
        return false;
    }
    if n.is_empty() {
        return matches!(kind, ArgKind::Goal);
    }
    if kind == ArgKind::File && has_file_like(words) && !looks_like_file(n) {
        return false;
    }
    if kind == ArgKind::Theme && n == "sky" {
        let other_theme = words
            .iter()
            .any(|w| w.trimmed_no_poss != "sky" && THEMES.contains(&w.trimmed_no_poss.as_str()));
        if other_theme {
            return false;
        }
    }
    if kind == ArgKind::Target && n == "all" {
        return true;
    }
    let no_poss = !matches!(kind, ArgKind::Goal | ArgKind::Text | ArgKind::Word);
    placement_end_ok(req_norm, words, n, no_poss)
}

/// If a kind leaves exactly one possible value in the request, return it.
fn unique_value(req_norm: &str, words: &[WordInfo], kind: ArgKind) -> Option<String> {
    match kind {
        ArgKind::Port | ArgKind::N => {
            let mut found: Option<String> = None;
            for w in words {
                if !w.trimmed_no_poss.is_empty()
                    && w.trimmed_no_poss.chars().all(|c| c.is_ascii_digit())
                {
                    if found.is_some() {
                        return None;
                    }
                    found = Some(w.trimmed_no_poss.clone());
                }
            }
            found
        }
        ArgKind::Theme => {
            let mut found: Option<String> = None;
            let mut has_other = false;
            for w in words {
                if THEMES.contains(&w.trimmed_no_poss.as_str()) && w.trimmed_no_poss != "sky" {
                    has_other = true;
                }
            }
            for w in words {
                if THEMES.contains(&w.trimmed_no_poss.as_str()) {
                    if w.trimmed_no_poss == "sky" && has_other {
                        continue;
                    }
                    if found.is_some() {
                        return None;
                    }
                    found = Some(w.trimmed_no_poss.clone());
                }
            }
            found
        }
        ArgKind::Target => {
            let cands = candidate_values(req_norm, words, ArgKind::Target);
            if cands.len() == 1 {
                Some(cands[0].clone())
            } else {
                None
            }
        }
        _ => None,
    }
}

/// Candidate values for a word-level kind, in request order, at most 8.
fn candidate_values(req_norm: &str, words: &[WordInfo], kind: ArgKind) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    match kind {
        ArgKind::Port | ArgKind::N => {
            for w in words {
                if !w.trimmed_no_poss.is_empty()
                    && w.trimmed_no_poss.chars().all(|c| c.is_ascii_digit())
                {
                    out.push(w.trimmed_no_poss.clone());
                }
            }
        }
        ArgKind::Theme => {
            let has_other = words
                .iter()
                .any(|w| w.trimmed_no_poss != "sky" && THEMES.contains(&w.trimmed_no_poss.as_str()));
            for w in words {
                if THEMES.contains(&w.trimmed_no_poss.as_str()) {
                    if w.trimmed_no_poss == "sky" && has_other {
                        continue;
                    }
                    out.push(w.trimmed_no_poss.clone());
                }
            }
        }
        ArgKind::Unit | ArgKind::Host => {
            for w in words {
                let t = w.trimmed_no_poss.as_str();
                if !t.is_empty() && !STOP_WORDS.contains(&t) && !UNIT_HOST_STOP.contains(&t) {
                    out.push(t.to_string());
                }
            }
        }
        ArgKind::File => {
            let file_like = has_file_like(words);
            for w in words {
                let t = w.trimmed_no_poss.as_str();
                if t.is_empty() || STOP_WORDS.contains(&t) {
                    continue;
                }
                if file_like && !looks_like_file(t) {
                    continue;
                }
                out.push(t.to_string());
            }
        }
        ArgKind::Target => {
            // `all` is always a candidate. A request word qualifies only when
            // it is not a stop word and either stands directly next to
            // cluster/clusters (ignoring the/my/our/a/named/called) or
            // contains a digit, '.', '-' or '_'.
            out.push("all".to_string());
            let ignore: &[&str] = &["the", "my", "our", "a", "named", "called"];
            for (i, w) in words.iter().enumerate() {
                let t = w.trimmed_no_poss.as_str();
                if t.is_empty() || STOP_WORDS.contains(&t) || TARGET_STOP.contains(&t) {
                    continue;
                }
                let mut adjacent = false;
                let mut j = i;
                while j > 0 {
                    j -= 1;
                    let prev = words[j].trimmed_no_poss.as_str();
                    if ignore.contains(&prev) {
                        continue;
                    }
                    if prev == "cluster" || prev == "clusters" {
                        adjacent = true;
                    }
                    break;
                }
                if !adjacent {
                    let mut j = i + 1;
                    while j < words.len() {
                        let next = words[j].trimmed_no_poss.as_str();
                        if ignore.contains(&next) {
                            j += 1;
                            continue;
                        }
                        if next == "cluster" || next == "clusters" {
                            adjacent = true;
                        }
                        break;
                    }
                }
                let has_special = t.chars().any(|c| c.is_ascii_digit())
                    || t.contains('.')
                    || t.contains('-')
                    || t.contains('_');
                if adjacent || has_special {
                    out.push(t.to_string());
                }
            }
        }
        ArgKind::Tool => {
            for w in words {
                let t = w.trimmed_no_poss.as_str();
                if !t.is_empty() {
                    out.push(t.to_string());
                }
            }
            for i in 0..words.len() {
                for n in 2..=3 {
                    if i + n > words.len() {
                        break;
                    }
                    let run: Vec<&str> = words[i..i + n]
                        .iter()
                        .map(|w| w.trimmed_no_poss.as_str())
                        .collect();
                    let joined = run.join(" ");
                    if MULTIWORD_TOOLS.contains(&joined.as_str()) {
                        out.push(joined);
                    }
                }
            }
        }
        _ => {}
    }
    out.sort_by_key(|v| {
        req_norm
            .find(v.as_str())
            .unwrap_or(usize::MAX)
    });
    out.dedup();
    out.truncate(8);
    out
}

/// Log-probability of `tok` under a softmax over `scores`/`cands`.
fn log_prob_of(scores: &[f32], cands: &[u32], tok: u32) -> f64 {
    if scores.is_empty() {
        return f64::NEG_INFINITY;
    }
    let max = scores.iter().cloned().fold(f32::NEG_INFINITY, f32::max);
    let sum: f64 = scores
        .iter()
        .map(|&s| ((s - max) as f64).exp())
        .sum();
    let log_denom = max as f64 + sum.ln();
    for (i, &c) in cands.iter().enumerate() {
        if c == tok {
            return scores[i] as f64 - log_denom;
        }
    }
    f64::NEG_INFINITY
}

/// The router: tokenizer, primed model (prefix already in the KV cache), stop ids.
pub struct Router {
    tokenizer: Tokenizer,
    primed: Model,
    embeddings: EmbeddingTable,
    prefix_len: usize,
    stop_ids: Vec<u32>,
    syntax_ids: Vec<u32>,
    mode: Mode,
    load_ms: f64,
    tokenizer_ms: f64,
    trie: HeadTrie,
    start_call_id: u32,
    escape_id: u32,
    mid_tokens: Vec<Vec<u32>>,
    tail_tokens: Vec<u32>,
    all_tokens: Vec<u32>,
    did_first_trim: bool,
    load_report: Vec<(String, f64)>,
    value_rules: bool,
}

/// Resident set size in MB from /proc/self/statm, or 0.0 elsewhere.
#[cfg(target_os = "linux")]
fn rss_mb() -> f64 {
    let text = match std::fs::read_to_string("/proc/self/statm") {
        Ok(t) => t,
        Err(_) => return 0.0,
    };
    let pages: f64 = match text.split_whitespace().nth(1).and_then(|s| s.parse().ok()) {
        Some(v) => v,
        None => return 0.0,
    };
    // page size is 4096 on Linux; statm reports resident pages.
    pages * 4096.0 / (1024.0 * 1024.0)
}

/// Resident set size in MB on macOS via getrusage (ru_maxrss is in bytes).
#[cfg(target_os = "macos")]
fn rss_mb() -> f64 {
    #[repr(C)]
    struct Timeval {
        tv_sec: i64,
        tv_usec: i64,
    }
    #[repr(C)]
    struct Rusage {
        ru_utime: Timeval,
        ru_stime: Timeval,
        ru_maxrss: i64,
        ru_ixrss: i64,
        ru_idrss: i64,
        ru_isrss: i64,
        ru_minflt: i64,
        ru_majflt: i64,
        ru_nswap: i64,
        ru_inblock: i64,
        ru_oublock: i64,
        ru_msgsnd: i64,
        ru_msgrcv: i64,
        ru_nsignals: i64,
        ru_nvcsw: i64,
        ru_nivcsw: i64,
    }
    unsafe extern "C" {
        fn getrusage(who: i32, usage: *mut Rusage) -> i32;
    }
    const RUSAGE_SELF: i32 = 0;
    let mut ru = Rusage {
        ru_utime: Timeval { tv_sec: 0, tv_usec: 0 },
        ru_stime: Timeval { tv_sec: 0, tv_usec: 0 },
        ru_maxrss: 0,
        ru_ixrss: 0,
        ru_idrss: 0,
        ru_isrss: 0,
        ru_minflt: 0,
        ru_majflt: 0,
        ru_nswap: 0,
        ru_inblock: 0,
        ru_oublock: 0,
        ru_msgsnd: 0,
        ru_msgrcv: 0,
        ru_nsignals: 0,
        ru_nvcsw: 0,
        ru_nivcsw: 0,
    };
    let rc = unsafe { getrusage(RUSAGE_SELF, &mut ru) };
    if rc != 0 {
        return 0.0;
    }
    ru.ru_maxrss as f64 / (1024.0 * 1024.0)
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn rss_mb() -> f64 {
    0.0
}

fn token_ids(tokenizer: &Tokenizer, text: &str) -> Vec<u32> {
    match tokenizer.encode(text, false) {
        Ok(enc) => enc.get_ids().to_vec(),
        Err(_) => Vec::new(),
    }
}

impl Router {
    /// Load config.json, tokenizer.json and model.safetensors from `model_dir`,
    /// then prime the model with the fixed prefix.
    pub fn load(model_dir: &Path) -> Result<Router> {
        let t0 = Instant::now();
        let mut report: Vec<(String, f64)> = Vec::new();
        report.push(("start".to_string(), rss_mb()));

        let cfg_path = model_dir.join("config.json");
        let cfg_text = std::fs::read_to_string(&cfg_path)
            .with_context(|| format!("cannot read {}", cfg_path.display()))?;
        let mut cfg_val: serde_json::Value = serde_json::from_str(&cfg_text)
            .with_context(|| format!("cannot parse {}", cfg_path.display()))?;
        patch_config(&mut cfg_val);
        let cfg: Config = serde_json::from_value(cfg_val)
            .with_context(|| format!("bad config in {}", cfg_path.display()))?;
        report.push(("config read".to_string(), rss_mb()));

        let tok_t0 = Instant::now();
        let tok_path = model_dir.join("tokenizer.json");
        let tokenizer = Tokenizer::from_file(&tok_path)
            .map_err(|e| anyhow!("cannot load {}: {}", tok_path.display(), e))?;
        let tokenizer_ms = tok_t0.elapsed().as_secs_f64() * 1000.0;
        report.push(("tokenizer loaded".to_string(), rss_mb()));

        let weights_path = model_dir.join("model.safetensors");
        if !weights_path.exists() {
            return Err(anyhow!("missing {}", weights_path.display()));
        }
        let embeddings = EmbeddingTable::open(&weights_path)?;
        report.push(("embedding table opened".to_string(), rss_mb()));
        let mut model = {
            let vb = unsafe {
                VarBuilder::from_mmaped_safetensors(
                    &[weights_path.as_path()],
                    DType::F32,
                    &Device::Cpu,
                )
                .with_context(|| format!("cannot mmap {}", weights_path.display()))?
            };
            Model::new(false, &cfg, vb)
                .with_context(|| format!("cannot build model from {}", weights_path.display()))?
        };
        report.push(("model built".to_string(), rss_mb()));

        // Fixed prefix, including <bos> as a token id.
        let prefix_text = format!(
            "<start_of_turn>developer\n{}<end_of_turn>\n<start_of_turn>user\n",
            DEV
        );
        let mut prefix_ids: Vec<u32> = Vec::new();
        prefix_ids.push(BOS_ID);
        let enc = tokenizer
            .encode(prefix_text.as_str(), false)
            .map_err(|e| anyhow!("tokenizer error on prefix: {}", e))?;
        prefix_ids.extend_from_slice(enc.get_ids());
        let prefix_len = prefix_ids.len();

        let prefix_rows = embeddings.rows(&prefix_ids)?;
        let scale = (cfg.hidden_size as f64).sqrt();
        let prefix_emb = (prefix_rows * scale)
            .with_context(|| "cannot scale prefix embeddings")?
            .reshape((1, prefix_len, cfg.hidden_size))
            .with_context(|| "cannot reshape prefix embeddings")?;
        let _ = model
            .forward_embeds(&prefix_emb, 0)
            .with_context(|| "prefix forward failed")?;
        report.push(("prefix primed".to_string(), rss_mb()));

        let mut stop_ids: Vec<u32> = Vec::new();
        for name in ["<end_function_call>", "<end_of_turn>", "<eos>"] {
            if let Some(id) = tokenizer.token_to_id(name) {
                stop_ids.push(id);
            }
        }
        if stop_ids.is_empty() {
            return Err(anyhow!(
                "tokenizer {} has none of the stop tokens",
                tok_path.display()
            ));
        }

        // VAANAM: token ids that any valid answer skeleton can contain.
        let mut syntax_ids: Vec<u32> = Vec::new();
        for (name, args) in FUNCTIONS {
            let text = if args.is_empty() {
                format!(
                    "<start_function_call>call:{}{{}}<end_function_call><end_of_turn>",
                    name
                )
            } else {
                let parts: Vec<String> = args
                    .iter()
                    .map(|a| format!("{}:<escape>X<escape>", a))
                    .collect();
                format!(
                    "<start_function_call>call:{}{{{}}}<end_function_call><end_of_turn>",
                    name,
                    parts.join(",")
                )
            };
            let enc = tokenizer
                .encode(text.as_str(), false)
                .map_err(|e| anyhow!("tokenizer error on syntax: {}", e))?;
            syntax_ids.extend_from_slice(enc.get_ids());
        }
        for extra in ["all", " all"] {
            let enc = tokenizer
                .encode(extra, false)
                .map_err(|e| anyhow!("tokenizer error on syntax: {}", e))?;
            syntax_ids.extend_from_slice(enc.get_ids());
        }
        syntax_ids.sort_unstable();
        syntax_ids.dedup();

        let start_call_id = tokenizer
            .token_to_id("<start_function_call>")
            .ok_or_else(|| anyhow!("tokenizer has no <start_function_call>"))?;
        let escape_id = tokenizer
            .token_to_id("<escape>")
            .ok_or_else(|| anyhow!("tokenizer has no <escape>"))?;

        // Build the function-head trie and the fixed mid/tail token sequences.
        let mut trie = HeadTrie::new();
        let mut mid_tokens: Vec<Vec<u32>> = Vec::new();
        let mut tail_tokens: Vec<u32> = Vec::new();
        for (idx, (name, args)) in FUNCTIONS.iter().enumerate() {
            let head_text = if args.is_empty() {
                format!("call:{}{{}}", name)
            } else {
                format!("call:{}{{{}:", name, args[0])
            };
            let head_ids = token_ids(&tokenizer, &head_text);
            if head_ids.is_empty() {
                return Err(anyhow!("tokenizer produced no tokens for {}", head_text));
            }
            trie.insert(&head_ids, idx);
            if args.len() > 1 {
                for a in &args[1..] {
                    let mid_text = format!(",{}:", a);
                    mid_tokens.push(token_ids(&tokenizer, &mid_text));
                }
            }
        }
        tail_tokens = token_ids(&tokenizer, "}");
        let mut all_tokens: Vec<u32> = Vec::new();
        for t in ["all", " all"] {
            all_tokens.extend(token_ids(&tokenizer, t));
        }
        all_tokens.sort_unstable();
        all_tokens.dedup();

        let mut router = Router {
            tokenizer,
            primed: model,
            embeddings,
            prefix_len,
            stop_ids,
            syntax_ids,
            mode: Mode::Grammar,
            load_ms: t0.elapsed().as_secs_f64() * 1000.0,
            tokenizer_ms,
            trie,
            start_call_id,
            escape_id,
            mid_tokens,
            tail_tokens,
            all_tokens,
            did_first_trim: false,
            load_report: report,
            value_rules: true,
        };
        trim_heap();
        router.load_report.push(("after trim".to_string(), rss_mb()));
        Ok(router)
    }

    /// RSS (MB) after each load stage, in order.
    pub fn load_report(&self) -> &[(String, f64)] {
        &self.load_report
    }

    fn embed_inputs(&self, ids: &[u32]) -> Result<Tensor> {
        let rows = self.embeddings.rows(ids)?;
        let scale = (self.embeddings.hidden() as f64).sqrt();
        let scaled = (rows * scale).with_context(|| "cannot scale embeddings")?;
        scaled
            .reshape((1, ids.len(), self.embeddings.hidden()))
            .with_context(|| "cannot reshape embeddings")
    }

    /// Select the decoding mode (default Grammar).
    pub fn set_mode(&mut self, mode: Mode) {
        self.mode = mode;
    }

    /// Enable or disable the value rules (default on).
    pub fn set_value_rules(&mut self, on: bool) {
        self.value_rules = on;
    }

    /// Time spent loading the tokenizer, in milliseconds.
    pub fn tokenizer_ms(&self) -> f64 {
        self.tokenizer_ms
    }

    fn allowed_ids(&self, req: &str) -> Vec<u32> {
        let mut allowed: Vec<u32> = self.syntax_ids.clone();
        allowed.extend(token_ids(&self.tokenizer, req));
        let req_lower = req.to_lowercase();
        allowed.extend(token_ids(&self.tokenizer, &req_lower));
        for w in req.split_whitespace() {
            allowed.extend(token_ids(&self.tokenizer, w));
            allowed.extend(token_ids(&self.tokenizer, &format!(" {}", w)));
            let wl = w.to_lowercase();
            allowed.extend(token_ids(&self.tokenizer, &wl));
            allowed.extend(token_ids(&self.tokenizer, &format!(" {}", wl)));
        }
        allowed.sort_unstable();
        allowed.dedup();
        allowed
    }

    fn decode_restricted(
        &mut self,
        rest_ids: &[u32],
        rest_len: usize,
        allowed: &[u32],
    ) -> Result<(Vec<u32>, String)> {
        let mut model = self.primed.clone();
        let mut seqlen = self.prefix_len;
        let input = self.embed_inputs(rest_ids)?;
        let head = self.embeddings.rows(allowed)?;
        let mut h = model
            .forward_embeds(&input, seqlen)
            .with_context(|| "forward failed")?;
        seqlen += rest_len;

        let mut out_ids: Vec<u32> = Vec::new();
        for _ in 0..MAX_NEW_TOKENS {
            let hidden = h.dim(2).with_context(|| "dim failed")?;
            let hv = h
                .reshape((hidden, 1))
                .with_context(|| "reshape failed")?;
            let scores = head
                .matmul(&hv)
                .with_context(|| "matmul failed")?
                .squeeze(1)
                .with_context(|| "squeeze failed")?
                .to_dtype(DType::F32)
                .with_context(|| "dtype failed")?;
            let vals: Vec<f32> = scores.to_vec1().with_context(|| "to_vec1 failed")?;
            let mut best = 0usize;
            let mut best_val = f32::NEG_INFINITY;
            for (i, &v) in vals.iter().enumerate() {
                if v > best_val {
                    best_val = v;
                    best = i;
                }
            }
            let tok = allowed[best];
            out_ids.push(tok);
            if self.stop_ids.contains(&tok) {
                break;
            }
            let next = self.embed_inputs(&[tok])?;
            h = model
                .forward_embeds(&next, seqlen)
                .with_context(|| "forward failed")?;
            seqlen += 1;
        }

        let raw = self
            .tokenizer
            .decode(&out_ids, false)
            .map_err(|e| anyhow!("tokenizer decode error: {}", e))?;
        Ok((out_ids, raw))
    }

    fn score_candidates(
        &self,
        h: &Tensor,
        cands: &[u32],
    ) -> Result<Vec<f32>> {
        let hidden = self.embeddings.hidden();
        let hv = h
            .reshape((hidden, 1))
            .with_context(|| "reshape failed")?;
        let rows = self.embeddings.rows(cands)?;
        let scores = rows
            .matmul(&hv)
            .with_context(|| "matmul failed")?
            .squeeze(1)
            .with_context(|| "squeeze failed")?
            .to_dtype(DType::F32)
            .with_context(|| "dtype failed")?;
        scores.to_vec1().with_context(|| "to_vec1 failed")
    }

    fn argmax_scores(scores: &[f32]) -> usize {
        let mut best = 0usize;
        let mut best_val = f32::NEG_INFINITY;
        for (i, &v) in scores.iter().enumerate() {
            if v > best_val {
                best_val = v;
                best = i;
            }
        }
        best
    }

    fn allowed_for_prefix(
        &self,
        req_norm: &str,
        words: &[WordInfo],
        kind: ArgKind,
        arg: &str,
        value_so_far: &str,
        base_cands: &[u32],
    ) -> Vec<u32> {
        let mut allowed: Vec<u32> = Vec::new();
        for &c in base_cands {
            if c == self.escape_id {
                let n = norm(value_so_far);
                let ok = if self.value_rules {
                    value_end_ok(req_norm, words, kind, &n)
                } else {
                    !value_so_far.is_empty() || arg == "goal"
                };
                if ok {
                    allowed.push(c);
                }
                continue;
            }
            let tt = token_text(&self.tokenizer, c);
            let combined = format!("{}{}", value_so_far, tt);
            let n = norm(&combined);
            let mut ok = if self.value_rules {
                value_ok(req_norm, words, kind, &n)
            } else {
                req_norm.contains(&n)
            };
            if !ok && kind == ArgKind::Target && "all".starts_with(&n) {
                ok = true;
            }
            if ok {
                allowed.push(c);
            }
        }
        allowed
    }

    fn score_word_candidate(
        &self,
        model: &Model,
        h0: &Tensor,
        seqlen0: usize,
        req_norm: &str,
        words: &[WordInfo],
        kind: ArgKind,
        arg: &str,
        base_cands: &[u32],
        value: &str,
    ) -> Result<f64> {
        let tokens = token_ids(&self.tokenizer, value);
        if tokens.is_empty() {
            return Ok(f64::NEG_INFINITY);
        }
        let mut m = model.clone();
        let mut h = h0.clone();
        let mut seqlen = seqlen0;
        let mut value_so_far = String::new();
        let mut total = 0.0f64;
        for tok in tokens {
            let allowed = self.allowed_for_prefix(
                req_norm,
                words,
                kind,
                arg,
                &value_so_far,
                base_cands,
            );
            if allowed.is_empty() {
                return Ok(f64::NEG_INFINITY);
            }
            let scores = self.score_candidates(&h, &allowed)?;
            let lp = log_prob_of(&scores, &allowed, tok);
            if !lp.is_finite() {
                return Ok(f64::NEG_INFINITY);
            }
            total += lp;
            let inp = self.embed_inputs(&[tok])?;
            h = m
                .forward_embeds(&inp, seqlen)
                .with_context(|| "forward failed")?;
            seqlen += 1;
            value_so_far.push_str(&token_text(&self.tokenizer, tok));
        }
        let allowed = self.allowed_for_prefix(
            req_norm,
            words,
            kind,
            arg,
            &value_so_far,
            base_cands,
        );
        if allowed.is_empty() {
            return Ok(f64::NEG_INFINITY);
        }
        let scores = self.score_candidates(&h, &allowed)?;
        let lp = log_prob_of(&scores, &allowed, self.escape_id);
        if !lp.is_finite() {
            return Ok(f64::NEG_INFINITY);
        }
        total += lp;
        Ok(total)
    }

    fn choose_word_value(
        &self,
        model: &Model,
        h0: &Tensor,
        seqlen0: usize,
        req_norm: &str,
        words: &[WordInfo],
        kind: ArgKind,
        arg: &str,
        base_cands: &[u32],
    ) -> Result<Option<String>> {
        let cands = candidate_values(req_norm, words, kind);
        if cands.is_empty() {
            return Ok(None);
        }
        let mut best: Option<(String, f64)> = None;
        for v in cands {
            let score = self.score_word_candidate(
                model,
                h0,
                seqlen0,
                req_norm,
                words,
                kind,
                arg,
                base_cands,
                &v,
            )?;
            match &best {
                Some((_, bs)) if *bs >= score => {}
                _ => best = Some((v, score)),
            }
        }
        Ok(best.map(|(v, _)| v))
    }

    /// Grammar-locked decoding: walk the function trie, then decode each
    /// argument value from the request text.
    fn decode_grammar(
        &mut self,
        rest_ids: &[u32],
        rest_len: usize,
        req: &str,
    ) -> Result<(Option<Call>, String, usize, usize, bool)> {
        let mut model = self.primed.clone();
        let mut seqlen = self.prefix_len;
        let mut decisions = 0usize;
        let mut forwards = 0usize;
        let mut value_rule = false;
        let req_norm = norm(req);
        let words = word_spans(&req_norm);

        let mut input_ids: Vec<u32> = rest_ids.to_vec();
        input_ids.push(self.start_call_id);
        let input = self.embed_inputs(&input_ids)?;
        let mut h = model
            .forward_embeds(&input, seqlen)
            .with_context(|| "forward failed")?;
        seqlen += input_ids.len();
        forwards += 1;

        // Walk the function-head trie.
        let mut node = 0usize;
        let mut pending: Vec<u32> = Vec::new();
        let func_idx: usize;
        loop {
            if let Some(idx) = self.trie.leaf(node) {
                func_idx = idx;
                break;
            }
            let children = self.trie.children(node);
            if children.is_empty() {
                return Ok((None, String::new(), decisions, forwards, value_rule));
            }
            if children.len() == 1 {
                let (tok, next) = children[0];
                pending.push(tok);
                node = next;
                continue;
            }
            if !pending.is_empty() {
                let inp = self.embed_inputs(&pending)?;
                h = model
                    .forward_embeds(&inp, seqlen)
                    .with_context(|| "forward failed")?;
                seqlen += pending.len();
                pending.clear();
                forwards += 1;
            }
            let cands: Vec<u32> = children.iter().map(|(t, _)| *t).collect();
            let scores = self.score_candidates(&h, &cands)?;
            let best = Self::argmax_scores(&scores);
            decisions += 1;
            let (tok, next) = children[best];
            pending.push(tok);
            node = next;
        }

        let (name, args) = FUNCTIONS[func_idx];
        if args.is_empty() {
            let call = Call {
                name: name.to_string(),
                args: Vec::new(),
            };
            let raw = format_call(&call);
            return Ok((Some(call), raw, decisions, forwards, value_rule));
        }

        // Decode each argument value.
        let mut out_args: Vec<(String, String)> = Vec::new();
        let mut pending_feed = pending;
        for (ai, arg) in args.iter().enumerate() {
            let kind = arg_kind(name, arg);
            if ai > 0 {
                let mid = &self.mid_tokens[ai - 1];
                pending_feed.extend_from_slice(mid);
            }
            pending_feed.push(self.escape_id);
            let inp = self.embed_inputs(&pending_feed)?;
            h = model
                .forward_embeds(&inp, seqlen)
                .with_context(|| "forward failed")?;
            seqlen += pending_feed.len();
            pending_feed.clear();
            forwards += 1;

            // Shortcut: a kind with exactly one possible value in the request.
            if self.value_rules {
                if let Some(uniq) = unique_value(&req_norm, &words, kind) {
                    value_rule = true;
                    let cleaned = clean_value(&uniq, name, arg);
                    if cleaned.is_empty() && *arg != "goal" {
                        return Ok((None, String::new(), decisions, forwards, value_rule));
                    }
                    out_args.push((arg.to_string(), cleaned));
                    continue;
                }
            }

            let mut base_cands: Vec<u32> = self.allowed_ids(req);
            if kind == ArgKind::Target {
                base_cands.extend_from_slice(&self.all_tokens);
            }
            base_cands.sort_unstable();
            base_cands.dedup();

            let word_kind = matches!(
                kind,
                ArgKind::Port
                    | ArgKind::N
                    | ArgKind::Theme
                    | ArgKind::Unit
                    | ArgKind::Host
                    | ArgKind::File
                    | ArgKind::Target
                    | ArgKind::Tool
            );
            if self.value_rules && word_kind {
                let chosen = self.choose_word_value(
                    &model,
                    &h,
                    seqlen,
                    &req_norm,
                    &words,
                    kind,
                    arg,
                    &base_cands,
                )?;
                let chosen = match chosen {
                    Some(v) => {
                        value_rule = true;
                        v
                    }
                    None => {
                        if kind == ArgKind::Target {
                            value_rule = true;
                            "all".to_string()
                        } else {
                            return Ok((None, String::new(), decisions, forwards, value_rule));
                        }
                    }
                };
                let final_val = if kind == ArgKind::Target && chosen == "all" {
                    "all".to_string()
                } else {
                    match find_original(req, &chosen) {
                        Some(s) => s,
                        None => chosen.clone(),
                    }
                };
                let cleaned = clean_value(&final_val, name, arg);
                if cleaned.is_empty() && *arg != "goal" {
                    return Ok((None, String::new(), decisions, forwards, value_rule));
                }
                out_args.push((arg.to_string(), cleaned));
                continue;
            }

            let mut value_so_far = String::new();
            let mut value_tokens = 0usize;
            let mut ended = false;
            while value_tokens < 32 {
                let allowed = self.allowed_for_prefix(
                    &req_norm,
                    &words,
                    kind,
                    arg,
                    &value_so_far,
                    &base_cands,
                );
                if allowed.is_empty() {
                    ended = true;
                    break;
                }
                if allowed.len() < base_cands.len() {
                    value_rule = true;
                }
                let scores = self.score_candidates(&h, &allowed)?;
                let best = Self::argmax_scores(&scores);
                decisions += 1;
                let tok = allowed[best];
                if tok == self.escape_id {
                    ended = true;
                    break;
                }
                value_so_far.push_str(&token_text(&self.tokenizer, tok));
                value_tokens += 1;
                let inp = self.embed_inputs(&[tok])?;
                h = model
                    .forward_embeds(&inp, seqlen)
                    .with_context(|| "forward failed")?;
                seqlen += 1;
                forwards += 1;
            }
            let _ = ended;

            let vnorm = norm(&value_so_far);
            let final_val = if kind == ArgKind::Target && vnorm == "all" {
                "all".to_string()
            } else {
                match find_original(req, &vnorm) {
                    Some(s) => s,
                    None => value_so_far.trim().to_string(),
                }
            };
            let cleaned = clean_value(&final_val, name, arg);
            if cleaned.is_empty() && *arg != "goal" {
                return Ok((None, String::new(), decisions, forwards, value_rule));
            }
            out_args.push((arg.to_string(), cleaned));
        }

        let call = Call {
            name: name.to_string(),
            args: out_args,
        };
        let raw = format_call(&call);
        Ok((Some(call), raw, decisions, forwards, value_rule))
    }

    /// Route one request. Greedy decoding, at most 48 new tokens.
    pub fn route(&mut self, request: &str) -> Result<Answer> {
        let t0 = Instant::now();

        // Cut to 400 chars, line breaks become spaces.
        let mut req: String = request.chars().take(MAX_REQUEST_CHARS).collect();
        req = req.replace(['\n', '\r'], " ");

        let rest_text = format!(
            "{}<end_of_turn>\n<start_of_turn>model\n",
            req
        );
        let enc = self
            .tokenizer
            .encode(rest_text.as_str(), false)
            .map_err(|e| anyhow!("tokenizer error on request: {}", e))?;
        let rest_ids: Vec<u32> = enc.get_ids().to_vec();
        let rest_len = rest_ids.len();

        let (call, raw, decisions, forwards, value_rule) = match self.mode {
            Mode::Grammar => self.decode_grammar(&rest_ids, rest_len, &req)?,
            Mode::Loose => {
                let allowed = self.allowed_ids(&req);
                let (out_ids, raw) = self.decode_restricted(&rest_ids, rest_len, &allowed)?;
                let call = parse_call(&raw);
                (call, raw, 0usize, 1usize + out_ids.len(), false)
            }
        };

        let ms = t0.elapsed().as_secs_f64() * 1000.0;
        if !self.did_first_trim {
            self.did_first_trim = true;
            trim_heap();
        }
        Ok(Answer {
            call,
            raw,
            tokens: 0,
            ms,
            decisions,
            forwards,
            value_rule,
        })
    }

    /// Time spent in `load`, in milliseconds.
    pub fn load_ms(&self) -> f64 {
        self.load_ms
    }
}

/// Patch a raw config.json value so both transformers 4.x (flat rope fields)
/// and 5.x (nested rope_parameters) shapes deserialize into `Config`.
fn patch_config(cfg_val: &mut serde_json::Value) {
    let obj = match cfg_val.as_object_mut() {
        Some(o) => o,
        None => return,
    };
    if !obj.contains_key("sliding_window_pattern") {
        let pat = obj
            .get("_sliding_window_pattern")
            .cloned()
            .unwrap_or(serde_json::Value::from(6u64));
        obj.insert("sliding_window_pattern".to_string(), pat);
    }
    if !obj.contains_key("rope_theta") {
        let v = obj
            .get("rope_parameters")
            .and_then(|v| v.get("full_attention"))
            .and_then(|v| v.get("rope_theta"))
            .cloned()
            .unwrap_or(serde_json::Value::from(1000000.0));
        obj.insert("rope_theta".to_string(), v);
    }
    if !obj.contains_key("rope_local_base_freq") {
        let v = obj
            .get("rope_parameters")
            .and_then(|v| v.get("sliding_attention"))
            .and_then(|v| v.get("rope_theta"))
            .cloned()
            .unwrap_or(serde_json::Value::from(10000.0));
        obj.insert("rope_local_base_freq".to_string(), v);
    }
    if !obj.contains_key("attention_bias") {
        obj.insert("attention_bias".to_string(), serde_json::Value::Bool(false));
    }
    if !obj.contains_key("final_logit_softcapping") {
        obj.insert(
            "final_logit_softcapping".to_string(),
            serde_json::Value::Null,
        );
    }
    if !obj.contains_key("attn_logit_softcapping") {
        obj.insert(
            "attn_logit_softcapping".to_string(),
            serde_json::Value::Null,
        );
    }
    if !obj.contains_key("max_position_embeddings") {
        obj.insert(
            "max_position_embeddings".to_string(),
            serde_json::Value::from(32768u64),
        );
    }
    if !obj.contains_key("sliding_window") {
        obj.insert(
            "sliding_window".to_string(),
            serde_json::Value::from(512u64),
        );
    }
}

/// Build the exact prompt text (no <bos>), as in router/schema.py.
pub fn build_prompt(request: &str) -> String {
    format!(
        "<start_of_turn>developer\n{}<end_of_turn>\n<start_of_turn>user\n{}<end_of_turn>\n<start_of_turn>model\n",
        DEV, request
    )
}

/// Format one call in FunctionGemma's native syntax.
pub fn format_call(call: &Call) -> String {
    let order: Vec<String> = match FUNCTIONS.iter().find(|(n, _)| *n == call.name) {
        Some((_, args)) => args.iter().map(|s| s.to_string()).collect(),
        None => call.args.iter().map(|(k, _)| k.clone()).collect(),
    };
    let mut parts: Vec<String> = Vec::new();
    for key in &order {
        let value = call
            .args
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
            .unwrap_or("");
        let text = value.replace("<escape>", "");
        parts.push(format!("{}:<escape>{}<escape>", key, text));
    }
    format!(
        "<start_function_call>call:{}{{{}}}<end_function_call>",
        call.name,
        parts.join(",")
    )
}

/// Tolerant parser: finds the first call in generated text; None if absent or unknown.
pub fn parse_call(text: &str) -> Option<Call> {
    let body_start = match text.find("<start_function_call>") {
        Some(s) => s + "<start_function_call>".len(),
        None => 0,
    };
    let ci = text[body_start..].find("call:")? + body_start;
    let name_start = ci + 5;
    let brace = text[name_start..].find('{')? + name_start;
    let name = text[name_start..brace].trim();
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return None;
    }
    if !FUNCTIONS.iter().any(|(n, _)| *n == name) {
        return None;
    }
    let end_tag = text[brace + 1..]
        .find("<end_function_call>")
        .map(|i| brace + 1 + i);
    let limit = end_tag.unwrap_or(text.len());
    let mut args: Vec<(String, String)> = Vec::new();
    let mut i = brace + 1;
    while i < limit {
        while i < limit && matches!(text.as_bytes()[i], b' ' | b'\t' | b'\r' | b'\n' | b',') {
            i += 1;
        }
        if i >= limit || text.as_bytes()[i] == b'}' {
            break;
        }
        let colon = match text[i..limit].find(':') {
            Some(c) => i + c,
            None => break,
        };
        let arg = text[i..colon].trim().to_string();
        i = colon + 1;
        while i < limit && matches!(text.as_bytes()[i], b' ' | b'\t' | b'\r' | b'\n') {
            i += 1;
        }
        let value: String;
        if text[i..].starts_with("<escape>") {
            i += "<escape>".len();
            if let Some(end_esc) = text[i..limit].find("<escape>") {
                value = text[i..i + end_esc].to_string();
                i = i + end_esc + "<escape>".len();
            } else {
                value = text[i..limit].to_string();
                i = limit;
            }
        } else {
            let mut j = i;
            while j < limit && !matches!(text.as_bytes()[j], b',' | b'}') {
                j += 1;
            }
            value = text[i..j].trim().to_string();
            i = j;
        }
        if !arg.is_empty() {
            args.push((arg, value));
        }
        while i < limit && !matches!(text.as_bytes()[i], b',' | b'}') {
            i += 1;
        }
        if i < limit && text.as_bytes()[i] == b',' {
            i += 1;
        } else if i < limit && text.as_bytes()[i] == b'}' {
            break;
        }
    }
    Some(Call {
        name: name.to_string(),
        args,
    })
}

fn norm_value(s: &str) -> String {
    s.trim()
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Compare a parsed call with a (name, args) pair; values are normalized.
pub fn same_call(a: &Call, b_name: &str, b_args: &[(String, String)]) -> bool {
    if a.name != b_name {
        return false;
    }
    let mut a_map: HashMap<&str, &str> = HashMap::new();
    for (k, v) in &a.args {
        a_map.insert(k.as_str(), v.as_str());
    }
    let mut b_map: HashMap<&str, &str> = HashMap::new();
    for (k, v) in b_args {
        b_map.insert(k.as_str(), v.as_str());
    }
    if a_map.len() != b_map.len() {
        return false;
    }
    for (k, v) in &a_map {
        match b_map.get(k) {
            Some(bv) => {
                if norm_value(v) != norm_value(bv) {
                    return false;
                }
            }
            None => return false,
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use candle_core::IndexOp;

    #[test]
    fn norm_collapses_and_lowers() {
        assert_eq!(norm("  Hello   World  "), "hello world ");
        assert_eq!(norm("Claude Code"), "claude code");
        assert_eq!(norm("  "), "");
    }

    #[test]
    fn substring_rule_examples() {
        let req = norm("install Claude Code");
        assert!(req.contains(&norm(" claude")));
        assert!(req.contains(&norm("claude code")));
        assert!(!req.contains(&norm("emberly")));
        let req2 = norm("what is on port 8080");
        assert!(req2.contains(&norm("8080")));
        assert!(!req2.contains(&norm("1103")));
    }

    #[test]
    fn final_value_cleanup() {
        assert_eq!(clean_value("22546.", "disk_space", "x"), "22546");
        assert_eq!(clean_value("  Htop  ", "install", "name"), "htop");
        assert_eq!(clean_value("Claude Code", "install", "name"), "claude code");
        assert_eq!(clean_value("MyFile.TXT", "extract", "file"), "MyFile.TXT");
        assert_eq!(clean_value("foo,", "focus_jot", "text"), "foo");
    }

    #[test]
    fn find_original_keeps_case() {
        let r = "install Claude Code";
        assert_eq!(find_original(r, "claude code").as_deref(), Some("Claude Code"));
        assert_eq!(find_original(r, "install").as_deref(), Some("install"));
        assert_eq!(find_original(r, "nope"), None);
    }

    #[test]
    fn trie_common_prefix() {
        let mut t = HeadTrie::new();
        let a = vec![1u32, 2, 3];
        let b = vec![1u32, 2, 4];
        let c = vec![1u32, 5];
        t.insert(&a, 0);
        t.insert(&b, 1);
        t.insert(&c, 2);

        let walk = |t: &HeadTrie, seq: &[u32]| -> Option<usize> {
            let mut node = 0usize;
            for &tok in seq {
                let next = t
                    .children(node)
                    .into_iter()
                    .find(|(tk, _)| *tk == tok)
                    .map(|(_, n)| n)?;
                node = next;
            }
            t.leaf(node)
        };

        assert_eq!(walk(&t, &a), Some(0));
        assert_eq!(walk(&t, &b), Some(1));
        assert_eq!(walk(&t, &c), Some(2));
        assert_eq!(walk(&t, &[1u32, 2]), None);
        assert_eq!(t.children(0), vec![(1, 1)]);
        assert_eq!(t.children(1).len(), 2);
    }

    #[test]
    fn parse_plain_call() {
        let text = "<start_function_call>call:install{name:<escape>htop<escape>}<end_function_call>";
        let c = parse_call(text).expect("call");
        assert_eq!(c.name, "install");
        assert_eq!(c.args, vec![("name".to_string(), "htop".to_string())]);
    }

    #[test]
    fn parse_no_arg_call() {
        let text = "<start_function_call>call:reboot{}<end_function_call>";
        let c = parse_call(text).expect("call");
        assert_eq!(c.name, "reboot");
        assert!(c.args.is_empty());
    }

    #[test]
    fn parse_value_with_commas_and_braces() {
        let text = "<start_function_call>call:focus_jot{text:<escape>a, b {c}<escape>}<end_function_call>";
        let c = parse_call(text).expect("call");
        assert_eq!(c.name, "focus_jot");
        assert_eq!(c.args, vec![("text".to_string(), "a, b {c}".to_string())]);
    }

    #[test]
    fn parse_unknown_name() {
        let text = "<start_function_call>call:nope{name:<escape>x<escape>}<end_function_call>";
        assert!(parse_call(text).is_none());
    }

    #[test]
    fn parse_garbage() {
        assert!(parse_call("").is_none());
        assert!(parse_call("hello world").is_none());
        assert!(parse_call("<start_function_call>call:install{name:<escape>htop").is_some());
    }

    #[test]
    fn format_roundtrip() {
        let c = Call {
            name: "install".to_string(),
            args: vec![("name".to_string(), "htop".to_string())],
        };
        let s = format_call(&c);
        assert_eq!(s, "<start_function_call>call:install{name:<escape>htop<escape>}<end_function_call>");
        let c2 = parse_call(&s).expect("call");
        assert_eq!(c, c2);
    }

    #[test]
    fn same_call_normalizes() {
        let a = Call {
            name: "install".to_string(),
            args: vec![("name".to_string(), "  Htop  ".to_string())],
        };
        let b = vec![("name".to_string(), "htop".to_string())];
        assert!(same_call(&a, "install", &b));
        assert!(!same_call(&a, "uninstall", &b));
    }

    #[test]
    fn prompt_matches_schema() {
        let p = build_prompt("install htop");
        assert!(p.starts_with("<start_of_turn>developer\n"));
        assert!(p.contains("install htop"));
        assert!(p.ends_with("<start_of_turn>model\n"));
    }

    #[test]
    fn word_spans_trim_edges() {
        let n = norm("  (Hello), world!  ");
        let ws = word_spans(&n);
        assert_eq!(ws.len(), 2);
        assert_eq!(ws[0].trimmed, "hello");
        assert_eq!(ws[1].trimmed, "world");
        assert_eq!(ws[0].trimmed_start, 1);
        assert_eq!(ws[0].trimmed_end, 6);
    }

    #[test]
    fn placement_rules() {
        let req = norm("throw lazygit on here");
        let ws = word_spans(&req);
        assert!(placement_start_ok(&req, &ws, "lazyg"));
        assert!(!placement_end_ok(&req, &ws, "lazyg", false));
        assert!(placement_end_ok(&req, &ws, "lazygit", false));
        let req2 = norm("is there a file named Makefile.bak around here");
        let ws2 = word_spans(&req2);
        assert!(placement_start_ok(&req2, &ws2, "makefile"));
        assert!(!placement_end_ok(&req2, &ws2, "makefile", false));
        assert!(placement_end_ok(&req2, &ws2, "makefile.bak", false));
        let req3 = norm("who has 5432.");
        let ws3 = word_spans(&req3);
        assert!(placement_end_ok(&req3, &ws3, "5432", false));
        assert!(placement_end_ok(&req3, &ws3, "5432.", false));
    }

    #[test]
    fn kind_rules() {
        assert!(kind_value_ok(ArgKind::Port, "5432"));
        assert!(!kind_value_ok(ArgKind::Port, "24.04"));
        assert!(kind_value_ok(ArgKind::Theme, "abyss"));
        assert!(!kind_value_ok(ArgKind::Theme, "sky blue"));
        assert!(kind_value_ok(ArgKind::Tool, "claude code"));
        assert!(!kind_value_ok(ArgKind::Tool, "a b c d"));
        assert!(kind_value_ok(ArgKind::Unit, "my-app.service"));
        assert!(!kind_value_ok(ArgKind::Unit, "the"));
        assert!(!kind_value_ok(ArgKind::Unit, "tail the output"));
        assert!(!kind_value_ok(ArgKind::Unit, "tail"));
        assert!(kind_value_ok(ArgKind::Target, "all"));
        assert!(!kind_value_ok(ArgKind::Target, "health"));
        assert!(kind_value_ok(ArgKind::Target, "vega"));
        assert!(kind_value_ok(ArgKind::Goal, "a b c d e f g h i j k l m n o p"));
        assert!(!kind_value_ok(ArgKind::Goal, "a b c d e f g h i j k l m n o p q"));
    }

    #[test]
    fn file_like_filter() {
        let req = norm("open up logs.tar.xz");
        let ws = word_spans(&req);
        let cands = candidate_values(&req, &ws, ArgKind::File);
        assert_eq!(cands, vec!["logs.tar.xz".to_string()]);
        let req2 = norm("extract foo");
        let ws2 = word_spans(&req2);
        let cands2 = candidate_values(&req2, &ws2, ArgKind::File);
        assert!(cands2.contains(&"foo".to_string()));
    }

    #[test]
    fn theme_sky_rule() {
        let req = norm("nebula sky please");
        let ws = word_spans(&req);
        let cands = candidate_values(&req, &ws, ArgKind::Theme);
        assert_eq!(cands, vec!["nebula".to_string()]);
        let req2 = norm("change sky to abyss");
        let ws2 = word_spans(&req2);
        let cands2 = candidate_values(&req2, &ws2, ArgKind::Theme);
        assert_eq!(cands2, vec!["abyss".to_string()]);
        let req3 = norm("switch to sky");
        let ws3 = word_spans(&req3);
        let cands3 = candidate_values(&req3, &ws3, ArgKind::Theme);
        assert_eq!(cands3, vec!["sky".to_string()]);
    }

    #[test]
    fn theme_mecha_rule() {
        let req = norm("switch to the mecha sky");
        let ws = word_spans(&req);
        assert_eq!(
            unique_value(&req, &ws, ArgKind::Theme).as_deref(),
            Some("mecha")
        );
        let cands = candidate_values(&req, &ws, ArgKind::Theme);
        assert_eq!(cands, vec!["mecha".to_string()]);
    }

    #[test]
    fn tool_multiword_candidates() {
        let req = norm("install claude code");
        let ws = word_spans(&req);
        let cands = candidate_values(&req, &ws, ArgKind::Tool);
        assert!(cands.contains(&"claude code".to_string()));
        let req2 = norm("pls install the gh cli");
        let ws2 = word_spans(&req2);
        let cands2 = candidate_values(&req2, &ws2, ArgKind::Tool);
        assert!(!cands2.contains(&"gh cli".to_string()));
        assert!(cands2.contains(&"gh".to_string()));
    }

    #[test]
    fn unique_values() {
        let req = norm("who has 5432.");
        let ws = word_spans(&req);
        assert_eq!(unique_value(&req, &ws, ArgKind::Port).as_deref(), Some("5432"));
        let req2 = norm("change sky to abyss");
        let ws2 = word_spans(&req2);
        assert_eq!(unique_value(&req2, &ws2, ArgKind::Theme).as_deref(), Some("abyss"));
        let req3 = norm("switch to abyss");
        let ws3 = word_spans(&req3);
        assert_eq!(unique_value(&req3, &ws3, ArgKind::Theme).as_deref(), Some("abyss"));
        let req4 = norm("cluster health check");
        let ws4 = word_spans(&req4);
        assert_eq!(unique_value(&req4, &ws4, ArgKind::Target).as_deref(), Some("all"));
        let req5 = norm("check cluster vega");
        let ws5 = word_spans(&req5);
        assert_eq!(unique_value(&req5, &ws5, ArgKind::Target), None);
        let req6 = norm("change nebula to abyss");
        let ws6 = word_spans(&req6);
        assert_eq!(unique_value(&req6, &ws6, ArgKind::Theme), None);
    }

    #[test]
    fn goal_end_rule() {
        let req = norm("focus on writing the report please");
        let ws = word_spans(&req);
        assert!(value_end_ok(&req, &ws, ArgKind::Goal, "writing the report"));
        assert!(value_end_ok(&req, &ws, ArgKind::Goal, "writing"));
        let req2 = norm("focus on writing the report");
        let ws2 = word_spans(&req2);
        assert!(value_end_ok(&req2, &ws2, ArgKind::Goal, "writing the report"));
        let req3 = norm("note plant the seeds down and i'll come back to it.");
        let ws3 = word_spans(&req3);
        assert!(value_end_ok(&req3, &ws3, ArgKind::Text, "plant the seeds"));
        assert!(value_end_ok(&req3, &ws3, ArgKind::Text, "plant the seeds down"));
        let req4 = norm("set invest aside so it stops nagging me.");
        let ws4 = word_spans(&req4);
        assert!(value_end_ok(&req4, &ws4, ArgKind::Text, "invest"));
    }

    #[test]
    fn possessive_trimming() {
        let req = norm("mind checking monitor-agent.service's logs?");
        let ws = word_spans(&req);
        let cands = candidate_values(&req, &ws, ArgKind::Unit);
        assert!(cands.contains(&"monitor-agent.service".to_string()));
        assert!(!cands.contains(&"monitor-agent.service's".to_string()));
        let req2 = norm("mind checking dovecot's logs?");
        let ws2 = word_spans(&req2);
        let cands2 = candidate_values(&req2, &ws2, ArgKind::Unit);
        assert!(cands2.contains(&"dovecot".to_string()));
        assert!(!cands2.contains(&"mind".to_string()));
        let req3 = norm("it's");
        let ws3 = word_spans(&req3);
        assert_eq!(ws3[0].trimmed, "it's");
        assert_eq!(ws3[0].trimmed_no_poss, "it");
    }

    #[test]
    fn target_candidates() {
        let req = norm("cluster ping test");
        let ws = word_spans(&req);
        let cands = candidate_values(&req, &ws, ArgKind::Target);
        assert!(!cands.contains(&"test".to_string()));
        assert_eq!(cands, vec!["all".to_string()]);
        let req2 = norm("are the clusters ghosting me or what?");
        let ws2 = word_spans(&req2);
        let cands2 = candidate_values(&req2, &ws2, ArgKind::Target);
        assert!(cands2.contains(&"all".to_string()));
        assert!(cands2.contains(&"ghosting".to_string()));
        let req3 = norm("make sure every cluster responds");
        let ws3 = word_spans(&req3);
        let cands3 = candidate_values(&req3, &ws3, ArgKind::Target);
        assert!(!cands3.contains(&"every".to_string()));
        assert!(!cands3.contains(&"responds".to_string()));
        assert_eq!(cands3, vec!["all".to_string()]);
        let req4 = norm("quick sanity check on the clusters");
        let ws4 = word_spans(&req4);
        let cands4 = candidate_values(&req4, &ws4, ArgKind::Target);
        assert!(cands4.contains(&"all".to_string()));
        assert!(!cands4.contains(&"quick".to_string()));
        let req5 = norm("if my clusters still respond");
        let ws5 = word_spans(&req5);
        let cands5 = candidate_values(&req5, &ws5, ArgKind::Target);
        assert!(cands5.contains(&"all".to_string()));
        assert!(!cands5.contains(&"respond".to_string()));
        assert!(!cands5.contains(&"still".to_string()));
        let req6 = norm("check cluster vega");
        let ws6 = word_spans(&req6);
        let cands6 = candidate_values(&req6, &ws6, ArgKind::Target);
        assert!(cands6.contains(&"vega".to_string()));
        let req7 = norm("cluster health check");
        let ws7 = word_spans(&req7);
        assert_eq!(unique_value(&req7, &ws7, ArgKind::Target).as_deref(), Some("all"));
    }

    fn base_config_json() -> serde_json::Value {
        serde_json::json!({
            "vocab_size": 262208,
            "hidden_size": 640,
            "intermediate_size": 2048,
            "num_hidden_layers": 18,
            "num_attention_heads": 4,
            "num_key_value_heads": 1,
            "head_dim": 256,
            "hidden_activation": "gelu_pytorch_tanh",
            "rms_norm_eps": 1e-6,
            "use_flash_attn": false,
            "query_pre_attn_scalar": 256,
            "attention_dropout": 0.0,
            "sliding_window_pattern": 6
        })
    }

    #[test]
    fn patch_old_flat_config() {
        let mut v = base_config_json();
        v["rope_theta"] = serde_json::json!(1000000.0);
        v["rope_local_base_freq"] = serde_json::json!(10000.0);
        patch_config(&mut v);
        let cfg: Config = serde_json::from_value(v).expect("config");
        assert_eq!(cfg.rope_theta, 1000000.0);
        assert_eq!(cfg.rope_local_base_freq, 10000.0);
        assert!(!cfg.attention_bias);
        assert_eq!(cfg.max_position_embeddings, 32768);
        assert_eq!(cfg.sliding_window, 512);
        assert!(cfg.final_logit_softcapping.is_none());
        assert!(cfg.attn_logit_softcapping.is_none());
    }

    #[test]
    fn patch_new_nested_config() {
        let mut v = base_config_json();
        v["rope_parameters"] = serde_json::json!({
            "full_attention": {"rope_theta": 1000000.0, "rope_type": "default"},
            "sliding_attention": {"rope_theta": 10000.0, "rope_type": "default"}
        });
        patch_config(&mut v);
        let cfg: Config = serde_json::from_value(v).expect("config");
        assert_eq!(cfg.rope_theta, 1000000.0);
        assert_eq!(cfg.rope_local_base_freq, 10000.0);
        assert!(!cfg.attention_bias);
        assert_eq!(cfg.max_position_embeddings, 32768);
        assert_eq!(cfg.sliding_window, 512);
        assert!(cfg.final_logit_softcapping.is_none());
        assert!(cfg.attn_logit_softcapping.is_none());
    }

    #[test]
    fn grammar_port_user() {
        let dir = match std::env::var("VAANAM_ROUTER_MODEL") {
            Ok(d) => d,
            Err(_) => return,
        };
        let mut router = Router::load(Path::new(&dir)).expect("load");
        router.set_mode(Mode::Grammar);
        let a = router.route("what is on port 8080").expect("route");
        let c = a.call.expect("call");
        assert_eq!(c.name, "port_user");
        assert_eq!(c.args, vec![("port".to_string(), "8080".to_string())]);
    }

    #[test]
    fn grammar_odd_inputs() {
        let dir = match std::env::var("VAANAM_ROUTER_MODEL") {
            Ok(d) => d,
            Err(_) => return,
        };
        let mut router = Router::load(Path::new(&dir)).expect("load");
        router.set_mode(Mode::Grammar);
        let long = "a".repeat(600);
        let inputs = ["", "asdf qwer", "!!!", long.as_str(), "install"];
        for req in inputs {
            let a = router.route(req).expect("route");
            if let Some(c) = &a.call {
                assert!(
                    FUNCTIONS.iter().any(|(n, _)| *n == c.name),
                    "unknown name {}",
                    c.name
                );
                let raw = format_call(c);
                let parsed = parse_call(&raw).expect("parse_call");
                assert_eq!(parsed.name, c.name);
            }
        }
    }

    #[test]
    fn rows_match_candle() {
        let dir = match std::env::var("VAANAM_ROUTER_MODEL") {
            Ok(d) => d,
            Err(_) => return,
        };
        let weights = Path::new(&dir).join("model.safetensors");
        let table = EmbeddingTable::open(&weights).expect("open");
        let vocab = table.vocab();
        let hidden = table.hidden();
        let vb = unsafe {
            VarBuilder::from_mmaped_safetensors(&[weights.as_path()], DType::F32, &Device::Cpu)
                .expect("vb")
        };
        let w = vb
            .get((vocab, hidden), "model.embed_tokens.weight")
            .expect("weight");
        let ids = [2u32, 106u32];
        let got = table.rows(&ids).expect("rows");
        for (i, &id) in ids.iter().enumerate() {
            let row = w
                .i(id as usize)
                .expect("row")
                .to_dtype(DType::F32)
                .expect("dtype");
            let got_row = got.i(i).expect("got row");
            let diff = (row - got_row)
                .expect("sub")
                .abs()
                .expect("abs")
                .max_all()
                .expect("max")
                .to_scalar::<f32>()
                .expect("scalar");
            assert!(diff < 1e-6, "row {} diff {}", id, diff);
        }
    }

    #[test]
    fn tokenization_prefix_plus_rest_matches_whole() {
        let dir = match std::env::var("VAANAM_ROUTER_MODEL") {
            Ok(d) => d,
            Err(_) => return,
        };
        let tok_path = Path::new(&dir).join("tokenizer.json");
        let tokenizer = Tokenizer::from_file(&tok_path).expect("tokenizer");
        let prefix_text = format!(
            "<start_of_turn>developer\n{}<end_of_turn>\n<start_of_turn>user\n",
            DEV
        );
        let mut prefix_ids: Vec<u32> = vec![BOS_ID];
        prefix_ids.extend_from_slice(tokenizer.encode(prefix_text.as_str(), false).expect("enc").get_ids());
        for req in ["install htop", "show my ip", "what is using port 8080"] {
            let rest_text = format!("{}<end_of_turn>\n<start_of_turn>model\n", req);
            let mut rest_ids: Vec<u32> = tokenizer.encode(rest_text.as_str(), false).expect("enc").get_ids().to_vec();
            let mut combined = prefix_ids.clone();
            combined.append(&mut rest_ids);
            let whole_text = format!("{}{}", prefix_text, rest_text);
            let mut whole_ids: Vec<u32> = vec![BOS_ID];
            whole_ids.extend_from_slice(tokenizer.encode(whole_text.as_str(), false).expect("enc").get_ids());
            assert_eq!(combined, whole_ids, "tokenization mismatch for {}", req);
        }
    }
}
