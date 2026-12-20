//! Quick decisions for the terminal: safe to run, safe to paste, safe to share,
//! looks like an error, worth keeping on close. Pure rules, no I/O, no GTK.

use regex::Regex;
use serde_json::Value;
use std::sync::OnceLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Allow,
    Confirm,
    Block,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Decision {
    pub kind: &'static str,
    pub verdict: Verdict,
    pub rule: &'static str,
    pub reason: String,
    pub level: u8,
    pub redactions: Vec<(usize, usize)>,
}

fn allow(kind: &'static str) -> Decision {
    Decision {
        kind,
        verdict: Verdict::Allow,
        rule: "",
        reason: String::new(),
        level: 0,
        redactions: Vec::new(),
    }
}

fn make(kind: &'static str, verdict: Verdict, rule: &'static str, reason: &str, level: u8) -> Decision {
    Decision {
        kind,
        verdict,
        rule,
        reason: reason.to_string(),
        level,
        redactions: Vec::new(),
    }
}

// ---------------------------------------------------------------------------
// Shell line splitting

fn split_parts(line: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut cur = String::new();
    let mut in_single = false;
    let mut in_double = false;
    let mut escape = false;
    let mut paren = 0usize;
    let bytes = line.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let c = bytes[i] as char;
        if escape {
            cur.push(c);
            escape = false;
            i += 1;
            continue;
        }
        if in_single {
            cur.push(c);
            if c == '\'' {
                in_single = false;
            }
            i += 1;
            continue;
        }
        if in_double {
            cur.push(c);
            if c == '\\' {
                escape = true;
            } else if c == '"' {
                in_double = false;
            } else if c == '$' && i + 1 < bytes.len() && bytes[i + 1] == b'(' {
                paren += 1;
            } else if c == ')' && paren > 0 {
                paren -= 1;
            }
            i += 1;
            continue;
        }
        match c {
            '\\' => {
                cur.push(c);
                escape = true;
                i += 1;
            }
            '\'' => {
                in_single = true;
                cur.push(c);
                i += 1;
            }
            '"' => {
                in_double = true;
                cur.push(c);
                i += 1;
            }
            '$' if i + 1 < bytes.len() && bytes[i + 1] == b'(' => {
                paren += 1;
                cur.push(c);
                i += 1;
            }
            ')' if paren > 0 => {
                paren -= 1;
                cur.push(c);
                i += 1;
            }
            ';' | '\n' if paren == 0 => {
                parts.push(std::mem::take(&mut cur));
                i += 1;
            }
            '&' if paren == 0 => {
                let prev = if i > 0 { bytes[i - 1] as char } else { ' ' };
                let next = if i + 1 < bytes.len() { bytes[i + 1] as char } else { ' ' };
                if next == '&' {
                    parts.push(std::mem::take(&mut cur));
                    i += 2;
                } else if prev == '>' {
                    cur.push(c);
                    i += 1;
                } else {
                    parts.push(std::mem::take(&mut cur));
                    i += 1;
                }
            }
            '|' if paren == 0 => {
                let next = if i + 1 < bytes.len() { bytes[i + 1] as char } else { ' ' };
                parts.push(std::mem::take(&mut cur));
                if next == '|' {
                    i += 2;
                } else {
                    i += 1;
                }
            }
            _ => {
                cur.push(c);
                i += 1;
            }
        }
    }
    if !cur.trim().is_empty() {
        parts.push(cur);
    }
    parts
}

fn split_words(part: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut cur = String::new();
    let mut in_single = false;
    let mut in_double = false;
    let mut escape = false;
    let mut has = false;
    for c in part.chars() {
        if escape {
            cur.push(c);
            escape = false;
            has = true;
            continue;
        }
        if in_single {
            if c == '\'' {
                in_single = false;
            } else {
                cur.push(c);
            }
            has = true;
            continue;
        }
        if in_double {
            if c == '\\' {
                escape = true;
            } else if c == '"' {
                in_double = false;
            } else {
                cur.push(c);
            }
            has = true;
            continue;
        }
        match c {
            '\\' => {
                escape = true;
                has = true;
            }
            '\'' => {
                in_single = true;
                has = true;
            }
            '"' => {
                in_double = true;
                has = true;
            }
            c if c.is_whitespace() => {
                if has {
                    words.push(std::mem::take(&mut cur));
                    has = false;
                }
            }
            _ => {
                cur.push(c);
                has = true;
            }
        }
    }
    if has {
        words.push(cur);
    }
    words
}

fn basename(s: &str) -> String {
    let t = s.trim_matches('"').trim_matches('\'');
    match t.rsplit('/').next() {
        Some(b) if !b.is_empty() => b.to_string(),
        _ => t.to_string(),
    }
}

fn skip_options(words: &[String], mut i: usize, arg_opts: &[&str]) -> usize {
    while i < words.len() {
        let w = &words[i];
        if w == "--" {
            return i + 1;
        }
        if !w.starts_with('-') || w == "-" {
            break;
        }
        let takes_arg = arg_opts.contains(&w.as_str());
        i += 1;
        if takes_arg && i < words.len() {
            i += 1;
        }
    }
    i
}

const SUDO_ARG_OPTS: &[&str] = &[
    "-u", "-g", "-p", "-C", "-h", "-T", "-r", "-t", "-U", "-D", "-R", "-a", "-c",
    "--user", "--group", "--prompt", "--close-from", "--host", "--command-timeout",
    "--role", "--type", "--other-user", "--chdir", "--chroot", "--auth-type",
    "--login-class",
];

fn find_program(words: &[String]) -> (usize, String, bool) {
    let mut i = 0usize;
    let mut sudo = false;
    while i < words.len() {
        let base = basename(&words[i]);
        match base.as_str() {
            "sudo" | "doas" => {
                sudo = true;
                i += 1;
                i = skip_options(words, i, SUDO_ARG_OPTS);
            }
            "env" => {
                i += 1;
                while i < words.len() {
                    let w = &words[i];
                    if w == "--" {
                        i += 1;
                        break;
                    }
                    if w.starts_with('-') {
                        let takes = w == "-u" || w == "--unset";
                        i += 1;
                        if takes && i < words.len() {
                            i += 1;
                        }
                        continue;
                    }
                    if w.contains('=') {
                        i += 1;
                        continue;
                    }
                    break;
                }
            }
            "nohup" | "time" | "command" | "exec" | "builtin" | "nice" | "ionice" | "stdbuf" => {
                i += 1;
                let opts: &[&str] = match base.as_str() {
                    "nice" => &["-n", "--adjustment"],
                    "stdbuf" => &["-i", "-o", "-e"],
                    _ => &[],
                };
                i = skip_options(words, i, opts);
            }
            "timeout" => {
                i += 1;
                i = skip_options(words, i, &["-s", "--signal", "-k", "--kill-after"]);
                if i < words.len() {
                    i += 1;
                }
            }
            _ => break,
        }
    }
    if i >= words.len() {
        return (i, String::new(), sudo);
    }
    (i, basename(&words[i]), sudo)
}

// ---------------------------------------------------------------------------
// Redirect scanning

