//! Spoken sentence -> intent (pure logic, no GTK, no I/O).
//!
//! Port of `vaanam/intents.py`. Every regex rule, homophone rule and filler
//! word is kept, in the same order.
//!
//! Mapping notes:
//! - Python `{"intent": "ask", "text": s}` maps to `Intent::Unknown(s)`.
//!   `s` is the original text stripped of a trailing period (as in Python),
//!   not the normalized sentence.
//! - Python `{"intent": "focus", "op": X, "text": T}` maps to
//!   `Intent::Focus { cmd: X, minutes, text }`. `minutes` is an extension:
//!   "start a sprint for 25 minutes" and "focus on X for 25 minutes" fill it.
//! - Addition to the reference: a theme can also be named with a verb phrase
//!   ("switch to ember", "go to nebula", "use the aurora sky"). This rule runs
//!   after the ssh and theme rules and before the final fallback.

use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

#[derive(Debug, Clone, PartialEq)]
pub enum Intent {
    None,
    Action(String),
    Ping(String),
    Ssh(String),
    Theme(String),
    Focus { cmd: String, minutes: Option<u32>, text: Option<String> },
    Unknown(String),
}

// ---------------------------------------------------------------------------
// Static tables
// ---------------------------------------------------------------------------

fn num_map() -> &'static HashMap<&'static str, &'static str> {
    static MAP: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    MAP.get_or_init(|| {
        let mut m = HashMap::new();
        m.insert("zero", "0");
        m.insert("one", "1");
        m.insert("two", "2");
        m.insert("three", "3");
        m.insert("four", "4");
        m.insert("five", "5");
        m.insert("six", "6");
        m.insert("seven", "7");
        m.insert("eight", "8");
        m.insert("nine", "9");
        m.insert("ten", "10");
        m.insert("eleven", "11");
        m.insert("twelve", "12");
        m
    })
}

fn filler() -> &'static HashSet<&'static str> {
    static SET: OnceLock<HashSet<&'static str>> = OnceLock::new();
    SET.get_or_init(|| {
        [
            "the", "a", "my", "of", "on", "please", "cluster", "clusters",
            "server", "servers", "host", "node", "up", "online", "alive",
            "doing", "status",
        ]
        .into_iter()
        .collect()
    })
}

fn ssh_filler() -> &'static HashSet<&'static str> {
    static SET: OnceLock<HashSet<&'static str>> = OnceLock::new();
    SET.get_or_init(|| {
        let mut s = filler().clone();
        for w in ["to", "into", "in", "me", "ssh", "connect", "login", "log"] {
            s.insert(w);
        }
        s
    })
}

const PING_WORDS: &[&str] = &[
    "ping", "pinged", "pinging", "pings", "bing", "pink", "pin", "check",
    "health", "status of", "how is", "how are",
];

fn all_words() -> &'static HashSet<&'static str> {
    static SET: OnceLock<HashSet<&'static str>> = OnceLock::new();
    SET.get_or_init(|| ["all", "everything", "them", "every", "both"].into_iter().collect())
}

fn homophone_digits() -> &'static HashMap<&'static str, &'static str> {
    static MAP: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    MAP.get_or_init(|| {
        let mut m = HashMap::new();
        m.insert("to", "2");
        m.insert("too", "2");
        m.insert("for", "4");
        m.insert("fore", "4");
        m.insert("won", "1");
        m.insert("ate", "8");
        m.insert("tree", "3");
        m
    })
}

fn other_verbs() -> &'static HashSet<&'static str> {
    static SET: OnceLock<HashSet<&'static str>> = OnceLock::new();
    SET.get_or_init(|| {
        [
            "connect", "ssh", "open", "switch", "theme", "show", "list", "run",
            "explain", "close", "split", "new", "go", "what", "how", "why",
        ]
        .into_iter()
        .collect()
    })
}

// ---------------------------------------------------------------------------
// Regex helpers (compiled once)
// ---------------------------------------------------------------------------

fn compile(pattern: &str) -> Regex {
    match Regex::new(pattern) {
        Ok(r) => r,
        Err(_) => match Regex::new("$^") {
            Ok(r) => r,
            Err(_) => panic!("static regex"),
        },
    }
}

macro_rules! re {
    ($name:ident, $pat:expr) => {
        fn $name() -> &'static Regex {
            static RE: OnceLock<Regex> = OnceLock::new();
            RE.get_or_init(|| compile($pat))
        }
    };
}

re!(re_normalize, r"[^a-z0-9 ]+");
re!(re_raspberry_pie, r"\braspberry pie\b");
re!(re_raspberry_pi, r"\braspberry pi\b");
re!(re_r_p_i, r"\br p i\b");
re!(re_pie, r"\bpie\b");
re!(re_trailing_digits, r"\d+$");
re!(re_digit, r"\d");
re!(re_is_up, r"\bis\b(?P<rest>.*?)\bup\b");
re!(re_theme_words, r"\b(theme|sky|scene|backdrop)\b");
re!(re_theme_next, r"\b(next|another|change|different)\b");
re!(re_theme_verb_to, r"^(?:switch|change|go|set it) to (?P<rest>.+)$");
re!(re_theme_verb_use, r"^(?:use|show|give me|i want) (?P<rest>.+)$");
re!(re_ssh, r"^(connect|ssh|log ?in|login|go|jump|hop|open|shell)( me)?( in)?( to| into| on)? (?P<rest>.+)");
re!(re_clusters_all, r"\b(clusters|everything|everyone|all nodes|all machines)\b");

re!(re_broadcast, r"\b(broadcast|type (in|to) all|all panes)\b");
re!(re_cluster_grid, r"\b(open|show|connect( to)?) (all|every|the) (clusters?|servers?|nodes?|machines?)\b");
re!(re_status, r"^(status|system status|(cluster|clusters) status|how is (the|my) (system|machine|computer)( doing)?|give me (a|the) status)$");
re!(re_new_tab, r"\b(new|open|another) tab\b");
re!(re_close_pane, r"\bclose( this| the)?( pane| tab| terminal| split)?$");
re!(re_split_right, r"\b(split|blit|spit|slit) (to the )?(right|side|vertical\w*)\b");
re!(re_side_by_side, r"\bside by side\b");
re!(re_split_down, r"\b(split|blit|spit|slit) (to the )?(down|below|bottom|under|horizontal\w*)\b");
re!(re_split_any, r"\b(split|blit)\b");
re!(re_next_tab, r"\bnext tab\b");
re!(re_prev_tab, r"\b(previous|last|prior) tab\b");
re!(re_zen, r"\b(zen|focus|distraction free)\b( mode)?");
re!(re_hud, r"\b(hud|side ?bar|side panel|dashboard|stats)\b");
re!(re_fullscreen, r"\bfull ?screen\b");
re!(re_explain, r"^(explain|what (does|did) (this|that) (mean|do)|what happened|why did (this|that|it) fail)");
re!(re_find, r"^(find|search) (in|the) (scroll ?back|output|history)");
re!(re_palette, r"\b(command )?palette\b");
re!(re_zoom_in, r"\b(zoom in|bigger|larger)\b");
re!(re_zoom_out, r"\b(zoom out|smaller)\b");
re!(re_copy, r"^copy\b");
re!(re_paste, r"^paste\b");
re!(re_clear, r"^clear( the)?( screen| terminal)?$");

