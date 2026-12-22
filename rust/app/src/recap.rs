//! "Where was I?" recap: a quiet card after a long pause and a one-paragraph
//! story of the day. Pure module: no GTK, no clock (times come in as arguments),
//! no file access.

use crate::history::is_secret_line;

/// (t, ms, exit, line, cwd), oldest first.
#[allow(dead_code)] // used by tests; wired into the window in a later change
pub type Row<'a> = (i64, i64, i32, &'a str, &'a str);

#[allow(dead_code)] // used by tests; wired into the window in a later change
#[derive(Debug, Clone, PartialEq)]
pub struct Back {
    pub title: String,
    pub lines: Vec<String>,
    pub command: Option<String>,
}

#[allow(dead_code)] // used by tests; wired into the window in a later change
#[derive(Debug, Clone, PartialEq)]
pub struct Day {
    pub sentence: String,
    pub facts: Vec<(String, String)>,
}

#[allow(dead_code)] // used by tests; wired into the window in a later change
const PAUSE: i64 = 3 * 3600;
#[allow(dead_code)] // used by tests; wired into the window in a later change
const WINDOW: i64 = 90 * 60;
#[allow(dead_code)] // used by tests; wired into the window in a later change
const MAX_AGE: i64 = 14 * 86_400;
#[allow(dead_code)] // used by tests; wired into the window in a later change
const GAP_CAP: i64 = 600;
#[allow(dead_code)] // used by tests; wired into the window in a later change
const CUT: usize = 60;

#[allow(dead_code)] // used by tests; wired into the window in a later change
const WEEKDAYS: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];

#[allow(dead_code)] // kept for date labels in the UI
const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

#[allow(dead_code)] // used by tests; wired into the window in a later change
fn failed(exit: i32) -> bool {
    exit != 0 && exit != -1
}

/// Cut at the first newline, trim, cut at 60 characters.
#[allow(dead_code)] // used by tests; wired into the window in a later change
fn clean(line: &str) -> String {
    let first = line.split('\n').next().unwrap_or("");
    let t = first.trim();
    let mut out = String::new();
    for (i, ch) in t.chars().enumerate() {
        if i >= CUT {
            break;
        }
        out.push(ch);
    }
    out
}

/// Displayable line: non-empty and not secret.
#[allow(dead_code)] // used by tests; wired into the window in a later change
fn visible(line: &str) -> Option<String> {
    let c = clean(line);
    if c.is_empty() || is_secret_line(&c) {
        return None;
    }
    Some(c)
}

#[allow(dead_code)] // used by tests; wired into the window in a later change
fn shorten(path: &str, home: &str) -> String {
    if home.is_empty() {
        return path.to_string();
    }
    let h = home.trim_end_matches('/');
    if h.is_empty() {
        return path.to_string();
    }
    if path == h {
        return "~".to_string();
    }
    if let Some(rest) = path.strip_prefix(h) {
        if rest.starts_with('/') {
            return format!("~{}", rest);
        }
    }
    path.to_string()
}

#[allow(dead_code)] // used by tests; wired into the window in a later change
fn needs_quote(s: &str) -> bool {
    s.is_empty()
        || s.chars()
            .any(|c| !(c.is_ascii_alphanumeric() || c == '_' || c == '.' || c == '/' || c == '-'))
}