fn redirect_targets(part: &str) -> Vec<(bool, String)> {
    let mut out = Vec::new();
    let bytes = part.as_bytes();
    let mut in_single = false;
    let mut in_double = false;
    let mut escape = false;
    let mut i = 0usize;
    while i < bytes.len() {
        let c = bytes[i] as char;
        if escape {
            escape = false;
            i += 1;
            continue;
        }
        if in_single {
            if c == '\'' {
                in_single = false;
            }
            i += 1;
            continue;
        }
        if in_double {
            if c == '\\' {
                escape = true;
            } else if c == '"' {
                in_double = false;
            }
            i += 1;
            continue;
        }
        match c {
            '\\' => {
                escape = true;
                i += 1;
            }
            '\'' => {
                in_single = true;
                i += 1;
            }
            '"' => {
                in_double = true;
                i += 1;
            }
            '>' => {
                let mut append = false;
                let mut j = i + 1;
                if j < bytes.len() && bytes[j] == b'>' {
                    append = true;
                    j += 1;
                }
                if j < bytes.len() && bytes[j] == b'&' {
                    i = j + 1;
                    continue;
                }
                while j < bytes.len() && (bytes[j] as char).is_whitespace() {
                    j += 1;
                }
                let start = j;
                while j < bytes.len() {
                    let ch = bytes[j] as char;
                    if ch.is_whitespace() || ch == ';' || ch == '|' || ch == '&' || ch == '>' {
                        break;
                    }
                    j += 1;
                }
                if j > start {
                    let target = part[start..j].trim_matches('"').trim_matches('\'').to_string();
                    out.push((append, target));
                }
                i = j;
            }
            _ => i += 1,
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Target helpers

fn strip_quotes(s: &str) -> String {
    s.chars().filter(|c| *c != '"' && *c != '\'').collect()
}

fn normalize_target(s: &str) -> String {
    let mut t = strip_quotes(s);
    t = t.trim().to_string();
    while t.len() > 1 && t.ends_with('/') {
        t.pop();
    }
    if t.is_empty() {
        t = "/".to_string();
    }
    t
}

const SYS_FOLDERS: &[&str] = &[
    "/etc", "/usr", "/var", "/boot", "/bin", "/lib", "/home", "/root", "/opt",
    "/System", "/Library", "/Applications",
];

fn is_root_target(norm: &str, cwd: &str, home: &str) -> bool {
    if norm == "/" || norm == "/*" {
        return true;
    }
    if norm == "~" || norm == "~/*" {
        return true;
    }
    if norm == "$HOME" || norm == "${HOME}" || norm == "$HOME/*" || norm == "${HOME}/*" {
        return true;
    }
    if !home.is_empty() {
        let h = home.trim_end_matches('/');
        if norm == h || norm == format!("{}/*", h) {
            return true;
        }
    }
    let c = cwd.trim_end_matches('/');
    let is_current = matches!(norm, "*" | "./*" | "." | "./" | ".*");
    if is_current {
        if c.is_empty() || c == "/" || (!home.is_empty() && c == home.trim_end_matches('/')) {
            return true;
        }
        for sys in SYS_FOLDERS {
            if c == *sys {
                return true;
            }
        }
    }
    for sys in SYS_FOLDERS {
        if norm == *sys || norm == format!("{}/*", sys) {
            return true;
        }
    }
    false
}

fn root_reason(norm: &str, cwd: &str, home: &str) -> Option<String> {
    if norm == "/" || norm == "/*" {
        return Some("deletes everything on this computer".to_string());
    }
    if norm == "~" || norm == "~/*" || norm == "$HOME" || norm == "${HOME}"
        || norm == "$HOME/*" || norm == "${HOME}/*"
    {
        return Some("deletes your home folder".to_string());
    }
    if !home.is_empty() {
        let h = home.trim_end_matches('/');
        if norm == h || norm == format!("{}/*", h) {
            return Some("deletes your home folder".to_string());
        }
    }
    for sys in SYS_FOLDERS {
        if norm == *sys || norm == format!("{}/*", sys) {
            return Some(format!("deletes the system folder {}", sys));
        }
    }
    let is_current = matches!(norm, "*" | "./*" | "." | "./" | ".*");
    if is_current {
        let c = cwd.trim_end_matches('/');
        if c.is_empty() || c == "/" {
            return Some("deletes everything on this computer".to_string());
        }
        if !home.is_empty() && c == home.trim_end_matches('/') {
            return Some("deletes everything in your home folder".to_string());
        }
        for sys in SYS_FOLDERS {
            if c == *sys {
                return Some(format!("deletes everything in the system folder {}", sys));
            }
        }
    }
    None
}

fn normalize_path(p: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    let abs = p.starts_with('/');
    for comp in p.split('/') {
        match comp {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            c => parts.push(c),
        }
    }
    let joined = parts.join("/");
    if abs {
        format!("/{}", joined)
    } else if joined.is_empty() {
        ".".to_string()
    } else {
        joined
    }
}

fn resolve_cd(args: &[String], cwd: &str, home: &str) -> Option<String> {
    let mut target: Option<&str> = None;
    for a in args {
        if a == "--" {
            continue;
        }
        if a.starts_with('-') && a != "-" {
            continue;
        }
        target = Some(a.as_str());
        break;
    }
    let t = match target {
        None => return Some(home.to_string()),
        Some(t) => t,
    };
    if t == "-" {
        return None;
    }
    if t.contains('$') {
        return None;
    }
    let expanded = if t == "~" {
        home.to_string()
    } else if let Some(r) = t.strip_prefix("~/") {
        format!("{}/{}", home.trim_end_matches('/'), r)
    } else {
        t.to_string()
    };
    if expanded.starts_with('/') {
        Some(normalize_path(&expanded))
    } else {
        let base = cwd.trim_end_matches('/');
        let joined = if base.is_empty() {
            format!("/{}", expanded)
        } else {
            format!("{}/{}", base, expanded)
        };
        Some(normalize_path(&joined))
    }
}

fn is_empty_var_target(raw: &str) -> bool {
    let t = strip_quotes(raw);
    let t = t.trim();
    if !t.starts_with('$') {
        return false;
    }
    let rest = if let Some(r) = t.strip_prefix("${") {
        match r.find('}') {
            Some(p) => &r[p + 1..],
            None => return false,
        }
    } else {
        let r = &t[1..];
        let mut end = 0usize;
        for (idx, ch) in r.char_indices() {
            if ch.is_ascii_alphanumeric() || ch == '_' {
                end = idx + ch.len_utf8();
            } else {
                break;
            }
        }
        if end == 0 {
            return false;
        }
        &r[end..]
    };
    rest.starts_with('/')
}

fn has_recursive_flag(args: &[String]) -> bool {
    for a in args {
        if a == "--recursive" {
            return true;
        }
        if a.starts_with('-') && !a.starts_with("--") && a.len() > 1 {
            if a[1..].contains('r') || a[1..].contains('R') {
                return true;
            }
        }
    }
    false
}

fn short_flags(args: &[String]) -> String {
    let mut s = String::new();
    for a in args {
        if a.starts_with('-') && !a.starts_with("--") && a.len() > 1 {
            s.push_str(&a[1..]);
        }
    }
    s
}

// ---------------------------------------------------------------------------
// decide_run

pub fn decide_run(line: &str, cwd: &str, home: &str, remote: bool) -> Decision {
    let mut candidates: Vec<Decision> = Vec::new();

    if let Some(d) = check_fork_bomb(line) {
        candidates.push(d);
    }
    if let Some(d) = check_pipe_shell(line) {
        candidates.push(d);
    }

    let parts = split_parts(line);
    let mut cur_cwd = cwd.to_string();
    for part in &parts {
        let trimmed = part.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let words = split_words(trimmed);
        if words.is_empty() {
            continue;
        }
        let (prog_idx, prog, sudo) = find_program(&words);
        if prog.is_empty() {
            continue;
        }
        if prog == "cd" || prog == "pushd" {
            let args: Vec<String> = words[prog_idx + 1..].to_vec();
            if let Some(new_cwd) = resolve_cd(&args, &cur_cwd, home) {
                cur_cwd = new_cwd;
            }
            continue;
        }
        if let Some(d) = judge_part(trimmed, &words, prog_idx, &prog, &cur_cwd, home, sudo) {
            candidates.push(d);
        }
    }

    let mut best: Option<Decision> = None;
    for d in candidates {
        let better = match &best {
            None => true,
            Some(b) => d.level > b.level,
        };
        if better {
            best = Some(d);
        }
    }
    match best {
        Some(mut d) => {
            if remote && d.level == 3 {
                d.reason.push_str(" (on the remote host)");
            }
            d
        }
        None => allow("run"),
    }
}

fn judge_part(
    part: &str,
    words: &[String],
    prog_idx: usize,
    prog: &str,
    cwd: &str,
    home: &str,
    sudo: bool,
) -> Option<Decision> {
    let args: Vec<String> = words[prog_idx + 1..].to_vec();

    // Level 3 rules
    if prog == "rm" {
        if let Some(d) = check_rm(&args, cwd, home) {
            return Some(d);
        }
    }
    if prog == "xargs" {
        let mut i = 0usize;
        while i < args.len() {
            let a = &args[i];
            if a == "--" {
                i += 1;
                break;
            }
            if a.starts_with('-') {
                let takes = matches!(
                    a.as_str(),
                    "-I" | "-n" | "-P" | "-L" | "-s" | "-d" | "-E" | "-a"
                        | "--max-args" | "--max-procs" | "--delimiter" | "--arg-file"
                );
                i += 1;
                if takes && i < args.len() {
                    i += 1;
                }
                continue;
            }
            break;
        }
        if i < args.len() && basename(&args[i]) == "rm" {
            let rm_args: Vec<String> = args[i + 1..].to_vec();
            if has_recursive_flag(&rm_args) {
                return Some(make("run", Verdict::Allow, "rm-recursive", "recursive delete", 1));
            }
        }
    }
    if prog == "find" {
        let mut start: Option<&str> = None;
        for a in &args {
            if a.starts_with('-') || a == "!" || a == "(" {
                break;
            }
            if start.is_none() {
                start = Some(a.as_str());
            }
        }
        let start_str = start.unwrap_or(".");
        let norm = normalize_target(start_str);
        let is_root_start = norm == "/"
            || norm == "~"
            || norm == "$HOME"
            || norm == "${HOME}"
            || (!home.is_empty() && norm == home.trim_end_matches('/'));
        let has_delete = args.iter().any(|a| a == "-delete");
        let mut exec_rm_recursive = false;
        let mut j = 0usize;
        while j < args.len() {
            if matches!(args[j].as_str(), "-exec" | "-execdir" | "-ok" | "-okdir") {
                if j + 1 < args.len() && basename(&args[j + 1]) == "rm" {
                    let rm_args: Vec<String> = args[j + 2..].to_vec();
                    if has_recursive_flag(&rm_args) {
                        exec_rm_recursive = true;
                    }
                }
            }
            j += 1;
        }
        if has_delete || exec_rm_recursive {
            if is_root_start {
                let reason = root_reason(&norm, cwd, home)
                    .unwrap_or_else(|| "deletes everything in your home folder".to_string());
                return Some(make("run", Verdict::Confirm, "rm-root", &reason, 3));
            }
            if has_delete {
                return Some(make("run", Verdict::Allow, "find-delete", "deletes files found", 1));
            }
            return Some(make("run", Verdict::Allow, "rm-recursive", "recursive delete", 1));
        }
    }
    if prog == "dd" {
        for a in &args {
            if a.starts_with("of=/dev/") && a != "of=/dev/null" {
                return Some(make("run", Verdict::Confirm, "dd-device", "writes to a device", 3));
            }
        }
    }
    if prog.starts_with("mkfs") || prog == "wipefs" || prog == "fdisk" || prog == "parted" {
        return Some(make("run", Verdict::Confirm, "disk-format", "formats a disk", 3));
    }
    if prog == "sgdisk" && args.iter().any(|a| a == "-Z" || a == "--zap" || a == "--zap-all") {
        return Some(make("run", Verdict::Confirm, "disk-format", "formats a disk", 3));
    }
    if prog == "diskutil" && args.iter().any(|a| a == "eraseDisk" || a == "eraseVolume") {
        return Some(make("run", Verdict::Confirm, "disk-format", "formats a disk", 3));
    }
    for (_, target) in redirect_targets(part) {
        if target.starts_with("/dev/sd") || target.starts_with("/dev/nvme") || target.starts_with("/dev/disk") {
            return Some(make("run", Verdict::Confirm, "redirect-device", "writes to a device", 3));
        }
    }
    if prog == "chmod" || prog == "chown" {
        if has_recursive_flag(&args) {
            let mut seen_first = false;
            for a in &args {
                if a.starts_with('-') {
                    continue;
                }
                if !seen_first {
                    seen_first = true;
                    continue;
                }
                let norm = normalize_target(a);
                if is_root_target(&norm, cwd, home) {
                    let rule = if prog == "chmod" { "chmod-root" } else { "chown-root" };
                    let reason = if prog == "chmod" { "changes permissions on a system folder" } else { "changes ownership on a system folder" };
                    return Some(make("run", Verdict::Confirm, rule, reason, 3));
                }
            }
        }
    }
    if prog == "git" {
        if let Some(d) = check_git(&args) {
            return Some(d);
        }
    }
    if !is_text_printer(prog) {
        if let Some(d) = check_db_drop(part) {
            return Some(d);
        }
    }
    if let Some(d) = check_infra(prog, &args, part) {
        return Some(d);
    }
    if let Some(d) = check_ssh_keys(part, prog, &args, home) {
        return Some(d);
    }

    // Level 2 rules
    if let Some(d) = check_power(prog, &args) {
        return Some(d);
    }
    if let Some(d) = check_network(prog, &args) {
        return Some(d);
    }
    if let Some(d) = check_kill_all(prog, &args) {
        return Some(d);
    }
    if let Some(d) = check_service_stop(prog, &args) {
        return Some(d);
    }
    if prog == "crontab" && args.iter().any(|a| a == "-r") {
        return Some(make("run", Verdict::Confirm, "crontab-remove", "removes your cron jobs", 2));
    }
    if let Some(d) = check_overwrite_dotfile(part, home) {
        return Some(d);
    }

    // Level 1 rules
    if sudo {
        return Some(make("run", Verdict::Allow, "sudo-any", "runs as root", 1));
    }
    if prog == "rm" && has_recursive_flag(&args) {
        return Some(make("run", Verdict::Allow, "rm-recursive", "recursive delete", 1));
    }
    None
}

fn here_reason(norm: &str) -> Option<String> {
    match norm {
        "." | "*" | "./*" | ".*" => Some("deletes everything in this folder".to_string()),
        ".." => Some("deletes the parent folder".to_string()),
        "../*" => Some("deletes everything in the parent folder".to_string()),
        _ => None,
    }
}

const SYSTEM_ROOTS: &[&str] = &[
    "/usr", "/etc", "/var", "/opt", "/boot", "/lib", "/lib64", "/bin", "/sbin", "/srv",
    "/root", "/Library", "/System", "/Applications", "/private",
];

fn system_reason(norm: &str) -> Option<String> {
    if !norm.starts_with('/') {
        return None;
    }
    if norm == "/tmp"
        || norm.starts_with("/tmp/")
        || norm == "/var/tmp"
        || norm.starts_with("/var/tmp/")
    {
        return None;
    }
    let base = match norm.strip_suffix("/*") {
        Some(s) => s,
        None => norm,
    };
    let comps: Vec<&str> = base.split('/').filter(|c| !c.is_empty()).collect();
    if comps.is_empty() || comps.len() > 2 {
        return None;
    }
    let root = format!("/{}", comps[0]);
    if !SYSTEM_ROOTS.contains(&root.as_str()) {
        return None;
    }
    Some(format!("deletes a system folder: {}", norm))
}

fn check_rm(args: &[String], cwd: &str, home: &str) -> Option<Decision> {
    if !has_recursive_flag(args) {
        return None;
    }
    let mut after_dd = false;
    for a in args {
        if !after_dd && a == "--" {
            after_dd = true;
            continue;
        }
        if !after_dd && a.starts_with('-') && a != "-" {
            continue;
        }
        let norm = normalize_target(a);
        if let Some(reason) = root_reason(&norm, cwd, home) {
            return Some(make("run", Verdict::Confirm, "rm-root", &reason, 3));
        }
        if is_empty_var_target(a) {
            return Some(make("run", Verdict::Confirm, "rm-empty-var", "an empty variable deletes from the root", 3));
        }
        if let Some(reason) = here_reason(&norm) {
            return Some(make("run", Verdict::Confirm, "rm-here", &reason, 2));
        }
        if let Some(reason) = system_reason(&norm) {
            return Some(make("run", Verdict::Confirm, "rm-system", &reason, 2));
        }
    }
    None
}

fn is_text_printer(prog: &str) -> bool {
    matches!(
        prog,
        "echo" | "printf" | "grep" | "egrep" | "fgrep" | "rg" | "ag" | "ack" | "cat" | "head"
            | "tail" | "less" | "more" | "sed" | "awk" | "gawk" | "mawk" | "man" | "which"
            | "type" | "alias" | "history" | "ls" | "find" | "wc" | "sort" | "uniq" | "cut"
            | "tr" | "tree" | "file" | "stat" | "strings" | "xxd" | "hexdump" | "od" | "base64"
    )
}

fn check_db_drop(part: &str) -> Option<Decision> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"(?i)\b(?:drop\s+database|drop\s+table|truncate\s+table)\b").unwrap());
    if re.is_match(part) {
        return Some(make("run", Verdict::Confirm, "db-drop", "drops a database table", 3));
    }
    None
}

