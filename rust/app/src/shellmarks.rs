//! Shell integration marks (OSC 133, OSC 7, OSC 1337) parser and command log.
//! Pure logic: no GTK, no I/O.
//!
//! Not wired into the terminal view yet: every item below is reached only by the
//! tests in this file, so each one carries `#[allow(dead_code)]` until the view
//! calls it.

/// A shell integration mark.
#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq)]
pub enum Mark {
    PromptStart,
    CommandStart,
    OutputStart,
    CommandEnd { status: Option<i32> },
    Cwd { host: Option<String>, path: String },
    Title(String),
}

/// Streaming OSC scanner. Bytes may arrive in any chunk size.
#[allow(dead_code)]
pub struct Scanner {
    state: State,
    buf: Vec<u8>,
    overflow: bool,
    total: u64,
    start_offset: u64,
    esc_offset: u64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
#[allow(dead_code)]
enum State {
    Normal,
    Esc,
    Osc,
    OscEsc,
}

#[allow(dead_code)]
impl Scanner {
    pub fn new() -> Self {
        Scanner {
            state: State::Normal,
            buf: Vec::new(),
            overflow: false,
            total: 0,
            start_offset: 0,
            esc_offset: 0,
        }
    }

    /// Feed bytes; returns completed marks with the offset of the sequence start
    /// relative to the start of this call.
    pub fn feed(&mut self, bytes: &[u8]) -> Vec<(u64, Mark)> {
        let mut out = Vec::new();
        self.total = 0;
        self.start_offset = 0;
        self.esc_offset = 0;
        for &b in bytes {
            let pos = self.total;
            self.total += 1;
            match self.state {
                State::Normal => {
                    if b == 0x1B {
                        self.esc_offset = pos;
                        self.state = State::Esc;
                    } else if b == 0x9D {
                        self.start_osc(pos);
                    }
                }
                State::Esc => {
                    if b == b']' {
                        self.start_osc(self.esc_offset);
                    } else if b == 0x1B {
                        self.esc_offset = pos;
                    } else {
                        self.state = State::Normal;
                    }
                }
                State::Osc => {
                    if b == 0x07 || b == 0x9C {
                        self.finish_osc(&mut out);
                    } else if b == 0x1B {
                        self.state = State::OscEsc;
                    } else {
                        self.push_byte(b);
                    }
                }
                State::OscEsc => {
                    if b == b'\\' {
                        self.finish_osc(&mut out);
                    } else if b == 0x1B {
                        self.push_byte(0x1B);
                    } else {
                        self.push_byte(0x1B);
                        self.push_byte(b);
                        self.state = State::Osc;
                    }
                }
            }
        }
        out
    }

    fn start_osc(&mut self, offset: u64) {
        self.state = State::Osc;
        self.buf.clear();
        self.overflow = false;
        self.start_offset = offset;
    }

    fn push_byte(&mut self, b: u8) {
        if self.buf.len() < 4096 {
            self.buf.push(b);
        } else {
            self.overflow = true;
        }
    }

    fn finish_osc(&mut self, out: &mut Vec<(u64, Mark)>) {
        let start = self.start_offset;
        let overflow = self.overflow;
        self.state = State::Normal;
        self.overflow = false;
        if overflow {
            self.buf.clear();
            return;
        }
        if let Some(mark) = parse_osc(&self.buf) {
            out.push((start, mark));
        }
        self.buf.clear();
    }
}

#[allow(dead_code)]
fn parse_osc(buf: &[u8]) -> Option<Mark> {
    let semi = buf.iter().position(|&b| b == b';');
    let (num_bytes, rest) = match semi {
        Some(i) => (&buf[..i], &buf[i + 1..]),
        None => (buf, &[][..]),
    };
    let num_str = std::str::from_utf8(num_bytes).ok()?;
    let num: u32 = num_str.parse().ok()?;
    match num {
        133 => parse_133(rest),
        7 => parse_7(rest),
        1337 => parse_1337(rest),
        0 | 2 => {
            let title = String::from_utf8_lossy(rest).into_owned();
            Some(Mark::Title(title))
        }
        _ => None,
    }
}

#[allow(dead_code)]
fn parse_133(rest: &[u8]) -> Option<Mark> {
    let mut parts = rest.split(|&b| b == b';');
    let first = parts.next()?;
    match first {
        b"A" => Some(Mark::PromptStart),
        b"B" => Some(Mark::CommandStart),
        b"C" => Some(Mark::OutputStart),
        b"D" => {
            let status = parts
                .next()
                .and_then(|s| std::str::from_utf8(s).ok())
                .and_then(|s| s.parse::<i32>().ok());
            Some(Mark::CommandEnd { status })
        }
        _ => None,
    }
}

#[allow(dead_code)]
fn parse_7(rest: &[u8]) -> Option<Mark> {
    let uri = String::from_utf8_lossy(rest);
    let rest = uri.strip_prefix("file://")?;
    let (host, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, ""),
    };
    let host = if host.is_empty() {
        None
    } else {
        Some(host.to_string())
    };
    let path = percent_decode(path);
    Some(Mark::Cwd { host, path })
}