#[allow(dead_code)] // used by tests; wired into the window in a later change
fn single_quote(s: &str) -> String {
    let mut out = String::from("'");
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

#[allow(dead_code)] // used by tests; wired into the window in a later change
fn quote_path(p: &str) -> String {
    if let Some(rest) = p.strip_prefix("~/") {
        if needs_quote(rest) {
            return format!("~/{}", single_quote(rest));
        }
        return p.to_string();
    }
    if needs_quote(p) {
        single_quote(p)
    } else {
        p.to_string()
    }
}

#[allow(dead_code)] // used by tests; wired into the window in a later change
fn plural(n: usize, word: &str) -> String {
    if n == 1 {
        format!("1 {}", word)
    } else {
        format!("{} {}s", n, word)
    }
}

/// "45 s", "4 min 12 s", "1 h 20 min".
#[allow(dead_code)] // used by tests; wired into the window in a later change
fn dur(secs: i64) -> String {
    if secs < 0 {
        return "0 s".to_string();
    }
    let h = secs / 3600;
    let m = (secs % 3600) / 60;
    let s = secs % 60;
    if h > 0 {
        format!("{} h {:02} min", h, m)
    } else if m > 0 {
        if s > 0 {
            format!("{} min {:02} s", m, s)
        } else {
            format!("{} min", m)
        }
    } else {
        format!("{} s", s)
    }
}

#[allow(dead_code)] // used by tests; wired into the window in a later change
fn local_day(t: i64, utc_offset: i64) -> i64 {
    (t + utc_offset).div_euclid(86_400)
}

#[allow(dead_code)] // used by tests; wired into the window in a later change
fn hhmm(t: i64, utc_offset: i64) -> String {
    let local = t + utc_offset;
    let sod = local.rem_euclid(86_400);
    format!("{:02}:{:02}", sod / 3600, (sod % 3600) / 60)
}

#[allow(dead_code)] // used by tests; wired into the window in a later change
fn weekday(days: i64) -> &'static str {
    // 1970-01-01 was a Thursday; 0 = Monday.
    let idx = (days + 3).rem_euclid(7) as usize;
    WEEKDAYS[idx]
}

#[allow(dead_code)] // kept for date labels in the UI
fn month_name(month: u32) -> &'static str {
    if month >= 1 && month <= 12 {
        MONTHS[(month - 1) as usize]
    } else {
        ""
    }
}

#[allow(dead_code)] // used by tests; wired into the window in a later change
fn title_time(t: i64, now: i64, utc_offset: i64) -> String {
    let d = local_day(t, utc_offset);
    let nd = local_day(now, utc_offset);
    let hm = hhmm(t, utc_offset);
    if d == nd {
        format!("today {}", hm)
    } else if d == nd - 1 {
        format!("yesterday {}", hm)
    } else {
        format!("{} {}", weekday(nd), hm)
    }
}

#[allow(dead_code)] // used by tests; wired into the window in a later change
fn common_prefix(a: &str, b: &str) -> Option<String> {
    let pa: Vec<&str> = a.split('/').collect();
    let pb: Vec<&str> = b.split('/').collect();
    let mut out: Vec<&str> = Vec::new();
    for (x, y) in pa.iter().zip(pb.iter()) {
        if x == y {
            out.push(x);
        } else {
            break;
        }
    }
    if out.len() <= 1 {
        return None;
    }
    let joined = out.join("/");
    if joined.is_empty() {
        None
    } else {
        Some(joined)
    }
}

#[allow(dead_code)] // used by tests; wired into the window in a later change
fn deeper_than_home(p: &str, home: &str) -> bool {
    let h = home.trim_end_matches('/');
    if h.is_empty() {
        return p != "/" && !p.is_empty();
    }
    p != h && p != "/" && !p.is_empty() && p.starts_with(h)
}

/// Folder with the most commands; reduced to a shared project root when two
/// folders share a prefix deeper than home.
#[allow(dead_code)] // used by tests; wired into the window in a later change
fn main_folder(rows: &[Row], home: &str) -> Option<String> {
    use std::collections::HashMap;
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for r in rows {
        *counts.entry(r.4).or_insert(0) += 1;
    }
    if counts.is_empty() {
        return None;
    }
    let mut best: Option<(&str, usize)> = None;
    for (cwd, n) in &counts {
        match best {
            None => best = Some((cwd, *n)),
            Some((b, bn)) => {
                if *n > bn || (*n == bn && *cwd > b) {
                    best = Some((cwd, *n));
                }
            }
        }
    }
    let (winner, winner_n) = best?;
    let mut result = winner.to_string();
    let mut changed = true;
    while changed {
        changed = false;
        for (cwd, n) in &counts {
            if *cwd == result {
                continue;
            }
            if *n * 2 < winner_n {
                continue;
            }
            if let Some(cp) = common_prefix(&result, cwd) {
                if cp != result && deeper_than_home(&cp, home) {
                    result = cp;
                    changed = true;
                }
            }
        }
    }
    Some(result)
}

#[allow(dead_code)] // used by tests; wired into the window in a later change
fn in_folder(cwd: &str, folder: &str) -> bool {
    if cwd == folder {
        return true;
    }
    if folder == "/" {
        return cwd.starts_with('/');
    }
    cwd.starts_with(folder) && cwd.as_bytes().get(folder.len()) == Some(&b'/')
}