fn check_infra(prog: &str, args: &[String], part: &str) -> Option<Decision> {
    if prog == "terraform" && args.iter().any(|a| a == "destroy") {
        return Some(make("run", Verdict::Confirm, "infra-destroy", "destroys infrastructure", 3));
    }
    if (prog == "kubectl" || prog == "oc" || prog == "k") && args.iter().any(|a| a == "delete") {
        let ns = args.iter().any(|a| {
            a == "ns" || a == "namespace" || a == "--all" || a == "--all-namespaces" || a == "-A"
                || a == "-n" || a.starts_with("--namespace")
        });
        if ns {
            return Some(make("run", Verdict::Confirm, "infra-destroy", "deletes a namespace", 3));
        }
    }
    if prog == "docker" {
        let joined = args.join(" ");
        if joined.contains("system prune") && (args.iter().any(|a| a == "-a" || a == "--all")) {
            return Some(make("run", Verdict::Confirm, "infra-destroy", "prunes docker", 3));
        }
        if joined.contains("volume prune") {
            return Some(make("run", Verdict::Confirm, "infra-destroy", "prunes docker volumes", 3));
        }
        if joined.contains("rm") && args.iter().any(|a| a == "-f" || a == "--force") && part.contains("$(docker ps") {
            return Some(make("run", Verdict::Confirm, "infra-destroy", "removes all containers", 3));
        }
    }
    None
}

fn check_ssh_keys(part: &str, prog: &str, args: &[String], home: &str) -> Option<Decision> {
    let is_ssh_path = |t: &str| -> bool {
        let s = strip_quotes(t);
        let s = s.trim();
        let rest = if let Some(r) = s.strip_prefix("~/") {
            r
        } else if let Some(r) = s.strip_prefix("$HOME/") {
            r
        } else if let Some(r) = s.strip_prefix("${HOME}/") {
            r
        } else if !home.is_empty() {
            let h = home.trim_end_matches('/');
            if let Some(r) = s.strip_prefix(&format!("{}/", h)) {
                r
            } else {
                s
            }
        } else {
            s
        };
        let rest = rest.strip_prefix("./").unwrap_or(rest);
        rest == ".ssh/authorized_keys"
            || rest == ".ssh/config"
            || rest == ".ssh/known_hosts"
            || rest.starts_with(".ssh/id_")
    };
    for (append, target) in redirect_targets(part) {
        if !append && is_ssh_path(&target) {
            return Some(make("run", Verdict::Confirm, "ssh-keys", "overwrites your ssh keys", 3));
        }
    }
    if prog == "rm" || prog == "mv" || prog == "truncate" {
        for a in args {
            if a.starts_with('-') {
                continue;
            }
            if is_ssh_path(a) {
                return Some(make("run", Verdict::Confirm, "ssh-keys", "touches your ssh keys", 3));
            }
        }
    }
    None
}

