//! Command log: what ran, how it went, where it is on the screen (pure module).
//!
//! No GTK, no clock (times come in as arguments), file access only in
//! `DayStore::load`, `DayStore::add` and `DayStore::compact`.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde_json::Value;

#[allow(dead_code)] // used by tests; wired into the window in a later change
const MAX_RECS: usize = 2000;
#[allow(dead_code)] // used by tests; wired into the window in a later change
const MAX_PROMPTS: usize = 2000;
#[allow(dead_code)] // used by tests; wired into the window in a later change
const MAX_DAY_LINES: usize = 20_000;
#[allow(dead_code)] // used by tests; wired into the window in a later change
const MAX_LINE_CHARS: usize = 2000;

#[allow(dead_code)] // used by tests; wired into the window in a later change
#[derive(Debug, Clone, PartialEq)]
pub struct Rec {
    pub n: u64,
    pub line: String,
    pub cwd: Option<String>,
    pub started: i64,
    pub ms: i64,
    pub exit: Option<i32>,
    pub prompt_row: Option<i64>,
    pub end_row: Option<i64>,
    pub far: Option<String>,
}

/// Number of a far record: tag in the high bits, n in the low 32 bits.
#[allow(dead_code)] // used by tests; wired into the window in a later change
pub fn far_n(tag: u32, n: u64) -> u64 {
    ((tag as u64 + 1) << 32) | (n & 0xffff_ffff)
}

#[allow(dead_code)] // used by tests; wired into the window in a later change
pub struct Log {
    recs: Vec<Rec>,
    prompt_rows: Vec<i64>,
    last_prompt_row: Option<i64>,
    active: bool,
    last_n: Option<u64>,
    far_at_prompt: bool,
    prompt_known: bool,
}

#[allow(dead_code)] // used by tests; wired into the window in a later change
impl Log {
    pub fn new() -> Self {
        Log {
            recs: Vec::new(),
            prompt_rows: Vec::new(),
            last_prompt_row: None,
            active: false,
            last_n: None,
            far_at_prompt: false,
            prompt_known: false,
        }
    }

    fn push_rec(&mut self, rec: Rec) {
        if self.recs.len() >= MAX_RECS {
            let drop = self.recs.len() - MAX_RECS + 1;
            self.recs.drain(0..drop);
        }
        self.recs.push(rec);
    }

    fn push_prompt_row(&mut self, row: i64) {
        if self.prompt_rows.last() == Some(&row) {
            return;
        }
        if let Err(pos) = self.prompt_rows.binary_search(&row) {
            self.prompt_rows.insert(pos, row);
            if self.prompt_rows.len() > MAX_PROMPTS {
                let drop = self.prompt_rows.len() - MAX_PROMPTS;
                self.prompt_rows.drain(0..drop);
            }
        }
    }

    fn effective_line(line: &str, typed: Option<&str>) -> String {
        if !line.is_empty() {
            return line.to_string();
        }
        match typed {
            Some(t) if !t.starts_with(' ') => t.to_string(),
            _ => String::new(),
        }
    }

    /// A prompt shows at this absolute row.
    pub fn on_prompt(&mut self, row: i64) {
        self.active = true;
        self.far_at_prompt = false;
        self.prompt_known = true;
        if let Some(last) = self.recs.last_mut() {
            if last.prompt_row.is_some() && last.end_row.is_none() {
                last.end_row = Some(row);
            }
        }
        self.push_prompt_row(row);
        self.last_prompt_row = Some(row);
    }

    /// A shell came from another window and waits at its prompt.
    pub fn adopted_at_prompt(&mut self, row: i64) {
        self.prompt_known = true;
        self.last_prompt_row = Some(row);
        if let Err(pos) = self.prompt_rows.binary_search(&row) {
            self.prompt_rows.insert(pos, row);
            if self.prompt_rows.len() > MAX_PROMPTS {
                let drop = self.prompt_rows.len() - MAX_PROMPTS;
                self.prompt_rows.drain(0..drop);
            }
        }
    }

    /// A far shell shows a prompt at this absolute row.
    pub fn on_far_prompt(&mut self, row: i64) {
        self.on_prompt(row);
        self.far_at_prompt = true;
    }

    /// A prompt is there: no command runs, or a far shell waits at its prompt.
    pub fn at_prompt(&self) -> bool {
        self.running().is_none() || self.far_at_prompt
    }

    /// A command starts. Its prompt row = the row of the last prompt.
    pub fn on_pre(&mut self, n: u64, line: &str, typed: Option<&str>, cwd: Option<&str>, now: i64) {
        self.active = true;
        self.far_at_prompt = false;
        let eff = Self::effective_line(line, typed);
        let rec = Rec {
            n,
            line: eff,
            cwd: cwd.map(|s| s.to_string()),
            started: now,
            ms: -1,
            exit: None,
            prompt_row: self.last_prompt_row,
            end_row: None,
            far: None,
        };
        self.push_rec(rec);
        self.prompt_known = false;
    }