#[allow(dead_code)] // used by tests; wired into the window in a later change
fn is_git_add_commit(line: &str) -> bool {
    let toks: Vec<&str> = line.split_whitespace().collect();
    if toks.len() < 2 || toks[0] != "git" {
        return false;
    }
    for t in &toks[1..] {
        if *t == "add" || *t == "commit" {
            return true;
        }
    }
    false
}

#[allow(dead_code)] // used by tests; wired into the window in a later change
fn is_git_push(line: &str) -> bool {
    let toks: Vec<&str> = line.split_whitespace().collect();
    if toks.len() < 2 || toks[0] != "git" {
        return false;
    }
    toks[1..].iter().any(|t| *t == "push")
}

/// Work time: gaps between neighbours (each at most 10 min) plus durations.
#[allow(dead_code)] // used by tests; wired into the window in a later change
pub fn work_seconds(rows: &[Row]) -> i64 {
    let mut total: i64 = 0;
    let mut prev: Option<i64> = None;
    for r in rows {
        if let Some(p) = prev {
            let gap = r.0 - p;
            if gap > 0 {
                total += gap.min(GAP_CAP);
            }
        }
        if r.1 > 0 {
            total += r.1 / 1000;
        }
        prev = Some(r.0);
    }
    total
}

#[allow(dead_code)] // used by tests; wired into the window in a later change
fn last_session<'a, 'b>(rows: &'a [Row<'b>]) -> &'a [Row<'b>] {
    if rows.is_empty() {
        return rows;
    }
    let mut start = rows.len() - 1;
    while start > 0 {
        let gap = rows[start].0 - rows[start - 1].0;
        if gap >= PAUSE {
            break;
        }
        start -= 1;
    }
    &rows[start..]
}

/// The quiet card after a pause of 3 h or more.
#[allow(dead_code)] // used by tests; wired into the window in a later change
pub fn back(rows: &[Row], now: i64, utc_offset: i64, home: &str) -> Option<Back> {
    if rows.is_empty() {
        return None;
    }
    let session = last_session(rows);
    let last_t = session.last()?.0;
    let pause = now - last_t;
    if pause < PAUSE {
        return None;
    }
    if pause > MAX_AGE {
        return None;
    }
    if session.len() < 5 {
        return None;
    }

    let win_start = last_t - WINDOW;
    let window: Vec<Row> = session
        .iter()
        .filter(|r| r.0 >= win_start)
        .cloned()
        .collect();
    let folder_raw = main_folder(&window, home).or_else(|| main_folder(session, home))?;
    let folder = shorten(&folder_raw, home);

    let title = format!("WHERE YOU WERE \u{00b7} {}", title_time(last_t, now, utc_offset));

    let mut lines: Vec<String> = Vec::new();
    let secs = work_seconds(session);
    lines.push(format!(
        "{} \u{00b7} {} \u{00b7} {}",
        folder,
        plural(session.len(), "command"),
        dur(secs)
    ));

    // Open end: first rule that fits.
    let last = session.last().unwrap();
    let last_vis = visible(last.3);
    let mut open: Option<String> = None;

    if failed(last.2) {
        if let Some(l) = &last_vis {
            open = Some(format!("last: {} \u{00b7} failed (exit {})", l, last.2));
        }
    }

    if open.is_none() {
        // git add / commit with no push after it in that folder.
        let mut last_git: Option<usize> = None;
        let mut pushed_after = false;
        for (i, r) in session.iter().enumerate() {
            if !in_folder(r.4, &folder_raw) {
                continue;
            }
            let c = clean(r.3);
            if is_git_add_commit(&c) {
                last_git = Some(i);
                pushed_after = false;
            } else if is_git_push(&c) && last_git.is_some() {
                pushed_after = true;
            }
        }
        if last_git.is_some() && !pushed_after {
            open = Some("committed, not pushed".to_string());
        }
    }

    if open.is_none() {
        if let Some(l) = &last_vis {
            open = Some(format!("last: {}", l));
        } else {
            // Last line is secret or empty: use the most recent visible one.
            for r in session.iter().rev() {
                if let Some(l) = visible(r.3) {
                    open = Some(format!("last: {}", l));
                    break;
                }
            }
        }
    }

    if let Some(o) = open {
        lines.push(o);
    }

    // Trailing run of the same failing command.
    if let Some(l) = &last_vis {
        if failed(last.2) {
            let mut count = 0usize;
            for r in session.iter().rev() {
                if failed(r.2) && clean(r.3) == *l {
                    count += 1;
                } else {
                    break;
                }
            }
            if count >= 4 {
                lines.push(format!("{} failed {} times in a row", l, count));
            }
        }
    }

    let command = if folder == "~" || folder_raw == home.trim_end_matches('/') {
        None
    } else {
        Some(format!("cd {}", quote_path(&folder)))
    };

    Some(Back {
        title,
        lines,
        command,
    })
}