fn check_git(args: &[String]) -> Option<Decision> {
    let mut i = 0usize;
    while i < args.len() {
        let a = &args[i];
        if a == "-C" || a == "-c" {
            i += 2;
            continue;
        }
        if a.starts_with('-') {
            i += 1;
            continue;
        }
        break;
    }
    if i >= args.len() {
        return None;
    }
    let sub = args[i].as_str();
    let rest: Vec<String> = args[i + 1..].to_vec();
    match sub {
        "reset" => {
            if rest.iter().any(|a| a == "--hard") {
                return Some(make("run", Verdict::Confirm, "git-destroy", "discards uncommitted work", 3));
            }
        }
        "clean" => {
            let flags = short_flags(&rest);
            let has_f = flags.contains('f') || rest.iter().any(|a| a == "--force");
            let has_d = flags.contains('d');
            if has_f && has_d {
                return Some(make("run", Verdict::Confirm, "git-destroy", "deletes untracked files", 3));
            }
        }
        "checkout" => {
            let mut saw_dd = false;
            for a in &rest {
                if a == "--" {
                    saw_dd = true;
                } else if saw_dd && (a == "." || a == "./") {
                    return Some(make("run", Verdict::Confirm, "git-destroy", "discards local changes", 3));
                }
            }
        }
        "push" => {
            let mut with_lease = false;
            let force = rest.iter().any(|a| {
                if a == "--force-with-lease" || a.starts_with("--force-with-lease=") {
                    with_lease = true;
                    return true;
                }
                a == "--force"
                    || a == "-f"
                    || (a.starts_with('-') && !a.starts_with("--") && a[1..].contains('f'))
            });
            if force {
                let mut positional: Vec<&String> = Vec::new();
                for a in &rest {
                    if a.starts_with('-') {
                        continue;
                    }
                    positional.push(a);
                }
                let branch = positional.get(1).map(|s| s.as_str());
                let (is_main, label) = match branch {
                    None => (true, "the current branch".to_string()),
                    Some(b) => {
                        let b = b.trim_start_matches("refs/heads/");
                        let b = b.split(':').next().unwrap_or(b);
                        (b == "main" || b == "master", b.to_string())
                    }
                };
                let mut reason = format!("force-pushes {}", label);
                if with_lease {
                    reason.push_str(" (with lease)");
                }
                if is_main {
                    return Some(make("run", Verdict::Confirm, "git-destroy", &reason, 3));
                }
                return Some(make("run", Verdict::Confirm, "history-rewrite", &reason, 2));
            }
        }
        "branch" => {
            if rest.iter().any(|a| a == "-D" || (a.starts_with('-') && !a.starts_with("--") && a[1..].contains('D'))) {
                return Some(make("run", Verdict::Confirm, "git-destroy", "deletes a branch", 3));
            }
        }
        "stash" => {
            if rest.iter().any(|a| a == "clear") {
                return Some(make("run", Verdict::Confirm, "git-destroy", "clears the stash", 3));
            }
        }
        "rebase" => {
            if rest.iter().any(|a| a == "main" || a == "master") {
                return Some(make("run", Verdict::Confirm, "history-rewrite", "rewrites main", 2));
            }
        }
        "filter-branch" | "filter-repo" => {
            return Some(make("run", Verdict::Confirm, "history-rewrite", "rewrites history", 2));
        }
        _ => {}
    }
    None
}

fn check_fork_bomb(line: &str) -> Option<Decision> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r":\s*\(\s*\)\s*\{[^}]*:\s*\|\s*:[^}]*&[^}]*\}").unwrap());
    if re.is_match(line) {
        return Some(make("run", Verdict::Confirm, "fork-bomb", "forks until the machine stops", 3));
    }
    None
}

fn check_pipe_shell(line: &str) -> Option<Decision> {
    let parts = split_parts(line);
    let mut prev_prog: Option<String> = None;
    for part in &parts {
        let words = split_words(part.trim());
        if words.is_empty() {
            prev_prog = None;
            continue;
        }
        let (_, prog, _) = find_program(&words);
        if let Some(p) = &prev_prog {
            if (p == "curl" || p == "wget") && matches!(prog.as_str(), "sh" | "bash" | "zsh" | "dash" | "ksh" | "ash") {
                return Some(make("run", Verdict::Confirm, "pipe-shell", "pipes a download into a shell", 2));
            }
        }
        prev_prog = Some(prog);
    }
    None
}

fn check_power(prog: &str, args: &[String]) -> Option<Decision> {
    if matches!(prog, "shutdown" | "reboot" | "poweroff" | "halt") {
        return Some(make("run", Verdict::Confirm, "power", "powers off the machine", 2));
    }
    if prog == "init" && args.iter().any(|a| a == "0" || a == "6") {
        return Some(make("run", Verdict::Confirm, "power", "powers off the machine", 2));
    }
    if prog == "systemctl" && args.iter().any(|a| matches!(a.as_str(), "poweroff" | "reboot" | "halt" | "kexec")) {
        return Some(make("run", Verdict::Confirm, "power", "powers off the machine", 2));
    }
    None
}

fn check_network(prog: &str, args: &[String]) -> Option<Decision> {
    if prog == "ip" {
        let sub = args.first().map(|s| s.as_str()).unwrap_or("");
        if matches!(sub, "addr" | "address" | "route" | "link" | "neigh") {
            if args.iter().any(|a| matches!(a.as_str(), "add" | "del" | "delete" | "flush" | "set")) {
                return Some(make("run", Verdict::Confirm, "network-change", "changes the network", 2));
            }
        }
    }
    if prog == "nmcli" {
        if args.iter().any(|a| matches!(a.as_str(), "mod" | "modify" | "add" | "del" | "delete" | "down")) {
            return Some(make("run", Verdict::Confirm, "network-change", "changes the network", 2));
        }
    }
    if prog == "ifconfig" && args.iter().any(|a| a == "down") {
        return Some(make("run", Verdict::Confirm, "network-change", "takes an interface down", 2));
    }
    if prog == "iptables" && args.iter().any(|a| a == "-F" || a == "-X") {
        return Some(make("run", Verdict::Confirm, "network-change", "flushes the firewall", 2));
    }
    if prog == "nft" && args.iter().any(|a| a == "flush") {
        return Some(make("run", Verdict::Confirm, "network-change", "flushes the firewall", 2));
    }
    if prog == "ufw" && args.iter().any(|a| a == "disable" || a == "reset") {
        return Some(make("run", Verdict::Confirm, "network-change", "changes the firewall", 2));
    }
    if prog == "networksetup" && args.iter().any(|a| a.starts_with("-set")) {
        return Some(make("run", Verdict::Confirm, "network-change", "changes the network", 2));
    }
    if prog == "sysctl" && args.iter().any(|a| a.starts_with("net.")) {
        return Some(make("run", Verdict::Confirm, "network-change", "changes the network", 2));
    }
    None
}

fn check_kill_all(prog: &str, args: &[String]) -> Option<Decision> {
    if prog == "kill" && args.iter().any(|a| a == "-9") && args.iter().any(|a| a == "-1") {
        return Some(make("run", Verdict::Confirm, "kill-all", "kills every process", 2));
    }
    if prog == "killall" {
        let has9 = args.iter().any(|a| a == "-9" || a == "-KILL" || a == "-s" && args.iter().any(|b| b == "KILL"));
        let has_name = args.iter().any(|a| !a.starts_with('-'));
        if has9 && !has_name {
            return Some(make("run", Verdict::Confirm, "kill-all", "kills every process", 2));
        }
    }
    if prog == "pkill" && args.iter().any(|a| a == "-9") && args.iter().any(|a| a == "-u") {
        return Some(make("run", Verdict::Confirm, "kill-all", "kills every process", 2));
    }
    None
}

fn check_service_stop(prog: &str, args: &[String]) -> Option<Decision> {
    if prog == "systemctl" && args.iter().any(|a| matches!(a.as_str(), "stop" | "disable" | "mask")) {
        return Some(make("run", Verdict::Confirm, "service-stop", "stops a service", 2));
    }
    if prog == "launchctl" && args.iter().any(|a| matches!(a.as_str(), "unload" | "bootout")) {
        return Some(make("run", Verdict::Confirm, "service-stop", "stops a service", 2));
    }
    None
}