re!(re_focus_start_exact, r"^(start focus|focus mode|start a sprint|start sprint|start focus mode)$");
re!(re_focus_start_minutes, r"^(start focus|focus mode|start a sprint|start sprint|start focus mode) for (\d+) min(?:ute)?s?$");
re!(re_focus_on, r"^(?:i want to |i wanna |let s |lets |let us )?focus on (?P<goal>.+)$");
re!(re_focus_break, r"^(take a break|break time|i need a break|start a break)$");
re!(re_focus_skip, r"^(skip break|skip the break|back to work)$");
re!(re_focus_stop, r"^(stop focus|end focus|stop focus mode|end focus mode)$");
re!(re_focus_where, r"^(where was i|what was i doing|what was i working on)$");
re!(re_focus_next, r"^(step done|next step|done with that step)$");
re!(re_focus_jot_self, r"^note to self (?P<text>.+)$");
re!(re_focus_jot, r"^(?:note|remember|park|jot down) (?P<text>.+)$");
re!(re_minutes, r"(\d+)\s*min");

fn ping_regexes() -> &'static Vec<(&'static str, Regex)> {
    static V: OnceLock<Vec<(&'static str, Regex)>> = OnceLock::new();
    V.get_or_init(|| {
        PING_WORDS
            .iter()
            .map(|w| {
                let pat = format!(r"\b{}\b", regex::escape(w));
                (*w, compile(&pat))
            })
            .collect()
    })
}

// ---------------------------------------------------------------------------
// String helpers
// ---------------------------------------------------------------------------

fn squash(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_whitespace() && *c != '-' && *c != '_' && *c != '.')
        .collect()
}

fn char_len(s: &str) -> usize {
    s.chars().count()
}

fn matching_chars(a: &[char], b: &[char]) -> usize {
    // Iterative: find the longest common substring, then repeat on the
    // remaining left and right parts with an explicit work stack. This keeps
    // the recursion depth at O(1) and the memory bounded for long inputs.
    let mut stack: Vec<(usize, usize, usize, usize)> = vec![(0, a.len(), 0, b.len())];
    let mut total = 0usize;
    while let Some((a0, a1, b0, b1)) = stack.pop() {
        if a0 >= a1 || b0 >= b1 {
            continue;
        }
        let alen = a1 - a0;
        let blen = b1 - b0;
        let mut prev = vec![0usize; blen + 1];
        let mut cur = vec![0usize; blen + 1];
        let (mut best_len, mut best_i, mut best_j) = (0usize, 0usize, 0usize);
        for i in 0..alen {
            cur[0] = 0;
            for j in 0..blen {
                if a[a0 + i] == b[b0 + j] {
                    let v = prev[j] + 1;
                    cur[j + 1] = v;
                    if v > best_len {
                        best_len = v;
                        best_i = i + 1 - v;
                        best_j = j + 1 - v;
                    }
                } else {
                    cur[j + 1] = 0;
                }
            }
            std::mem::swap(&mut prev, &mut cur);
        }
        if best_len == 0 {
            continue;
        }
        total += best_len;
        let li = a0 + best_i;
        let lj = b0 + best_j;
        if li > a0 && lj > b0 {
            stack.push((a0, li, b0, lj));
        }
        let ri = li + best_len;
        let rj = lj + best_len;
        if ri < a1 && rj < b1 {
            stack.push((ri, a1, rj, b1));
        }
    }
    total
}

const RATIO_MAX_CHARS: usize = 200;

fn ratio(a: &str, b: &str) -> f64 {
    let ac: Vec<char> = a.chars().take(RATIO_MAX_CHARS).collect();
    let bc: Vec<char> = b.chars().take(RATIO_MAX_CHARS).collect();
    let total = ac.len() + bc.len();
    if total == 0 {
        return 1.0;
    }
    let m = matching_chars(&ac, &bc);
    2.0 * m as f64 / total as f64
}

// ---------------------------------------------------------------------------
// Normalization and fuzzy matching
// ---------------------------------------------------------------------------

pub fn normalize(text: &str) -> String {
    let s = text.to_lowercase();
    let s = re_normalize().replace_all(&s, " ");
    let mut out: Vec<String> = Vec::new();
    for tok in s.split_whitespace() {
        if let Some(d) = num_map().get(tok) {
            out.push((*d).to_string());
        } else {
            out.push(tok.to_string());
        }
    }
    out.join(" ").trim().to_string()
}

pub fn best_match(spoken: &str, names: &[String], cutoff: f64) -> Option<String> {
    if names.is_empty() {
        return None;
    }
    let a = squash(&normalize(spoken));
    if a.is_empty() {
        return None;
    }
    let mut squashed: Vec<(String, String)> = Vec::new();
    for name in names {
        let b = squash(&normalize(name));
        if b.is_empty() {
            continue;
        }
        if a == b {
            return Some(name.clone());
        }
        squashed.push((name.clone(), b));
    }

    // containment, longest wins
    let mut best: Option<String> = None;
    let mut best_len = 0usize;
    for (name, b) in &squashed {
        let bl = char_len(b);
        if a.contains(b.as_str()) && bl > best_len {
            best = Some(name.clone());
            best_len = bl;
        } else if char_len(&a) >= 3 && b.contains(a.as_str()) && char_len(&a) > best_len {
            best = Some(name.clone());
            best_len = char_len(&a);
        }
    }
    if best.is_some() {
        return best;
    }

    // similarity
    let mut best: Option<String> = None;
    let mut best_ratio = 0.0f64;
    for (name, b) in &squashed {
        let r = ratio(&a, b);
        if r >= cutoff && r > best_ratio {
            best = Some(name.clone());
            best_ratio = r;
        }
    }
    best
}

fn spoken_forms(text: &str) -> Vec<String> {
    let base = normalize(text);
    let mut forms = vec![base.clone()];
    let mut s = base.clone();
    s = re_raspberry_pie().replace_all(&s, "rpi").to_string();
    s = re_raspberry_pi().replace_all(&s, "rpi").to_string();
    s = re_r_p_i().replace_all(&s, "rpi").to_string();
    s = re_pie().replace_all(&s, "pi").to_string();
    if s != base {
        forms.push(s);
    }
    forms
}

fn stem(name: &str) -> String {
    let n = normalize(name);
    re_trailing_digits().replace(&n, "").trim().to_string()
}

fn homophone_variants(text: &str, names: &[String]) -> Vec<String> {
    let base = normalize(text);
    let mut forms = vec![base.clone()];
    let stems: HashSet<String> = names
        .iter()
        .map(|n| stem(n))
        .filter(|s| !s.is_empty())
        .collect();
    if stems.is_empty() {
        return forms;
    }
    let tokens: Vec<&str> = base.split_whitespace().collect();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0usize;
    let mut changed = false;
    while i < tokens.len() {
        let tok = tokens[i];
        out.push(tok.to_string());
        if i + 1 < tokens.len() {
            if let Some(d) = homophone_digits().get(tokens[i + 1]) {
                let mut matched = false;
                let start_min = i.saturating_sub(3);
                for start in start_min..=i {
                    let cand = tokens[start..=i].join(" ");
                    if stems.contains(&cand) {
                        matched = true;
                        break;
                    }
                }
                if matched {
                    out.push((*d).to_string());
                    changed = true;
                    i += 2;
                    continue;
                }
            }
        }
        i += 1;
    }
    if changed {
        forms.push(out.join(" "));
    }
    forms
}