    /// A far command starts. Its number is far_n(tag, n).
    pub fn on_far_pre(
        &mut self,
        tag: u32,
        n: u64,
        line: &str,
        host: &str,
        folder: Option<&str>,
        now: i64,
    ) {
        self.active = true;
        self.far_at_prompt = false;
        let num = far_n(tag, n);
        // A new shell with the same tag: move the old record out of the way.
        for r in self.recs.iter_mut() {
            if r.n == num {
                r.n = num | (1 << 63);
                if r.exit.is_none() {
                    r.exit = Some(-1);
                }
            }
        }
        let rec = Rec {
            n: num,
            line: line.to_string(),
            cwd: folder.map(|s| s.to_string()),
            started: now,
            ms: -1,
            exit: None,
            prompt_row: self.last_prompt_row,
            end_row: None,
            far: Some(host.to_string()),
        };
        self.push_rec(rec);
        self.prompt_known = false;
    }

    /// A command ended. Creates the record when no pre came (same n missing).
    /// end_row is set by the NEXT on_prompt.
    pub fn on_post(
        &mut self,
        n: u64,
        exit: i32,
        ms: i64,
        line: &str,
        typed: Option<&str>,
        cwd: Option<&str>,
        now: i64,
    ) -> Option<Rec> {
        self.active = true;

        // Any earlier command that never ended is finished unknown.
        for r in self.recs.iter_mut() {
            if r.exit.is_none() && (r.n < n || r.far.is_some()) {
                r.exit = Some(-1);
            }
        }

        let eff = Self::effective_line(line, typed);

        if let Some(pos) = self.recs.iter().position(|r| r.n == n) {
            if self.recs[pos].exit.is_some() {
                return None;
            }
            let r = &mut self.recs[pos];
            r.exit = Some(exit);
            r.ms = ms;
            if r.line.is_empty() && !eff.is_empty() {
                r.line = eff;
            }
            if r.cwd.is_none() {
                if let Some(c) = cwd {
                    r.cwd = Some(c.to_string());
                }
            }
            self.last_n = Some(n);
            self.prompt_known = false;
            return Some(r.clone());
        }

        let prompt_row = if self.prompt_known {
            self.last_prompt_row
        } else {
            None
        };
        let rec = Rec {
            n,
            line: eff,
            cwd: cwd.map(|s| s.to_string()),
            started: now,
            ms,
            exit: Some(exit),
            prompt_row,
            end_row: None,
            far: None,
        };
        self.push_rec(rec.clone());
        self.last_n = Some(n);
        self.prompt_known = false;
        Some(rec)
    }

    /// A far command ended. Only records of the same tag with a lower number,
    /// and every unfinished record after this one in the list, become exit -1.
    pub fn on_far_post(
        &mut self,
        tag: u32,
        n: u64,
        exit: i32,
        ms: i64,
        line: &str,
        host: &str,
        folder: Option<&str>,
        now: i64,
    ) -> Option<Rec> {
        self.active = true;
        self.far_at_prompt = false;
        let num = far_n(tag, n);

        // Earlier far commands of the same tag that never ended.
        for r in self.recs.iter_mut() {
            if r.exit.is_none() && r.far.is_some() && r.n < num && (r.n >> 32) == (num >> 32) {
                r.exit = Some(-1);
            }
        }

        if let Some(pos) = self.recs.iter().position(|r| r.n == num) {
            if self.recs[pos].exit.is_some() {
                return None;
            }
            let done = {
                let r = &mut self.recs[pos];
                r.exit = Some(exit);
                r.ms = ms;
                if r.line.is_empty() && !line.is_empty() {
                    r.line = line.to_string();
                }
                if r.cwd.is_none() {
                    if let Some(c) = folder {
                        r.cwd = Some(c.to_string());
                    }
                }
                r.clone()
            };
            self.last_n = Some(num);
            // Every unfinished record after this one in the list.
            for r in self.recs.iter_mut().skip(pos + 1) {
                if r.exit.is_none() {
                    r.exit = Some(-1);
                }
            }
            self.prompt_known = false;
            return Some(done);
        }

        let prompt_row = if self.prompt_known {
            self.last_prompt_row
        } else {
            None
        };
        let rec = Rec {
            n: num,
            line: line.to_string(),
            cwd: folder.map(|s| s.to_string()),
            started: now,
            ms,
            exit: Some(exit),
            prompt_row,
            end_row: None,
            far: Some(host.to_string()),
        };
        self.push_rec(rec.clone());
        self.last_n = Some(num);
        self.prompt_known = false;
        Some(rec)
    }

    /// Last finished record.
    pub fn last(&self) -> Option<&Rec> {
        if let Some(n) = self.last_n {
            if let Some(r) = self.recs.iter().find(|r| r.n == n) {
                return Some(r);
            }
        }
        self.recs.iter().rev().find(|r| r.exit.is_some())
    }

    /// Last running record.
    pub fn running(&self) -> Option<&Rec> {
        self.recs.iter().rev().find(|r| r.exit.is_none())
    }

    pub fn recs(&self) -> &[Rec] {
        &self.recs
    }

    pub fn prompt_rows_len(&self) -> usize {
        self.prompt_rows.len()
    }

    /// At least one event came: the shell has the hooks.
    pub fn active(&self) -> bool {
        self.active
    }