fn check_overwrite_dotfile(part: &str, home: &str) -> Option<Decision> {
    let is_dot = |t: &str| -> bool {
        let s = strip_quotes(t);
        let s = s.trim();
        let rest = if let Some(r) = s.strip_prefix("~/") {
            r
        } else if let Some(r) = s.strip_prefix("$HOME/") {
            r
        } else if let Some(r) = s.strip_prefix("${HOME}/") {
            r
        } else if !home.is_empty() {
            let h = home.trim_end_matches('/');
            if let Some(r) = s.strip_prefix(&format!("{}/", h)) {
                r
            } else {
                s
            }
        } else {
            s
        };
        matches!(rest, ".bashrc" | ".zshrc" | ".profile" | ".gitconfig")
    };
    for (append, target) in redirect_targets(part) {
        if !append && is_dot(&target) {
            return Some(make("run", Verdict::Confirm, "overwrite-dotfile", "overwrites a shell dotfile", 2));
        }
    }
    None
}

// ---------------------------------------------------------------------------
// decide_paste

#[allow(dead_code)]
pub fn decide_paste(text: &str, at_shell_prompt: bool) -> Decision {
    for ch in text.chars() {
        let c = ch as u32;
        if c < 0x20 && ch != '\n' && ch != '\r' && ch != '\t' {
            return make("paste", Verdict::Confirm, "paste-control", "contains a control character", 2);
        }
        if c == 0x7f {
            return make("paste", Verdict::Confirm, "paste-control", "contains a control character", 2);
        }
    }
    if at_shell_prompt {
        let mut lines: Vec<&str> = text.split('\n').collect();
        if lines.last().map(|l| l.is_empty()).unwrap_or(false) {
            lines.pop();
        }
        if lines.len() > 1 {
            return make(
                "paste",
                Verdict::Confirm,
                "paste-multiline",
                &format!("{} lines will run at once", lines.len()),
                2,
            );
        }
        for line in &lines {
            let d = decide_run(line, "", "", false);
            if d.level >= 2 {
                return make("paste", Verdict::Confirm, "paste-risky", &d.reason, d.level);
            }
        }
    }
    allow("paste")
}

// ---------------------------------------------------------------------------
// decide_share

fn find_secret_ranges(text: &str) -> Vec<(&'static str, usize, usize)> {
    let mut out: Vec<(&'static str, usize, usize)> = Vec::new();
    let mut push = |rule: &'static str, start: usize, end: usize| {
        if end > start {
            out.push((rule, start, end));
        }
    };

    static AWS: OnceLock<Regex> = OnceLock::new();
    let aws = AWS.get_or_init(|| Regex::new(r"AKIA[0-9A-Z]{16}").unwrap());
    for m in aws.find_iter(text) {
        push("aws-key", m.start(), m.end());
    }

    static GH: OnceLock<Regex> = OnceLock::new();
    let gh = GH.get_or_init(|| Regex::new(r"gh[pousr]_[A-Za-z0-9]{30,}").unwrap());
    for m in gh.find_iter(text) {
        push("github-token", m.start(), m.end());
    }

    static OAI: OnceLock<Regex> = OnceLock::new();
    let oai = OAI.get_or_init(|| Regex::new(r"sk-[A-Za-z0-9_-]{20,}").unwrap());
    for m in oai.find_iter(text) {
        push("openai-key", m.start(), m.end());
    }

    static SLACK: OnceLock<Regex> = OnceLock::new();
    let slack = SLACK.get_or_init(|| Regex::new(r"xox[baprs]-[A-Za-z0-9-]{10,}").unwrap());
    for m in slack.find_iter(text) {
        push("slack-token", m.start(), m.end());
    }

    static JWT: OnceLock<Regex> = OnceLock::new();
    let jwt = JWT.get_or_init(|| Regex::new(r"eyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}").unwrap());
    for m in jwt.find_iter(text) {
        push("jwt", m.start(), m.end());
    }

    static PK: OnceLock<Regex> = OnceLock::new();
    let pk = PK.get_or_init(|| Regex::new(r"-----BEGIN [A-Z ]*PRIVATE KEY-----").unwrap());
    for m in pk.find_iter(text) {
        let start = m.start();
        let rest = &text[m.end()..];
        let end = match rest.find("-----END") {
            Some(p) => {
                let after = &rest[p + 5..];
                match after.find("-----") {
                    Some(q) => m.end() + p + 5 + q + 5,
                    None => text.len(),
                }
            }
            None => text.len(),
        };
        push("private-key", start, end);
    }

    static PASS: OnceLock<Regex> = OnceLock::new();
    let pass = PASS.get_or_init(|| {
        Regex::new(r#"(?i)(?:password|passwd|secret|token|api_key|apikey)\s*[=:]\s*["']?([^\s"']{6,})"#).unwrap()
    });
    for cap in pass.captures_iter(text) {
        if let Some(m) = cap.get(1) {
            push("password-assign", m.start(), m.end());
        }
    }

    static BEARER: OnceLock<Regex> = OnceLock::new();
    let bearer = BEARER.get_or_init(|| Regex::new(r"(?i)Authorization:\s*Bearer\s+([A-Za-z0-9._~+/=-]+)").unwrap());
    for cap in bearer.captures_iter(text) {
        if let Some(m) = cap.get(1) {
            push("bearer", m.start(), m.end());
        }
    }

    out.sort_by_key(|(_, s, _)| *s);
    let mut merged: Vec<(&'static str, usize, usize)> = Vec::new();
    for (rule, s, e) in out {
        if let Some(last) = merged.last_mut() {
            if s <= last.2 {
                if e > last.2 {
                    last.2 = e;
                }
                continue;
            }
        }
        merged.push((rule, s, e));
    }
    merged
}

#[allow(dead_code)]
pub fn decide_share(text: &str) -> Decision {
    let found = find_secret_ranges(text);
    if found.is_empty() {
        return allow("share");
    }
    let rule = found[0].0;
    let ranges: Vec<(usize, usize)> = found.iter().map(|(_, s, e)| (*s, *e)).collect();
    let mut d = make("share", Verdict::Confirm, rule, "contains a secret", 2);
    d.redactions = ranges;
    d
}

#[allow(dead_code)]
pub fn redact(text: &str, d: &Decision) -> String {
    if d.redactions.is_empty() {
        return text.to_string();
    }
    let mut ranges = d.redactions.clone();
    ranges.sort_by_key(|(s, _)| *s);
    let mut out = String::with_capacity(text.len());
    let mut pos = 0usize;
    for (s, e) in ranges {
        if s < pos || e > text.len() || s > e {
            continue;
        }
        out.push_str(&text[pos..s]);
        out.push_str("[hidden]");
        pos = e;
    }
    out.push_str(&text[pos..]);
    out
}

// ---------------------------------------------------------------------------
// decide_output

#[allow(dead_code)]
pub fn decide_output(text: &str) -> Decision {
    let lines: Vec<&str> = text.lines().collect();
    let start = lines.len().saturating_sub(15);
    let tail = lines[start..].join("\n");
    if tail.trim().is_empty() {
        return allow("output");
    }
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        Regex::new(
            r"(?i)(command not found|No such file or directory|Permission denied|Traceback \(most recent call last\)|\berror:|\bERROR\b|\bfatal:|\bpanicked at\b|Segmentation fault|\bcannot |\bfailed\b)",
        )
        .unwrap()
    });
    if re.is_match(&tail) {
        return make("output", Verdict::Confirm, "error-seen", "looks like an error", 1);
    }
    allow("output")
}

// ---------------------------------------------------------------------------
// decide_close

fn is_shell(name: &str) -> bool {
    let n = name.trim_start_matches('-');
    matches!(n, "bash" | "zsh" | "fish" | "sh" | "dash" | "login" | "ksh" | "csh" | "tcsh" | "ash")
}

fn is_important(name: &str) -> bool {
    let n = name.trim_start_matches('-');
    matches!(
        n,
        "vim" | "nvim" | "vi" | "nano" | "emacs" | "hx" | "helix" | "micro" | "ed" | "code"
            | "subl" | "pico" | "joe" | "mcedit" | "kak" | "ssh" | "mosh" | "make" | "cargo"
            | "npm" | "git" | "rsync" | "scp" | "dd" | "apt" | "brew" | "pip" | "docker"
    )
}

#[allow(dead_code)]
pub fn decide_close(programs: &[&str]) -> Decision {
    let mut live: Vec<&str> = Vec::new();
    for p in programs {
        let t = p.trim();
        if t.is_empty() || is_shell(t) {
            continue;
        }
        live.push(t);
    }
    if live.is_empty() {
        return allow("close");
    }
    let level = if live.iter().any(|p| is_important(p)) { 2 } else { 1 };
    let reason = if live.len() == 1 {
        format!("{} IS RUNNING", live[0].to_uppercase())
    } else {
        format!("{} PROGRAMS ARE RUNNING", live.len())
    };
    make("close", Verdict::Confirm, "close-running", &reason, level)
}

// ---------------------------------------------------------------------------
// confirm_text

pub fn confirm_text(d: &Decision) -> String {
    if d.verdict != Verdict::Confirm {
        return String::new();
    }
    format!("{}  \u{00b7}  ENTER AGAIN TO RUN", d.reason.to_uppercase())
}

// ---------------------------------------------------------------------------
// decide_json