#[allow(dead_code)]
fn parse_1337(rest: &[u8]) -> Option<Mark> {
    let s = String::from_utf8_lossy(rest);
    let path = s.strip_prefix("CurrentDir=")?;
    Some(Mark::Cwd {
        host: None,
        path: path.to_string(),
    })
}

/// Percent-decode a path. Bad escapes are left as they are.
#[allow(dead_code)]
pub fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(a), Some(b)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push((a << 4) | b);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[allow(dead_code)]
fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// A finished or running command.
#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq)]
pub struct CommandRecord {
    pub line: String,
    pub cwd: Option<String>,
    pub started_at: f64,
    pub ended_at: Option<f64>,
    pub status: Option<i32>,
    pub prompt_row: i64,
    pub output_row: Option<i64>,
}

/// Log of commands for one terminal. Keeps the last 500 records.
#[allow(dead_code)]
pub struct CommandLog {
    records: Vec<CommandRecord>,
    cwd: Option<String>,
    has_integration: bool,
    prompt_row: Option<i64>,
}

#[allow(dead_code)]
impl CommandLog {
    pub fn new() -> Self {
        CommandLog {
            records: Vec::new(),
            cwd: None,
            has_integration: false,
            prompt_row: None,
        }
    }

    pub fn on_mark(&mut self, mark: &Mark, now: f64, row: i64, typed_line: Option<&str>) {
        match mark {
            Mark::PromptStart => {
                self.has_integration = true;
                self.prompt_row = Some(row);
            }
            Mark::CommandStart => {
                self.has_integration = true;
            }
            Mark::OutputStart => {
                self.has_integration = true;
                if let Some(line) = typed_line {
                    if !line.is_empty() {
                        let rec = CommandRecord {
                            line: line.to_string(),
                            cwd: self.cwd.clone(),
                            started_at: now,
                            ended_at: None,
                            status: None,
                            prompt_row: self.prompt_row.unwrap_or(row),
                            output_row: Some(row),
                        };
                        if self.records.len() >= 500 {
                            self.records.remove(0);
                        }
                        self.records.push(rec);
                    }
                }
            }
            Mark::CommandEnd { status } => {
                self.has_integration = true;
                if let Some(rec) = self.records.iter_mut().rev().find(|r| r.ended_at.is_none()) {
                    rec.ended_at = Some(now);
                    rec.status = *status;
                }
            }
            Mark::Cwd { path, .. } => {
                self.cwd = Some(path.clone());
            }
            Mark::Title(_) => {}
        }
    }

    pub fn last(&self) -> Option<&CommandRecord> {
        self.records.last()
    }

    pub fn running(&self) -> Option<&CommandRecord> {
        self.records.iter().rev().find(|r| r.ended_at.is_none())
    }

    pub fn records(&self) -> &[CommandRecord] {
        &self.records
    }

    pub fn prev_prompt_row(&self, from_row: i64) -> Option<i64> {
        self.records
            .iter()
            .rev()
            .filter(|r| r.prompt_row < from_row)
            .map(|r| r.prompt_row)
            .next()
    }

    pub fn next_prompt_row(&self, from_row: i64) -> Option<i64> {
        self.records
            .iter()
            .filter(|r| r.prompt_row > from_row)
            .map(|r| r.prompt_row)
            .next()
    }

    pub fn cwd(&self) -> Option<&str> {
        self.cwd.as_deref()
    }

    pub fn has_integration(&self) -> bool {
        self.has_integration
    }
}