fn match_name(spoken: &str, names: &[String], cutoff: f64) -> Option<String> {
    if names.is_empty() {
        return None;
    }
    let forms = spoken_forms(spoken);
    for form in &forms {
        let a = squash(form);
        if a.is_empty() {
            continue;
        }
        for name in names {
            let b = squash(&normalize(name));
            if !b.is_empty() && a == b {
                return Some(name.clone());
            }
        }
    }
    for form in &forms {
        if let Some(name) = best_match(form, names, cutoff) {
            return Some(name);
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Cluster matching
// ---------------------------------------------------------------------------

fn cluster_match(spoken: &str, clusters: &[(String, Vec<String>)]) -> (Option<String>, bool) {
    if clusters.is_empty() {
        return (None, false);
    }
    let mut all_names: Vec<String> = Vec::new();
    let mut primary_of: Vec<String> = Vec::new();
    for (name, aliases) in clusters {
        all_names.push(name.clone());
        primary_of.push(name.clone());
        for a in aliases {
            all_names.push(a.clone());
            primary_of.push(name.clone());
        }
    }

    let forms = homophone_variants(spoken, &all_names);
    for form in &forms {
        let a = squash(form);
        if a.is_empty() {
            continue;
        }
        for (idx, name) in all_names.iter().enumerate() {
            if squash(&normalize(name)) == a {
                return (Some(primary_of[idx].clone()), false);
            }
        }
    }

    let base = normalize(spoken);
    let mut stems: HashMap<String, Vec<String>> = HashMap::new();
    for (idx, name) in all_names.iter().enumerate() {
        let st = stem(name);
        if !st.is_empty() {
            stems.entry(st).or_default().push(primary_of[idx].clone());
        }
    }
    if let Some(v) = stems.get(&base) {
        if v.len() > 1 {
            return (None, true);
        }
        return (Some(v[0].clone()), false);
    }
    let tokens: Vec<&str> = base.split_whitespace().collect();
    if tokens.len() >= 2 {
        if let Some(_d) = homophone_digits().get(tokens[tokens.len() - 1]) {
            let stem_cand = tokens[..tokens.len() - 1].join(" ");
            if let Some(v) = stems.get(&stem_cand) {
                if v.len() > 1 {
                    return (None, true);
                }
                return (Some(v[0].clone()), false);
            }
        }
    }

    let name = match_name(spoken, &all_names, 0.6);
    if let Some(n) = name {
        let primary = all_names
            .iter()
            .position(|x| x == &n)
            .map(|i| primary_of[i].clone())
            .unwrap_or(n.clone());
        if !re_digit().is_match(&base) {
            let st = stem(&primary);
            if !st.is_empty() {
                let same: Vec<&String> = all_names
                    .iter()
                    .filter(|x| stem(x) == st)
                    .collect();
                if same.len() > 1 {
                    return (None, true);
                }
            }
        }
        return (Some(primary), false);
    }
    (None, false)
}

// ---------------------------------------------------------------------------
// Filler, ping, theme
// ---------------------------------------------------------------------------

fn drop_filler(text: &str, filler: &HashSet<&str>) -> String {
    text.split_whitespace()
        .filter(|w| !filler.contains(*w))
        .collect::<Vec<_>>()
        .join(" ")
}

fn ping_target(t: &str) -> (Option<String>, Option<String>) {
    if let Some(caps) = re_is_up().captures(t) {
        if let Some(rest) = caps.name("rest") {
            return (Some(rest.as_str().trim().to_string()), Some("is".to_string()));
        }
    }
    let mut best: Option<(usize, usize, &str)> = None;
    for (w, re) in ping_regexes() {
        if let Some(m) = re.find(t) {
            let better = match best {
                None => true,
                Some((bs, be, _)) => {
                    m.start() < bs || (m.start() == bs && m.end() > be)
                }
            };
            if better {
                best = Some((m.start(), m.end(), w));
            }
        }
    }
    match best {
        None => (None, None),
        Some((_, end, w)) => (
            Some(t[end..].trim().to_string()),
            Some(w.to_string()),
        ),
    }
}

fn theme_verb_target(t: &str, themes: &[String]) -> Option<String> {
    if themes.is_empty() {
        return None;
    }
    let rest = if let Some(caps) = re_theme_verb_to().captures(t) {
        caps.name("rest").map(|m| m.as_str().to_string())
    } else if let Some(caps) = re_theme_verb_use().captures(t) {
        caps.name("rest").map(|m| m.as_str().to_string())
    } else {
        None
    };
    let rest = rest?;
    let cleaned: Vec<&str> = rest
        .split_whitespace()
        .filter(|w| !matches!(*w, "the" | "sky" | "theme" | "look"))
        .collect();
    if cleaned.is_empty() {
        return None;
    }
    match_name(&cleaned.join(" "), themes, 0.75)
}

fn theme_target(t: &str, themes: &[String]) -> Option<String> {
    if themes.is_empty() {
        return None;
    }
    if let Some(name) = match_name(t, themes, 0.75) {
        return Some(name);
    }
    for word in t.split_whitespace() {
        if let Some(name) = match_name(word, themes, 0.75) {
            return Some(name);
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Action rules
// ---------------------------------------------------------------------------

fn action(t: &str) -> Option<&'static str> {
    if re_broadcast().is_match(t) {
        return Some("broadcast");
    }
    if re_cluster_grid().is_match(t) {
        return Some("cluster-grid");
    }
    if re_status().is_match(t) {
        return Some("status");
    }
    if re_new_tab().is_match(t) {
        return Some("new-tab");
    }
    if re_close_pane().is_match(t) {
        return Some("close-pane");
    }
    if re_split_right().is_match(t) || re_side_by_side().is_match(t) {
        return Some("split-right");
    }
    if re_split_down().is_match(t) {
        return Some("split-down");
    }
    if re_split_any().is_match(t) {
        return Some("split-right");
    }
    if re_next_tab().is_match(t) {
        return Some("next-tab");
    }
    if re_prev_tab().is_match(t) {
        return Some("prev-tab");
    }
    if re_zen().is_match(t) {
        return Some("zen");
    }
    if re_hud().is_match(t) {
        return Some("toggle-hud");
    }
    if re_fullscreen().is_match(t) {
        return Some("fullscreen");
    }
    if re_explain().is_match(t) {
        return Some("explain");
    }
    if re_find().is_match(t) {
        return Some("find");
    }
    if re_palette().is_match(t) {
        return Some("palette");
    }
    if re_zoom_in().is_match(t) {
        return Some("zoom-in");
    }
    if re_zoom_out().is_match(t) {
        return Some("zoom-out");
    }
    if re_copy().is_match(t) {
        return Some("copy");
    }
    if re_paste().is_match(t) {
        return Some("paste");
    }
    if re_clear().is_match(t) {
        return Some("clear");
    }
    None
}

// ---------------------------------------------------------------------------
// Focus rules
// ---------------------------------------------------------------------------

fn extract_minutes(s: &str) -> Option<u32> {
    re_minutes()
        .captures(s)
        .and_then(|c| c.get(1))
        .and_then(|m| m.as_str().parse::<u32>().ok())
}

fn focus_intent(t: &str) -> Option<Intent> {
    if re_focus_start_exact().is_match(t) {
        return Some(Intent::Focus {
            cmd: "start".to_string(),
            minutes: None,
            text: None,
        });
    }
    if let Some(caps) = re_focus_start_minutes().captures(t) {
        let minutes = caps.get(2).and_then(|m| m.as_str().parse::<u32>().ok());
        return Some(Intent::Focus {
            cmd: "start".to_string(),
            minutes,
            text: None,
        });
    }
    if let Some(caps) = re_focus_on().captures(t) {
        if let Some(goal) = caps.name("goal") {
            let goal = goal.as_str().trim();
            if !goal.is_empty() {
                let minutes = extract_minutes(goal);
                return Some(Intent::Focus {
                    cmd: "start".to_string(),
                    minutes,
                    text: Some(goal.to_string()),
                });
            }
        }
    }
    if re_focus_break().is_match(t) {
        return Some(Intent::Focus {
            cmd: "break".to_string(),
            minutes: None,
            text: None,
        });
    }
    if re_focus_skip().is_match(t) {
        return Some(Intent::Focus {
            cmd: "skip".to_string(),
            minutes: None,
            text: None,
        });
    }
    if re_focus_stop().is_match(t) {
        return Some(Intent::Focus {
            cmd: "stop".to_string(),
            minutes: None,
            text: None,
        });
    }
    if re_focus_where().is_match(t) {
        return Some(Intent::Focus {
            cmd: "where".to_string(),
            minutes: None,
            text: None,
        });
    }
    if re_focus_next().is_match(t) {
        return Some(Intent::Focus {
            cmd: "next".to_string(),
            minutes: None,
            text: None,
        });
    }
    if t == "note to self" {
        return None;
    }
    let mut body: Option<String> = None;
    if let Some(caps) = re_focus_jot_self().captures(t) {
        if let Some(m) = caps.name("text") {
            body = Some(m.as_str().trim().to_string());
        }
    }
    if body.is_none() {
        if let Some(caps) = re_focus_jot().captures(t) {
            if let Some(m) = caps.name("text") {
                body = Some(m.as_str().trim().to_string());
            }
        }
    }
    if let Some(b) = body {
        if !b.is_empty() {
            return Some(Intent::Focus {
                cmd: "jot".to_string(),
                minutes: None,
                text: Some(b),
            });
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Main parse
// ---------------------------------------------------------------------------

pub fn parse(
    text: &str,
    clusters: &[(String, Vec<String>)],
    hosts: &[String],
    themes: &[String],
) -> Intent {
    let t = normalize(text);
    if t.is_empty() {
        return Intent::None;
    }

    // 0. focus mode phrases (before actions: "focus mode" would otherwise be zen)
    if let Some(f) = focus_intent(&t) {
        return f;
    }

    // 1. actions
    if let Some(a) = action(&t) {
        return Intent::Action(a.to_string());
    }

    // 2. ping
    let (rest, ping_word) = ping_target(&t);
    if let Some(_pw) = ping_word {
        let rest_s = rest.unwrap_or_default();
        let cleaned = drop_filler(&rest_s, filler());
        if cleaned.is_empty() || all_words().contains(cleaned.as_str()) {
            return Intent::Ping("all".to_string());
        }
        let (name, ambiguous) = cluster_match(&cleaned, clusters);
        if ambiguous {
            return Intent::Ping("all".to_string());
        }
        let name = match name {
            Some(n) => Some(n),
            None => match_name(&cleaned, hosts, 0.6),
        };
        if let Some(n) = name {
            return Intent::Ping(n);
        }
        let first = t.split_whitespace().next().unwrap_or("");
        if first != "check" && first != "how" {
            return Intent::Ping("all".to_string());
        }
        // else fall through: it may be an ordinary question
    }

    // 3. ssh
    if let Some(caps) = re_ssh().captures(&t) {
        if let Some(rest) = caps.name("rest") {
            let cleaned = drop_filler(rest.as_str(), ssh_filler());
            if !cleaned.is_empty() {
                let mut names: Vec<String> = hosts.to_vec();
                for (name, aliases) in clusters {
                    names.push(name.clone());
                    for a in aliases {
                        names.push(a.clone());
                    }
                }
                if let Some(name) = match_name(&cleaned, &names, 0.6) {
                    return Intent::Ssh(name);
                }
            }
        }
    }

    // 4. theme
    let theme_word = re_theme_words().is_match(&t)
        || themes.iter().any(|n| t == normalize(n));
    if theme_word {
        if let Some(name) = theme_target(&t, themes) {
            return Intent::Theme(name);
        }
        if re_theme_next().is_match(&t) {
            return Intent::Theme("next".to_string());
        }
    }

    // 4a. theme named with a verb phrase (addition to the reference)
    if let Some(name) = theme_verb_target(&t, themes) {
        return Intent::Theme(name);
    }

    // 4b. speech-to-text tolerant ping rules
    let words: Vec<&str> = t.split_whitespace().collect();
    if !words.is_empty() && words.len() <= 5 && !other_verbs().contains(words[0]) {
        let (mut name, ambiguous) = cluster_match(&t, clusters);
        if ambiguous {
            return Intent::Ping("all".to_string());
        }
        if name.is_none() && words.len() > 1 {
            let tail = words[1..].join(" ");
            let (n2, a2) = cluster_match(&tail, clusters);
            if a2 {
                return Intent::Ping("all".to_string());
            }
            name = n2;
        }
        if name.is_none() {
            let cleaned = drop_filler(&t, filler());
            if !cleaned.is_empty() && cleaned != t {
                let (n3, a3) = cluster_match(&cleaned, clusters);
                if a3 {
                    return Intent::Ping("all".to_string());
                }
                name = n3;
            }
        }
        if let Some(n) = name {
            return Intent::Ping(n);
        }
    }

    if !words.is_empty()
        && words.len() <= 4
        && !other_verbs().contains(words[0])
        && re_clusters_all().is_match(&t)
    {
        return Intent::Ping("all".to_string());
    }

    // 5. ask
    let mut s = text.trim().to_string();
    if s.ends_with('.') {
        s.pop();
        s = s.trim_end().to_string();
    }
    Intent::Unknown(s)
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn clusters() -> Vec<(String, Vec<String>)> {
        vec![
            ("nova1".to_string(), vec![]),
            ("nova2".to_string(), vec![]),
            ("tinypi".to_string(), vec![]),
        ]
    }

    fn hosts() -> Vec<String> {
        vec!["nas".to_string(), "router".to_string()]
    }

    fn themes() -> Vec<String> {
        vec![
            "ursid".to_string(),
            "aurora".to_string(),
            "nebula".to_string(),
            "horizon".to_string(),
            "abyss".to_string(),
            "ember".to_string(),
            "void".to_string(),
            "mecha".to_string(),
            "singularity".to_string(),
            "monsoon".to_string(),
            "kolam".to_string(),
            "karthigai".to_string(),
            "kurinji".to_string(),
            "mullai".to_string(),
            "marutham".to_string(),
            "neithal".to_string(),
            "paalai".to_string(),
            "margazhi".to_string(),
            "koodal".to_string(),
            "vizha".to_string(),
        ]
    }

    #[test]
    fn ratio_matches_python() {
        assert!((ratio("abcd", "bcde") - 0.75).abs() < 1e-9);
        assert!((ratio("clusty", "clustie") - 0.7692307692307693).abs() < 1e-9);
        assert!((ratio("", "") - 1.0).abs() < 1e-9);
        assert!((ratio("abc", "xyz") - 0.0).abs() < 1e-9);
    }

    #[test]
    fn normalize_basics() {
        assert_eq!(normalize("Hello, World!"), "hello world");
        assert_eq!(normalize("nova one"), "nova 1");
        assert_eq!(normalize("  "), "");
        assert_eq!(normalize("TWO three"), "2 3");
    }

    #[test]
    fn empty_is_none() {
        assert_eq!(parse("", &clusters(), &hosts(), &themes()), Intent::None);
        assert_eq!(parse("   ", &clusters(), &hosts(), &themes()), Intent::None);
    }

    #[test]
    fn action_rules() {
        let c = clusters();
        let h = hosts();
        let th = themes();
        let cases: &[(&str, &str)] = &[
            ("broadcast", "broadcast"),
            ("type in all", "broadcast"),
            ("all panes", "broadcast"),
            ("open all clusters", "cluster-grid"),
            ("show every server", "cluster-grid"),
            ("connect to the nodes", "cluster-grid"),
            ("status", "status"),
            ("system status", "status"),
            ("cluster status", "status"),
            ("how is the system", "status"),
            ("how is my machine doing", "status"),
            ("give me a status", "status"),
            ("new tab", "new-tab"),
            ("open another tab", "new-tab"),
            ("close", "close-pane"),
            ("close this pane", "close-pane"),
            ("close the tab", "close-pane"),
            ("close terminal", "close-pane"),
            ("close split", "close-pane"),
            ("split right", "split-right"),
            ("split to the right", "split-right"),
            ("split side", "split-right"),
            ("split vertical", "split-right"),
            ("side by side", "split-right"),
            ("split down", "split-down"),
            ("split below", "split-down"),
            ("split bottom", "split-down"),
            ("split under", "split-down"),
            ("split horizontal", "split-down"),
            ("split", "split-right"),
            ("blit", "split-right"),
            ("next tab", "next-tab"),
            ("previous tab", "prev-tab"),
            ("last tab", "prev-tab"),
            ("prior tab", "prev-tab"),
            ("zen", "zen"),
            ("zen mode", "zen"),
            ("distraction free", "zen"),
            ("hud", "toggle-hud"),
            ("sidebar", "toggle-hud"),
            ("side bar", "toggle-hud"),
            ("side panel", "toggle-hud"),
            ("dashboard", "toggle-hud"),
            ("stats", "toggle-hud"),
            ("fullscreen", "fullscreen"),
            ("full screen", "fullscreen"),
            ("explain", "explain"),
            ("what does this mean", "explain"),
            ("what did that do", "explain"),
            ("what happened", "explain"),
            ("why did it fail", "explain"),
            ("find in scrollback", "find"),
            ("search the output", "find"),
            ("find in history", "find"),
            ("palette", "palette"),
            ("command palette", "palette"),
            ("zoom in", "zoom-in"),
            ("bigger", "zoom-in"),
            ("larger", "zoom-in"),
            ("zoom out", "zoom-out"),
            ("smaller", "zoom-out"),
            ("copy", "copy"),
            ("paste", "paste"),
            ("clear", "clear"),
            ("clear the screen", "clear"),
            ("clear terminal", "clear"),
        ];
        for (text, want) in cases {
            assert_eq!(
                parse(text, &c, &h, &th),
                Intent::Action((*want).to_string()),
                "text: {}",
                text
            );
        }
    }

    #[test]
    fn focus_rules() {
        let c = clusters();
        let h = hosts();
        let th = themes();
        assert_eq!(
            parse("start focus", &c, &h, &th),
            Intent::Focus { cmd: "start".into(), minutes: None, text: None }
        );
        assert_eq!(
            parse("focus mode", &c, &h, &th),
            Intent::Focus { cmd: "start".into(), minutes: None, text: None }
        );
        assert_eq!(
            parse("start a sprint", &c, &h, &th),
            Intent::Focus { cmd: "start".into(), minutes: None, text: None }
        );
        assert_eq!(
            parse("start sprint", &c, &h, &th),
            Intent::Focus { cmd: "start".into(), minutes: None, text: None }
        );
        assert_eq!(
            parse("start focus mode", &c, &h, &th),
            Intent::Focus { cmd: "start".into(), minutes: None, text: None }
        );
        assert_eq!(
            parse("start a sprint for 25 minutes", &c, &h, &th),
            Intent::Focus { cmd: "start".into(), minutes: Some(25), text: None }
        );
        assert_eq!(
            parse("focus on writing", &c, &h, &th),
            Intent::Focus { cmd: "start".into(), minutes: None, text: Some("writing".into()) }
        );
        assert_eq!(
            parse("i want to focus on writing for 25 minutes", &c, &h, &th),
            Intent::Focus { cmd: "start".into(), minutes: Some(25), text: Some("writing for 25 minutes".into()) }
        );
        assert_eq!(
            parse("take a break", &c, &h, &th),
            Intent::Focus { cmd: "break".into(), minutes: None, text: None }
        );
        assert_eq!(
            parse("break time", &c, &h, &th),
            Intent::Focus { cmd: "break".into(), minutes: None, text: None }
        );
        assert_eq!(
            parse("i need a break", &c, &h, &th),
            Intent::Focus { cmd: "break".into(), minutes: None, text: None }
        );
        assert_eq!(
            parse("start a break", &c, &h, &th),
            Intent::Focus { cmd: "break".into(), minutes: None, text: None }
        );
        assert_eq!(
            parse("skip break", &c, &h, &th),
            Intent::Focus { cmd: "skip".into(), minutes: None, text: None }
        );
        assert_eq!(
            parse("skip the break", &c, &h, &th),
            Intent::Focus { cmd: "skip".into(), minutes: None, text: None }
        );
        assert_eq!(
            parse("back to work", &c, &h, &th),
            Intent::Focus { cmd: "skip".into(), minutes: None, text: None }
        );
        assert_eq!(
            parse("stop focus", &c, &h, &th),
            Intent::Focus { cmd: "stop".into(), minutes: None, text: None }
        );
        assert_eq!(
            parse("end focus", &c, &h, &th),
            Intent::Focus { cmd: "stop".into(), minutes: None, text: None }
        );
        assert_eq!(
            parse("stop focus mode", &c, &h, &th),
            Intent::Focus { cmd: "stop".into(), minutes: None, text: None }
        );
        assert_eq!(
            parse("end focus mode", &c, &h, &th),
            Intent::Focus { cmd: "stop".into(), minutes: None, text: None }
        );
        assert_eq!(
            parse("where was i", &c, &h, &th),
            Intent::Focus { cmd: "where".into(), minutes: None, text: None }
        );
        assert_eq!(
            parse("what was i doing", &c, &h, &th),
            Intent::Focus { cmd: "where".into(), minutes: None, text: None }
        );
        assert_eq!(
            parse("what was i working on", &c, &h, &th),
            Intent::Focus { cmd: "where".into(), minutes: None, text: None }
        );
        assert_eq!(
            parse("step done", &c, &h, &th),
            Intent::Focus { cmd: "next".into(), minutes: None, text: None }
        );
        assert_eq!(
            parse("next step", &c, &h, &th),
            Intent::Focus { cmd: "next".into(), minutes: None, text: None }
        );
        assert_eq!(
            parse("done with that step", &c, &h, &th),
            Intent::Focus { cmd: "next".into(), minutes: None, text: None }
        );
        assert_eq!(
            parse("note to self buy milk", &c, &h, &th),
            Intent::Focus { cmd: "jot".into(), minutes: None, text: Some("buy milk".into()) }
        );
        assert_eq!(
            parse("remember the thing", &c, &h, &th),
            Intent::Focus { cmd: "jot".into(), minutes: None, text: Some("the thing".into()) }
        );
        assert_eq!(
            parse("park the idea", &c, &h, &th),
            Intent::Focus { cmd: "jot".into(), minutes: None, text: Some("the idea".into()) }
        );
        assert_eq!(
            parse("jot down a note", &c, &h, &th),
            Intent::Focus { cmd: "jot".into(), minutes: None, text: Some("a note".into()) }
        );
    }

    #[test]
    fn focus_mode_beats_zen() {
        let c = clusters();
        let h = hosts();
        let th = themes();
        assert_eq!(
            parse("focus mode", &c, &h, &th),
            Intent::Focus { cmd: "start".into(), minutes: None, text: None }
        );
        assert_eq!(
            parse("zen mode", &c, &h, &th),
            Intent::Action("zen".into())
        );
    }

    #[test]
    fn ping_rules() {
        let c = clusters();
        let h = hosts();
        let th = themes();
        assert_eq!(parse("ping all", &c, &h, &th), Intent::Ping("all".into()));
        assert_eq!(parse("ping nova one", &c, &h, &th), Intent::Ping("nova1".into()));
        assert_eq!(parse("ping nova 1", &c, &h, &th), Intent::Ping("nova1".into()));
        assert_eq!(parse("ping nas", &c, &h, &th), Intent::Ping("nas".into()));
        assert_eq!(parse("is tiny pie up", &c, &h, &th), Intent::Ping("tinypi".into()));
        assert_eq!(parse("check the weather", &c, &h, &th), Intent::Unknown("check the weather".into()));
        assert_eq!(parse("how is the cluster doing", &c, &h, &th), Intent::Ping("all".into()));
        assert_eq!(parse("ping clusty", &c, &h, &th), Intent::Ping("all".into()));
        assert_eq!(parse("ping nova too", &c, &h, &th), Intent::Ping("nova2".into()));
    }

    #[test]
    fn ssh_rules() {
        let c = clusters();
        let h = hosts();
        let th = themes();
        assert_eq!(parse("ssh nas", &c, &h, &th), Intent::Ssh("nas".into()));
        assert_eq!(parse("connect to nova two", &c, &h, &th), Intent::Ssh("nova2".into()));
        assert_eq!(parse("connect to nova 2", &c, &h, &th), Intent::Ssh("nova2".into()));
        assert_eq!(parse("login router", &c, &h, &th), Intent::Ssh("router".into()));
        assert_eq!(parse("go to nas", &c, &h, &th), Intent::Ssh("nas".into()));
    }

    #[test]
    fn theme_rules() {
        let c = clusters();
        let h = hosts();
        let th = themes();
        assert_eq!(parse("switch to ember", &c, &h, &th), Intent::Theme("ember".into()));
        assert_eq!(parse("ember theme", &c, &h, &th), Intent::Theme("ember".into()));
        assert_eq!(parse("next theme", &c, &h, &th), Intent::Theme("next".into()));
        assert_eq!(parse("change the sky", &c, &h, &th), Intent::Theme("next".into()));
        assert_eq!(parse("aurora", &c, &h, &th), Intent::Theme("aurora".into()));
        assert_eq!(parse("switch to ember", &c, &h, &th), Intent::Theme("ember".into()));
        assert_eq!(parse("Switch to Ember.", &c, &h, &th), Intent::Theme("ember".into()));
        assert_eq!(parse("go to nebula", &c, &h, &th), Intent::Theme("nebula".into()));
        assert_eq!(parse("use the aurora sky", &c, &h, &th), Intent::Theme("aurora".into()));
        assert_eq!(
            parse("switch to the kitchen", &c, &h, &th),
            Intent::Unknown("switch to the kitchen".into())
        );
    }

    #[test]
    fn whisper_style_input() {
        let c = clusters();
        let h = hosts();
        let th = themes();
        assert_eq!(parse("Split right.", &c, &h, &th), Intent::Action("split-right".into()));
        assert_eq!(parse("Open a new tab.", &c, &h, &th), Intent::Action("new-tab".into()));
        assert_eq!(parse("Ping Nova One.", &c, &h, &th), Intent::Ping("nova1".into()));
        assert_eq!(parse("Switch to Ember.", &c, &h, &th), Intent::Theme("ember".into()));
    }

    #[test]
    fn unknown_keeps_text() {
        let c = clusters();
        let h = hosts();
        let th = themes();
        assert_eq!(
            parse("what is the meaning of life", &c, &h, &th),
            Intent::Unknown("what is the meaning of life".into())
        );
        assert_eq!(
            parse("what is the meaning of life.", &c, &h, &th),
            Intent::Unknown("what is the meaning of life".into())
        );
    }

    #[test]
    fn best_match_fuzzy() {
        let names = vec!["nova1".to_string(), "nova2".to_string(), "tinypi".to_string()];
        assert_eq!(best_match("nova one", &names, 0.6), Some("nova1".to_string()));
        assert_eq!(best_match("tiny pie", &names, 0.6), Some("tinypi".to_string()));
        assert_eq!(best_match("zzz", &names, 0.6), None);
    }

    #[test]
    fn normalize_empty_and_punctuation() {
        assert_eq!(normalize(""), "");
        assert_eq!(normalize("   "), "");
        assert_eq!(normalize("..."), "");
        assert_eq!(normalize("!?.,;:"), "");
        assert_eq!(normalize("---"), "");
        assert_eq!(normalize("___"), "");
        assert_eq!(normalize("."), "");
    }

    #[test]
    fn normalize_non_ascii_and_combining() {
        // Non-ASCII letters are removed by the [^a-z0-9 ]+ rule.
        assert_eq!(normalize("தமிழ்"), "");
        assert_eq!(normalize("nova 😀 one"), "nova 1");
        assert_eq!(normalize("e\u{0301}"), "e");
        assert_eq!(normalize("İ"), "i");
        assert_eq!(normalize("ß"), "");
    }

    #[test]
    fn parse_empty_and_punctuation_only() {
        let c = clusters();
        let h = hosts();
        let th = themes();
        assert_eq!(parse("", &c, &h, &th), Intent::None);
        assert_eq!(parse("   ", &c, &h, &th), Intent::None);
        assert_eq!(parse("...", &c, &h, &th), Intent::None);
        assert_eq!(parse("!?", &c, &h, &th), Intent::None);
        assert_eq!(parse(".", &c, &h, &th), Intent::None);
    }

    #[test]
    fn parse_very_long_unknown_input() {
        let c = clusters();
        let h = hosts();
        let th = themes();
        let long = "word ".repeat(5000);
        let trimmed = long.trim();
        assert_eq!(parse(&long, &c, &h, &th), Intent::Unknown(trimmed.to_string()));
        let long_dot = format!("{}.", trimmed);
        assert_eq!(parse(&long_dot, &c, &h, &th), Intent::Unknown(trimmed.to_string()));
    }

    #[test]
    fn parse_non_ascii_unknown_keeps_original_text() {
        let c = clusters();
        let h = hosts();
        let th = themes();
        assert_eq!(
            parse("what is தமிழ்", &c, &h, &th),
            Intent::Unknown("what is தமிழ்".into())
        );
        assert_eq!(
            parse("what is 😀", &c, &h, &th),
            Intent::Unknown("what is 😀".into())
        );
        assert_eq!(
            parse("what is e\u{0301}", &c, &h, &th),
            Intent::Unknown("what is e\u{0301}".into())
        );
    }

    #[test]
    fn parse_repeated_calls_are_stable() {
        let c = clusters();
        let h = hosts();
        let th = themes();
        let first = parse("ping nova one", &c, &h, &th);
        for _ in 0..100 {
            assert_eq!(parse("ping nova one", &c, &h, &th), first);
        }
        let first_theme = parse("switch to ember", &c, &h, &th);
        for _ in 0..100 {
            assert_eq!(parse("switch to ember", &c, &h, &th), first_theme);
        }
    }

    #[test]
    fn focus_minutes_boundaries() {
        let c = clusters();
        let h = hosts();
        let th = themes();
        assert_eq!(
            parse("start a sprint for 0 minutes", &c, &h, &th),
            Intent::Focus { cmd: "start".into(), minutes: Some(0), text: None }
        );
        assert_eq!(
            parse("start a sprint for 4294967295 minutes", &c, &h, &th),
            Intent::Focus { cmd: "start".into(), minutes: Some(4294967295), text: None }
        );
        assert_eq!(
            parse("start a sprint for 4294967296 minutes", &c, &h, &th),
            Intent::Focus { cmd: "start".into(), minutes: None, text: None }
        );
        assert_eq!(
            parse("start a sprint for 999999999999999999999999 minutes", &c, &h, &th),
            Intent::Focus { cmd: "start".into(), minutes: None, text: None }
        );
    }

    #[test]
    fn focus_on_minutes_boundaries() {
        let c = clusters();
        let h = hosts();
        let th = themes();
        assert_eq!(
            parse("focus on writing for 0 minutes", &c, &h, &th),
            Intent::Focus {
                cmd: "start".into(),
                minutes: Some(0),
                text: Some("writing for 0 minutes".into()),
            }
        );
        assert_eq!(
            parse("focus on writing for 4294967295 minutes", &c, &h, &th),
            Intent::Focus {
                cmd: "start".into(),
                minutes: Some(4294967295),
                text: Some("writing for 4294967295 minutes".into()),
            }
        );
        assert_eq!(
            parse("focus on writing for 4294967296 minutes", &c, &h, &th),
            Intent::Focus {
                cmd: "start".into(),
                minutes: None,
                text: Some("writing for 4294967296 minutes".into()),
            }
        );
    }

    #[test]
    fn focus_on_goal_only() {
        let c = clusters();
        let h = hosts();
        let th = themes();
        assert_eq!(
            parse("focus on writing", &c, &h, &th),
            Intent::Focus { cmd: "start".into(), minutes: None, text: Some("writing".into()) }
        );
        assert_eq!(
            parse("i want to focus on writing", &c, &h, &th),
            Intent::Focus { cmd: "start".into(), minutes: None, text: Some("writing".into()) }
        );
        assert_eq!(
            parse("i wanna focus on writing", &c, &h, &th),
            Intent::Focus { cmd: "start".into(), minutes: None, text: Some("writing".into()) }
        );
        assert_eq!(
            parse("let s focus on writing", &c, &h, &th),
            Intent::Focus { cmd: "start".into(), minutes: None, text: Some("writing".into()) }
        );
        assert_eq!(
            parse("lets focus on writing", &c, &h, &th),
            Intent::Focus { cmd: "start".into(), minutes: None, text: Some("writing".into()) }
        );
        assert_eq!(
            parse("let us focus on writing", &c, &h, &th),
            Intent::Focus { cmd: "start".into(), minutes: None, text: Some("writing".into()) }
        );
    }

    #[test]
    fn focus_note_to_self_without_body_is_unknown() {
        let c = clusters();
        let h = hosts();
        let th = themes();
        assert_eq!(
            parse("note to self", &c, &h, &th),
            Intent::Unknown("note to self".into())
        );
        assert_eq!(
            parse("note to self.", &c, &h, &th),
            Intent::Unknown("note to self".into())
        );
    }

    #[test]
    fn ping_alone_and_health_alone() {
        let c = clusters();
        let h = hosts();
        let th = themes();
        assert_eq!(parse("ping", &c, &h, &th), Intent::Ping("all".into()));
        assert_eq!(parse("ping ", &c, &h, &th), Intent::Ping("all".into()));
        assert_eq!(parse("check", &c, &h, &th), Intent::Ping("all".into()));
        assert_eq!(parse("health", &c, &h, &th), Intent::Ping("all".into()));
        assert_eq!(parse("status of", &c, &h, &th), Intent::Ping("all".into()));
    }

    #[test]
    fn ping_all_words() {
        let c = clusters();
        let h = hosts();
        let th = themes();
        assert_eq!(parse("ping everything", &c, &h, &th), Intent::Ping("all".into()));
        assert_eq!(parse("ping them", &c, &h, &th), Intent::Ping("all".into()));
        assert_eq!(parse("ping every", &c, &h, &th), Intent::Ping("all".into()));
        assert_eq!(parse("ping both", &c, &h, &th), Intent::Ping("all".into()));
    }

    #[test]
    fn ping_is_up_forms() {
        let c = clusters();
        let h = hosts();
        let th = themes();
        assert_eq!(parse("is nova one up", &c, &h, &th), Intent::Ping("nova1".into()));
        assert_eq!(parse("is nova 1 up", &c, &h, &th), Intent::Ping("nova1".into()));
        assert_eq!(parse("is the cluster up", &c, &h, &th), Intent::Ping("all".into()));
        assert_eq!(parse("is up", &c, &h, &th), Intent::Ping("all".into()));
    }

    #[test]
    fn ping_health_of_target() {
        let c = clusters();
        let h = hosts();
        let th = themes();
        assert_eq!(parse("health of nova one", &c, &h, &th), Intent::Ping("nova1".into()));
        assert_eq!(parse("status of nova one", &c, &h, &th), Intent::Ping("nova1".into()));
        assert_eq!(parse("how is nova one", &c, &h, &th), Intent::Ping("nova1".into()));
    }

    #[test]
    fn ssh_alone_is_unknown() {
        let c = clusters();
        let h = hosts();
        let th = themes();
        assert_eq!(parse("ssh", &c, &h, &th), Intent::Unknown("ssh".into()));
        assert_eq!(parse("connect", &c, &h, &th), Intent::Unknown("connect".into()));
        assert_eq!(parse("connect to", &c, &h, &th), Intent::Unknown("connect to".into()));
    }

    #[test]
    fn theme_alone_is_unknown() {
        let c = clusters();
        let h = hosts();
        let th = themes();
        assert_eq!(parse("theme", &c, &h, &th), Intent::Unknown("theme".into()));
        assert_eq!(parse("sky", &c, &h, &th), Intent::Unknown("sky".into()));
        assert_eq!(parse("scene", &c, &h, &th), Intent::Unknown("scene".into()));
        assert_eq!(parse("backdrop", &c, &h, &th), Intent::Unknown("backdrop".into()));
    }

    #[test]
    fn theme_next_words() {
        let c = clusters();
        let h = hosts();
        let th = themes();
        assert_eq!(parse("change theme", &c, &h, &th), Intent::Theme("next".into()));
        assert_eq!(parse("another theme", &c, &h, &th), Intent::Theme("next".into()));
        assert_eq!(parse("different theme", &c, &h, &th), Intent::Theme("next".into()));
    }

    #[test]
    fn theme_verb_with_article() {
        let c = clusters();
        let h = hosts();
        let th = themes();
        assert_eq!(parse("go to the ember", &c, &h, &th), Intent::Theme("ember".into()));
        assert_eq!(parse("switch to the ember", &c, &h, &th), Intent::Theme("ember".into()));
        assert_eq!(parse("use the ember", &c, &h, &th), Intent::Theme("ember".into()));
    }

    #[test]
    fn theme_case_and_whitespace() {
        let c = clusters();
        let h = hosts();
        let th = themes();
        assert_eq!(parse("EMBER", &c, &h, &th), Intent::Theme("ember".into()));
        assert_eq!(parse("  ember  ", &c, &h, &th), Intent::Theme("ember".into()));
        assert_eq!(parse("Ember.", &c, &h, &th), Intent::Theme("ember".into()));
    }

    #[test]
    fn focus_alone_is_zen() {
        let c = clusters();
        let h = hosts();
        let th = themes();
        assert_eq!(parse("focus", &c, &h, &th), Intent::Action("zen".into()));
    }

    #[test]
    fn focus_mode_minutes_forms() {
        let c = clusters();
        let h = hosts();
        let th = themes();
        assert_eq!(
            parse("focus mode for 25 minutes", &c, &h, &th),
            Intent::Focus { cmd: "start".into(), minutes: Some(25), text: None }
        );
        assert_eq!(
            parse("start focus for 25 minutes", &c, &h, &th),
            Intent::Focus { cmd: "start".into(), minutes: Some(25), text: None }
        );
        assert_eq!(
            parse("start sprint for 25 minutes", &c, &h, &th),
            Intent::Focus { cmd: "start".into(), minutes: Some(25), text: None }
        );
        assert_eq!(
            parse("start focus mode for 25 minutes", &c, &h, &th),
            Intent::Focus { cmd: "start".into(), minutes: Some(25), text: None }
        );
    }

    #[test]
    fn focus_minutes_suffix_forms() {
        let c = clusters();
        let h = hosts();
        let th = themes();
        assert_eq!(
            parse("start a sprint for 25 min", &c, &h, &th),
            Intent::Focus { cmd: "start".into(), minutes: Some(25), text: None }
        );
        assert_eq!(
            parse("start a sprint for 25 mins", &c, &h, &th),
            Intent::Focus { cmd: "start".into(), minutes: Some(25), text: None }
        );
        assert_eq!(
            parse("start a sprint for 25 minute", &c, &h, &th),
            Intent::Focus { cmd: "start".into(), minutes: Some(25), text: None }
        );
        assert_eq!(
            parse("start a sprint for 25 minutes.", &c, &h, &th),
            Intent::Focus { cmd: "start".into(), minutes: Some(25), text: None }
        );
    }

    #[test]
    fn focus_on_minutes_suffix_forms() {
        let c = clusters();
        let h = hosts();
        let th = themes();
        assert_eq!(
            parse("focus on writing for 25 min", &c, &h, &th),
            Intent::Focus {
                cmd: "start".into(),
                minutes: Some(25),
                text: Some("writing for 25 min".into()),
            }
        );
        assert_eq!(
            parse("focus on writing for 25 minutes and more", &c, &h, &th),
            Intent::Focus {
                cmd: "start".into(),
                minutes: Some(25),
                text: Some("writing for 25 minutes and more".into()),
            }
        );
    }

    #[test]
    fn focus_on_goal_without_minutes() {
        let c = clusters();
        let h = hosts();
        let th = themes();
        assert_eq!(
            parse("focus on 25", &c, &h, &th),
            Intent::Focus { cmd: "start".into(), minutes: None, text: Some("25".into()) }
        );
        assert_eq!(
            parse("focus on 25 minutes", &c, &h, &th),
            Intent::Focus { cmd: "start".into(), minutes: Some(25), text: Some("25 minutes".into()) }
        );
    }

    #[test]
    fn focus_on_empty_goal_falls_through_to_zen() {
        let c = clusters();
        let h = hosts();
        let th = themes();
        assert_eq!(parse("focus on", &c, &h, &th), Intent::Action("zen".into()));
        assert_eq!(parse("focus on.", &c, &h, &th), Intent::Action("zen".into()));
    }

    #[test]
    fn focus_jot_with_punctuation() {
        let c = clusters();
        let h = hosts();
        let th = themes();
        assert_eq!(
            parse("note to self buy milk.", &c, &h, &th),
            Intent::Focus { cmd: "jot".into(), minutes: None, text: Some("buy milk".into()) }
        );
        assert_eq!(
            parse("note to self  buy milk", &c, &h, &th),
            Intent::Focus { cmd: "jot".into(), minutes: None, text: Some("buy milk".into()) }
        );
        assert_eq!(
            parse("note to self buy milk and eggs", &c, &h, &th),
            Intent::Focus { cmd: "jot".into(), minutes: None, text: Some("buy milk and eggs".into()) }
        );
    }

    #[test]
    fn remember_alone_is_unknown() {
        let c = clusters();
        let h = hosts();
        let th = themes();
        assert_eq!(parse("remember", &c, &h, &th), Intent::Unknown("remember".into()));
        assert_eq!(parse("remember ", &c, &h, &th), Intent::Unknown("remember".into()));
    }

    #[test]
    fn unknown_trailing_period_removed_once() {
        let c = clusters();
        let h = hosts();
        let th = themes();
        assert_eq!(
            parse("what is the meaning of life..", &c, &h, &th),
            Intent::Unknown("what is the meaning of life.".into())
        );
        assert_eq!(
            parse("what is the meaning of life. ", &c, &h, &th),
            Intent::Unknown("what is the meaning of life".into())
        );
    }

    #[test]
    fn best_match_empty_and_short() {
        let names = vec!["nova1".to_string(), "nova2".to_string(), "tinypi".to_string()];
        assert_eq!(best_match("", &names, 0.6), None);
        assert_eq!(best_match("   ", &names, 0.6), None);
        assert_eq!(best_match("a", &names, 0.6), None);
        assert_eq!(best_match("nova one", &[], 0.6), None);
    }

    #[test]
    fn ratio_edge_cases() {
        assert!((ratio("", "abc") - 0.0).abs() < 1e-9);
        assert!((ratio("abc", "") - 0.0).abs() < 1e-9);
        assert!((ratio("a", "a") - 1.0).abs() < 1e-9);
        assert!((ratio("a", "b") - 0.0).abs() < 1e-9);
    }

    // review-fix: matching_chars recurses per matched char and overflows stack
    #[test]
    fn ratio_long_inputs_do_not_overflow() {
        let a = "aX".repeat(4000);
        let b = "aY".repeat(4000);
        let r = ratio(&a, &b);
        assert!(r > 0.0 && r < 1.0);
        let same = "a".repeat(20000);
        assert!((ratio(&same, &same) - 1.0).abs() < 1e-9);
        let start = std::time::Instant::now();
        for _ in 0..10 {
            let _ = ratio(&same, &same);
        }
        assert!(start.elapsed() < std::time::Duration::from_secs(2));
    }
}
