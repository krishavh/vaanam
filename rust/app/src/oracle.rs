//! What comes next? (pure module)
//!
//! On an empty prompt the window can show the most likely next command in grey.
//! Everything comes from the user's own past plus a small table of habits.

use std::collections::HashMap;

use crate::history::is_secret_line;

#[derive(Debug, Clone, PartialEq)]
pub struct Guess {
    pub command: String,
    pub confidence: f32,
    pub why: &'static str,
}

#[derive(Debug, Clone)]
pub struct Seen {
    pub line: String,
    pub cwd: String,
    pub t: i64,
    pub ok: bool,
}

#[derive(Debug, Clone)]
struct Occ {
    t: i64,
    cwd: String,
    ok: bool,
}

#[derive(Debug, Clone)]
struct FreshOcc {
    line: String,
    t: i64,
    ok: bool,
}

const MAX_PAIRS: usize = 4000;
const GAP_SECS: i64 = 30 * 60;
const HALF_LIFE_DAYS: f64 = 14.0;
const MIN_CONFIDENCE: f64 = 0.04;
const MIN_COUNT: u32 = 2;

pub struct Oracle {
    pairs: HashMap<(String, String), Vec<Occ>>,
    pane_last: HashMap<u64, Seen>,
    cwd_last_time: HashMap<String, i64>,
    fresh: HashMap<String, Vec<FreshOcc>>,
    last_time: i64,
}

impl Oracle {
    pub fn new() -> Self {
        Oracle {
            pairs: HashMap::new(),
            pane_last: HashMap::new(),
            cwd_last_time: HashMap::new(),
            fresh: HashMap::new(),
            last_time: 0,
        }
    }

    /// Learn one finished command. Pairs are made with the previous command of
    /// the SAME `pane` key when it is less than 30 min older.
    pub fn learn(&mut self, pane: u64, s: &Seen) {
        if s.t > self.last_time {
            self.last_time = s.t;
        }

        // Fresh-start detection: first command after a gap >= 30 min in the same cwd.
        let prev_cwd_t = self.cwd_last_time.get(&s.cwd).copied();
        let is_fresh = match prev_cwd_t {
            None => true,
            Some(pt) => s.t - pt >= GAP_SECS,
        };
        if is_fresh {
            self.fresh
                .entry(s.cwd.clone())
                .or_default()
                .push(FreshOcc {
                    line: s.line.clone(),
                    t: s.t,
                    ok: s.ok,
                });
        }
        self.cwd_last_time.insert(s.cwd.clone(), s.t);

        // Pair with the previous command of the same pane if within 30 min.
        if let Some(prev) = self.pane_last.get(&pane).cloned() {
            if s.t - prev.t < GAP_SECS {
                let key = (prev.line.clone(), s.line.clone());
                let occ = Occ {
                    t: s.t,
                    cwd: s.cwd.clone(),
                    ok: s.ok,
                };
                if let Some(v) = self.pairs.get_mut(&key) {
                    v.push(occ);
                } else {
                    if self.pairs.len() >= MAX_PAIRS {
                        self.evict_lightest();
                    }
                    self.pairs.insert(key, vec![occ]);
                }
            }
        }

        self.pane_last.insert(pane, s.clone());
    }

    fn evict_lightest(&mut self) {
        let now = self.last_time;
        let mut worst_key: Option<(String, String)> = None;
        let mut worst_score = f64::INFINITY;
        for (k, occs) in &self.pairs {
            let mut score = 0.0_f64;
            for o in occs {
                let age_days = (now - o.t).max(0) as f64 / 86400.0;
                let decay = 0.5_f64.powf(age_days / HALF_LIFE_DAYS);
                let ok_factor = if o.ok { 1.0 } else { 0.3 };
                score += decay * ok_factor;
            }
            if score < worst_score {
                worst_score = score;
                worst_key = Some(k.clone());
            }
        }
        if let Some(k) = worst_key {
            self.pairs.remove(&k);
        }
    }