/// Human-readable duration.
#[allow(dead_code)]
pub fn duration_text(seconds: f64) -> String {
    if seconds < 1.0 {
        return format!("{:.1} s", seconds);
    }
    let total = seconds.round() as i64;
    if total < 60 {
        format!("{} s", total)
    } else if total < 3600 {
        let m = total / 60;
        let s = total % 60;
        format!("{} m {:02} s", m, s)
    } else {
        let h = total / 3600;
        let m = (total % 3600) / 60;
        format!("{} h {:02} m", h, m)
    }
}

/// Badge text after a command.
#[allow(dead_code)]
pub fn badge(rec: &CommandRecord, min_seconds: f64) -> Option<String> {
    let ended = rec.ended_at?;
    let dur = ended - rec.started_at;
    match rec.status {
        Some(0) => {
            if dur < min_seconds {
                None
            } else {
                Some(format!("✓ {}", duration_text(dur)))
            }
        }
        Some(code) => Some(format!("✗ {} · {}", code, duration_text(dur))),
        None => Some(format!("✗ · {}", duration_text(dur))),
    }
}

/// True when a finished command should raise a desktop notification.
#[allow(dead_code)]
pub fn should_notify(rec: &CommandRecord, min_seconds: f64, window_focused: bool) -> bool {
    if window_focused {
        return false;
    }
    let ended = match rec.ended_at {
        Some(t) => t,
        None => return false,
    };
    (ended - rec.started_at) >= min_seconds
}

/// Shell snippet for bash, zsh or fish. Unknown shell -> None.
#[allow(dead_code)]
pub fn snippet(shell: &str) -> Option<&'static str> {
    match shell {
        "bash" => Some(BASH_SNIPPET),
        "zsh" => Some(ZSH_SNIPPET),
        "fish" => Some(FISH_SNIPPET),
        _ => None,
    }
}

#[allow(dead_code)]
const BASH_SNIPPET: &str = r#"# Vaanam shell integration (bash)
if [ -n "$VAANAM" ] && [ -z "$__VAANAM_LOADED" ]; then
  __VAANAM_LOADED=1
  __vaanam_osc() { printf '\033]%s\007' "$1"; }
  __vaanam_prompt_start() { __vaanam_osc "133;A"; }
  __vaanam_prompt_end() { __vaanam_osc "133;B"; }
  __vaanam_cmd_start() { __vaanam_osc "133;C"; }
  __vaanam_cmd_end() { __vaanam_osc "133;D;$?"; }
  __vaanam_cwd() { __vaanam_osc "7;file://$HOSTNAME$PWD"; }
  __vaanam_precmd() {
    __vaanam_cmd_end
    __vaanam_cwd
    __vaanam_prompt_start
  }
  __vaanam_preexec() {
    __vaanam_prompt_end
    __vaanam_cmd_start
  }
  if [ -n "$PROMPT_COMMAND" ]; then
    PROMPT_COMMAND="__vaanam_precmd; $PROMPT_COMMAND"
  else
    PROMPT_COMMAND="__vaanam_precmd"
  fi
  trap '__vaanam_preexec' DEBUG
fi
"#;

#[allow(dead_code)]
const ZSH_SNIPPET: &str = r#"# Vaanam shell integration (zsh)
if [[ -n "$VAANAM" && -z "$__VAANAM_LOADED" ]]; then
  __VAANAM_LOADED=1
  __vaanam_osc() { printf '\033]%s\007' "$1" }
  __vaanam_prompt_start() { __vaanam_osc "133;A" }
  __vaanam_prompt_end() { __vaanam_osc "133;B" }
  __vaanam_cmd_start() { __vaanam_osc "133;C" }
  __vaanam_cmd_end() { __vaanam_osc "133;D;$?" }
  __vaanam_cwd() { __vaanam_osc "7;file://$HOST$PWD" }
  __vaanam_precmd() {
    __vaanam_cmd_end
    __vaanam_cwd
    __vaanam_prompt_start
  }
  __vaanam_preexec() {
    __vaanam_prompt_end
    __vaanam_cmd_start
  }
  precmd_functions+=(__vaanam_precmd)
  preexec_functions+=(__vaanam_preexec)
fi
"#;