    /// Prompt row before `from` (strictly).
    pub fn prev_prompt(&self, from: i64) -> Option<i64> {
        let mut best: Option<i64> = None;
        for &r in &self.prompt_rows {
            if r < from {
                best = Some(r);
            } else {
                break;
            }
        }
        best
    }

    /// Prompt row after `from` (strictly).
    pub fn next_prompt(&self, from: i64) -> Option<i64> {
        for &r in &self.prompt_rows {
            if r > from {
                return Some(r);
            }
        }
        None
    }

    /// First and last row (inclusive) of the OUTPUT of record n.
    pub fn output_rows(&self, n: u64, cols: i64, prompt_cols: i64) -> Option<(i64, i64)> {
        if cols <= 0 {
            return None;
        }
        let rec = self.recs.iter().find(|r| r.n == n)?;
        let prompt_row = rec.prompt_row?;
        let end_row = rec.end_row?;
        let pcols = if prompt_cols < 0 { 0 } else { prompt_cols };
        let mut cmd_rows: i64 = 0;
        for (i, l) in rec.line.split('\n').enumerate() {
            let chars = l.chars().count() as i64;
            let cells = if i == 0 { pcols + chars } else { chars + 2 };
            let rows = ((cells + cols - 1) / cols).max(1);
            cmd_rows += rows;
        }
        let start = prompt_row + cmd_rows;
        let end = end_row - 1;
        if end < start {
            return None;
        }
        Some((start, end))
    }

    /// Rows changed (terminal resized, or cleared): forget all rows, keep the records.
    pub fn forget_rows(&mut self) {
        for r in self.recs.iter_mut() {
            r.prompt_row = None;
            r.end_row = None;
        }
        self.prompt_rows.clear();
        self.last_prompt_row = None;
    }

    /// After the text was wrapped anew: find the prompt rows again. `rows` = (row, text), oldest first.
    /// A command stands at the end of its prompt row, after a space. Newest first, each above the one before.
    pub fn find_rows(&mut self, rows: &[(i64, String)]) {
        let mut below = rows.len();
        let mut found = Vec::new();
        for r in self.recs.iter_mut().rev() {
            let line = r.line.lines().next().unwrap_or("").trim();
            if line.is_empty() {
                continue;
            }
            let long: String = line.chars().take(24).collect();
            let hit = rows[..below].iter().rposition(|(_, t)| {
                let t = t.trim_end();
                let whole = t.strip_suffix(line).is_some_and(|p| p.ends_with(char::is_whitespace));
                whole || (line.chars().count() > 24 && t.contains(&format!(" {}", long)))
            });
            if let Some(i) = hit {
                r.prompt_row = Some(rows[i].0);
                found.push(rows[i].0);
                below = i;
            }
        }
        for p in found {
            if !self.prompt_rows.contains(&p) {
                self.prompt_rows.push(p);
            }
        }
        self.prompt_rows.sort_unstable();
    }

    /// Set the row of the current prompt (the last prompt without a command
    /// after it). Does nothing while a command runs.
    pub fn set_prompt_row(&mut self, row: i64) {
        if !self.prompt_known || !self.at_prompt() {
            return;
        }
        let current = match self.last_prompt_row {
            Some(p) => {
                let used = self.recs.iter().any(|r| r.prompt_row == Some(p));
                if used { None } else { Some(p) }
            }
            None => None,
        };
        if let Some(old) = current {
            if old != row {
                self.prompt_rows.retain(|&r| r != old);
                if let Some(last) = self.recs.last_mut() {
                    if last.exit.is_some() && last.end_row == Some(old) {
                        last.end_row = Some(row);
                    }
                }
            }
        }
        if let Err(pos) = self.prompt_rows.binary_search(&row) {
            self.prompt_rows.insert(pos, row);
            if self.prompt_rows.len() > MAX_PROMPTS {
                let drop = self.prompt_rows.len() - MAX_PROMPTS;
                self.prompt_rows.drain(0..drop);
            }
        }
        self.last_prompt_row = Some(row);
    }

    /// Rows above `first` are gone from the scrollback.
    pub fn trim_rows(&mut self, first: i64) {
        for r in self.recs.iter_mut() {
            if let Some(p) = r.prompt_row {
                if p < first {
                    r.prompt_row = None;
                }
            }
            if let Some(e) = r.end_row {
                if e < first {
                    r.end_row = None;
                }
            }
        }
        self.prompt_rows.retain(|&r| r >= first);
        if let Some(p) = self.last_prompt_row {
            if p < first {
                self.last_prompt_row = None;
            }
        }
    }

    /// One entry per record with a badge: (prompt_row, text, kind).
    /// kind 0 = ok, 1 = failed, 2 = stopped by the user.
    pub fn badges(&self, min_ms: i64) -> Vec<(i64, String, u8)> {
        let mut out = Vec::new();
        for r in &self.recs {
            let row = match r.prompt_row {
                Some(p) => p,
                None => continue,
            };
            let code = match r.exit {
                Some(c) => c,
                None => continue,
            };
            if code == -1 {
                continue;
            }
            let (text, kind) = if code == 130 || code == 143 {
                let t = if r.ms < 0 {
                    "stopped".to_string()
                } else {
                    format!("stopped \u{00b7} {}", dur(r.ms))
                };
                (t, 2u8)
            } else if code == 127 {
                ("not found".to_string(), 1u8)
            } else if code != 0 {
                let t = if r.ms < 0 {
                    format!("exit {}", code)
                } else {
                    format!("exit {} \u{00b7} {}", code, dur(r.ms))
                };
                (t, 1u8)
            } else {
                if r.ms < 0 || r.ms < min_ms {
                    continue;
                }
                (dur(r.ms), 0u8)
            };
            out.push((row, text, kind));
        }
        out
    }
}