    /// Best next command. `last` = the command that just ended in this pane
    /// (None = fresh shell).
    pub fn next(&self, last: Option<&Seen>, cwd: &str, now: i64) -> Option<Guess> {
        if let Some(l) = last {
            if let Some(g) = self.best_from_pairs(&l.line, cwd, now, true) {
                return Some(g);
            }
            if let Some(g) = self.best_from_pairs(&l.line, cwd, now, false) {
                return Some(g);
            }
            if l.ok {
                if let Some(g) = self.habit(l, cwd) {
                    return Some(g);
                }
            }
            None
        } else {
            self.best_fresh(cwd, now)
        }
    }

    pub fn len(&self) -> usize {
        self.pairs.len()
    }

    fn best_from_pairs(
        &self,
        prev_line: &str,
        cwd: &str,
        now: i64,
        exact: bool,
    ) -> Option<Guess> {
        let prev_shape = if exact { None } else { Some(shape(prev_line)) };
        let mut weights: HashMap<&str, f64> = HashMap::new();
        let mut counts: HashMap<&str, u32> = HashMap::new();
        let mut total_weight = 0.0_f64;

        for ((pl, fl), occs) in &self.pairs {
            let matches = if exact {
                pl.as_str() == prev_line
            } else {
                shape(pl) == prev_shape.as_ref().unwrap().as_str()
            };
            if !matches {
                continue;
            }
            for occ in occs {
                let age_days = (now - occ.t).max(0) as f64 / 86400.0;
                let decay = 0.5_f64.powf(age_days / HALF_LIFE_DAYS);
                let cwd_factor = if occ.cwd == cwd { 1.5 } else { 1.0 };
                let ok_factor = if occ.ok { 1.0 } else { 0.3 };
                let w = decay * cwd_factor * ok_factor;
                *weights.entry(fl.as_str()).or_insert(0.0) += w;
                *counts.entry(fl.as_str()).or_insert(0) += 1;
                total_weight += decay * cwd_factor;
            }
        }

        if weights.is_empty() {
            return None;
        }

        let mut best: Option<(&str, f64, u32)> = None;
        for (fl, w) in &weights {
            let c = counts[fl];
            if c < MIN_COUNT {
                continue;
            }
            if best.map_or(true, |(_, bw, _)| *w > bw) {
                best = Some((fl, *w, c));
            }
        }

        let (fl, w, _c) = best?;
        let confidence = w / (total_weight + 2.0);
        if confidence < MIN_CONFIDENCE {
            return None;
        }
        if !self.allowed(fl, prev_line, cwd) {
            return None;
        }
        Some(Guess {
            command: fl.to_string(),
            confidence: confidence as f32,
            why: "you did this before",
        })
    }

    fn best_fresh(&self, cwd: &str, now: i64) -> Option<Guess> {
        let occs = self.fresh.get(cwd)?;
        let mut weights: HashMap<&str, f64> = HashMap::new();
        let mut counts: HashMap<&str, u32> = HashMap::new();
        let mut total_weight = 0.0_f64;

        for occ in occs {
            let age_days = (now - occ.t).max(0) as f64 / 86400.0;
            let decay = 0.5_f64.powf(age_days / HALF_LIFE_DAYS);
            let ok_factor = if occ.ok { 1.0 } else { 0.3 };
            let w = decay * ok_factor;
            *weights.entry(occ.line.as_str()).or_insert(0.0) += w;
            *counts.entry(occ.line.as_str()).or_insert(0) += 1;
            total_weight += decay;
        }

        if weights.is_empty() {
            return None;
        }

        let mut best: Option<(&str, f64, u32)> = None;
        for (line, w) in &weights {
            let c = counts[line];
            if c < MIN_COUNT {
                continue;
            }
            if best.map_or(true, |(_, bw, _)| *w > bw) {
                best = Some((line, *w, c));
            }
        }

        let (line, w, _c) = best?;
        let confidence = w / (total_weight + 2.0);
        if confidence < MIN_CONFIDENCE {
            return None;
        }
        if !self.allowed(line, "", cwd) {
            return None;
        }
        Some(Guess {
            command: line.to_string(),
            confidence: confidence as f32,
            why: "fresh start",
        })
    }