#[allow(dead_code)]
const FISH_SNIPPET: &str = r#"# Vaanam shell integration (fish)
if test -n "$VAANAM"; and not set -q __VAANAM_LOADED
  set -g __VAANAM_LOADED 1
  function __vaanam_osc
    printf '\033]%s\007' $argv[1]
  end
  function __vaanam_prompt_start
    __vaanam_osc "133;A"
  end
  function __vaanam_prompt_end
    __vaanam_osc "133;B"
  end
  function __vaanam_cmd_start
    __vaanam_osc "133;C"
  end
  function __vaanam_cmd_end
    __vaanam_osc "133;D;$status"
  end
  function __vaanam_cwd
    __vaanam_osc "7;file://$hostname$PWD"
  end
  function __vaanam_prompt
    __vaanam_cmd_end
    __vaanam_cwd
    __vaanam_prompt_start
  end
  function __vaanam_preexec
    __vaanam_prompt_end
    __vaanam_cmd_start
  end
  function __vaanam_postexec
    __vaanam_cmd_end
  end
  if not contains __vaanam_prompt $fish_prompt_functions
    set -a fish_prompt_functions __vaanam_prompt
  end
  if not contains __vaanam_preexec $fish_preexec_functions
    set -a fish_preexec_functions __vaanam_preexec
  end
  if not contains __vaanam_postexec $fish_postexec_functions
    set -a fish_postexec_functions __vaanam_postexec
  end
end
"#;

#[cfg(test)]
mod tests {
    use super::*;

    fn feed_all(scanner: &mut Scanner, bytes: &[u8]) -> Vec<(u64, Mark)> {
        scanner.feed(bytes)
    }

    #[test]
    fn test_each_mark_in_one_chunk() {
        let mut s = Scanner::new();
        let marks = feed_all(&mut s, b"\x1b]133;A\x07");
        assert_eq!(marks, vec![(0, Mark::PromptStart)]);
        let marks = feed_all(&mut s, b"\x1b]133;B\x07");
        assert_eq!(marks, vec![(0, Mark::CommandStart)]);
        let marks = feed_all(&mut s, b"\x1b]133;C\x07");
        assert_eq!(marks, vec![(0, Mark::OutputStart)]);
        let marks = feed_all(&mut s, b"\x1b]133;D;0\x07");
        assert_eq!(marks, vec![(0, Mark::CommandEnd { status: Some(0) })]);
        let marks = feed_all(&mut s, b"\x1b]133;D\x07");
        assert_eq!(marks, vec![(0, Mark::CommandEnd { status: None })]);
        let marks = feed_all(&mut s, b"\x1b]7;file://host/path\x07");
        assert_eq!(
            marks,
            vec![(
                0,
                Mark::Cwd {
                    host: Some("host".into()),
                    path: "/path".into()
                }
            )]
        );
        let marks = feed_all(&mut s, b"\x1b]1337;CurrentDir=/tmp\x07");
        assert_eq!(
            marks,
            vec![(
                0,
                Mark::Cwd {
                    host: None,
                    path: "/tmp".into()
                }
            )]
        );
        let marks = feed_all(&mut s, b"\x1b]0;title\x07");
        assert_eq!(marks, vec![(0, Mark::Title("title".into()))]);
        let marks = feed_all(&mut s, b"\x1b]2;title2\x07");
        assert_eq!(marks, vec![(0, Mark::Title("title2".into()))]);
    }

    #[test]
    fn test_bel_and_st_endings() {
        let mut s = Scanner::new();
        let marks = feed_all(&mut s, b"\x1b]133;A\x07");
        assert_eq!(marks.len(), 1);
        let marks = feed_all(&mut s, b"\x1b]133;A\x1b\\");
        assert_eq!(marks.len(), 1);
        assert_eq!(marks[0].1, Mark::PromptStart);
    }

    #[test]
    fn test_8bit_forms() {
        let mut s = Scanner::new();
        let marks = feed_all(&mut s, b"\x9d133;A\x9c");
        assert_eq!(marks, vec![(0, Mark::PromptStart)]);
        let marks = feed_all(&mut s, b"\x9d133;D;1\x07");
        assert_eq!(marks, vec![(0, Mark::CommandEnd { status: Some(1) })]);
    }

    #[test]
    fn test_split_at_every_byte() {
        let seq = b"\x1b]133;D;2\x07";
        for i in 0..seq.len() {
            let mut s = Scanner::new();
            let mut marks = s.feed(&seq[..i]);
            marks.extend(s.feed(&seq[i..]));
            assert_eq!(marks.len(), 1, "split at {}", i);
            assert_eq!(marks[0].0, 0);
            assert_eq!(marks[0].1, Mark::CommandEnd { status: Some(2) });
        }
    }

