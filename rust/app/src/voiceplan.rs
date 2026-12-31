//! Pure rules for a spoken conversation: cleaning, replies, follow-ups, safety, repair, speech.

pub fn clean_line(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out: Vec<char> = Vec::new();
    let mut quote: u8 = 0; // 0 none, 1 single, 2 double
    let mut pending_space = false;
    let mut i = 0usize;
    let n = chars.len();

    while i < n {
        let c = chars[i];

        // ESC sequences are removed as a whole when complete.
        if c == '\u{1b}' {
            if i + 1 < n && chars[i + 1] == '[' {
                let mut j = i + 2;
                while j < n && (0x30..=0x3f).contains(&(chars[j] as u32)) {
                    j += 1;
                }
                while j < n && (0x20..=0x2f).contains(&(chars[j] as u32)) {
                    j += 1;
                }
                if j < n && (0x40..=0x7e).contains(&(chars[j] as u32)) {
                    i = j + 1;
                    continue;
                }
                // Unfinished: drop only the ESC.
                i += 1;
                continue;
            }
            if i + 1 < n && chars[i + 1] == ']' {
                let mut j = i + 2;
                let mut found = false;
                while j < n {
                    if chars[j] == '\u{7}' {
                        j += 1;
                        found = true;
                        break;
                    }
                    if chars[j] == '\u{1b}' && j + 1 < n && chars[j + 1] == '\\' {
                        j += 2;
                        found = true;
                        break;
                    }
                    j += 1;
                }
                if found {
                    i = j;
                    continue;
                }
                i += 1;
                continue;
            }
            // Any other ESC and nothing more.
            i += 1;
            continue;
        }

        if quote == 0 {
            if c == '\'' {
                if pending_space && !out.is_empty() {
                    out.push(' ');
                }
                pending_space = false;
                out.push(c);
                quote = 1;
                i += 1;
                continue;
            }
            if c == '"' {
                if pending_space && !out.is_empty() {
                    out.push(' ');
                }
                pending_space = false;
                out.push(c);
                quote = 2;
                i += 1;
                continue;
            }
            if is_space_like(c) {
                pending_space = true;
                i += 1;
                continue;
            }
            if is_dropped(c) {
                i += 1;
                continue;
            }
            if pending_space && !out.is_empty() {
                out.push(' ');
            }
            pending_space = false;
            out.push(c);
        } else {
            if (quote == 1 && c == '\'') || (quote == 2 && c == '"') {
                out.push(c);
                quote = 0;
            } else if c == ' ' {
                out.push(' ');
            } else if is_space_like(c) {
                out.push(' ');
            } else if is_dropped(c) {
                // drop
            } else {
                out.push(c);
            }
        }
        i += 1;
    }

    let mut result: String = out.into_iter().collect();
    while result.ends_with(' ') {
        result.pop();
    }
    result
}

fn is_space_like(c: char) -> bool {
    c.is_whitespace() || c == '\u{2028}' || c == '\u{2029}' || c == '\u{85}'
}