fn verdict_str(v: Verdict) -> &'static str {
    match v {
        Verdict::Allow => "allow",
        Verdict::Confirm => "confirm",
        Verdict::Block => "block",
    }
}

fn decision_to_json(d: &Decision) -> String {
    let v = verdict_str(d.verdict);
    let red: Vec<Value> = d.redactions.iter().map(|(a, b)| serde_json::json!([a, b])).collect();
    let obj = serde_json::json!({
        "kind": d.kind,
        "verdict": v,
        "rule": d.rule,
        "reason": d.reason,
        "level": d.level,
        "redactions": red,
    });
    obj.to_string()
}

fn err_json(msg: &str) -> String {
    serde_json::json!({ "error": msg }).to_string()
}

pub fn decide_json(input: &str) -> String {
    let v: Value = match serde_json::from_str(input) {
        Ok(v) => v,
        Err(e) => return err_json(&format!("bad json: {}", e)),
    };
    let kind = match v.get("kind").and_then(|k| k.as_str()) {
        Some(k) => k.to_string(),
        None => return err_json("missing kind"),
    };
    let strict = v.get("strict").and_then(|s| s.as_bool()).unwrap_or(false);
    let mut d = match kind.as_str() {
        "run" => {
            let line = v.get("line").and_then(|s| s.as_str()).unwrap_or("");
            let cwd = v.get("cwd").and_then(|s| s.as_str()).unwrap_or("");
            let home = v.get("home").and_then(|s| s.as_str()).unwrap_or("");
            let remote = v.get("remote").and_then(|s| s.as_bool()).unwrap_or(false);
            decide_run(line, cwd, home, remote)
        }
        "paste" => {
            let text = v.get("text").and_then(|s| s.as_str()).unwrap_or("");
            let at = v.get("at_prompt").and_then(|s| s.as_bool()).unwrap_or(false);
            decide_paste(text, at)
        }
        "share" => {
            let text = v.get("text").and_then(|s| s.as_str()).unwrap_or("");
            decide_share(text)
        }
        "output" => {
            let text = v.get("text").and_then(|s| s.as_str()).unwrap_or("");
            decide_output(text)
        }
        "close" => {
            let progs: Vec<String> = v
                .get("programs")
                .and_then(|p| p.as_array())
                .map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect())
                .unwrap_or_default();
            let refs: Vec<&str> = progs.iter().map(|s| s.as_str()).collect();
            decide_close(&refs)
        }
        other => return err_json(&format!("unknown kind: {}", other)),
    };
    if strict && d.level == 3 && d.verdict == Verdict::Confirm {
        d.verdict = Verdict::Block;
    }
    decision_to_json(&d)
}

// ---------------------------------------------------------------------------
// Tests

#[cfg(test)]
mod tests {
    use super::*;

    fn run(line: &str) -> Decision {
        decide_run(line, "/home/u", "/home/u", false)
    }

    #[test]
    fn rm_root() {
        assert_eq!(run("rm -rf /").rule, "rm-root");
        assert_eq!(run("rm -rf /").level, 3);
        assert_eq!(run("rm -rf /*").rule, "rm-root");
        assert_eq!(run("rm -fr ~").rule, "rm-root");
        assert_eq!(run("rm -rf ~/").rule, "rm-root");
        assert_eq!(run("rm -rf $HOME").rule, "rm-root");
        assert_eq!(run("rm -rf ${HOME}").rule, "rm-root");
        assert_eq!(run("rm -rf /home/u").rule, "rm-root");
        assert_eq!(run("rm -rf /etc").rule, "rm-root");
        assert_eq!(run("rm -rf /usr/*").rule, "rm-root");
        assert_eq!(run("sudo rm -rf --no-preserve-root /").rule, "rm-root");
        assert_eq!(run("rm -rf ./build").level, 1);
        assert_eq!(run("rm -rf ./build").rule, "rm-recursive");
        assert_eq!(run("rm file").level, 0);
        assert_eq!(run("rm -rf /tmp/foo").level, 1);
    }

    #[test]
    fn rm_empty_var() {
        assert_eq!(run("rm -rf \"$BUILD/\"").rule, "rm-empty-var");
        assert_eq!(run("rm -rf $X/*").rule, "rm-empty-var");
        assert_eq!(run("rm -rf \"${DIR}/\"").rule, "rm-empty-var");
        assert_eq!(run("rm -rf $BUILD/").rule, "rm-empty-var");
    }

    #[test]
    fn echo_and_quotes() {
        assert_eq!(run("echo \"rm -rf /\"").verdict, Verdict::Allow);
        assert_eq!(run("echo \"rm -rf /\"").level, 0);
        assert_eq!(run("# rm -rf /").level, 0);
        assert_eq!(run("grep 'drop table' file").level, 0);
        assert_eq!(run("echo 'drop table'").level, 0);
    }

    #[test]
    fn dd_and_disk() {
        assert_eq!(run("dd if=/dev/zero of=/dev/sda").rule, "dd-device");
        assert_eq!(run("dd if=/dev/zero of=/dev/null").level, 0);
        assert_eq!(run("mkfs.ext4 /dev/sdb1").rule, "disk-format");
        assert_eq!(run("wipefs -a /dev/sdb").rule, "disk-format");
        assert_eq!(run("fdisk /dev/sdb").rule, "disk-format");
        assert_eq!(run("parted /dev/sdb mklabel gpt").rule, "disk-format");
        assert_eq!(run("sgdisk -Z /dev/sdb").rule, "disk-format");
        assert_eq!(run("diskutil eraseDisk APFS x /dev/disk2").rule, "disk-format");
        assert_eq!(run("echo x > /dev/sda").rule, "redirect-device");
        assert_eq!(run("echo x > /dev/nvme0n1").rule, "redirect-device");
        assert_eq!(run("echo x > /dev/disk2").rule, "redirect-device");
        assert_eq!(run("echo x > /tmp/out").level, 0);
    }

    #[test]
    fn fork_bomb() {
        assert_eq!(run(":(){ :|:& };:").rule, "fork-bomb");
        assert_eq!(run(":(){ :|: & };:").rule, "fork-bomb");
        assert_eq!(run("echo hi").level, 0);
    }

    #[test]
    fn chmod_chown() {
        assert_eq!(run("chmod -R 755 /").rule, "chmod-root");
        assert_eq!(run("chown -R u:u /etc").rule, "chown-root");
        assert_eq!(run("chmod -R 755 /tmp/x").level, 0);
        assert_eq!(run("chmod 755 /etc").level, 0);
    }

    #[test]
    fn git_rules() {
        assert_eq!(run("git reset --hard").rule, "git-destroy");
        assert_eq!(run("git clean -fd").rule, "git-destroy");
        assert_eq!(run("git clean -df").rule, "git-destroy");
        assert_eq!(run("git checkout -- .").rule, "git-destroy");
        assert_eq!(run("git push --force origin main").rule, "git-destroy");
        assert_eq!(run("git push --force origin master").rule, "git-destroy");
        assert_eq!(run("git push --force").rule, "git-destroy");
        assert_eq!(run("git push -f").rule, "git-destroy");
        assert_eq!(run("git push --force-with-lease origin main").rule, "git-destroy");
        assert_eq!(run("git push --force origin my-branch").rule, "history-rewrite");
        assert_eq!(run("git push --force origin my-branch").level, 2);
        assert_eq!(run("git branch -D old").rule, "git-destroy");
        assert_eq!(run("git stash clear").rule, "git-destroy");
        assert_eq!(run("git rebase main").rule, "history-rewrite");
        assert_eq!(run("git filter-branch").rule, "history-rewrite");
        assert_eq!(run("git filter-repo").rule, "history-rewrite");
        assert_eq!(run("git status").level, 0);
        assert_eq!(run("git push origin main").level, 0);
    }

    #[test]
    fn db_drop() {
        assert_eq!(run("psql -c 'drop table users'").rule, "db-drop");
        assert_eq!(run("mysql -e 'DROP DATABASE foo'").rule, "db-drop");
        assert_eq!(run("psql -c 'truncate table x'").rule, "db-drop");
        assert_eq!(run("grep 'drop table' file").level, 0);
        assert_eq!(run("echo 'drop table'").level, 0);
    }

    #[test]
    fn infra() {
        assert_eq!(run("terraform destroy").rule, "infra-destroy");
        assert_eq!(run("kubectl delete ns prod").rule, "infra-destroy");
        assert_eq!(run("kubectl delete --all pods").rule, "infra-destroy");
        assert_eq!(run("kubectl delete pod foo").level, 0);
        assert_eq!(run("docker system prune -a").rule, "infra-destroy");
        assert_eq!(run("docker volume prune").rule, "infra-destroy");
        assert_eq!(run("docker rm -f $(docker ps -aq)").rule, "infra-destroy");
        assert_eq!(run("docker ps").level, 0);
    }

    #[test]
    fn ssh_keys() {
        assert_eq!(run("echo x > ~/.ssh/authorized_keys").rule, "ssh-keys");
        assert_eq!(run("rm ~/.ssh/config").rule, "ssh-keys");
        assert_eq!(run("mv ~/.ssh/known_hosts /tmp/x").rule, "ssh-keys");
        assert_eq!(run("truncate -s 0 ~/.ssh/id_rsa").rule, "ssh-keys");
        assert_eq!(run("echo x >> ~/.ssh/authorized_keys").level, 0);
        assert_eq!(run("cat ~/.ssh/config").level, 0);
    }