    fn allowed(&self, cmd: &str, prev_line: &str, _cwd: &str) -> bool {
        if cmd.is_empty() {
            return false;
        }
        if cmd.chars().count() > 200 {
            return false;
        }
        if cmd.chars().any(|c| c.is_control()) {
            return false;
        }
        if is_secret_line(cmd) {
            return false;
        }
        if cmd.contains('*') {
            return false;
        }
        let trimmed = cmd.trim();
        if trimmed == "exit" || trimmed == "logout" || trimmed == "clear" {
            return false;
        }
        if trimmed == "cd" {
            return false;
        }
        if matches!(trimmed, "ls" | "ll" | "la" | "pwd" | "clear" | "history") {
            return false;
        }
        if cmd == prev_line {
            return false;
        }
        true
    }

    fn habit(&self, last: &Seen, _cwd: &str) -> Option<Guess> {
        let line = last.line.trim();
        if line.is_empty() {
            return None;
        }
        let cmd = habit_command(line)?;
        if cmd.is_empty() {
            return None;
        }
        if !self.allowed(&cmd, &last.line, _cwd) {
            return None;
        }
        Some(Guess {
            command: cmd,
            confidence: 0.5,
            why: "habit",
        })
    }
}

/// The shape of a command for matching: commit messages, quoted text, hashes
/// (7+ hex), numbers with 4+ digits and dates become `*`.
pub fn shape(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let bytes = line.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        // Quoted text: "..." or '...'
        if b == b'"' || b == b'\'' {
            let quote = b;
            out.push(quote as char);
            i += 1;
            while i < bytes.len() && bytes[i] != quote {
                i += 1;
            }
            if i < bytes.len() {
                out.push('*');
                out.push(quote as char);
                i += 1;
            } else {
                out.push('*');
            }
            continue;
        }
        // Date: YYYY-MM-DD (checked before digit runs)
        if b.is_ascii_digit() && i + 10 <= bytes.len() {
            // Bytes, not text: ten bytes from here can end inside a Tamil letter or an emoji.
            let s = &bytes[i..i + 10];
            if s[4] == b'-' && s[7] == b'-' {
                let all_digits = s[0..4].iter().all(|c| c.is_ascii_digit())
                    && s[5..7].iter().all(|c| c.is_ascii_digit())
                    && s[8..10].iter().all(|c| c.is_ascii_digit());
                if all_digits {
                    out.push('*');
                    i += 10;
                    continue;
                }
            }
        }
        // Hex run: 7+ hex chars with a letter, or 4+ digits
        if b.is_ascii_hexdigit() {
            let start = i;
            let mut has_letter = false;
            while i < bytes.len() && bytes[i].is_ascii_hexdigit() {
                if bytes[i].is_ascii_alphabetic() {
                    has_letter = true;
                }
                i += 1;
            }
            let len = i - start;
            if (has_letter && len >= 7) || (!has_letter && len >= 4) {
                out.push('*');
            } else {
                out.push_str(&line[start..i]);
            }
            continue;
        }
        out.push(b as char);
        i += 1;
    }
    out
}