    // review-fix: stale OSC start offset across feed calls
    #[test]
    fn test_offset_relative_to_finishing_call() {
        let mut s = Scanner::new();
        let marks = s.feed(b"abc\x1b]133;A");
        assert!(marks.is_empty());
        let marks = s.feed(b"\x07");
        assert_eq!(marks, vec![(0, Mark::PromptStart)]);

        let mut s = Scanner::new();
        let marks = s.feed(b"abc\x1b");
        assert!(marks.is_empty());
        let marks = s.feed(b"]133;A\x07");
        assert_eq!(marks, vec![(0, Mark::PromptStart)]);
    }

    #[test]
    fn test_two_marks_in_one_chunk() {
        let mut s = Scanner::new();
        let marks = feed_all(&mut s, b"\x1b]133;A\x07\x1b]133;B\x07");
        assert_eq!(marks.len(), 2);
        assert_eq!(marks[0].1, Mark::PromptStart);
        assert_eq!(marks[1].1, Mark::CommandStart);
    }

    #[test]
    fn test_unknown_osc() {
        let mut s = Scanner::new();
        let marks = feed_all(&mut s, b"\x1b]999;foo\x07");
        assert!(marks.is_empty());
        let marks = feed_all(&mut s, b"\x1b]133;A\x07");
        assert_eq!(marks.len(), 1);
    }

    #[test]
    fn test_osc_too_long() {
        let mut s = Scanner::new();
        let mut long = Vec::new();
        long.extend_from_slice(b"\x1b]133;A");
        long.extend(std::iter::repeat(b'x').take(5000));
        long.extend_from_slice(b"\x07");
        let marks = feed_all(&mut s, &long);
        assert!(marks.is_empty());
        let marks = feed_all(&mut s, b"\x1b]133;A\x07");
        assert_eq!(marks.len(), 1);
    }

    #[test]
    fn test_plain_text_and_lone_esc() {
        let mut s = Scanner::new();
        let marks = feed_all(&mut s, b"hello\x1bworld");
        assert!(marks.is_empty());
        let marks = feed_all(&mut s, b"\x1b]133;A\x07");
        assert_eq!(marks.len(), 1);
    }

    #[test]
    fn test_d_with_aid() {
        let mut s = Scanner::new();
        let marks = feed_all(&mut s, b"\x1b]133;D;0;aid=123\x07");
        assert_eq!(marks, vec![(0, Mark::CommandEnd { status: Some(0) })]);
        let marks = feed_all(&mut s, b"\x1b]133;D;abc\x07");
        assert_eq!(marks, vec![(0, Mark::CommandEnd { status: None })]);
    }

    #[test]
    fn test_osc7_percent() {
        let mut s = Scanner::new();
        let marks = feed_all(&mut s, b"\x1b]7;file://host/foo%20bar\x07");
        assert_eq!(
            marks,
            vec![(
                0,
                Mark::Cwd {
                    host: Some("host".into()),
                    path: "/foo bar".into()
                }
            )]
        );
        let tamil = "%E0%AE%A4%E0%AE%AE%E0%AE%BF%E0%AE%B4%E0%AF%8D";
        let seq = format!("\x1b]7;file://host/{}\x07", tamil);
        let marks = feed_all(&mut s, seq.as_bytes());
        assert_eq!(
            marks,
            vec![(
                0,
                Mark::Cwd {
                    host: Some("host".into()),
                    path: "/தமிழ்".into()
                }
            )]
        );
    }

    #[test]
    fn test_command_log_full_cycle() {
        let mut log = CommandLog::new();
        log.on_mark(&Mark::PromptStart, 1.0, 10, None);
        log.on_mark(&Mark::CommandStart, 1.1, 10, None);
        log.on_mark(&Mark::OutputStart, 1.2, 10, Some("ls"));
        assert!(log.running().is_some());
        log.on_mark(&Mark::CommandEnd { status: Some(0) }, 2.5, 12, None);
        let rec = log.last().unwrap();
        assert_eq!(rec.line, "ls");
        assert_eq!(rec.started_at, 1.2);
        assert_eq!(rec.ended_at, Some(2.5));
        assert_eq!(rec.status, Some(0));
        assert_eq!(rec.prompt_row, 10);
        assert_eq!(rec.output_row, Some(10));
        assert!(log.running().is_none());
    }