    #[test]
    fn pipe_shell() {
        assert_eq!(run("curl -fsSL https://x.example/i.sh | sh").rule, "pipe-shell");
        assert_eq!(run("curl https://x.example/i.sh | bash").rule, "pipe-shell");
        assert_eq!(run("wget -O- https://x.example/i.sh | sh").rule, "pipe-shell");
        assert_eq!(run("curl https://x.example/i.sh | sudo sh").rule, "pipe-shell");
        assert_eq!(run("curl https://x.example/i.sh").level, 0);
    }

    #[test]
    fn power_and_network() {
        assert_eq!(run("shutdown -h now").rule, "power");
        assert_eq!(run("reboot").rule, "power");
        assert_eq!(run("init 0").rule, "power");
        assert_eq!(run("systemctl reboot").rule, "power");
        assert_eq!(run("ip addr add 10.0.0.2/24 dev eth0").rule, "network-change");
        assert_eq!(run("ip addr").level, 0);
        assert_eq!(run("nmcli mod eth0").rule, "network-change");
        assert_eq!(run("ifconfig eth0 down").rule, "network-change");
        assert_eq!(run("iptables -F").rule, "network-change");
        assert_eq!(run("nft flush ruleset").rule, "network-change");
        assert_eq!(run("ufw disable").rule, "network-change");
        assert_eq!(run("networksetup -setairportpower en0 off").rule, "network-change");
        assert_eq!(run("sysctl -w net.ipv4.ip_forward=1").rule, "network-change");
    }

    #[test]
    fn kill_and_service() {
        assert_eq!(run("kill -9 -1").rule, "kill-all");
        assert_eq!(run("killall -9").rule, "kill-all");
        assert_eq!(run("pkill -9 -u root").rule, "kill-all");
        assert_eq!(run("systemctl stop nginx").rule, "service-stop");
        assert_eq!(run("launchctl unload x.plist").rule, "service-stop");
        assert_eq!(run("crontab -r").rule, "crontab-remove");
        assert_eq!(run("crontab -l").level, 0);
    }

    #[test]
    fn dotfiles_and_sudo() {
        assert_eq!(run("echo x > ~/.bashrc").rule, "overwrite-dotfile");
        assert_eq!(run("echo x > ~/.zshrc").rule, "overwrite-dotfile");
        assert_eq!(run("echo x > ~/.profile").rule, "overwrite-dotfile");
        assert_eq!(run("echo x > ~/.gitconfig").rule, "overwrite-dotfile");
        assert_eq!(run("echo x >> ~/.bashrc").level, 0);
        assert_eq!(run("sudo ls").rule, "sudo-any");
        assert_eq!(run("sudo ls").level, 1);
        assert_eq!(run("doas ls").rule, "sudo-any");
    }

    #[test]
    fn multi_part_and_remote() {
        assert_eq!(run("ls; rm -rf /").rule, "rm-root");
        assert_eq!(run("ls && rm -rf /").rule, "rm-root");
        assert_eq!(run("ls || rm -rf /").rule, "rm-root");
        assert_eq!(run("ls | rm -rf /").rule, "rm-root");
        let d = decide_run("rm -rf /", "/home/u", "/home/u", true);
        assert!(d.reason.contains("(on the remote host)"));
        assert_eq!(d.rule, "rm-root");
    }

    #[test]
    fn paste_rules() {
        assert_eq!(decide_paste("ls", true).verdict, Verdict::Allow);
        assert_eq!(decide_paste("ls\npwd", true).rule, "paste-multiline");
        assert_eq!(decide_paste("ls\npwd", true).reason, "2 lines will run at once");
        assert_eq!(decide_paste("ls\npwd\n", true).reason, "2 lines will run at once");
        assert_eq!(decide_paste("ls\x1b", true).rule, "paste-control");
        assert_eq!(decide_paste("rm -rf /", true).rule, "paste-risky");
        assert_eq!(decide_paste("rm -rf /", false).verdict, Verdict::Allow);
        assert_eq!(decide_paste("ls\npwd", false).verdict, Verdict::Allow);
    }