/// "0.4 s", "12 s", "2 min 05 s", "1 h 03 min"; under 100 ms "87 ms"; -1 => "".
#[allow(dead_code)] // used by tests; wired into the window in a later change
pub fn dur(ms: i64) -> String {
    if ms < 0 {
        return String::new();
    }
    if ms < 100 {
        return format!("{} ms", ms);
    }
    if ms < 10_000 {
        return format!("{:.1} s", ms as f64 / 1000.0);
    }
    if ms < 60_000 {
        return format!("{} s", ms / 1000);
    }
    if ms < 3_600_000 {
        let m = ms / 60_000;
        let s = (ms % 60_000) / 1000;
        return format!("{} min {:02} s", m, s);
    }
    let h = ms / 3_600_000;
    let m = (ms % 3_600_000) / 60_000;
    format!("{} h {:02} min", h, m)
}

#[allow(dead_code)] // used by tests; wired into the window in a later change
#[derive(Debug, Clone, PartialEq)]
pub struct Star {
    pub t: i64,
    pub ms: i64,
    pub exit: i32,
    pub line: String,
    pub cwd: String,
}

#[allow(dead_code)] // used by tests; wired into the window in a later change
pub struct DayStore {
    path: PathBuf,
    keep_days: u32,
    stars: Vec<Star>,
}

#[allow(dead_code)] // used by tests; wired into the window in a later change
impl DayStore {
    pub fn new(path: &Path, keep_days: u32) -> Self {
        DayStore {
            path: path.to_path_buf(),
            keep_days,
            stars: Vec::new(),
        }
    }

    /// Reads the file; drops lines older than keep_days or not valid; at most the newest 20,000.
    pub fn load(&mut self, now: i64) {
        self.stars.clear();
        let text = match fs::read_to_string(&self.path) {
            Ok(t) => t,
            Err(_) => return,
        };
        let cutoff = now - (self.keep_days as i64) * 86_400;
        let mut loaded: Vec<Star> = Vec::new();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let v: Value = match serde_json::from_str(line) {
                Ok(v) => v,
                Err(_) => continue,
            };
            let t = match v.get("t").and_then(|x| x.as_i64()) {
                Some(t) => t,
                None => continue,
            };
            let ms = match v.get("ms").and_then(|x| x.as_i64()) {
                Some(m) => m,
                None => continue,
            };
            let exit = match v.get("x").and_then(|x| x.as_i64()) {
                Some(x) => x as i32,
                None => continue,
            };
            let l = match v.get("l").and_then(|x| x.as_str()) {
                Some(s) => s.to_string(),
                None => continue,
            };
            let d = match v.get("d").and_then(|x| x.as_str()) {
                Some(s) => s.to_string(),
                None => continue,
            };
            if t < cutoff {
                continue;
            }
            loaded.push(Star {
                t,
                ms,
                exit,
                line: l,
                cwd: d,
            });
        }
        loaded.sort_by_key(|s| s.t);
        if loaded.len() > MAX_DAY_LINES {
            let drop = loaded.len() - MAX_DAY_LINES;
            loaded.drain(0..drop);
        }
        self.stars = loaded;
    }

    /// Appends one line to the file (create with mode 600) and to memory.
    pub fn add(&mut self, s: Star) -> bool {
        if s.line.is_empty()
            || s.line.starts_with(' ')
            || s.line.chars().count() > MAX_LINE_CHARS
            || crate::history::is_secret_line(&s.line)
        {
            return false;
        }
        let json = serde_json::json!({
            "t": s.t,
            "ms": s.ms,
            "x": s.exit,
            "l": s.line,
            "d": s.cwd,
        });
        let line = match serde_json::to_string(&json) {
            Ok(l) => l,
            Err(_) => return false,
        };
        let mut opts = OpenOptions::new();
        opts.create(true).append(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        if let Ok(mut f) = opts.open(&self.path) {
            let _ = writeln!(f, "{}", line);
        }
        self.stars.push(s);
        if self.stars.len() > MAX_DAY_LINES {
            let drop = self.stars.len() - MAX_DAY_LINES;
            self.stars.drain(0..drop);
        }
        true
    }

    pub fn all(&self) -> &[Star] {
        &self.stars
    }

    /// Stars with t in [from, to), oldest first.
    pub fn between(&self, from: i64, to: i64) -> Vec<&Star> {
        self.stars
            .iter()
            .filter(|s| s.t >= from && s.t < to)
            .collect()
    }

    /// Rewrite the file with what is in memory when it has more than 1.5 times that many lines.
    pub fn compact(&mut self) -> io::Result<()> {
        let text = match fs::read_to_string(&self.path) {
            Ok(t) => t,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e),
        };
        let file_lines = text.lines().count();
        let mem = self.stars.len();
        if (file_lines as f64) <= 1.5 * (mem as f64) {
            return Ok(());
        }
        let tmp = self.path.with_extension("tmp");
        let mut opts = OpenOptions::new();
        opts.create(true).write(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut f = opts.open(&tmp)?;
        for s in &self.stars {
            let json = serde_json::json!({
                "t": s.t,
                "ms": s.ms,
                "x": s.exit,
                "l": s.line,
                "d": s.cwd,
            });
            let line = serde_json::to_string(&json).map_err(|e| {
                io::Error::new(io::ErrorKind::Other, e.to_string())
            })?;
            writeln!(f, "{}", line)?;
        }
        f.flush()?;
        drop(f);
        fs::rename(&tmp, &self.path)?;
        Ok(())
    }
}