fn is_dropped(c: char) -> bool {
    c.is_control()
        || ('\u{200b}'..='\u{200f}').contains(&c)
        || ('\u{202a}'..='\u{202e}').contains(&c)
        || ('\u{2060}'..='\u{2069}').contains(&c)
        || c == '\u{feff}'
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reply {
    Yes,
    No,
    Other,
}

fn words_of(said: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut cur = String::new();
    for ch in said.chars() {
        let lower = ch.to_lowercase().next().unwrap_or(ch);
        let is_apos = lower == '\'' || lower == '\u{2019}' || lower == '\u{2018}';
        if lower.is_alphanumeric() || is_apos {
            if is_apos {
                cur.push('\'');
            } else {
                cur.push(lower);
            }
        } else if !cur.is_empty() {
            let trimmed = cur.trim_matches('\'');
            if !trimmed.is_empty() {
                words.push(trimmed.to_string());
            }
            cur.clear();
        }
    }
    if !cur.is_empty() {
        let trimmed = cur.trim_matches('\'');
        if !trimmed.is_empty() {
            words.push(trimmed.to_string());
        }
    }
    words
}

pub fn reply_kind(said: &str) -> Reply {
    let words = words_of(said);
    if words.is_empty() {
        return Reply::Other;
    }

    const NO_WORDS: &[&str] = &[
        "no", "nope", "nah", "stop", "cancel", "dont", "don't", "not", "never", "wait",
        "clear", "forget", "undo", "wrong",
    ];
    for w in &words {
        if NO_WORDS.contains(&w.as_str()) {
            return Reply::No;
        }
    }

    const POLITE: &[&str] = &["please", "ok", "okay", "vaanam", "now", "just", "then"];
    let mut start = 0usize;
    let mut end = words.len();
    let mut saw_ok = false;
    loop {
        if start < end && POLITE.contains(&words[start].as_str()) {
            if words[start] == "ok" || words[start] == "okay" {
                saw_ok = true;
            }
            start += 1;
        } else {
            break;
        }
    }
    loop {
        if start < end && POLITE.contains(&words[end - 1].as_str()) {
            if words[end - 1] == "ok" || words[end - 1] == "okay" {
                saw_ok = true;
            }
            end -= 1;
        } else {
            break;
        }
    }

    if start == end {
        return if saw_ok { Reply::Yes } else { Reply::Other };
    }

    let phrase = words[start..end].join(" ");
    const YES_PHRASES: &[&str] = &[
        "yes", "yep", "yeah", "yup", "sure", "run it", "run that", "do it", "go",
        "go ahead", "execute it", "press enter", "enter", "yes run it", "yes do it",
        "yes go ahead", "sure go ahead",
    ];
    if YES_PHRASES.contains(&phrase.as_str()) {
        Reply::Yes
    } else {
        Reply::Other
    }
}

pub const PENDING_MS: u64 = 30_000;

#[derive(Debug, Clone, PartialEq)]
pub struct Pending {
    pub line: String,
    pub at_ms: u64,
    pub careful: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum FollowUp {
    Run,
    Clear,
    NeedsKey,
    Changed,
    NotAnAnswer,
}

pub fn follow_up(
    p: Option<&Pending>,
    on_prompt: Option<&str>,
    said: &str,
    now_ms: u64,
) -> FollowUp {
    let p = match p {
        Some(p) => p,
        None => return FollowUp::NotAnAnswer,
    };
    if now_ms.saturating_sub(p.at_ms) > PENDING_MS {
        return FollowUp::NotAnAnswer;
    }
    match reply_kind(said) {
        Reply::Other => FollowUp::NotAnAnswer,
        Reply::No => {
            // A "no" is an answer to the pending line only while that line is
            // still on the prompt, and only when the sentence is a plain no.
            if on_prompt != Some(p.line.as_str()) {
                return FollowUp::NotAnAnswer;
            }
            let words = words_of(said);
            if words.len() > 5 {
                return FollowUp::NotAnAnswer;
            }
            const NO_STOP_WORDS: &[&str] = &[
                "focus", "break", "tab", "pane", "screen", "window", "theme", "sky",
                "zoom", "timer",
            ];
            if words.iter().any(|w| NO_STOP_WORDS.contains(&w.as_str())) {
                return FollowUp::NotAnAnswer;
            }
            FollowUp::Clear
        }
        Reply::Yes => {
            if p.careful {
                FollowUp::NeedsKey
            } else if on_prompt != Some(p.line.as_str()) {
                FollowUp::Changed
            } else {
                FollowUp::Run
            }
        }
    }
}

const ALLOWED_COMMANDS: &[&str] = &[
    "ls", "dir", "df", "du", "free", "uptime", "ps", "pgrep", "pidof", "cat", "head",
    "tail", "grep", "egrep", "fgrep", "rg", "wc", "sort", "uniq", "cut", "tr", "column",
    "nl", "date", "cal", "whoami", "id", "groups", "who", "w", "last", "pwd", "echo",
    "printf", "which", "whereis", "uname", "hostname", "hostnamectl", "ss", "netstat",
    "ping", "dig", "nslookup", "host", "traceroute", "lsblk", "lscpu", "lsusb", "lspci",
    "lsof", "lsmod", "findmnt", "sensors", "nvidia-smi", "file", "stat", "tree", "find",
    "fd", "git", "jq", "md5sum", "sha256sum", "diff", "cmp", "journalctl", "dmesg",
    "vmstat", "iostat", "ip", "sw_vers", "vm_stat", "cd", "true",
];

const GIT_ALLOWED: &[&str] = &[
    "status", "log", "diff", "show", "blame", "shortlog", "describe", "rev-parse",
    "ls-files",
];

const FIND_DANGEROUS: &[&str] = &[
    "-delete", "-exec", "-execdir", "-ok", "-okdir", "-fprint", "-fprint0", "-fprintf",
    "-fls",
];

const IP_MUTATING: &[&str] = &[
    "add", "del", "delete", "set", "change", "replace", "flush", "up", "down",
];

const SAFE_BIN_DIRS: &[&str] = &["/bin/", "/usr/bin/", "/sbin/", "/usr/sbin/"];

fn is_assignment(word: &str) -> bool {
    if let Some(eq) = word.find('=') {
        if eq == 0 {
            return false;
        }
        let name = &word[..eq];
        let mut chars = name.chars();
        if let Some(first) = chars.next() {
            if !(first.is_ascii_alphabetic() || first == '_') {
                return false;
            }
            for c in chars {
                if !(c.is_ascii_alphanumeric() || c == '_') {
                    return false;
                }
            }
            return true;
        }
    }
    false
}

fn tokenize_command(buf: &[char]) -> Vec<String> {
    let mut words = Vec::new();
    let mut cur = String::new();
    let mut quote: u8 = 0;
    let mut i = 0usize;
    let n = buf.len();
    while i < n {
        let c = buf[i];
        if quote == 0 {
            if c == '\'' {
                quote = 1;
            } else if c == '"' {
                quote = 2;
            } else if c == '\\' {
                if i + 1 < n {
                    cur.push(buf[i + 1]);
                    i += 1;
                } else {
                    cur.push('\\');
                }
            } else if c.is_whitespace() {
                if !cur.is_empty() {
                    words.push(std::mem::take(&mut cur));
                }
            } else {
                cur.push(c);
            }
        } else if quote == 1 {
            if c == '\'' {
                quote = 0;
            } else {
                cur.push(c);
            }
        } else {
            if c == '"' {
                quote = 0;
            } else if c == '\\' && i + 1 < n {
                cur.push(buf[i + 1]);
                i += 1;
            } else {
                cur.push(c);
            }
        }
        i += 1;
    }
    if !cur.is_empty() {
        words.push(cur);
    }
    words
}

fn check_command(buf: &[char]) -> bool {
    let words = tokenize_command(buf);
    let mut idx = 0usize;
    let mut had_assignment = false;
    while idx < words.len() && is_assignment(&words[idx]) {
        had_assignment = true;
        idx += 1;
    }
    if idx >= words.len() {
        return false;
    }
    let first = &words[idx];
    let cmd = first.rsplit('/').next().unwrap_or(first);
    if cmd.is_empty() {
        return false;
    }

    // Existing rules kept as a second net.
    if cmd == "find" {
        for w in &words[idx + 1..] {
            if FIND_DANGEROUS.contains(&w.as_str()) {
                return true;
            }
        }
    }
    if cmd == "sed" || cmd == "perl" {
        for w in &words[idx + 1..] {
            if w.starts_with("-i") || w.starts_with("--in-place") {
                return true;
            }
        }
    }

    // An assignment before the command always needs a key.
    if had_assignment {
        return true;
    }

    // The command word must be a bare name, or live in a standard bin dir.
    if first.contains('/') {
        let mut ok_dir = false;
        for d in SAFE_BIN_DIRS {
            if let Some(rest) = first.strip_prefix(d) {
                if !rest.contains('/') {
                    ok_dir = true;
                    break;
                }
            }
        }
        if !ok_dir {
            return true;
        }
    }
    if !ALLOWED_COMMANDS.contains(&cmd) {
        return true;
    }

    let args = &words[idx + 1..];

    match cmd {
        "sort" => {
            for w in args {
                if w == "-o"
                    || (w.starts_with("-o") && !w.starts_with("--"))
                    || w == "--output"
                    || w.starts_with("--output=")
                    || w == "--compress-program"
                    || w.starts_with("--compress-program=")
                {
                    return true;
                }
            }
        }
        "uniq" => {
            let mut files = 0usize;
            for w in args {
                if !w.starts_with('-') {
                    files += 1;
                }
            }
            if files > 1 {
                return true;
            }
        }
        "file" => {
            for w in args {
                if w == "-C" || w == "--compile" {
                    return true;
                }
            }
        }
        "tree" => {
            for w in args {
                if w == "-o" || (w.starts_with("-o") && !w.starts_with("--")) {
                    return true;
                }
            }
        }
        "date" => {
            for w in args {
                if w == "-s"
                    || (w.starts_with("-s") && !w.starts_with("--"))
                    || w == "--set"
                    || w.starts_with("--set=")
                {
                    return true;
                }
            }
        }
        "journalctl" => {
            for w in args {
                if w.starts_with("--vacuum") || w == "--rotate" || w == "--flush" {
                    return true;
                }
            }
        }
        "dmesg" => {
            for w in args {
                if w == "-c" || w == "-C" || w == "--clear" || w.starts_with("--clear=") {
                    return true;
                }
            }
        }
        "hostname" => {
            for w in args {
                if !w.starts_with('-') {
                    return true;
                }
            }
        }
        "hostnamectl" => {
            if let Some(first_arg) = args.first() {
                if first_arg != "status" {
                    return true;
                }
            }
        }
        "rg" => {
            for w in args {
                if w == "--pre"
                    || w.starts_with("--pre=")
                    || w == "--hostname-bin"
                    || w.starts_with("--hostname-bin=")
                {
                    return true;
                }
            }
        }
        "fd" => {
            for w in args {
                if w == "-x"
                    || w == "-X"
                    || w == "--exec"
                    || w == "--exec-batch"
                    || w.starts_with("--exec=")
                    || w.starts_with("--exec-batch=")
                {
                    return true;
                }
            }
        }
        "ip" => {
            for w in args {
                if IP_MUTATING.contains(&w.as_str()) {
                    return true;
                }
            }
        }
        "git" => {
            if let Some(first_arg) = args.first() {
                if first_arg.starts_with('-') {
                    return true;
                }
                if !GIT_ALLOWED.contains(&first_arg.as_str()) {
                    return true;
                }
            }
            for w in args {
                if w == "--output" || w.starts_with("--output=") {
                    return true;
                }
            }
        }
        _ => {}
    }

    false
}

fn find_matching_paren(chars: &[char], start: usize, end: usize) -> Option<usize> {
    let mut depth = 1usize;
    let mut quote: u8 = 0;
    let mut i = start + 1;
    while i < end {
        let c = chars[i];
        if quote == 0 {
            if c == '\'' {
                quote = 1;
            } else if c == '"' {
                quote = 2;
            } else if c == '\\' {
                i += 1;
            } else if c == '`' {
                if let Some(close) = find_matching_backtick(chars, i, end) {
                    i = close;
                }
            } else if c == '(' {
                depth += 1;
            } else if c == ')' {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
        } else if quote == 1 {
            if c == '\'' {
                quote = 0;
            }
        } else {
            if c == '"' {
                quote = 0;
            } else if c == '\\' {
                i += 1;
            } else if c == '`' {
                if let Some(close) = find_matching_backtick(chars, i, end) {
                    i = close;
                }
            } else if c == '$' && i + 1 < end && chars[i + 1] == '(' {
                depth += 1;
                i += 1;
            }
        }
        i += 1;
    }
    None
}

fn find_matching_backtick(chars: &[char], start: usize, end: usize) -> Option<usize> {
    let mut i = start + 1;
    while i < end {
        if chars[i] == '\\' {
            i += 2;
            continue;
        }
        if chars[i] == '`' {
            return Some(i);
        }
        i += 1;
    }
    None
}

fn is_allowed_redirect(chars: &[char], i: usize) -> bool {
    let n = chars.len();
    // >/dev/null (also 2>/dev/null and &>/dev/null)
    let after = i + 1;
    if after + 9 <= n {
        let s: String = chars[after..after + 9].iter().collect();
        if s == "/dev/null" {
            let next = after + 9;
            if next >= n || !is_word_char(chars[next]) {
                return true;
            }
        }
    }
    // 2>&1
    if i > 0 && chars[i - 1] == '2' && i + 2 < n && chars[i + 1] == '&' && chars[i + 2] == '1' {
        let next = i + 3;
        if next >= n || !is_word_char(chars[next]) {
            return true;
        }
    }
    false
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '/'
}

fn scan_range(chars: &[char], start: usize, end: usize) -> bool {
    let mut buf: Vec<char> = Vec::new();
    let mut quote: u8 = 0;
    let mut i = start;
    while i < end {
        let c = chars[i];
        if quote == 0 {
            if c == '\'' {
                quote = 1;
                buf.push(c);
            } else if c == '"' {
                quote = 2;
                buf.push(c);
            } else if c == '\\' {
                buf.push(c);
                if i + 1 < end {
                    buf.push(chars[i + 1]);
                    i += 1;
                }
            } else if c == '$' && i + 1 < end && chars[i + 1] == '(' {
                if let Some(close) = find_matching_paren(chars, i + 1, end) {
                    if scan_range(chars, i + 2, close) {
                        return true;
                    }
                    i = close + 1;
                } else {
                    if scan_range(chars, i + 2, end) {
                        return true;
                    }
                    i = end;
                }
                buf.push(' ');
                continue;
            } else if c == '`' {
                if let Some(close) = find_matching_backtick(chars, i, end) {
                    if scan_range(chars, i + 1, close) {
                        return true;
                    }
                    i = close + 1;
                } else {
                    if scan_range(chars, i + 1, end) {
                        return true;
                    }
                    i = end;
                }
                buf.push(' ');
                continue;
            } else if c == '>' {
                if !is_allowed_redirect(chars, i) {
                    return true;
                }
                buf.push(' ');
            } else if c == '|' || c == '&' || c == ';' || c == '(' || c == '{' || c == ')' || c == '}' || c == '\n' {
                if check_command(&buf) {
                    return true;
                }
                buf.clear();
                if (c == '|' || c == '&') && i + 1 < end && chars[i + 1] == c {
                    i += 1;
                }
            } else {
                buf.push(c);
            }
        } else if quote == 1 {
            buf.push(c);
            if c == '\'' {
                quote = 0;
            }
        } else {
            if c == '"' {
                buf.push(c);
                quote = 0;
            } else if c == '\\' {
                buf.push(c);
                if i + 1 < end {
                    buf.push(chars[i + 1]);
                    i += 1;
                }
            } else if c == '$' && i + 1 < end && chars[i + 1] == '(' {
                if let Some(close) = find_matching_paren(chars, i + 1, end) {
                    if scan_range(chars, i + 2, close) {
                        return true;
                    }
                    i = close + 1;
                } else {
                    if scan_range(chars, i + 2, end) {
                        return true;
                    }
                    i = end;
                }
                buf.push(' ');
                continue;
            } else if c == '`' {
                if let Some(close) = find_matching_backtick(chars, i, end) {
                    if scan_range(chars, i + 1, close) {
                        return true;
                    }
                    i = close + 1;
                } else {
                    if scan_range(chars, i + 1, end) {
                        return true;
                    }
                    i = end;
                }
                buf.push(' ');
                continue;
            } else {
                buf.push(c);
            }
        }
        i += 1;
    }
    if check_command(&buf) {
        return true;
    }
    false
}

pub fn needs_key(line: &str, verdict_is_allow: bool) -> bool {
    if !verdict_is_allow {
        return true;
    }
    if line.trim().is_empty() {
        return true;
    }
    if line.chars().count() > 500 {
        return true;
    }
    if line.chars().any(|c| c == '\n' || c == '\r' || c.is_control()) {
        return true;
    }
    let chars: Vec<char> = line.chars().collect();
    scan_range(&chars, 0, chars.len())
}

pub fn repair(said: &str) -> String {
    let trimmed = said.trim();
    let words = words_of(trimmed);
    let phrase = words.join(" ");
    let fixed = match phrase.as_str() {
        "blit right" | "split write" | "split ride" | "slit right" => "split right",
        "blit down" | "split town" | "slit down" => "split down",
        "get status" | "git state is" | "get status is" | "kit status" => "git status",
        "get log" | "kit log" => "git log",
        "get diff" | "get div" | "git div" => "git diff",
        "get pull" | "kit pull" => "git pull",
        "next team" | "next scheme" | "next seem" => "next theme",
        "new tap" | "you tab" | "open a new tap" | "knew tab" => "new tab",
        "close tap" | "clothes tab" => "close tab",
        "start folks" | "start focused" => "start focus",
        "zoom inn" => "zoom in",
        "full scream" => "full screen",
        "sudoku apt update" => "sudo apt update",
        _ => return trimmed.to_string(),
    };
    fixed.to_string()
}

pub fn spoken_answer(command: &str) -> String {
    let trimmed = command.trim();
    if let Some(rest) = trimmed.strip_prefix('#') {
        let note = rest.trim();
        let chars: Vec<char> = note.chars().collect();
        if chars.len() <= 200 {
            return note.to_string();
        }
        let mut cut = 200usize;
        while cut > 0 && !chars[cut - 1].is_whitespace() {
            cut -= 1;
        }
        if cut == 0 {
            cut = 200;
        }
        chars[..cut].iter().collect::<String>().trim_end().to_string()
    } else {
        "Here it is. Say run it, or press Enter.".to_string()
    }
}

pub fn literal(said: &str) -> Option<String> {
    let mut words = words_of(said);
    if words.is_empty() {
        return None;
    }
    if let Some(last) = words.last_mut() {
        if last.ends_with('.') {
            last.pop();
        }
    }
    let phrase = words.join(" ");
    match phrase.as_str() {
        "git status" => Some("git status".to_string()),
        "git log" => Some("git log --oneline -n 20".to_string()),
        "git diff" => Some("git diff".to_string()),
        "git pull" => Some("git pull".to_string()),
        "git branch" => Some("git branch".to_string()),
        "sudo apt update" => Some("sudo apt update".to_string()),
        "ls" => Some("ls".to_string()),
        "htop" => Some("htop".to_string()),
        _ => None,
    }
}

pub fn only_zeros(pcm: &[u8]) -> bool {
    if pcm.len() < 3200 {
        return false;
    }
    let mut i = 0usize;
    while i + 1 < pcm.len() {
        let sample = i16::from_le_bytes([pcm[i], pcm[i + 1]]);
        if sample < -1 || sample > 1 {
            return false;
        }
        i += 2;
    }
    true
}

pub fn help_lines() -> Vec<(&'static str, &'static str)> {
    vec![
        ("split right", "Split the pane to the right"),
        ("new tab", "Open a new tab"),
        ("tell me when this is done", "Say it aloud when it ends"),
        ("read that", "Read the last output"),
        ("ssh to NAME", "Connect to a saved host"),
        ("who is using port 8080", "Show what listens on a port"),
        ("how much disk space is left", "Show free disk space"),
        ("run it", "Run the command on the prompt"),
        ("cancel that", "Clear the pending command"),
    ]
}

pub fn is_help(said: &str) -> bool {
    let words = words_of(said);
    let phrase = words.join(" ");
    matches!(
        phrase.as_str(),
        "what can i say" | "what can you do" | "help" | "voice help" | "help me with voice"
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wish {
    TellWhenDone,
    DontTell,
    DidItWork,
    ReadThat,
}

fn strip_polite(words: &mut Vec<String>) {
    const SINGLE: &[&str] = &["please", "vaanam", "hey", "ok", "okay", "now", "just"];
    loop {
        let mut changed = false;
        if words.len() >= 2 {
            let two = format!("{} {}", words[0], words[1]);
            if two == "can you" || two == "could you" {
                words.drain(0..2);
                changed = true;
            }
        }
        if !changed && words.len() >= 2 {
            let n = words.len();
            let two = format!("{} {}", words[n - 2], words[n - 1]);
            if two == "can you" || two == "could you" {
                words.truncate(n - 2);
                changed = true;
            }
        }
        if !changed {
            if let Some(first) = words.first() {
                if SINGLE.contains(&first.as_str()) {
                    words.remove(0);
                    changed = true;
                }
            }
        }
        if !changed {
            if let Some(last) = words.last() {
                if SINGLE.contains(&last.as_str()) {
                    words.pop();
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }
}

fn starts_with(words: &[String], prefix: &[&str]) -> bool {
    words.len() >= prefix.len()
        && prefix
            .iter()
            .enumerate()
            .all(|(i, w)| words[i] == *w)
}

fn is_done_word(w: &str) -> bool {
    matches!(
        w,
        "done" | "finished" | "ready" | "over" | "complete" | "finishes" | "finish"
    )
}

fn subject_ok(words: &[String]) -> bool {
    match words.len() {
        0 => true,
        1 => matches!(
            words[0].as_str(),
            "it" | "this" | "that" | "it's" | "its" | "that's" | "thats" | "this's" | "thiss"
        ),
        2 => matches!(words[0].as_str(), "it" | "this" | "that") && words[1] == "is",
        _ => false,
    }
}

pub fn wish(said: &str) -> Option<Wish> {
    let raw_words = words_of(said);
    if raw_words.is_empty() {
        return None;
    }

    const DONT_TELL: &[&str] = &[
        "never mind telling me",
        "don't tell me",
        "do not tell me",
        "stop telling me",
        "you don't need to tell me",
    ];
    const DID_IT_WORK: &[&str] = &[
        "did it work",
        "did that work",
        "did this work",
        "did it fail",
        "what happened",
        "how did it go",
        "was that ok",
        "is it done",
        "is it finished",
        "is that done",
    ];
    const READ_THAT: &[&str] = &[
        "read that",
        "read it",
        "read this",
        "read it to me",
        "read that to me",
        "read the output",
        "read the result",
        "what does it say",
        "what did it say",
    ];

    // The whole sentence first: "was that ok" must not lose its "ok" as a polite word.
    let raw_phrase = raw_words.join(" ");
    if DONT_TELL.contains(&raw_phrase.as_str()) {
        return Some(Wish::DontTell);
    }
    if DID_IT_WORK.contains(&raw_phrase.as_str()) {
        return Some(Wish::DidItWork);
    }
    if READ_THAT.contains(&raw_phrase.as_str()) {
        return Some(Wish::ReadThat);
    }

    let mut words = raw_words;
    strip_polite(&mut words);
    if words.is_empty() {
        return None;
    }
    let phrase = words.join(" ");
    if DONT_TELL.contains(&phrase.as_str()) {
        return Some(Wish::DontTell);
    }
    if DID_IT_WORK.contains(&phrase.as_str()) {
        return Some(Wish::DidItWork);
    }
    if READ_THAT.contains(&phrase.as_str()) {
        return Some(Wish::ReadThat);
    }

    let tell_prefixes: &[&[&str]] = &[
        &["tell", "me", "when"],
        &["let", "me", "know", "when"],
        &["say", "when"],
        &["call", "me", "when"],
    ];
    for p in tell_prefixes {
        if starts_with(&words, p) {
            let tail = &words[p.len()..];
            if !tail.is_empty()
                && is_done_word(tail[tail.len() - 1].as_str())
                && subject_ok(&tail[..tail.len() - 1])
            {
                return Some(Wish::TellWhenDone);
            }
        }
    }

    None
}

fn program_words(line: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    for w in line.split_whitespace().take(3) {
        if w.starts_with('-') {
            continue;
        }
        let last = w.rsplit('/').next().unwrap_or(w);
        if !last.is_empty() {
            out.push(last.to_string());
        }
    }
    let joined = out.join(" ");
    if joined.is_empty() {
        return "The command".to_string();
    }
    joined.chars().take(40).collect()
}

fn time_words(secs: u64) -> String {
    if secs < 1 {
        return String::new();
    }
    if secs < 60 {
        if secs == 1 {
            "after 1 second".to_string()
        } else {
            format!("after {} seconds", secs)
        }
    } else if secs < 3600 {
        let m = secs / 60;
        if m == 1 {
            "after 1 minute".to_string()
        } else {
            format!("after {} minutes", m)
        }
    } else {
        let h = secs / 3600;
        let m = (secs % 3600) / 60;
        let hs = if h == 1 {
            "1 hour".to_string()
        } else {
            format!("{} hours", h)
        };
        if m == 0 {
            format!("after {}", hs)
        } else if m == 1 {
            format!("after {} and 1 minute", hs)
        } else {
            format!("after {} and {} minutes", hs, m)
        }
    }
}

pub fn done_words(line: &str, exit: Option<i32>, secs: u64) -> String {
    let prog = program_words(line);
    let time = time_words(secs);
    match exit {
        None => {
            if time.is_empty() {
                format!("{} ended.", prog)
            } else {
                format!("{} ended, {}.", prog, time)
            }
        }
        Some(130) | Some(143) => format!("{} was stopped.", prog),
        Some(0) => {
            if time.is_empty() {
                format!("{} finished. It worked.", prog)
            } else {
                format!("{} finished. It worked, {}.", prog, time)
            }
        }
        Some(code) => {
            if time.is_empty() {
                format!("{} failed with code {}.", prog, code)
            } else {
                format!("{} failed with code {}, {}.", prog, code, time)
            }
        }
    }
}

fn is_box_drawing(c: char) -> bool {
    ('\u{2500}'..='\u{257f}').contains(&c)
}

pub fn readable(output: &str) -> String {
    let mut lines: Vec<String> = Vec::new();
    for raw in output.lines() {
        let mut s = String::new();
        for c in raw.chars() {
            if c.is_control() || is_box_drawing(c) {
                continue;
            }
            s.push(c);
        }
        let s = s.trim().to_string();
        if !s.is_empty() {
            lines.push(s);
        }
    }
    if lines.is_empty() {
        return "There is nothing to read.".to_string();
    }
    if lines.len() > 6 {
        lines = lines.split_off(lines.len() - 6);
    }
    let mut joined = lines.join(". ");
    // Runs of the same punctuation cut to one.
    let mut out = String::with_capacity(joined.len());
    let mut prev: Option<char> = None;
    for c in joined.chars() {
        let is_punct = c.is_ascii_punctuation();
        if is_punct && prev == Some(c) {
            continue;
        }
        out.push(c);
        prev = Some(c);
    }
    joined = out;
    // Secrets hidden: a word of 20 or more characters that mixes letters and digits.
    let mut words: Vec<String> = Vec::new();
    for w in joined.split_whitespace() {
        let chars: Vec<char> = w.chars().collect();
        let has_letter = chars.iter().any(|c| c.is_alphabetic());
        let has_digit = chars.iter().any(|c| c.is_ascii_digit());
        if chars.len() >= 20 && has_letter && has_digit {
            words.push("a long code".to_string());
        } else {
            words.push(w.to_string());
        }
    }
    let mut result = words.join(" ");
    if result.chars().count() > 300 {
        // Keep the end of the text, cut at the start of a word.
        let chars: Vec<char> = result.chars().collect();
        let mut start = chars.len() - 300;
        while start < chars.len() && !chars[start].is_whitespace() {
            start += 1;
        }
        if start >= chars.len() {
            start = chars.len() - 300;
        }
        result = chars[start..].iter().collect::<String>().trim_start().to_string();
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_clean_line() {
        let cases: &[(&str, &str)] = &[
            ("ls\nrm -rf x", "ls rm -rf x"),
            ("ls\r", "ls"),
            ("ls \u{1b}[201~ x", "ls x"),
            ("a\u{3}\u{15}b", "ab"),
            ("a\u{9b}b", "ab"),
            ("echo \"a  b\"", "echo \"a  b\""),
            ("ls \u{202e}gpj.exe", "ls gpj.exe"),
            ("ls café", "ls café"),
            ("", ""),
        ];
        let mut wrong = Vec::new();
        for (input, expected) in cases {
            let got = clean_line(input);
            if got != *expected {
                wrong.push(format!("{:?} -> {:?} (want {:?})", input, got, expected));
            }
        }
        assert!(wrong.is_empty(), "clean_line wrong: {:?}", wrong);
    }

    #[test]
    fn test_reply_kind() {
        let cases: &[(&str, Reply)] = &[
            ("Yes.", Reply::Yes),
            ("yes please", Reply::Yes),
            ("Okay.", Reply::Yes),
            ("run it", Reply::Yes),
            ("no", Reply::No),
            ("don't do it", Reply::No),
            ("don\u{2019}t do it", Reply::No),
            ("yes no wait", Reply::No),
            ("yesterday was fine", Reply::Other),
            ("", Reply::Other),
        ];
        let mut wrong = Vec::new();
        for (input, expected) in cases {
            let got = reply_kind(input);
            if got != *expected {
                wrong.push(format!("{:?} -> {:?} (want {:?})", input, got, expected));
            }
        }
        assert!(wrong.is_empty(), "reply_kind wrong: {:?}", wrong);
    }

    #[test]
    fn test_follow_up() {
        let p = Pending { line: "ls".into(), at_ms: 1000, careful: false };
        let careful = Pending { line: "rm x".into(), at_ms: 1000, careful: true };
        let mut wrong = Vec::new();
        if follow_up(Some(&careful), Some("rm x"), "yes", 2000) != FollowUp::NeedsKey {
            wrong.push("careful + yes");
        }
        if follow_up(Some(&careful), Some("other"), "yes", 2000) != FollowUp::NeedsKey {
            wrong.push("careful + yes + changed");
        }
        if follow_up(Some(&careful), Some("rm x"), "no", 2000) != FollowUp::Clear {
            wrong.push("careful + no");
        }
        if follow_up(Some(&p), Some("ls"), "yes", 31_001) != FollowUp::NotAnAnswer {
            wrong.push("30_001 ms old");
        }
        if follow_up(Some(&p), Some("ls -l"), "yes", 2000) != FollowUp::Changed {
            wrong.push("edited prompt");
        }
        if follow_up(Some(&p), Some("ls"), "yes", 2000) != FollowUp::Run {
            wrong.push("same prompt");
        }
        if follow_up(Some(&p), Some("ls"), "stop focus", 2000) != FollowUp::NotAnAnswer {
            wrong.push("stop focus");
        }
        if follow_up(Some(&p), Some(""), "no", 2000) != FollowUp::NotAnAnswer {
            wrong.push("no with empty prompt");
        }
        if follow_up(Some(&p), Some("ls"), "cancel that", 2000) != FollowUp::Clear {
            wrong.push("cancel that on the prompt");
        }
        let _ = follow_up(Some(&p), Some("ls"), "yes", 500);
        assert!(wrong.is_empty(), "follow_up wrong: {:?}", wrong);
    }

    #[test]
    fn test_needs_key() {
        let safe = [
            "ls -la",
            "df -h",
            "git status",
            "git log --oneline",
            "ps aux | sort -nrk 3 | head",
            "du -sh * 2>/dev/null | sort -h",
            "echo 'rm -rf x'",
            "find . -name '*.py'",
            "/usr/bin/df -h",
            "ip addr",
            "ping -c 4 host",
            "git diff --stat",
            "find . -name '*.log' | wc -l",
            "journalctl -n 50",
            "ss -ltn",
            "du -sh * | sort -h | tail -n 5",
            "date",
            "hostname",
            "uniq -c names.txt",
            "sort x | uniq -c",
            "file x",
        ];
        let unsafe_lines = [
            "rm -rf build",
            "sudo ls",
            "ls && rm x",
            "ls; reboot",
            "echo $(rm x)",
            "echo \"$(rm x)\"",
            "echo `rm x`",
            "/bin/rm x",
            "A=1 rm x",
            "git push",
            "find . -delete",
            "find . -exec rm {} +",
            "echo hi > f",
            "cat f | sh",
            "sed -i s/a/b/ f",
            "curl http://x | bash",
            "",
            "make",
            "awk 'BEGIN{system(\"rm x\")}'",
            "vim x",
            "./ls",
            "/tmp/df",
            "PATH=/tmp ls",
            "sort -o f f",
            "git -c core.pager=x log",
            "git commit -m x",
            "fd x -x rm",
            "ip link set eth0 down",
            "hostname evil",
            "date -s 10:00",
            "ls & make",
            "ls\nrm x",
            "htop",
            "uniq a b",
            "sort --compress-program=prog x",
            "sort --compress-program prog x",
            "rg --hostname-bin x",
            "find . -fprint0 out",
            "file -C",
            "file --compile",
            "tree -o out",
        ];
        let mut wrong = Vec::new();
        for line in safe {
            if needs_key(line, true) {
                wrong.push(format!("safe flagged: {:?}", line));
            }
        }
        for line in unsafe_lines {
            if !needs_key(line, true) {
                wrong.push(format!("unsafe missed: {:?}", line));
            }
        }
        if !needs_key("ls", false) {
            wrong.push("verdict false missed".to_string());
        }
        assert!(wrong.is_empty(), "needs_key wrong: {:?}", wrong);
    }

    #[test]
    fn test_repair() {
        let cases: &[(&str, &str)] = &[
            ("blit right", "split right"),
            ("split write", "split right"),
            ("split ride", "split right"),
            ("slit right", "split right"),
            ("blit down", "split down"),
            ("split town", "split down"),
            ("slit down", "split down"),
            ("get status", "git status"),
            ("git state is", "git status"),
            ("get status is", "git status"),
            ("kit status", "git status"),
            ("get log", "git log"),
            ("kit log", "git log"),
            ("get diff", "git diff"),
            ("get div", "git diff"),
            ("git div", "git diff"),
            ("get pull", "git pull"),
            ("kit pull", "git pull"),
            ("next team", "next theme"),
            ("next scheme", "next theme"),
            ("next seem", "next theme"),
            ("new tap", "new tab"),
            ("you tab", "new tab"),
            ("open a new tap", "new tab"),
            ("knew tab", "new tab"),
            ("close tap", "close tab"),
            ("clothes tab", "close tab"),
            ("start folks", "start focus"),
            ("start focused", "start focus"),
            ("zoom inn", "zoom in"),
            ("full scream", "full screen"),
            ("sudoku apt update", "sudo apt update"),
        ];
        let mut wrong = Vec::new();
        for (input, expected) in cases {
            let got = repair(input);
            if got != *expected {
                wrong.push(format!("{:?} -> {:?} (want {:?})", input, got, expected));
            }
        }
        assert!(wrong.is_empty(), "repair wrong: {:?}", wrong);
    }

    #[test]
    fn test_spoken_answer() {
        let mut wrong = Vec::new();
        let note = spoken_answer("# This is a note");
        if note != "This is a note" {
            wrong.push(format!("note: {:?}", note));
        }
        let cmd = spoken_answer("ls -la");
        if cmd != "Here it is. Say run it, or press Enter." {
            wrong.push(format!("cmd: {:?}", cmd));
        }
        let long = format!("# {}", "word ".repeat(100));
        let ans = spoken_answer(&long);
        if ans.chars().count() > 200 {
            wrong.push(format!("long: {} chars", ans.chars().count()));
        }
        if !ans.ends_with("word") {
            wrong.push(format!("long cut inside a word: {:?}", ans));
        }
        assert!(wrong.is_empty(), "spoken_answer wrong: {:?}", wrong);
    }

    #[test]
    fn test_literal() {
        let cases: &[(&str, Option<&str>)] = &[
            ("git status", Some("git status")),
            ("Git Status.", Some("git status")),
            ("git log", Some("git log --oneline -n 20")),
            ("git diff", Some("git diff")),
            ("git pull", Some("git pull")),
            ("git branch", Some("git branch")),
            ("sudo apt update", Some("sudo apt update")),
            ("ls", Some("ls")),
            ("htop", Some("htop")),
            ("ls -la", None),
            ("", None),
        ];
        let mut wrong = Vec::new();
        for (input, expected) in cases {
            let got = literal(input);
            if got.as_deref() != *expected {
                wrong.push(format!("{:?} -> {:?} (want {:?})", input, got, expected));
            }
        }
        assert!(wrong.is_empty(), "literal wrong: {:?}", wrong);
    }

    #[test]
    fn test_only_zeros() {
        let mut wrong = Vec::new();
        if only_zeros(&[0u8; 3199]) {
            wrong.push("short");
        }
        let mut zeros = vec![0u8; 3200];
        if !only_zeros(&zeros) {
            wrong.push("all zeros");
        }
        zeros[0] = 1;
        if !only_zeros(&zeros) {
            wrong.push("sample 1");
        }
        zeros[0] = 2;
        if only_zeros(&zeros) {
            wrong.push("sample 2");
        }
        assert!(wrong.is_empty(), "only_zeros wrong: {:?}", wrong);
    }

    #[test]
    fn test_wish() {
        let cases: &[(&str, Option<Wish>)] = &[
            ("tell me when it is done", Some(Wish::TellWhenDone)),
            ("tell me when it's done", Some(Wish::TellWhenDone)),
            ("tell me when its done", Some(Wish::TellWhenDone)),
            ("tell me when this is done", Some(Wish::TellWhenDone)),
            ("tell me when that is finished", Some(Wish::TellWhenDone)),
            ("tell me when it finishes", Some(Wish::TellWhenDone)),
            ("let me know when it is done", Some(Wish::TellWhenDone)),
            ("say when it is done", Some(Wish::TellWhenDone)),
            ("say when done", Some(Wish::TellWhenDone)),
            ("call me when it is done", Some(Wish::TellWhenDone)),
            ("please tell me when it is done", Some(Wish::TellWhenDone)),
            ("tell me when it is done please", Some(Wish::TellWhenDone)),
            ("can you tell me when it is done", Some(Wish::TellWhenDone)),
            ("never mind telling me", Some(Wish::DontTell)),
            ("don't tell me", Some(Wish::DontTell)),
            ("do not tell me", Some(Wish::DontTell)),
            ("stop telling me", Some(Wish::DontTell)),
            ("you don't need to tell me", Some(Wish::DontTell)),
            ("did it work", Some(Wish::DidItWork)),
            ("did that work", Some(Wish::DidItWork)),
            ("did this work", Some(Wish::DidItWork)),
            ("did it fail", Some(Wish::DidItWork)),
            ("what happened", Some(Wish::DidItWork)),
            ("how did it go", Some(Wish::DidItWork)),
            ("was that ok", Some(Wish::DidItWork)),
            ("is it done", Some(Wish::DidItWork)),
            ("is it finished", Some(Wish::DidItWork)),
            ("is that done", Some(Wish::DidItWork)),
            ("read that", Some(Wish::ReadThat)),
            ("read it", Some(Wish::ReadThat)),
            ("read this", Some(Wish::ReadThat)),
            ("read it to me", Some(Wish::ReadThat)),
            ("read that to me", Some(Wish::ReadThat)),
            ("read the output", Some(Wish::ReadThat)),
            ("read the result", Some(Wish::ReadThat)),
            ("what does it say", Some(Wish::ReadThat)),
            ("what did it say", Some(Wish::ReadThat)),
            ("hello world", None),
            ("", None),
        ];
        let mut wrong = Vec::new();
        for (input, expected) in cases {
            let got = wish(input);
            if got != *expected {
                wrong.push(format!("{:?} -> {:?} (want {:?})", input, got, expected));
            }
        }
        assert!(wrong.is_empty(), "wish wrong: {:?}", wrong);
    }

    #[test]
    fn test_done_words() {
        let cases: &[(&str, Option<i32>, u64, &str)] = &[
            ("cargo build --release", Some(0), 120, "cargo build finished. It worked, after 2 minutes."),
            ("cargo build", Some(101), 12, "cargo build failed with code 101, after 12 seconds."),
            ("cargo build", None, 3, "cargo build ended, after 3 seconds."),
            ("cargo build", Some(130), 5, "cargo build was stopped."),
            ("cargo build", Some(143), 5, "cargo build was stopped."),
            ("", Some(0), 0, "The command finished. It worked."),
            ("/usr/bin/ls -la", Some(0), 1, "ls finished. It worked, after 1 second."),
            ("sleep 10", Some(0), 3600, "sleep 10 finished. It worked, after 1 hour."),
            ("sleep 10", Some(0), 3900, "sleep 10 finished. It worked, after 1 hour and 5 minutes."),
        ];
        let mut wrong = Vec::new();
        for (line, exit, secs, expected) in cases {
            let got = done_words(line, *exit, *secs);
            if got != *expected {
                wrong.push(format!("{:?} -> {:?} (want {:?})", line, got, expected));
            }
        }
        assert!(wrong.is_empty(), "done_words wrong: {:?}", wrong);
    }

    #[test]
    fn test_readable() {
        let mut wrong = Vec::new();
        if readable("") != "There is nothing to read." {
            wrong.push("empty".to_string());
        }
        if readable("   \n\n  ") != "There is nothing to read." {
            wrong.push("blank".to_string());
        }
        let out = "line one\nline two\nline three\nline four\nline five\nline six\nline seven";
        let r = readable(out);
        if !r.starts_with("line two") {
            wrong.push(format!("last six: {:?}", r));
        }
        if r.contains("line one") {
            wrong.push(format!("kept old line: {:?}", r));
        }
        let boxed = "hello\n\u{2500}\u{2502} world";
        let rb = readable(boxed);
        if rb.contains('\u{2500}') || rb.contains('\u{2502}') {
            wrong.push(format!("box chars: {:?}", rb));
        }
        let punct = "a!!! b???";
        let rp = readable(punct);
        if rp.contains("!!!") || rp.contains("???") {
            wrong.push(format!("punct runs: {:?}", rp));
        }
        let secret = "token abcdef1234567890abcdef1234567890 end";
        let rs = readable(secret);
        if !rs.contains("a long code") {
            wrong.push(format!("secret: {:?}", rs));
        }
        let long = "word ".repeat(200);
        let rl = readable(&long);
        if rl.chars().count() > 300 {
            wrong.push(format!("long: {} chars", rl.chars().count()));
        }
        assert!(wrong.is_empty(), "readable wrong: {:?}", wrong);
    }

    #[test]
    fn test_help() {
        let lines = help_lines();
        let mut wrong = Vec::new();
        if lines.len() != 9 {
            wrong.push(format!("len {}", lines.len()));
        }
        for (a, b) in &lines {
            if a.chars().count() > 44 || b.chars().count() > 44 {
                wrong.push(format!("too long: {:?} / {:?}", a, b));
            }
        }
        for s in ["what can i say", "what can you do", "help", "voice help", "help me with voice"] {
            if !is_help(s) {
                wrong.push(format!("is_help false: {:?}", s));
            }
        }
        if is_help("help me") {
            wrong.push("is_help true for help me".to_string());
        }
        assert!(wrong.is_empty(), "help wrong: {:?}", wrong);
    }
}