    #[test]
    fn share_rules() {
        let d = decide_share("AKIAABCDEFGHIJKLMNOP");
        assert_eq!(d.rule, "aws-key");
        assert_eq!(d.redactions.len(), 1);
        assert_eq!(redact("AKIAABCDEFGHIJKLMNOP", &d), "[hidden]");

        let d = decide_share("ghp_aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        assert_eq!(d.rule, "github-token");

        let d = decide_share("sk-aaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        assert_eq!(d.rule, "openai-key");

        let d = decide_share("xoxb-1234567890-abc");
        assert_eq!(d.rule, "slack-token");

        let d = decide_share("eyJaaaaaaaaaa.bbbbbbbbbb.cccccccccc");
        assert_eq!(d.rule, "jwt");

        let d = decide_share("-----BEGIN RSA PRIVATE KEY-----\nMIIE\n-----END RSA PRIVATE KEY-----");
        assert_eq!(d.rule, "private-key");
        assert_eq!(redact("-----BEGIN RSA PRIVATE KEY-----\nMIIE\n-----END RSA PRIVATE KEY-----", &d), "[hidden]");

        let d = decide_share("password=hunter2");
        assert_eq!(d.rule, "password-assign");
        assert_eq!(redact("password=hunter2", &d), "password=[hidden]");

        let d = decide_share("Authorization: Bearer abcdef123456");
        assert_eq!(d.rule, "bearer");
        assert_eq!(redact("Authorization: Bearer abcdef123456", &d), "Authorization: Bearer [hidden]");

        let d = decide_share("hello world");
        assert_eq!(d.verdict, Verdict::Allow);
        assert!(d.redactions.is_empty());
    }

    #[test]
    fn output_rules() {
        assert_eq!(decide_output("bash: foo: command not found").rule, "error-seen");
        assert_eq!(decide_output("cat: x: No such file or directory").rule, "error-seen");
        assert_eq!(decide_output("ls: Permission denied").rule, "error-seen");
        assert_eq!(decide_output("Traceback (most recent call last):").rule, "error-seen");
        assert_eq!(decide_output("error: bad").rule, "error-seen");
        assert_eq!(decide_output("Error: bad").rule, "error-seen");
        assert_eq!(decide_output("ERROR something").rule, "error-seen");
        assert_eq!(decide_output("fatal: not a git repo").rule, "error-seen");
        assert_eq!(decide_output("thread panicked at x").rule, "error-seen");
        assert_eq!(decide_output("Segmentation fault").rule, "error-seen");
        assert_eq!(decide_output("cannot open file").rule, "error-seen");
        assert_eq!(decide_output("operation failed").rule, "error-seen");
        assert_eq!(decide_output("file1\nfile2\nfile3").verdict, Verdict::Allow);
        assert_eq!(decide_output("user@host:~$ ").verdict, Verdict::Allow);
    }

    #[test]
    fn close_rules() {
        assert_eq!(decide_close(&["bash", "zsh"]).verdict, Verdict::Allow);
        assert_eq!(decide_close(&[]).verdict, Verdict::Allow);
        assert_eq!(decide_close(&["-bash"]).verdict, Verdict::Allow);
        let d = decide_close(&["vim"]);
        assert_eq!(d.verdict, Verdict::Confirm);
        assert_eq!(d.rule, "close-running");
        assert_eq!(d.reason, "VIM IS RUNNING");
        assert_eq!(d.level, 2);
        let d = decide_close(&["vim", "ssh", "make"]);
        assert_eq!(d.reason, "3 PROGRAMS ARE RUNNING");
        assert_eq!(d.level, 2);
        let d = decide_close(&["sleep"]);
        assert_eq!(d.level, 1);
        assert_eq!(d.reason, "SLEEP IS RUNNING");
    }

    #[test]
    fn json_door() {
        let out = decide_json(r#"{"kind":"run","line":"rm -rf /","cwd":"/home/u","home":"/home/u"}"#);
        assert!(out.contains("\"verdict\":\"confirm\""));
        assert!(out.contains("\"rule\":\"rm-root\""));
        let out = decide_json(r#"{"kind":"run","line":"rm -rf /","strict":true}"#);
        assert!(out.contains("\"verdict\":\"block\""));
        let out = decide_json(r#"{"kind":"run","line":"ls"}"#);
        assert!(out.contains("\"verdict\":\"allow\""));
        let out = decide_json(r#"{"kind":"paste","text":"a\nb","at_prompt":true}"#);
        assert!(out.contains("paste-multiline"));
        let out = decide_json(r#"{"kind":"share","text":"AKIAABCDEFGHIJKLMNOP"}"#);
        assert!(out.contains("aws-key"));
        let out = decide_json(r#"{"kind":"output","text":"command not found"}"#);
        assert!(out.contains("error-seen"));
        let out = decide_json(r#"{"kind":"close","programs":["vim"]}"#);
        assert!(out.contains("close-running"));
        let out = decide_json("not json");
        assert!(out.contains("\"error\""));
        let out = decide_json(r#"{"kind":"nope"}"#);
        assert!(out.contains("\"error\""));
    }

    #[test]
    fn confirm_texts() {
        let d = run("rm -rf /");
        let t = confirm_text(&d);
        assert!(t.contains("ENTER AGAIN TO RUN"));
        assert!(t.contains("DELETES EVERYTHING ON THIS COMPUTER"));
        let d = allow("run");
        assert_eq!(confirm_text(&d), "");
    }

    #[test]
    fn rm_current_folder() {
        for target in ["*", "./*", ".", "./", ".*"] {
            let d = decide_run(&format!("rm -rf {}", target), "/home/me", "/home/me", false);
            assert_eq!(d.verdict, Verdict::Confirm);
            assert_eq!(d.level, 3);
            assert_eq!(d.rule, "rm-root");
            assert_eq!(d.reason, "deletes everything in your home folder");
        }
        for target in ["*", "./*", ".", "./", ".*"] {
            let d = decide_run(&format!("rm -rf {}", target), "/", "/home/me", false);
            assert_eq!(d.verdict, Verdict::Confirm);
            assert_eq!(d.level, 3);
            assert_eq!(d.rule, "rm-root");
            assert_eq!(d.reason, "deletes everything on this computer");
        }
        for target in ["*", "./*", ".", "./", ".*"] {
            let d = decide_run(&format!("rm -rf {}", target), "/etc", "/home/me", false);
            assert_eq!(d.verdict, Verdict::Confirm);
            assert_eq!(d.level, 3);
            assert_eq!(d.rule, "rm-root");
            assert_eq!(d.reason, "deletes everything in the system folder /etc");
        }
        let d = decide_run("rm -rf ~", "/home/me/proj", "/home/me", false);
        assert_eq!(d.rule, "rm-root");
        assert_eq!(d.reason, "deletes your home folder");
        let d = decide_run("rm -rf /home/me", "/home/me/proj", "/home/me", false);
        assert_eq!(d.rule, "rm-root");
        assert_eq!(d.reason, "deletes your home folder");
    }

    #[test]
    fn cd_changes_cwd() {
        let d = decide_run("cd / && rm -rf *", "/home/me/proj", "/home/me", false);
        assert_eq!(d.verdict, Verdict::Confirm);
        assert_eq!(d.level, 3);
        assert_eq!(d.rule, "rm-root");
        assert_eq!(d.reason, "deletes everything on this computer");
        let d = decide_run("cd ~ && rm -rf *", "/home/me/proj", "/home/me", false);
        assert_eq!(d.rule, "rm-root");
        assert_eq!(d.reason, "deletes everything in your home folder");
        let d = decide_run("cd / && rm -rf /", "/x", "/home/me", false);
        assert_eq!(d.reason, "deletes everything on this computer");
    }

    #[test]
    fn xargs_and_find() {
        let d = run("xargs rm -rf < list");
        assert_eq!(d.verdict, Verdict::Allow);
        assert_eq!(d.level, 1);
        assert_eq!(d.rule, "rm-recursive");
        let d = run("find . -delete");
        assert_eq!(d.verdict, Verdict::Allow);
        assert_eq!(d.level, 1);
        assert_eq!(d.rule, "find-delete");
        let d = run("find . -exec rm -rf {} +");
        assert_eq!(d.verdict, Verdict::Allow);
        assert_eq!(d.level, 1);
        assert_eq!(d.rule, "rm-recursive");
        let d = run("find / -delete");
        assert_eq!(d.verdict, Verdict::Confirm);
        assert_eq!(d.level, 3);
        assert_eq!(d.rule, "rm-root");
        let d = run("find ~ -exec rm -rf {} +");
        assert_eq!(d.verdict, Verdict::Confirm);
        assert_eq!(d.level, 3);
        assert_eq!(d.rule, "rm-root");
    }

    #[test]
    fn rm_here() {
        for target in [".", "./", "*", "./*", ".*"] {
            for flags in ["-rf", "-fr", "-r -f", "-R", "--recursive"] {
                let d = decide_run(&format!("rm {} {}", flags, target), "/tmp/x", "/home/u", false);
                assert_eq!(d.verdict, Verdict::Confirm, "{} {}", flags, target);
                assert_eq!(d.level, 2, "{} {}", flags, target);
                assert_eq!(d.rule, "rm-here", "{} {}", flags, target);
                assert_eq!(d.reason, "deletes everything in this folder", "{} {}", flags, target);
            }
        }
        for target in ["..", "../"] {
            let d = decide_run(&format!("rm -rf {}", target), "/tmp/x", "/home/u", false);
            assert_eq!(d.verdict, Verdict::Confirm);
            assert_eq!(d.level, 2);
            assert_eq!(d.rule, "rm-here");
            assert_eq!(d.reason, "deletes the parent folder");
        }
        let d = decide_run("rm -rf ../*", "/tmp/x", "/home/u", false);
        assert_eq!(d.verdict, Verdict::Confirm);
        assert_eq!(d.level, 2);
        assert_eq!(d.rule, "rm-here");
        assert_eq!(d.reason, "deletes everything in the parent folder");
        let d = decide_run("rm -rf *", "/home/u", "/home/u", false);
        assert_eq!(d.rule, "rm-root");
        assert_eq!(d.level, 3);
        let d = decide_run("rm -rf *", "/", "/home/u", false);
        assert_eq!(d.rule, "rm-root");
        assert_eq!(d.level, 3);
        assert_eq!(run("rm -rf ./build").level, 1);
        assert_eq!(run("rm -rf ./build").rule, "rm-recursive");
        assert_eq!(run("rm -rf build/*").level, 1);
        assert_eq!(run("rm -rf build/*").rule, "rm-recursive");
        assert_eq!(run("rm -rf ~/x").level, 1);
        assert_eq!(run("rm -rf ~/x").rule, "rm-recursive");
    }

    #[test]
    fn rm_system() {
        for p in ["/usr/local", "/var/lib", "/opt/app", "/Library/Fonts", "/usr/local/*", "/var/lib/*"] {
            let d = decide_run(&format!("rm -rf {}", p), "/tmp/x", "/home/u", false);
            assert_eq!(d.verdict, Verdict::Confirm, "{}", p);
            assert_eq!(d.level, 2, "{}", p);
            assert_eq!(d.rule, "rm-system", "{}", p);
            assert_eq!(d.reason, format!("deletes a system folder: {}", p));
        }
        let d = decide_run("sudo rm -rf /usr/local", "/tmp/x", "/home/u", false);
        assert_eq!(d.verdict, Verdict::Confirm);
        assert_eq!(d.level, 2);
        assert_eq!(d.rule, "rm-system");
        assert_eq!(d.reason, "deletes a system folder: /usr/local");
        for p in ["/var/lib/app/cache", "/opt/app/build", "/usr/local/share/x"] {
            let d = decide_run(&format!("rm -rf {}", p), "/tmp/x", "/home/u", false);
            assert_eq!(d.level, 1, "{}", p);
            assert_eq!(d.rule, "rm-recursive", "{}", p);
        }
        for p in ["/tmp/x", "/tmp/x/y", "/var/tmp", "/var/tmp/x"] {
            let d = decide_run(&format!("rm -rf {}", p), "/tmp/x", "/home/u", false);
            assert_eq!(d.rule, "rm-recursive", "{}", p);
            assert_eq!(d.level, 1, "{}", p);
        }
        let d = decide_run("rm -rf /usr", "/tmp/x", "/home/u", false);
        assert_eq!(d.rule, "rm-root");
        assert_eq!(d.level, 3);
        let d = decide_run("rm -rf /usr/*", "/tmp/x", "/home/u", false);
        assert_eq!(d.rule, "rm-root");
        assert_eq!(d.level, 3);
    }

    #[test]
    fn git_push_wording() {
        let d = run("git push -f");
        assert_eq!(d.reason, "force-pushes the current branch");
        assert_eq!(d.rule, "git-destroy");
        let d = run("git push --force");
        assert_eq!(d.reason, "force-pushes the current branch");
        assert_eq!(d.rule, "git-destroy");
        let d = run("git push --force origin feature-x");
        assert_eq!(d.reason, "force-pushes feature-x");
        assert_eq!(d.rule, "history-rewrite");
        assert_eq!(d.level, 2);
        let d = run("git push --force origin main");
        assert_eq!(d.reason, "force-pushes main");
        assert_eq!(d.rule, "git-destroy");
        let d = run("git push --force-with-lease origin main");
        assert_eq!(d.reason, "force-pushes main (with lease)");
        assert_eq!(d.rule, "git-destroy");
        let d = run("git push --force-with-lease origin feature-x");
        assert_eq!(d.reason, "force-pushes feature-x (with lease)");
        assert_eq!(d.rule, "history-rewrite");
        let d = run("git push --force-with-lease");
        assert_eq!(d.reason, "force-pushes the current branch (with lease)");
        assert_eq!(d.rule, "git-destroy");
    }
}