/// Start of the local day that holds `now`, for a fixed offset from UTC in seconds.
#[allow(dead_code)] // used by tests; wired into the window in a later change
pub fn day_start(now: i64, utc_offset: i64) -> i64 {
    let local = now + utc_offset;
    let day = local.div_euclid(86_400) * 86_400;
    day - utc_offset
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    fn tmpdir(name: &str) -> PathBuf {
        let mut p = std::env::temp_dir();
        p.push(format!("vaanam_cmdlog_test_{}_{}", name, std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn normal_run() {
        let mut log = Log::new();
        log.on_prompt(10);
        log.on_pre(1, "ls -la", None, Some("/tmp"), 1000);
        assert!(log.running().is_some());
        let r = log.on_post(1, 0, 120, "ls -la", None, Some("/tmp"), 1001).unwrap();
        assert_eq!(r.exit, Some(0));
        assert_eq!(r.ms, 120);
        assert_eq!(r.line, "ls -la");
        assert_eq!(r.prompt_row, Some(10));
        assert_eq!(r.far, None);
        assert!(log.running().is_none());
        assert_eq!(log.last().unwrap().n, 1);
        log.on_prompt(20);
        assert_eq!(log.recs()[0].end_row, Some(20));
    }

    #[test]
    fn empty_line_with_typed_text() {
        let mut log = Log::new();
        log.on_prompt(5);
        log.on_pre(1, "", Some("echo hi"), None, 100);
        let r = log.on_post(1, 0, 10, "", Some("echo hi"), None, 101).unwrap();
        assert_eq!(r.line, "echo hi");
    }

    #[test]
    fn private_line_stays_without_text() {
        let mut log = Log::new();
        log.on_prompt(5);
        log.on_pre(1, "", Some(" secret"), None, 100);
        let r = log.on_post(1, 0, 10, "", Some(" secret"), None, 101).unwrap();
        assert_eq!(r.line, "");
        let dir = tmpdir("private");
        let path = dir.join("day.jsonl");
        let mut store = DayStore::new(&path, 7);
        let s = Star { t: 100, ms: 10, exit: 0, line: r.line.clone(), cwd: "/tmp".into() };
        assert!(!store.add(s));
        assert!(store.all().is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn post_without_pre() {
        let mut log = Log::new();
        log.on_prompt(3);
        let r = log.on_post(7, 0, 50, "pwd", None, None, 200).unwrap();
        assert_eq!(r.n, 7);
        assert_eq!(r.line, "pwd");
        assert_eq!(r.exit, Some(0));
        assert_eq!(r.prompt_row, Some(3));
    }

    #[test]
    fn two_commands_in_one_chunk() {
        let mut log = Log::new();
        log.on_prompt(1);
        log.on_pre(4, "sleep 1", None, None, 100);
        log.on_prompt(2);
        let r5 = log.on_post(5, 0, 20, "echo done", None, None, 200).unwrap();
        assert_eq!(r5.n, 5);
        let r4 = log.recs().iter().find(|r| r.n == 4).unwrap();
        assert_eq!(r4.exit, Some(-1));
        assert!(log.badges(0).iter().all(|(_, _, k)| *k != 0 || true));
        // n=4 has no badge
        let b = log.badges(0);
        assert!(b.iter().all(|(row, _, _)| *row != 1));
    }

    #[test]
    fn output_rows_wrapped() {
        let mut log = Log::new();
        log.on_prompt(10);
        log.on_pre(1, "echo aaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", None, None, 100);
        log.on_post(1, 0, 10, "echo aaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", None, None, 101);
        log.on_prompt(14);
        // prompt_cols=2, chars=35, cols=20 => ceil(37/20)=2 rows, start=12, end=13
        let (a, b) = log.output_rows(1, 20, 2).unwrap();
        assert_eq!(a, 12);
        assert_eq!(b, 13);
    }

    #[test]
    fn output_rows_no_output() {
        let mut log = Log::new();
        log.on_prompt(10);
        log.on_pre(1, "true", None, None, 100);
        log.on_post(1, 0, 10, "true", None, None, 101);
        log.on_prompt(11);
        assert!(log.output_rows(1, 80, 2).is_none());
    }

    #[test]
    fn output_rows_single_row() {
        let mut log = Log::new();
        log.on_prompt(5);
        log.on_pre(1, "false-cmd", None, None, 100);
        log.on_post(1, 1, 10, "false-cmd", None, None, 101);
        log.on_prompt(7);
        assert_eq!(log.output_rows(1, 80, 2), Some((6, 6)));

        let mut log2 = Log::new();
        log2.on_prompt(5);
        log2.on_pre(1, "false-cmd", None, None, 100);
        log2.on_post(1, 1, 10, "false-cmd", None, None, 101);
        log2.on_prompt(6);
        assert_eq!(log2.output_rows(1, 80, 2), None);
    }

    #[test]
    fn jump_up_and_down() {
        let mut log = Log::new();
        log.on_prompt(5);
        log.on_prompt(15);
        log.on_prompt(25);
        assert_eq!(log.prev_prompt(20), Some(15));
        assert_eq!(log.next_prompt(20), Some(25));
        assert_eq!(log.prev_prompt(5), None);
        assert_eq!(log.next_prompt(25), None);
    }

    #[test]
    fn forget_and_trim() {
        let mut log = Log::new();
        log.on_prompt(10);
        log.on_pre(1, "ls", None, None, 100);
        log.on_post(1, 0, 10, "ls", None, None, 101);
        log.on_prompt(20);
        log.forget_rows();
        assert_eq!(log.recs()[0].prompt_row, None);
        assert_eq!(log.recs()[0].end_row, None);
        assert_eq!(log.prev_prompt(100), None);

        log.on_prompt(30);
        log.on_pre(2, "pwd", None, None, 200);
        log.on_post(2, 0, 10, "pwd", None, None, 201);
        log.on_prompt(40);
        log.trim_rows(25);
        assert_eq!(log.recs().last().unwrap().prompt_row, Some(30));
        assert_eq!(log.recs().last().unwrap().end_row, Some(40));
        assert_eq!(log.prev_prompt(40), Some(30));
    }

    #[test]
    fn all_badge_texts() {
        let mut log = Log::new();
        log.on_prompt(1);
        log.on_pre(1, "false", None, None, 100);
        log.on_post(1, 1, 400, "false", None, None, 101);
        log.on_prompt(2);
        log.on_pre(2, "sleep 3", None, None, 100);
        log.on_post(2, 130, 3000, "sleep 3", None, None, 101);
        log.on_prompt(3);
        log.on_pre(3, "nope", None, None, 100);
        log.on_post(3, 127, 10, "nope", None, None, 101);
        log.on_prompt(4);
        log.on_pre(4, "true", None, None, 100);
        log.on_post(4, 0, 125_000, "true", None, None, 101);
        log.on_prompt(5);
        log.on_pre(5, "true", None, None, 100);
        log.on_post(5, 0, 50, "true", None, None, 101);
        log.on_prompt(6);
        let b = log.badges(100);
        assert_eq!(b.len(), 4);
        assert_eq!(b[0], (1, "exit 1 \u{00b7} 0.4 s".to_string(), 1));
        assert_eq!(b[1], (2, "stopped \u{00b7} 3.0 s".to_string(), 2));
        assert_eq!(b[2], (3, "not found".to_string(), 1));
        assert_eq!(b[3], (4, "2 min 05 s".to_string(), 0));
    }

    #[test]
    fn dur_formats() {
        assert_eq!(dur(-1), "");
        assert_eq!(dur(87), "87 ms");
        assert_eq!(dur(400), "0.4 s");
        assert_eq!(dur(12_000), "12 s");
        assert_eq!(dur(125_000), "2 min 05 s");
        assert_eq!(dur(3_780_000), "1 h 03 min");
    }

    #[test]
    fn secret_lines_refused() {
        let dir = tmpdir("secret");
        let path = dir.join("day.jsonl");
        let mut store = DayStore::new(&path, 7);
        let s = Star { t: 1, ms: 1, exit: 0, line: "export TOKEN=abc".into(), cwd: "/".into() };
        assert!(!store.add(s));
        assert!(store.all().is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn load_add_compact() {
        let dir = tmpdir("compact");
        let path = dir.join("day.jsonl");
        let mut store = DayStore::new(&path, 7);
        let now = 1_700_000_000;
        for i in 0..5 {
            let s = Star { t: now + i, ms: 10, exit: 0, line: format!("cmd {}", i), cwd: "/tmp".into() };
            assert!(store.add(s));
        }
        assert_eq!(store.all().len(), 5);
        let mut store2 = DayStore::new(&path, 7);
        store2.load(now + 10);
        assert_eq!(store2.all().len(), 5);
        // add more to make file lines > 1.5 * memory? memory grows too, so compact won't trigger.
        // Force by loading with a shorter keep_days.
        let mut store3 = DayStore::new(&path, 0);
        store3.load(now + 10);
        assert_eq!(store3.all().len(), 0);
        store3.compact().unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn broken_line_in_file() {
        let dir = tmpdir("broken");
        let path = dir.join("day.jsonl");
        let now = 1_700_000_000;
        let good = serde_json::json!({"t": now, "ms": 10, "x": 0, "l": "ls", "d": "/tmp"}).to_string();
        fs::write(&path, format!("{}\nnot json\n{}\n", good, good)).unwrap();
        let mut store = DayStore::new(&path, 7);
        store.load(now + 10);
        assert_eq!(store.all().len(), 2);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn file_mode_600() {
        let dir = tmpdir("mode");
        let path = dir.join("day.jsonl");
        let mut store = DayStore::new(&path, 7);
        let s = Star { t: 1, ms: 1, exit: 0, line: "ls".into(), cwd: "/".into() };
        assert!(store.add(s));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let meta = fs::metadata(&path).unwrap();
            assert_eq!(meta.permissions().mode() & 0o777, 0o600);
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn day_start_negative_offsets() {
        // UTC-5: local midnight is 05:00 UTC.
        assert_eq!(day_start(0, -18_000), -68_400);
        // UTC+5:30: local midnight is 18:30 UTC previous day.
        assert_eq!(day_start(0, 19_800), -19_800);
        // UTC: midnight.
        assert_eq!(day_start(86_400 * 3 + 123, 0), 86_400 * 3);
    }

    #[test]
    fn set_prompt_row_after_forget() {
        let mut log = Log::new();
        log.on_prompt(10);
        log.on_pre(1, "ls", None, None, 100);
        log.on_post(1, 0, 10, "ls", None, None, 101);
        log.on_prompt(20);
        log.forget_rows();
        assert_eq!(log.recs()[0].prompt_row, None);
        assert_eq!(log.prev_prompt(100), None);
        log.set_prompt_row(30);
        assert_eq!(log.prev_prompt(100), Some(30));
        log.on_pre(2, "pwd", None, None, 200);
        log.on_post(2, 0, 10, "pwd", None, None, 201);
        log.on_prompt(40);
        let r = log.recs().iter().find(|r| r.n == 2).unwrap();
        assert_eq!(r.prompt_row, Some(30));
        assert_eq!(r.end_row, Some(40));
    }

    #[test]
    fn set_prompt_row_while_running_does_nothing() {
        let mut log = Log::new();
        log.on_prompt(10);
        log.on_pre(1, "sleep 1", None, None, 100);
        log.forget_rows();
        log.set_prompt_row(30);
        assert_eq!(log.prev_prompt(100), None);
        assert_eq!(log.recs()[0].prompt_row, None);
    }

    #[test]
    fn output_rows_multiline_command() {
        let mut log = Log::new();
        log.on_prompt(10);
        log.on_pre(1, "aaaaa\nbbbbb", None, None, 100);
        log.on_post(1, 0, 10, "aaaaa\nbbbbb", None, None, 101);
        log.on_prompt(14);
        // first line: 2 + 5 = 7 cells -> 1 row; second: 5 + 2 = 7 cells -> 1 row.
        assert_eq!(log.output_rows(1, 10, 2), Some((12, 13)));
    }

    #[test]
    fn between_filters() {
        let dir = tmpdir("between");
        let path = dir.join("day.jsonl");
        let mut store = DayStore::new(&path, 7);
        for i in 0..5 {
            let s = Star { t: i * 10, ms: 1, exit: 0, line: format!("c{}", i), cwd: "/".into() };
            store.add(s);
        }
        let v = store.between(10, 30);
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].t, 10);
        assert_eq!(v[1].t, 20);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn what_a_person_types_into_a_program_is_no_command() {
        // The hook sends an empty line for a repeated or hidden command. The password typed later must not take its place.
        let mut l = Log::new();
        l.on_pre(2, "", None, None, 1);
        let r = l.on_post(2, 0, 400, "", None, None, 2).expect("a record");
        assert_eq!(r.line, "");
    }

    #[test]
    fn far_events_in_the_same_log() {
        let mut l = Log::new();
        l.on_prompt(1);
        l.on_pre(3, "ssh prod1", None, None, 100);
        // far shell with tag 7
        l.on_far_pre(7, 1, "ls", "prod1", Some("/root"), 200);
        let r = l.on_far_post(7, 1, 0, 42, "ls", "prod1", Some("/root"), 201).unwrap();
        assert_eq!(r.exit, Some(0));
        assert_eq!(r.ms, 42);
        assert_eq!(r.far.as_deref(), Some("prod1"));
        assert_eq!(r.n, far_n(7, 1));
        // ssh is still running
        assert_eq!(l.running().unwrap().n, 3);
        // last() is the far one
        assert_eq!(l.last().unwrap().n, far_n(7, 1));
        // local post for ssh
        l.on_post(3, 0, 500, "ssh prod1", None, None, 600).unwrap();
        assert_eq!(l.last().unwrap().n, 3);
        assert!(l.running().is_none());
    }

    #[test]
    fn far_cut_off_by_ssh_end() {
        let mut l = Log::new();
        l.on_prompt(1);
        l.on_pre(3, "ssh prod1", None, None, 100);
        l.on_far_pre(7, 1, "sleep 100", "prod1", None, 200);
        l.on_post(3, 0, 500, "ssh prod1", None, None, 600).unwrap();
        let far = l.recs().iter().find(|r| r.n == far_n(7, 1)).unwrap();
        assert_eq!(far.exit, Some(-1));
    }

    #[test]
    fn far_same_tag_twice() {
        let mut l = Log::new();
        l.on_prompt(1);
        l.on_pre(3, "ssh prod1", None, None, 100);
        l.on_far_pre(7, 1, "ls", "prod1", None, 200);
        l.on_far_post(7, 1, 0, 10, "ls", "prod1", None, 201).unwrap();
        // new shell with the same tag
        l.on_far_pre(7, 1, "pwd", "prod1", None, 300);
        let old = l.recs().iter().find(|r| r.n == (far_n(7, 1) | (1 << 63))).unwrap();
        assert_eq!(old.exit, Some(0));
        let r = l.on_far_post(7, 1, 0, 20, "pwd", "prod1", None, 301).unwrap();
        assert_eq!(r.exit, Some(0));
        assert_eq!(r.ms, 20);
    }

    #[test]
    fn far_output_rows_and_prompt() {
        let mut l = Log::new();
        l.on_prompt(1);
        l.on_pre(3, "ssh prod1", None, None, 100);
        l.on_far_pre(7, 1, "ls", "prod1", None, 200);
        l.on_far_post(7, 1, 0, 10, "ls", "prod1", None, 201).unwrap();
        l.on_far_prompt(20);
        let (a, b) = l.output_rows(far_n(7, 1), 80, 2).unwrap();
        assert_eq!(a, 2);
        assert_eq!(b, 19);
        // set_prompt_row works at a far prompt
        l.set_prompt_row(25);
        assert_eq!(l.prev_prompt(30), Some(25));
    }

    #[test]
    fn nested_far_shell_other_tag() {
        let mut l = Log::new();
        l.on_prompt(1);
        l.on_pre(3, "ssh prod1", None, None, 100);
        l.on_far_pre(7, 1, "ssh prod2", "prod1", None, 200);
        l.on_far_pre(8, 1, "ls", "prod2", None, 300);
        l.on_far_post(8, 1, 0, 5, "ls", "prod2", None, 301).unwrap();
        l.on_far_post(7, 1, 0, 50, "ssh prod2", "prod1", None, 302).unwrap();
        assert_eq!(l.last().unwrap().n, far_n(7, 1));
        assert_eq!(l.running().unwrap().n, 3);
    }

    #[test]
    fn adopted_log_with_width_change_has_no_badge() {
        let mut l = Log::new();
        l.forget_rows();
        l.set_prompt_row(50);
        let r = l.on_post(7, 1, 10, "make all", None, None, 100).unwrap();
        assert_eq!(r.prompt_row, None);
        assert!(l.badges(0).is_empty());
    }

    #[test]
    fn adopted_log_finds_row_from_text() {
        let mut l = Log::new();
        l.forget_rows();
        l.set_prompt_row(50);
        let r = l.on_post(7, 1, 10, "make all", None, None, 100).unwrap();
        assert_eq!(r.prompt_row, None);
        let rows = vec![(40i64, "$ make all".to_string())];
        l.find_rows(&rows);
        let rec = l.recs().iter().find(|r| r.n == 7).unwrap();
        assert_eq!(rec.prompt_row, Some(40));
        assert_eq!(l.badges(0).len(), 1);
    }

    #[test]
    fn old_bash_without_pre_keeps_its_row() {
        let mut l = Log::new();
        l.on_prompt(5);
        let r = l.on_post(1, 0, 10, "ls", None, None, 100).unwrap();
        assert_eq!(r.prompt_row, Some(5));
    }

    #[test]
    fn adopted_at_prompt_then_pre_post() {
        let mut l = Log::new();
        l.adopted_at_prompt(30);
        l.on_pre(1, "ls", None, None, 100);
        let r = l.on_post(1, 0, 10, "ls", None, None, 101).unwrap();
        assert_eq!(r.prompt_row, Some(30));
    }

    #[test]
    fn set_prompt_row_moves_end_row() {
        let mut l = Log::new();
        l.on_prompt(10);
        l.on_pre(1, "ls", None, None, 100);
        l.on_post(1, 0, 10, "ls", None, None, 101);
        l.on_prompt(20);
        assert_eq!(l.recs()[0].end_row, Some(20));
        l.set_prompt_row(25);
        assert_eq!(l.recs()[0].end_row, Some(25));
    }

    #[test]
    fn prompt_rows_are_found_again_after_a_new_width() {
        let mut l = Log::new();
        for (n, line) in [(1, "ls"), (2, "echo a long line that wraps over two rows"), (3, "ls"), (4, "gone")] {
            l.on_pre(n, line, None, None, 1);
            l.on_post(n, 0, 5, line, None, None, 2);
        }
        l.forget_rows();
        let t = ["~ $ ls", "tools", "~ $ echo a long line that wr", "aps over two rows", "~ $ ls", "credentials", "~ $ "];
        let rows: Vec<(i64, String)> = t.iter().enumerate().map(|(i, s)| (i as i64 + 10, s.to_string())).collect();
        l.find_rows(&rows);
        assert_eq!(l.recs().iter().map(|r| r.prompt_row).collect::<Vec<_>>(), vec![Some(10), Some(12), Some(14), None]);
        assert_eq!(l.prev_prompt(14), Some(12));
    }
}