    #[test]
    fn test_command_never_ends() {
        let mut log = CommandLog::new();
        log.on_mark(&Mark::PromptStart, 1.0, 5, None);
        log.on_mark(&Mark::OutputStart, 1.1, 5, Some("sleep 100"));
        assert!(log.running().is_some());
        assert_eq!(log.last().unwrap().ended_at, None);
    }

    #[test]
    fn test_empty_enter_no_record() {
        let mut log = CommandLog::new();
        log.on_mark(&Mark::PromptStart, 1.0, 1, None);
        log.on_mark(&Mark::CommandStart, 1.1, 1, None);
        log.on_mark(&Mark::OutputStart, 1.2, 1, Some(""));
        log.on_mark(&Mark::CommandEnd { status: Some(0) }, 1.3, 1, None);
        assert!(log.records().is_empty());
        log.on_mark(&Mark::PromptStart, 2.0, 2, None);
        log.on_mark(&Mark::OutputStart, 2.1, 2, Some("pwd"));
        log.on_mark(&Mark::CommandEnd { status: Some(0) }, 2.2, 2, None);
        assert_eq!(log.records().len(), 1);
    }

    #[test]
    fn test_501_commands_keep_500() {
        let mut log = CommandLog::new();
        for i in 0..501 {
            log.on_mark(&Mark::PromptStart, i as f64, i, None);
            log.on_mark(&Mark::OutputStart, i as f64 + 0.1, i, Some("cmd"));
            log.on_mark(&Mark::CommandEnd { status: Some(0) }, i as f64 + 0.2, i, None);
        }
        assert_eq!(log.records().len(), 500);
        assert_eq!(log.records()[0].prompt_row, 1);
    }

    #[test]
    fn test_prompt_jumps() {
        let mut log = CommandLog::new();
        for i in 0..5 {
            log.on_mark(&Mark::PromptStart, i as f64, i * 10, None);
            log.on_mark(&Mark::OutputStart, i as f64 + 0.1, i * 10, Some("cmd"));
            log.on_mark(&Mark::CommandEnd { status: Some(0) }, i as f64 + 0.2, i * 10, None);
        }
        assert_eq!(log.prev_prompt_row(25), Some(20));
        assert_eq!(log.next_prompt_row(25), Some(30));
        assert_eq!(log.prev_prompt_row(0), None);
        assert_eq!(log.next_prompt_row(100), None);
    }

    #[test]
    fn test_duration_text() {
        assert_eq!(duration_text(0.4), "0.4 s");
        assert_eq!(duration_text(12.0), "12 s");
        assert_eq!(duration_text(185.0), "3 m 05 s");
        assert_eq!(duration_text(8040.0), "2 h 14 m");
    }

    #[test]
    fn test_badge_and_notify() {
        let rec = CommandRecord {
            line: "ls".into(),
            cwd: None,
            started_at: 0.0,
            ended_at: Some(12.0),
            status: Some(0),
            prompt_row: 0,
            output_row: Some(0),
        };
        assert_eq!(badge(&rec, 10.0), Some("✓ 12 s".into()));
        assert_eq!(badge(&rec, 20.0), None);
        let rec2 = CommandRecord {
            status: Some(2),
            ended_at: Some(185.0),
            ..rec.clone()
        };
        assert_eq!(badge(&rec2, 10.0), Some("✗ 2 · 3 m 05 s".into()));
        assert!(should_notify(&rec, 10.0, false));
        assert!(!should_notify(&rec, 10.0, true));
        assert!(!should_notify(&rec, 20.0, false));
    }

    #[test]
    fn test_snippets() {
        for sh in &["bash", "zsh", "fish"] {
            let s = snippet(sh).unwrap();
            assert!(s.contains("133;A"));
            assert!(s.contains("133;D"));
            assert!(s.contains("VAANAM"));
        }
        assert!(snippet("bash").unwrap().contains("PROMPT_COMMAND"));
        assert!(snippet("zsh").unwrap().contains("precmd"));
        assert!(snippet("fish").unwrap().contains("fish_prompt"));
        assert!(snippet("unknown").is_none());
    }
}