fn habit_command(line: &str) -> Option<String> {
    let parts: Vec<&str> = line.split_whitespace().collect();
    if parts.is_empty() {
        return None;
    }
    match parts[0] {
        "git" => {
            if parts.len() < 2 {
                return None;
            }
            match parts[1] {
                "add" => Some("git commit -m \"".to_string()),
                "commit" => Some("git push".to_string()),
                "clone" => {
                    if parts.len() >= 3 {
                        let url = parts[2];
                        let name = url.rsplit('/').next().unwrap_or(url);
                        let name = name.strip_suffix(".git").unwrap_or(name);
                        if !name.is_empty() {
                            return Some(format!("cd {}", name));
                        }
                    }
                    None
                }
                "checkout" => {
                    if parts.len() >= 4 && parts[2] == "-b" {
                        return None;
                    }
                    None
                }
                "switch" => {
                    if parts.len() >= 4 && parts[2] == "-c" {
                        return None;
                    }
                    None
                }
                "stash" => Some("git pull".to_string()),
                "pull" => None,
                _ => None,
            }
        }
        "mkdir" => {
            let mut idx = 1;
            if parts.len() > 1 && parts[1] == "-p" {
                idx = 2;
            }
            if parts.len() == idx + 1 {
                Some(format!("cd {}", parts[idx]))
            } else {
                None
            }
        }
        "python3" => {
            if parts.len() >= 4 && parts[1] == "-m" && parts[2] == "venv" {
                Some(format!("source {}/bin/activate", parts[3]))
            } else {
                None
            }
        }
        "npm" => {
            if parts.len() >= 2 && parts[1] == "init" {
                Some("npm install".to_string())
            } else {
                None
            }
        }
        "cargo" => {
            if parts.len() >= 3 && parts[1] == "new" {
                Some(format!("cd {}", parts[2]))
            } else {
                None
            }
        }
        "brew" => {
            if parts.len() >= 2 && parts[1] == "update" {
                Some("brew upgrade".to_string())
            } else {
                None
            }
        }
        "sudo" => {
            if parts.len() >= 3 && parts[1] == "apt" && parts[2] == "update" {
                Some("sudo apt upgrade".to_string())
            } else {
                None
            }
        }
        "ssh-keygen" => None,
        "tar" => None,
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(line: &str, cwd: &str, t: i64, ok: bool) -> Seen {
        Seen {
            line: line.to_string(),
            cwd: cwd.to_string(),
            t,
            ok,
        }
    }

    #[test]
    fn shape_examples() {
        assert_eq!(shape("git commit -m \"fix a\""), shape("git commit -m \"fix b\""));
        assert_eq!(shape("echo 'hello world'"), "echo '*'");
        assert_eq!(shape("git log abc1234"), "git log *");
        assert_eq!(shape("echo 123"), "echo 123");
        assert_eq!(shape("echo 1234"), "echo *");
        assert_eq!(shape("date 2024-01-01"), "date *");
    }

    #[test]
    fn learned_pair_wins_over_habit() {
        let mut o = Oracle::new();
        let a = seen("git add .", "/p", 1000, true);
        let b = seen("git commit -m \"x\"", "/p", 1010, true);
        o.learn(1, &a);
        o.learn(1, &b);
        o.learn(1, &a);
        o.learn(1, &b);
        let g = o.next(Some(&a), "/p", 1020).unwrap();
        assert_eq!(g.command, "git commit -m \"x\"");
        assert!(g.confidence >= 0.45);
    }

    #[test]
    fn one_time_not_enough() {
        let mut o = Oracle::new();
        let a = seen("git add .", "/p", 1000, true);
        let b = seen("git commit -m \"x\"", "/p", 1010, true);
        o.learn(1, &a);
        o.learn(1, &b);
        let g = o.next(Some(&a), "/p", 1020);
        // Falls back to habit because raw count < 2.
        assert_eq!(g.unwrap().command, "git commit -m \"");
    }

    #[test]
    fn same_cwd_wins() {
        let mut o = Oracle::new();
        let a = seen("make", "/p", 1000, true);
        let b1 = seen("make test", "/other", 1010, true);
        let b2 = seen("make test", "/p", 1020, true);
        o.learn(1, &a);
        o.learn(1, &b1);
        o.learn(1, &a);
        o.learn(1, &b2);
        let g = o.next(Some(&a), "/p", 1030).unwrap();
        assert_eq!(g.command, "make test");
    }

    #[test]
    fn old_habits_fade() {
        let mut o = Oracle::new();
        let a = seen("make", "/p", 1000, true);
        let b = seen("make test", "/p", 1010, true);
        o.learn(1, &a);
        o.learn(1, &b);
        o.learn(1, &a);
        o.learn(1, &b);
        let g = o.next(Some(&a), "/p", 1000 + 60 * 86400).unwrap();
        assert!(g.confidence < 0.45);
    }

    #[test]
    fn failed_followers_count_less() {
        let mut o = Oracle::new();
        let a = seen("make", "/p", 1000, true);
        let b_ok = seen("make test", "/p", 1010, true);
        let b_fail = seen("make test", "/p", 1020, false);
        o.learn(1, &a);
        o.learn(1, &b_ok);
        o.learn(1, &a);
        o.learn(1, &b_fail);
        let g = o.next(Some(&a), "/p", 1030).unwrap();
        assert!(g.confidence < 0.45);
    }

    #[test]
    fn gap_breaks_pair() {
        let mut o = Oracle::new();
        let a = seen("make", "/p", 1000, true);
        let b = seen("make test", "/p", 1000 + 31 * 60, true);
        o.learn(1, &a);
        o.learn(1, &b);
        let g = o.next(Some(&a), "/p", 1000 + 32 * 60);
        assert!(g.is_none());
    }

    #[test]
    fn panes_do_not_mix() {
        let mut o = Oracle::new();
        let a = seen("make", "/p", 1000, true);
        let b = seen("make test", "/p", 1010, true);
        o.learn(1, &a);
        o.learn(2, &b);
        let g = o.next(Some(&a), "/p", 1020);
        assert!(g.is_none());
    }

    #[test]
    fn fresh_shell() {
        let mut o = Oracle::new();
        let a = seen("make", "/p", 1000, true);
        let b = seen("make", "/p", 1000 + 31 * 60, true);
        o.learn(1, &a);
        o.learn(1, &b);
        let g = o.next(None, "/p", 1000 + 32 * 60).unwrap();
        assert_eq!(g.command, "make");
    }

    #[test]
    fn never_ls_alone() {
        let mut o = Oracle::new();
        let a = seen("make", "/p", 1000, true);
        let b = seen("ls", "/p", 1010, true);
        o.learn(1, &a);
        o.learn(1, &b);
        o.learn(1, &a);
        o.learn(1, &b);
        let g = o.next(Some(&a), "/p", 1020);
        assert!(g.is_none() || g.unwrap().command != "ls");
    }

    #[test]
    fn never_same_as_last_even_after_three() {
        let mut o = Oracle::new();
        let a = seen("make", "/p", 1000, true);
        o.learn(1, &a);
        o.learn(1, &a);
        o.learn(1, &a);
        o.learn(1, &a);
        let g = o.next(Some(&a), "/p", 1010);
        assert!(g.is_none() || g.unwrap().command != "make");
    }

    #[test]
    fn habit_git_add() {
        let o = Oracle::new();
        let a = seen("git add .", "/p", 1000, true);
        let g = o.next(Some(&a), "/p", 1010).unwrap();
        assert_eq!(g.command, "git commit -m \"");
        assert_eq!(g.confidence, 0.5);
    }

    #[test]
    fn habit_git_commit() {
        let o = Oracle::new();
        let a = seen("git commit -m \"x\"", "/p", 1000, true);
        let g = o.next(Some(&a), "/p", 1010).unwrap();
        assert_eq!(g.command, "git push");
    }

    #[test]
    fn habit_git_clone() {
        let o = Oracle::new();
        let a = seen("git clone https://x/y/repo.git", "/p", 1000, true);
        let g = o.next(Some(&a), "/p", 1010).unwrap();
        assert_eq!(g.command, "cd repo");
    }

    #[test]
    fn habit_mkdir() {
        let o = Oracle::new();
        let a = seen("mkdir foo", "/p", 1000, true);
        let g = o.next(Some(&a), "/p", 1010).unwrap();
        assert_eq!(g.command, "cd foo");
        let b = seen("mkdir -p bar", "/p", 1000, true);
        let g2 = o.next(Some(&b), "/p", 1010).unwrap();
        assert_eq!(g2.command, "cd bar");
    }

    #[test]
    fn habit_venv() {
        let o = Oracle::new();
        let a = seen("python3 -m venv env", "/p", 1000, true);
        let g = o.next(Some(&a), "/p", 1010).unwrap();
        assert_eq!(g.command, "source env/bin/activate");
    }

    #[test]
    fn habit_stash_pull() {
        let o = Oracle::new();
        let a = seen("git stash", "/p", 1000, true);
        let g = o.next(Some(&a), "/p", 1010).unwrap();
        assert_eq!(g.command, "git pull");
    }

    #[test]
    fn habit_npm_init() {
        let o = Oracle::new();
        let a = seen("npm init -y", "/p", 1000, true);
        let g = o.next(Some(&a), "/p", 1010).unwrap();
        assert_eq!(g.command, "npm install");
    }

    #[test]
    fn habit_cargo_new() {
        let o = Oracle::new();
        let a = seen("cargo new proj", "/p", 1000, true);
        let g = o.next(Some(&a), "/p", 1010).unwrap();
        assert_eq!(g.command, "cd proj");
    }

    #[test]
    fn habit_brew_update() {
        let o = Oracle::new();
        let a = seen("brew update", "/p", 1000, true);
        let g = o.next(Some(&a), "/p", 1010).unwrap();
        assert_eq!(g.command, "brew upgrade");
    }

    #[test]
    fn habit_apt_update() {
        let o = Oracle::new();
        let a = seen("sudo apt update", "/p", 1000, true);
        let g = o.next(Some(&a), "/p", 1010).unwrap();
        assert_eq!(g.command, "sudo apt upgrade");
    }

    #[test]
    fn never_exit_logout_clear() {
        let mut o = Oracle::new();
        for cmd in ["exit", "logout", "clear"] {
            let a = seen("ls", "/p", 1000, true);
            let b = seen(cmd, "/p", 1010, true);
            o.learn(1, &a);
            o.learn(1, &b);
            o.learn(1, &a);
            o.learn(1, &b);
            let g = o.next(Some(&a), "/p", 1020);
            assert!(g.is_none() || g.unwrap().command != cmd);
        }
    }

    #[test]
    fn never_cd_no_arg() {
        let mut o = Oracle::new();
        let a = seen("ls", "/p", 1000, true);
        let b = seen("cd", "/p", 1010, true);
        o.learn(1, &a);
        o.learn(1, &b);
        o.learn(1, &a);
        o.learn(1, &b);
        let g = o.next(Some(&a), "/p", 1020);
        assert!(g.is_none() || g.unwrap().command != "cd");
    }

    #[test]
    fn never_secret() {
        let mut o = Oracle::new();
        let a = seen("ls", "/p", 1000, true);
        let b = seen("export TOKEN=abc", "/p", 1010, true);
        o.learn(1, &a);
        o.learn(1, &b);
        o.learn(1, &a);
        o.learn(1, &b);
        let g = o.next(Some(&a), "/p", 1020);
        assert!(g.is_none() || g.unwrap().command != "export TOKEN=abc");
    }

    #[test]
    fn never_same_as_last_unless_3() {
        let mut o = Oracle::new();
        let a = seen("make", "/p", 1000, true);
        o.learn(1, &a);
        o.learn(1, &a);
        o.learn(1, &a);
        let g = o.next(Some(&a), "/p", 1010);
        assert!(g.is_none() || g.unwrap().command != "make");
    }

    #[test]
    fn never_control_char() {
        let mut o = Oracle::new();
        let a = seen("ls", "/p", 1000, true);
        let b = seen("echo \x07", "/p", 1010, true);
        o.learn(1, &a);
        o.learn(1, &b);
        o.learn(1, &a);
        o.learn(1, &b);
        let g = o.next(Some(&a), "/p", 1020);
        assert!(g.is_none() || g.unwrap().command != "echo \x07");
    }

    #[test]
    fn never_too_long() {
        let mut o = Oracle::new();
        let a = seen("ls", "/p", 1000, true);
        let long = format!("echo {}", "a".repeat(200));
        let b = seen(&long, "/p", 1010, true);
        o.learn(1, &a);
        o.learn(1, &b);
        o.learn(1, &a);
        o.learn(1, &b);
        let g = o.next(Some(&a), "/p", 1020);
        assert!(g.is_none() || g.unwrap().command != long);
    }

    #[test]
    fn never_star() {
        let mut o = Oracle::new();
        let a = seen("ls", "/p", 1000, true);
        let b = seen("cat *", "/p", 1010, true);
        o.learn(1, &a);
        o.learn(1, &b);
        o.learn(1, &a);
        o.learn(1, &b);
        let g = o.next(Some(&a), "/p", 1020);
        assert!(g.is_none() || g.unwrap().command != "cat *");
    }

    #[test]
    fn len_counts_pairs() {
        let mut o = Oracle::new();
        let a = seen("a", "/p", 1000, true);
        let b = seen("b", "/p", 1010, true);
        o.learn(1, &a);
        o.learn(1, &b);
        assert_eq!(o.len(), 1);
    }

    #[test]
    fn a_number_before_a_letter_of_any_script() {
        for l in ["head -5 கோலம்.txt", "cat 2024-வரவு.txt", "vim 3章-まとめ.md", "cd ~/2026/தமிழ்"] {
            assert!(!shape(l).is_empty());
        }
        assert_eq!(shape("log 2024-05-01 x"), "log * x");
    }
}