/// One-paragraph story of a day.
#[allow(dead_code)] // used by tests; wired into the window in a later change
pub fn day(rows: &[Row], utc_offset: i64, home: &str) -> Option<Day> {
    if rows.is_empty() {
        return None;
    }
    let secs = work_seconds(rows);
    let mut folders: Vec<&str> = Vec::new();
    for r in rows {
        if !folders.contains(&r.4) {
            folders.push(r.4);
        }
    }
    let nfolders = folders.len();
    let mostly_raw = main_folder(rows, home)?;
    let mostly = shorten(&mostly_raw, home);

    let cmds = rows.len();
    let failed_n = rows.iter().filter(|r| failed(r.2)).count();

    let mut sentence = if secs < 60 {
        format!("{} in {}.", plural(cmds, "command"), mostly)
    } else {
        format!(
            "{} in {}, mostly {}. {}, {} failed.",
            dur(secs),
            plural(nfolders, "folder"),
            mostly,
            plural(cmds, "command"),
            failed_n
        )
    };

    // Longest command with a known duration and a displayable line.
    let mut longest: Option<(i64, String)> = None;
    for r in rows {
        if r.1 < 0 {
            continue;
        }
        if let Some(l) = visible(r.3) {
            match &longest {
                None => longest = Some((r.1, l)),
                Some((ms, _)) => {
                    if r.1 > *ms {
                        longest = Some((r.1, l));
                    }
                }
            }
        }
    }
    if let Some((ms, l)) = &longest {
        if *ms >= 2000 {
            sentence.push_str(&format!(" Longest: {} ({}).", l, dur(ms / 1000)));
        }
    }

    let mut facts: Vec<(String, String)> = Vec::new();
    let first = rows.first().unwrap();
    let last = rows.last().unwrap();
    facts.push(("First".to_string(), hhmm(first.0, utc_offset)));
    facts.push(("Last".to_string(), hhmm(last.0, utc_offset)));

    // Most used line among commands that worked.
    use std::collections::HashMap;
    let mut counts: HashMap<String, (usize, usize)> = HashMap::new();
    for (i, r) in rows.iter().enumerate() {
        if r.2 != 0 {
            continue;
        }
        if let Some(l) = visible(r.3) {
            let e = counts.entry(l).or_insert((0, i));
            e.0 += 1;
            e.1 = i;
        }
    }
    let mut most: Option<(String, usize, usize)> = None;
    for (l, (n, idx)) in &counts {
        match &most {
            None => most = Some((l.clone(), *n, *idx)),
            Some((_, mn, mi)) => {
                if *n > *mn || (*n == *mn && *idx > *mi) {
                    most = Some((l.clone(), *n, *idx));
                }
            }
        }
    }
    if let Some((l, n, _)) = most {
        facts.push(("Most used".to_string(), format!("{} \u{00b7} {}", l, n)));
    }

    // Solved: failed at least twice, then worked.
    let mut solved: Option<(String, usize, usize)> = None;
    let mut fail_run: HashMap<String, usize> = HashMap::new();
    for (i, r) in rows.iter().enumerate() {
        let l = match visible(r.3) {
            Some(l) => l,
            None => continue,
        };
        if failed(r.2) {
            let e = fail_run.entry(l).or_insert(0);
            *e += 1;
        } else {
            if let Some(f) = fail_run.get(&l).copied() {
                if f >= 2 {
                    let tries = f + 1;
                    match &solved {
                        None => solved = Some((l.clone(), tries, i)),
                        Some((_, t, _)) => {
                            if tries > *t {
                                solved = Some((l.clone(), tries, i));
                            }
                        }
                    }
                }
                fail_run.insert(l, 0);
            }
        }
    }
    if let Some((l, tries, _)) = solved {
        facts.push((
            "Solved".to_string(),
            format!("{} \u{00b7} after {} tries", l, tries),
        ));
    }

    if facts.len() > 4 {
        facts.truncate(4);
    }

    Some(Day { sentence, facts })
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOME: &str = "/home/ana";
    const OFF: i64 = 0;

    fn r(t: i64, ms: i64, exit: i32, line: &'static str, cwd: &'static str) -> Row<'static> {
        (t, ms, exit, line, cwd)
    }

    fn session_at(base: i64, cwd: &'static str) -> Vec<Row<'static>> {
        vec![
            r(base, 1000, 0, "ls", cwd),
            r(base + 60, 2000, 0, "git status", cwd),
            r(base + 120, 3000, 0, "cargo test", cwd),
            r(base + 180, 4000, 0, "cargo build", cwd),
            r(base + 240, 5000, 0, "echo done", cwd),
        ]
    }

    #[test]
    fn back_none_when_pause_short() {
        let base = 1_700_000_000;
        let rows = session_at(base, "/home/ana/p/x");
        assert!(back(&rows, base + 240 + 3600, OFF, HOME).is_none());
    }

    #[test]
    fn back_none_when_few_commands() {
        let base = 1_700_000_000;
        let rows = vec![
            r(base, 1000, 0, "ls", "/home/ana/p/x"),
            r(base + 60, 1000, 0, "pwd", "/home/ana/p/x"),
            r(base + 120, 1000, 0, "date", "/home/ana/p/x"),
            r(base + 180, 1000, 0, "id", "/home/ana/p/x"),
        ];
        assert!(back(&rows, base + 20_000, OFF, HOME).is_none());
    }

    #[test]
    fn back_none_when_too_old() {
        let base = 1_700_000_000;
        let rows = session_at(base, "/home/ana/p/x");
        assert!(back(&rows, base + 240 + 14 * 86_400 + 1, OFF, HOME).is_none());
        assert!(back(&rows, base + 240 + 14 * 86_400, OFF, HOME).is_some());
    }

    #[test]
    fn back_basic() {
        let base = 1_700_000_000;
        let rows = session_at(base, "/home/ana/p/x");
        let b = back(&rows, base + 240 + 4 * 3600, OFF, HOME).unwrap();
        assert!(b.title.starts_with("WHERE YOU WERE \u{00b7} "));
        assert!(b.lines[0].starts_with("~/p/x \u{00b7} 5 commands \u{00b7} "));
        assert_eq!(b.lines[1], "last: echo done");
        assert_eq!(b.command.as_deref(), Some("cd ~/p/x"));
    }

    #[test]
    fn back_last_failed() {
        let base = 1_700_000_000;
        let mut rows = session_at(base, "/home/ana/p/x");
        rows.push(r(base + 300, 500, 101, "cargo test", "/home/ana/p/x"));
        let b = back(&rows, base + 300 + 4 * 3600, OFF, HOME).unwrap();
        assert_eq!(b.lines[1], "last: cargo test \u{00b7} failed (exit 101)");
    }

    #[test]
    fn back_committed_not_pushed() {
        let base = 1_700_000_000;
        let rows = vec![
            r(base, 1000, 0, "ls", "/home/ana/p/x"),
            r(base + 60, 1000, 0, "git add .", "/home/ana/p/x"),
            r(base + 120, 1000, 0, "git commit -m x", "/home/ana/p/x"),
            r(base + 180, 1000, 0, "echo hi", "/home/ana/p/x"),
            r(base + 240, 1000, 0, "ls", "/home/ana/p/x"),
        ];
        let b = back(&rows, base + 240 + 4 * 3600, OFF, HOME).unwrap();
        assert_eq!(b.lines[1], "committed, not pushed");
    }

    #[test]
    fn back_pushed_is_fine() {
        let base = 1_700_000_000;
        let rows = vec![
            r(base, 1000, 0, "ls", "/home/ana/p/x"),
            r(base + 60, 1000, 0, "git commit -m x", "/home/ana/p/x"),
            r(base + 120, 1000, 0, "git push", "/home/ana/p/x"),
            r(base + 180, 1000, 0, "echo hi", "/home/ana/p/x"),
            r(base + 240, 1000, 0, "ls", "/home/ana/p/x"),
        ];
        let b = back(&rows, base + 240 + 4 * 3600, OFF, HOME).unwrap();
        assert_eq!(b.lines[1], "last: ls");
    }

    #[test]
    fn back_failed_in_a_row() {
        let base = 1_700_000_000;
        let rows = vec![
            r(base, 1000, 0, "ls", "/home/ana/p/x"),
            r(base + 60, 1000, 0, "cargo test", "/home/ana/p/x"),
            r(base + 120, 1000, 101, "cargo test", "/home/ana/p/x"),
            r(base + 180, 1000, 101, "cargo test", "/home/ana/p/x"),
            r(base + 240, 1000, 101, "cargo test", "/home/ana/p/x"),
            r(base + 300, 1000, 101, "cargo test", "/home/ana/p/x"),
        ];
        let b = back(&rows, base + 300 + 4 * 3600, OFF, HOME).unwrap();
        assert_eq!(b.lines[2], "cargo test failed 4 times in a row");
    }

    #[test]
    fn back_no_row_line_when_two_failures() {
        let base = 1_700_000_000;
        let rows = vec![
            r(base, 1000, 0, "ls", "/home/ana/p/x"),
            r(base + 60, 1000, 0, "pwd", "/home/ana/p/x"),
            r(base + 120, 1000, 101, "cargo test", "/home/ana/p/x"),
            r(base + 180, 1000, 101, "cargo test", "/home/ana/p/x"),
            r(base + 240, 1000, 101, "cargo test", "/home/ana/p/x"),
        ];
        let b = back(&rows, base + 240 + 4 * 3600, OFF, HOME).unwrap();
        assert_eq!(b.lines.len(), 2);
    }

    #[test]
    fn back_main_folder_shared_prefix() {
        let base = 1_700_000_000;
        let rows = vec![
            r(base, 1000, 0, "ls", "/home/ana/p/x/src"),
            r(base + 60, 1000, 0, "ls", "/home/ana/p/x/src"),
            r(base + 120, 1000, 0, "ls", "/home/ana/p/x/tests"),
            r(base + 180, 1000, 0, "ls", "/home/ana/p/x/tests"),
            r(base + 240, 1000, 0, "ls", "/home/ana/p/x/src"),
        ];
        let b = back(&rows, base + 240 + 4 * 3600, OFF, HOME).unwrap();
        assert!(b.lines[0].starts_with("~/p/x \u{00b7} "));
        assert_eq!(b.command.as_deref(), Some("cd ~/p/x"));
    }

    #[test]
    fn back_home_has_no_command() {
        let base = 1_700_000_000;
        let rows = session_at(base, "/home/ana");
        let b = back(&rows, base + 240 + 4 * 3600, OFF, HOME).unwrap();
        assert!(b.lines[0].starts_with("~ \u{00b7} "));
        assert_eq!(b.command, None);
    }

    #[test]
    fn back_quotes_spaces() {
        let base = 1_700_000_000;
        let rows = session_at(base, "/home/ana/p/x y");
        let b = back(&rows, base + 240 + 4 * 3600, OFF, HOME).unwrap();
        assert_eq!(b.command.as_deref(), Some("cd ~/'p/x y'"));
    }

    #[test]
    fn back_secret_line_hidden() {
        let base = 1_700_000_000;
        let rows = vec![
            r(base, 1000, 0, "ls", "/home/ana/p/x"),
            r(base + 60, 1000, 0, "pwd", "/home/ana/p/x"),
            r(base + 120, 1000, 0, "echo hi", "/home/ana/p/x"),
            r(base + 180, 1000, 0, "date", "/home/ana/p/x"),
            r(base + 240, 1000, 0, "export TOKEN=abc", "/home/ana/p/x"),
        ];
        let b = back(&rows, base + 240 + 4 * 3600, OFF, HOME).unwrap();
        assert_eq!(b.lines[1], "last: date");
    }

    #[test]
    fn back_newline_cut() {
        let base = 1_700_000_000;
        let rows = vec![
            r(base, 1000, 0, "ls", "/home/ana/p/x"),
            r(base + 60, 1000, 0, "pwd", "/home/ana/p/x"),
            r(base + 120, 1000, 0, "echo hi", "/home/ana/p/x"),
            r(base + 180, 1000, 0, "date", "/home/ana/p/x"),
            r(base + 240, 1000, 0, "echo a\necho b", "/home/ana/p/x"),
        ];
        let b = back(&rows, base + 240 + 4 * 3600, OFF, HOME).unwrap();
        assert_eq!(b.lines[1], "last: echo a");
    }

    #[test]
    fn back_long_line_cut() {
        let base = 1_700_000_000;
        let long = "echo aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        let rows = vec![
            r(base, 1000, 0, "ls", "/home/ana/p/x"),
            r(base + 60, 1000, 0, "pwd", "/home/ana/p/x"),
            r(base + 120, 1000, 0, "echo hi", "/home/ana/p/x"),
            r(base + 180, 1000, 0, "date", "/home/ana/p/x"),
            r(base + 240, 1000, 0, long, "/home/ana/p/x"),
        ];
        let b = back(&rows, base + 240 + 4 * 3600, OFF, HOME).unwrap();
        let l = b.lines[1].strip_prefix("last: ").unwrap();
        assert_eq!(l.chars().count(), 60);
    }

    #[test]
    fn back_title_today_yesterday_weekday() {
        // 2023-11-14 12:00:00 UTC is a Tuesday.
        let now = 1_700_000_000;
        let base = now - 4 * 3600;
        let rows = session_at(base, "/home/ana/p/x");
        let b = back(&rows, now, OFF, HOME).unwrap();
        assert!(b.title.contains("today "));
        let b2 = back(&rows, now + 86_400, OFF, HOME).unwrap();
        assert!(b2.title.contains("yesterday "));
        let b3 = back(&rows, now + 3 * 86_400, OFF, HOME).unwrap();
        assert!(b3.title.contains("Friday "));
    }

    #[test]
    fn work_seconds_caps_gaps() {
        let rows = vec![
            r(0, 2000, 0, "a", "/"),
            r(100, 3000, 0, "b", "/"),
            r(100 + 5000, 1000, 0, "c", "/"),
        ];
        // gaps: 100 + 600 (capped) = 700; durations: 2 + 3 + 1 = 6
        assert_eq!(work_seconds(&rows), 706);
    }

    #[test]
    fn work_seconds_empty() {
        assert_eq!(work_seconds(&[]), 0);
    }

    #[test]
    fn day_basic() {
        let base = 1_700_000_000;
        let rows = vec![
            r(base, 60_000, 0, "git status", "/home/ana/p/x"),
            r(base + 120, 120_000, 0, "cargo build --release", "/home/ana/p/x"),
            r(base + 240, 1000, 1, "cargo test", "/home/ana/p/x"),
            r(base + 300, 1000, 1, "cargo test", "/home/ana/p/x"),
            r(base + 360, 1000, 0, "cargo test", "/home/ana/p/x"),
            r(base + 420, 1000, 0, "git status", "/home/ana/p/y"),
        ];
        let d = day(&rows, OFF, HOME).unwrap();
        assert!(d.sentence.contains("in 2 folders, mostly ~/p/x."));
        assert!(d.sentence.contains("6 commands, 2 failed."));
        assert!(d.sentence.contains("Longest: cargo build --release (2 min)."));
        assert_eq!(d.facts[0].0, "First");
        assert_eq!(d.facts[1].0, "Last");
        assert_eq!(d.facts[2], ("Most used".to_string(), "git status \u{00b7} 2".to_string()));
        assert_eq!(d.facts[3], ("Solved".to_string(), "cargo test \u{00b7} after 3 tries".to_string()));
    }

    #[test]
    fn day_empty() {
        assert!(day(&[], OFF, HOME).is_none());
    }

    #[test]
    fn day_no_solved_when_single_failure() {
        let base = 1_700_000_000;
        let rows = vec![
            r(base, 1000, 1, "cargo test", "/home/ana/p/x"),
            r(base + 60, 1000, 0, "cargo test", "/home/ana/p/x"),
        ];
        let d = day(&rows, OFF, HOME).unwrap();
        assert!(d.facts.iter().all(|(k, _)| k != "Solved"));
    }

    #[test]
    fn day_secret_not_shown() {
        let base = 1_700_000_000;
        let rows = vec![
            r(base, 1000, 0, "export TOKEN=abc", "/home/ana/p/x"),
            r(base + 60, 1000, 0, "ls", "/home/ana/p/x"),
        ];
        let d = day(&rows, OFF, HOME).unwrap();
        assert!(!d.sentence.contains("TOKEN"));
        assert!(d.facts.iter().all(|(_, v)| !v.contains("TOKEN")));
    }

    #[test]
    fn day_facts_at_most_four() {
        let base = 1_700_000_000;
        let rows = vec![
            r(base, 1000, 1, "cargo test", "/home/ana/p/x"),
            r(base + 60, 1000, 1, "cargo test", "/home/ana/p/x"),
            r(base + 120, 1000, 0, "cargo test", "/home/ana/p/x"),
            r(base + 180, 1000, 0, "ls", "/home/ana/p/x"),
        ];
        let d = day(&rows, OFF, HOME).unwrap();
        assert!(d.facts.len() <= 4);
    }

    #[test]
    fn day_weekday_and_month_names() {
        // 2023-11-14 is a Tuesday.
        let days = 1_700_000_000 / 86_400;
        assert_eq!(weekday(days), "Tuesday");
        assert_eq!(month_name(11), "November");
    }

    #[test]
    fn back_uses_last_session_only() {
        let base = 1_700_000_000;
        let mut rows = session_at(base, "/home/ana/p/old");
        let later = base + 10 * 3600;
        rows.extend(session_at(later, "/home/ana/p/new"));
        let b = back(&rows, later + 240 + 4 * 3600, OFF, HOME).unwrap();
        assert!(b.lines[0].starts_with("~/p/new \u{00b7} 5 commands"));
    }

    #[test]
    fn back_ignores_unknown_exit() {
        let base = 1_700_000_000;
        let mut rows = session_at(base, "/home/ana/p/x");
        rows.push(r(base + 300, 500, -1, "sleep 1", "/home/ana/p/x"));
        let b = back(&rows, base + 300 + 4 * 3600, OFF, HOME).unwrap();
        assert_eq!(b.lines[1], "last: sleep 1");
    }

    #[test]
    fn day_longest_ignores_secret() {
        let base = 1_700_000_000;
        let rows = vec![
            r(base, 999_000, 0, "export TOKEN=abc", "/home/ana/p/x"),
            r(base + 60, 2000, 0, "ls", "/home/ana/p/x"),
        ];
        let d = day(&rows, OFF, HOME).unwrap();
        assert!(d.sentence.contains("Longest: ls"));
        assert!(!d.sentence.contains("TOKEN"));
    }

    #[test]
    fn day_short_time_omits_duration() {
        let base = 1_700_000_000;
        let rows = vec![r(base, 1000, 0, "ls", "/home/ana")];
        let d = day(&rows, OFF, HOME).unwrap();
        assert_eq!(d.sentence, "1 command in ~.");
    }

    #[test]
    fn day_longest_under_two_seconds_omitted() {
        let base = 1_700_000_000;
        let rows = vec![
            r(base, 1500, 0, "ls", "/home/ana/p/x"),
            r(base + 60, 1000, 0, "pwd", "/home/ana/p/x"),
        ];
        let d = day(&rows, OFF, HOME).unwrap();
        assert!(!d.sentence.contains("Longest"));
    }

    #[test]
    fn back_title_weekday_english() {
        // 2023-11-14 12:00 UTC Tuesday; 3 days later is Friday.
        let now = 1_700_000_000;
        let base = now - 4 * 3600;
        let rows = session_at(base, "/home/ana/p/x");
        let b = back(&rows, now + 3 * 86_400, OFF, HOME).unwrap();
        assert!(b.title.contains("Friday "));
    }

    #[test]
    fn day_single_folder() {
        let base = 1_700_000_000;
        let rows = vec![
            r(base, 1000, 0, "ls", "/home/ana/p/x"),
            r(base + 60, 1000, 0, "pwd", "/home/ana/p/x"),
        ];
        let d = day(&rows, OFF, HOME).unwrap();
        assert!(d.sentence.starts_with("1 min 02 s in 1 folder, mostly ~/p/x."));
    }
}
