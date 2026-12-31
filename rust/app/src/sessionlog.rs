use std::path::{Path, PathBuf};

/// Name of a session log file.
pub fn name(date: &str, time: &str, tab: usize, number: u32) -> String {
    if number <= 1 {
        format!("vaanam-{}-{}-tab{}.log", date, time, tab)
    } else {
        format!("vaanam-{}-{}-tab{}-{}.log", date, time, tab, number)
    }
}

/// Date of a session log file name.
pub fn date_of(name: &str) -> Option<(i32, u32, u32)> {
    let bytes = name.as_bytes();
    if bytes.len() < 24 || !name.starts_with("vaanam-") || !name.ends_with(".log") {
        return None;
    }
    let body = &bytes[7..bytes.len() - 4];
    if body.len() < 17 {
        return None;
    }
    if body[4] != b'-' || body[7] != b'-' || body[10] != b'-' {
        return None;
    }
    if !body[0..4].iter().all(|b| b.is_ascii_digit())
        || !body[5..7].iter().all(|b| b.is_ascii_digit())
        || !body[8..10].iter().all(|b| b.is_ascii_digit())
        || !body[11..17].iter().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let rest = &body[17..];
    if !rest.starts_with(b"-tab") {
        return None;
    }
    let mut i = 4;
    let tab_start = i;
    while i < rest.len() && rest[i].is_ascii_digit() {
        i += 1;
    }
    if i == tab_start {
        return None;
    }
    if i < rest.len() {
        if rest[i] != b'-' {
            return None;
        }
        i += 1;
        let num_start = i;
        while i < rest.len() && rest[i].is_ascii_digit() {
            i += 1;
        }
        if i == num_start || i != rest.len() {
            return None;
        }
    }
    let y = std::str::from_utf8(&body[0..4]).ok()?.parse::<i32>().ok()?;
    let m = std::str::from_utf8(&body[5..7]).ok()?.parse::<u32>().ok()?;
    let d = std::str::from_utf8(&body[8..10]).ok()?.parse::<u32>().ok()?;
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    Some((y, m, d))
}

/// Days since 1970-01-01 in the civil calendar.
pub fn day_number(y: i32, m: u32, d: u32) -> i64 {
    let mut y = y as i64;
    let m = m as i64;
    let d = d as i64;
    if m <= 2 {
        y -= 1;
    }
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// Names of our logs that are older than `keep` days.
pub fn old(names: &[String], today: (i32, u32, u32), keep: u32) -> Vec<String> {
    let today_day = day_number(today.0, today.1, today.2);
    let mut out = Vec::new();
    for n in names {
        if let Some((y, m, d)) = date_of(n) {
            let day = day_number(y, m, d);
            if today_day.saturating_sub(day) > keep as i64 {
                out.push(n.clone());
            }
        }
    }
    out
}

/// Delete old session logs in `dir`. Returns the number of deleted files.
pub fn clear_old(dir: &Path, today: (i32, u32, u32), keep: u32) -> usize {
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) => {
            if e.kind() != std::io::ErrorKind::NotFound {
                eprintln!("sessionlog: cannot read {}: {}", dir.display(), e);
            }
            return 0;
        }
    };
    let mut names = Vec::new();
    for entry in entries {
        let entry = match entry {
            Ok(e) => e,
            Err(e) => {
                eprintln!("sessionlog: cannot read entry: {}", e);
                continue;
            }
        };
        let file_type = match entry.file_type() {
            Ok(t) => t,
            Err(e) => {
                eprintln!("sessionlog: cannot stat {}: {}", entry.path().display(), e);
                continue;
            }
        };
        if !file_type.is_file() {
            continue;
        }
        if let Ok(name) = entry.file_name().into_string() {
            names.push(name);
        }
    }
    let mut deleted = 0usize;
    for name in old(&names, today, keep) {
        let path = dir.join(&name);
        match std::fs::remove_file(&path) {
            Ok(()) => deleted += 1,
            Err(e) => eprintln!("sessionlog: cannot remove {}: {}", path.display(), e),
        }
    }
    deleted
}

/// Directory for session logs.
pub fn dir() -> PathBuf {
    let base = match std::env::var_os("XDG_DATA_HOME") {
        Some(v) if !v.is_empty() => PathBuf::from(v),
        _ => {
            let home = std::env::var_os("HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("."));
            home.join(".local").join("share")
        }
    };
    base.join("vaanam").join("logs")
}

/// End of the rows that will not change any more.
pub fn ready_end(base: i64, total: i64, page: i64, prompt: Option<i64>) -> i64 {
    let stable = base.saturating_add(total.saturating_sub(page).max(0));
    match prompt {
        Some(p) => stable.max(p),
        None => stable,
    }
}

/// Number of lines that went by before the log could read them.
pub fn lost(next: i64, first: i64, page: i64) -> Option<i64> {
    if first > next.saturating_add(page) {
        Some(first.saturating_sub(next))
    } else {
        None
    }
}

/// Find the last place where `tail` stands in `rows` and return the row after it.
pub fn place_again(rows: &[(i64, String)], tail: &[String]) -> Option<i64> {
    if tail.is_empty() || tail.len() > rows.len() {
        return None;
    }
    let last_start = rows.len() - tail.len();
    for i in (0..=last_start).rev() {
        let mut ok = true;
        for j in 0..tail.len() {
            let Some((_, row_text)) = rows.get(i + j) else {
                ok = false;
                break;
            };
            let Some(tail_text) = tail.get(j) else {
                ok = false;
                break;
            };
            if row_text.trim_end() != tail_text.trim_end() {
                ok = false;
                break;
            }
        }
        if ok {
            let Some((row, _)) = rows.get(i + tail.len() - 1) else {
                return None;
            };
            return Some(row.saturating_add(1));
        }
    }
    None
}

fn is_prompt_sign(c: char) -> bool {
    matches!(c, '$' | '#' | '%' | '>' | '❯' | '➜' | '»' | 'λ')
}

fn is_blank(c: char) -> bool {
    c == ' ' || c == '\t'
}

fn first_sign_blank(row: &str) -> Option<usize> {
    let mut chars = row.char_indices();
    let mut count = 0usize;
    while let Some((idx, c)) = chars.next() {
        if count > 200 {
            return None;
        }
        if is_prompt_sign(c) {
            if let Some((_, next)) = chars.clone().next() {
                if is_blank(next) {
                    return Some(idx);
                }
            }
        }
        count += 1;
    }
    None
}

/// Does the row show a prompt sign and then at least 2 blanks and a letter or sign?
pub fn private_prompt(row: &str) -> bool {
    let Some(idx) = first_sign_blank(row) else {
        return false;
    };
    let Some(sign) = row.get(idx..).and_then(|s| s.chars().next()) else {
        return false;
    };
    let after_sign = idx + sign.len_utf8();
    let Some(rest) = row.get(after_sign..) else {
        return false;
    };
    let mut blanks = 0usize;
    let mut chars = rest.chars();
    while let Some(c) = chars.next() {
        if is_blank(c) {
            blanks += 1;
        } else {
            return blanks >= 2;
        }
    }
    false
}

/// The same for a line without shell marks (another computer over ssh).
pub fn private_remote(row: &str) -> bool {
    let Some(idx) = first_sign_blank(row) else {
        return false;
    };
    let before = match row.get(..idx) {
        Some(s) => s,
        None => return false,
    };
    let Some(at) = before.find('@') else {
        return false;
    };
    if before.get(..at).map_or(true, |s| s.contains(is_blank)) {
        return false;
    }
    let Some(sign) = row.get(idx..).and_then(|s| s.chars().next()) else {
        return false;
    };
    let after_sign = idx + sign.len_utf8();
    let Some(rest) = row.get(after_sign..) else {
        return false;
    };
    let mut blanks = 0usize;
    let mut chars = rest.chars();
    while let Some(c) = chars.next() {
        if is_blank(c) {
            blanks += 1;
        } else {
            return blanks >= 2;
        }
    }
    false
}

/// One command in the session log.
pub struct Cmd {
    pub from: i64,
    pub to: Option<i64>,
    pub line: String,
    pub rows: Vec<String>,
}

/// Rows that must not be written because the command is private.
pub fn private_ranges(cmds: &[Cmd]) -> Vec<(i64, i64)> {
    let mut out = Vec::new();
    for cmd in cmds {
        let private = cmd.line.starts_with(' ')
            || (cmd.line.is_empty() && cmd.rows.iter().any(|r| private_prompt(r)));
        if private {
            let to = cmd.to.unwrap_or(i64::MAX);
            out.push((cmd.from, to));
        }
    }
    out
}

#[derive(Debug, Clone, PartialEq)]
pub enum Part {
    Rows(i64, i64),
    Private,
}

/// Split `from..to` around private ranges.
pub fn parts(from: i64, to: i64, ranges: &[(i64, i64)]) -> Vec<Part> {
    if from >= to {
        return Vec::new();
    }
    let mut sorted: Vec<(i64, i64)> = ranges
        .iter()
        .copied()
        .filter(|(a, b)| a < b && *b > from && *a < to)
        .collect();
    sorted.sort_by_key(|(a, _)| *a);
    let mut out = Vec::new();
    let mut pos = from;
    for (a, b) in sorted {
        let start = a.max(from);
        let end = b.min(to);
        if start > pos {
            out.push(Part::Rows(pos, start));
        }
        if a >= from && a < to {
            out.push(Part::Private);
        }
        if end > pos {
            pos = end;
        }
    }
    if pos < to {
        out.push(Part::Rows(pos, to));
    }
    out
}

/// Text for a private command part.
pub const PRIVATE_LINE: &str = "[private command]";

/// Text for lost lines.
pub fn lost_line(n: i64) -> String {
    format!("[{} lines went by too fast for the log]", n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_dates() {
        let mut bad = Vec::new();
        let cases = [
            ("vaanam-2026-12-26-140533-tab2.log", Some((2026, 12, 26))),
            ("vaanam-2026-12-26-140533-tab2-3.log", Some((2026, 12, 26))),
            ("xvaanam-2026-12-26-140533-tab2.log", None),
            ("vaanam-2026-12-26-140533-tab2.logx", None),
            ("vaanam-2026-12-26-140533-tabx.log", None),
            ("vaanam-2026-12-26-140533-tab2-3-4.log", None),
        ];
        for (name, want) in cases {
            let got = date_of(name);
            if got != want {
                bad.push(format!("{}: {:?} != {:?}", name, got, want));
            }
        }
        if !bad.is_empty() {
            panic!("{}", bad.join("\n"));
        }
        assert_eq!(name("2026-12-26", "140533", 2, 0), "vaanam-2026-12-26-140533-tab2.log");
        assert_eq!(name("2026-12-26", "140533", 2, 1), "vaanam-2026-12-26-140533-tab2.log");
        assert_eq!(name("2026-12-26", "140533", 2, 3), "vaanam-2026-12-26-140533-tab2-3.log");
    }

    #[test]
    fn day_numbers() {
        let mut bad = Vec::new();
        let cases = [
            ((1970, 1, 1), 0),
            ((2000, 3, 1), 11017),
            ((2026, 12, 26), 20813),
        ];
        for ((y, m, d), want) in cases {
            let got = day_number(y, m, d);
            if got != want {
                bad.push(format!("{}-{}-{}: {} != {}", y, m, d, got, want));
            }
        }
        if !bad.is_empty() {
            panic!("{}", bad.join("\n"));
        }
    }

    #[test]
    fn old_names() {
        let names = vec![
            "vaanam-2026-12-20-100000-tab1.log".to_string(),
            "vaanam-2026-12-26-100000-tab1.log".to_string(),
            "other.log".to_string(),
        ];
        let got = old(&names, (2026, 12, 26), 5);
        assert_eq!(got, vec!["vaanam-2026-12-20-100000-tab1.log".to_string()]);
    }

    #[test]
    fn ready_and_lost() {
        assert_eq!(ready_end(10, 100, 20, None), 90);
        assert_eq!(ready_end(10, 100, 20, Some(95)), 95);
        assert_eq!(ready_end(10, 5, 20, None), 10);
        assert_eq!(lost(10, 40, 20), Some(30));
        assert_eq!(lost(10, 30, 20), None);
    }

    #[test]
    fn place_again_finds_last() {
        let rows = vec![
            (100, "a".to_string()),
            (101, "b  ".to_string()),
            (102, "c".to_string()),
            (103, "b".to_string()),
            (104, "c".to_string()),
        ];
        let tail = vec!["b".to_string(), "c".to_string()];
        assert_eq!(place_again(&rows, &tail), Some(105));
        assert_eq!(place_again(&rows, &[]), None);
    }

    #[test]
    fn private_prompt_cases() {
        let mut bad = Vec::new();
        let cases = [
            ("$  secret", true),
            ("me@box:~/src$  secret x", true),
            ("$ ls  -l", false),
            ("$ ", false),
            ("plain text", false),
            ("❯  key", true),
            ("$ echo $  a", false),
        ];
        for (row, want) in cases {
            let got = private_prompt(row);
            if got != want {
                bad.push(format!("{}: {} != {}", row, got, want));
            }
        }
        if !bad.is_empty() {
            panic!("{}", bad.join("\n"));
        }
    }

    #[test]
    fn private_remote_cases() {
        let mut bad = Vec::new();
        let cases = [
            ("me@box:~$  secret", true),
            ("#  Title", false),
            ("a > b  c", false),
        ];
        for (row, want) in cases {
            let got = private_remote(row);
            if got != want {
                bad.push(format!("{}: {} != {}", row, got, want));
            }
        }
        if !bad.is_empty() {
            panic!("{}", bad.join("\n"));
        }
    }

    #[test]
    fn private_ranges_and_parts() {
        let cmds = vec![
            Cmd { from: 10, to: Some(20), line: " ls".to_string(), rows: vec![] },
            Cmd { from: 20, to: Some(30), line: String::new(), rows: vec!["$  secret".to_string()] },
            Cmd { from: 30, to: None, line: "echo hi".to_string(), rows: vec![] },
        ];
        let ranges = private_ranges(&cmds);
        assert_eq!(ranges, vec![(10, 20), (20, 30)]);
        assert_eq!(
            parts(5, 35, &ranges),
            vec![
                Part::Rows(5, 10),
                Part::Private,
                Part::Private,
                Part::Rows(30, 35),
            ]
        );
        assert_eq!(parts(12, 18, &ranges), Vec::new());
    }

    #[test]
    fn clear_old_temp() {
        let base = std::env::temp_dir().join(format!(
            "vaanam-sessionlog-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let old_name = "vaanam-2026-12-20-100000-tab1.log";
        let new_name = "vaanam-2026-12-26-100000-tab1.log";
        let foreign = "other.log";
        let link_name = "vaanam-2026-12-19-100000-tab1.log";
        std::fs::write(base.join(old_name), "old").unwrap();
        std::fs::write(base.join(new_name), "new").unwrap();
        std::fs::write(base.join(foreign), "foreign").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            let _ = symlink(base.join(old_name), base.join(link_name));
        }
        let n = clear_old(&base, (2026, 12, 26), 5);
        assert_eq!(n, 1);
        assert!(!base.join(old_name).exists());
        assert!(base.join(new_name).exists());
        assert!(base.join(foreign).exists());
        assert!(std::fs::symlink_metadata(base.join(link_name)).is_ok());
        let _ = std::fs::remove_dir_all(&base);
    }
}
