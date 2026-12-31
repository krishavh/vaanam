use serde_json::{Map, Value};
use std::collections::HashSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Off,
    Look,
    Write,
    Run,
}

impl Level {
    pub fn parse(s: &str) -> Level {
        match s {
            "off" => Level::Off,
            "look" => Level::Look,
            "write" => Level::Write,
            "run" => Level::Run,
            _ => Level::Off,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Level::Off => "off",
            Level::Look => "look",
            Level::Write => "write",
            Level::Run => "run",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Cmd {
    Here,
    List,
    Text {
        pane: Option<i32>,
        last: bool,
        lines: usize,
    },
    Wait {
        pane: Option<i32>,
        next: bool,
        timeout_ms: u64,
    },
    NewTab {
        cwd: Option<String>,
        title: Option<String>,
        run: Option<String>,
    },
    Split {
        pane: Option<i32>,
        down: bool,
        cwd: Option<String>,
        run: Option<String>,
    },
    Focus {
        pane: Option<i32>,
        tab: Option<usize>,
    },
    Title {
        tab: Option<usize>,
        text: String,
    },
    Theme {
        name: String,
    },
    Put {
        pane: Option<i32>,
        text: String,
    },
    Run {
        pane: Option<i32>,
        line: String,
        wait: bool,
        timeout_ms: u64,
    },
    Notice {
        text: String,
    },
    Open {
        text: String,
        base: String,
    },
}

impl Cmd {
    pub fn need(&self) -> Level {
        match self {
            Cmd::Here | Cmd::List | Cmd::Text { .. } | Cmd::Wait { .. } => Level::Look,
            Cmd::NewTab { run: Some(_), .. } | Cmd::Split { run: Some(_), .. } => Level::Run,
            Cmd::Run { .. } => Level::Run,
            _ => Level::Write,
        }
    }

    pub fn name(&self) -> &'static str {
        match self {
            Cmd::Here => "here",
            Cmd::List => "ls",
            Cmd::Text { .. } => "text",
            Cmd::Wait { .. } => "wait",
            Cmd::NewTab { .. } => "new-tab",
            Cmd::Split { .. } => "split",
            Cmd::Focus { .. } => "focus",
            Cmd::Title { .. } => "title",
            Cmd::Theme { .. } => "theme",
            Cmd::Put { .. } => "put",
            Cmd::Run { .. } => "run",
            Cmd::Notice { .. } => "notice",
            Cmd::Open { .. } => "open",
        }
    }

    pub fn moves_keyboard(&self) -> bool {
        matches!(
            self,
            Cmd::NewTab { .. }
                | Cmd::Split { .. }
                | Cmd::Focus { .. }
                | Cmd::Put { .. }
                | Cmd::Run { .. }
                | Cmd::Open { .. }
        )
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Refusal {
    pub code: &'static str,
    pub text: String,
}

pub fn refuse(code: &'static str, text: impl Into<String>) -> Refusal {
    Refusal {
        code,
        text: text.into(),
    }
}

pub const MAX_REQUEST: usize = 1024 * 1024;

fn is_break(c: char) -> bool {
    matches!(c, '\r' | '\n' | '\u{0085}' | '\u{2028}' | '\u{2029}' | '\t')
}

fn is_control(c: char) -> bool {
    let u = c as u32;
    (0x00..=0x1f).contains(&u) || u == 0x7f || (0x80..=0x9f).contains(&u)
}

fn is_invisible(c: char) -> bool {
    let u = c as u32;
    u == 0x00AD
        || u == 0x061C
        || u == 0x180E
        || (0x200B..=0x200F).contains(&u)
        || (0x202A..=0x202E).contains(&u)
        || (0x2060..=0x2064).contains(&u)
        || (0x2066..=0x206F).contains(&u)
        || u == 0xFEFF
        || (0xFFF9..=0xFFFB).contains(&u)
        || (0xE0000..=0xE007F).contains(&u)
}

pub fn one_line(text: &str, max_chars: usize) -> String {
    let mut out = String::new();
    let mut last_break = false;
    for c in text.chars() {
        if is_break(c) {
            if !last_break {
                out.push(' ');
                last_break = true;
            }
            continue;
        }
        if is_control(c) || is_invisible(c) {
            continue;
        }
        last_break = false;
        out.push(c);
    }
    let trimmed = out.trim();
    trimmed.chars().take(max_chars).collect()
}

fn get_str(obj: &Map<String, Value>, key: &str) -> Result<Option<String>, Refusal> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => Err(refuse("usage", format!("field {} must be a string", key))),
    }
}

fn req_str(obj: &Map<String, Value>, key: &str) -> Result<String, Refusal> {
    match get_str(obj, key)? {
        Some(s) => Ok(s),
        None => Err(refuse("usage", format!("missing field {}", key))),
    }
}

fn get_bool(obj: &Map<String, Value>, key: &str) -> Result<bool, Refusal> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(false),
        Some(Value::Bool(b)) => Ok(*b),
        Some(_) => Err(refuse("usage", format!("field {} must be a boolean", key))),
    }
}

fn get_pane(obj: &Map<String, Value>, key: &str) -> Result<Option<i32>, Refusal> {
    match obj.get(key) {
        None => Ok(None),
        Some(Value::Null) => Err(refuse("usage", format!("field {} must be an integer", key))),
        Some(Value::Number(n)) => {
            let v = if let Some(i) = n.as_i64() {
                i
            } else if let Some(u) = n.as_u64() {
                if u > i32::MAX as u64 {
                    return Err(refuse("usage", format!("field {} is too large", key)));
                }
                u as i64
            } else {
                return Err(refuse("usage", format!("field {} must be an integer", key)));
            };
            if v <= 0 || v > i32::MAX as i64 {
                return Err(refuse("usage", format!("field {} must be a positive pane id", key)));
            }
            Ok(Some(v as i32))
        }
        Some(_) => Err(refuse("usage", format!("field {} must be an integer", key))),
    }
}

fn get_tab(obj: &Map<String, Value>, key: &str) -> Result<Option<usize>, Refusal> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => {
            let v = if let Some(i) = n.as_i64() {
                if i < 0 {
                    return Err(refuse("usage", format!("field {} must not be negative", key)));
                }
                i as u64
            } else if let Some(u) = n.as_u64() {
                u
            } else {
                return Err(refuse("usage", format!("field {} must be an integer", key)));
            };
            let idx = usize::try_from(v)
                .map_err(|_| refuse("usage", format!("field {} is too large", key)))?;
            Ok(Some(idx))
        }
        Some(_) => Err(refuse("usage", format!("field {} must be an integer", key))),
    }
}

fn get_lines(obj: &Map<String, Value>, key: &str) -> Result<usize, Refusal> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(200),
        Some(Value::Number(n)) => {
            let v = if let Some(i) = n.as_i64() {
                if i < 0 {
                    return Err(refuse("usage", format!("field {} must not be negative", key)));
                }
                i as u64
            } else if let Some(u) = n.as_u64() {
                u
            } else {
                return Err(refuse("usage", format!("field {} must be an integer", key)));
            };
            let clamped = v.clamp(1, 20_000);
            Ok(clamped as usize)
        }
        Some(_) => Err(refuse("usage", format!("field {} must be an integer", key))),
    }
}

fn get_timeout(obj: &Map<String, Value>, key: &str) -> Result<u64, Refusal> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(0),
        Some(Value::Number(n)) => {
            let v = if let Some(i) = n.as_i64() {
                if i < 0 {
                    return Err(refuse("usage", format!("field {} must not be negative", key)));
                }
                i as u64
            } else if let Some(u) = n.as_u64() {
                u
            } else {
                return Err(refuse("usage", format!("field {} must be an integer", key)));
            };
            Ok(v.min(86_400_000))
        }
        Some(_) => Err(refuse("usage", format!("field {} must be an integer", key))),
    }
}

fn check_path(s: &str, key: &str) -> Result<(), Refusal> {
    if !s.starts_with('/') {
        return Err(refuse("usage", format!("field {} must start with /", key)));
    }
    if s.len() > 4096 {
        return Err(refuse("usage", format!("field {} is too long", key)));
    }
    if s.chars().any(|c| c.is_control()) {
        return Err(refuse("usage", format!("field {} has a control character", key)));
    }
    Ok(())
}

fn check_unknown(obj: &Map<String, Value>, allowed: &[&str]) -> Result<(), Refusal> {
    let set: HashSet<&str> = allowed.iter().copied().collect();
    for key in obj.keys() {
        if !set.contains(key.as_str()) {
            return Err(refuse("usage", format!("unknown field {}", key)));
        }
    }
    Ok(())
}

fn clean_run_line(original: &str) -> Result<String, Refusal> {
    let cleaned = one_line(original, 4096);
    if cleaned.is_empty() {
        return Err(refuse("usage", "empty run line"));
    }
    if original.trim_matches(' ') != cleaned {
        return Err(refuse("refused", "the line has control characters"));
    }
    Ok(cleaned)
}

pub fn parse(line: &str) -> Result<Cmd, Refusal> {
    if line.len() > MAX_REQUEST {
        return Err(refuse("usage", "request too long"));
    }
    let value: Value = serde_json::from_str(line)
        .map_err(|_| refuse("usage", "request is not valid JSON"))?;
    let obj = value
        .as_object()
        .ok_or_else(|| refuse("usage", "request must be a JSON object"))?;
    let cmd_name = match obj.get("cmd") {
        Some(Value::String(s)) => s.as_str(),
        Some(Value::Null) | None => return Err(refuse("usage", "missing cmd")),
        Some(_) => return Err(refuse("usage", "cmd must be a string")),
    };
    match cmd_name {
        "here" => {
            check_unknown(obj, &["cmd"])?;
            Ok(Cmd::Here)
        }
        "ls" => {
            check_unknown(obj, &["cmd"])?;
            Ok(Cmd::List)
        }
        "text" => {
            check_unknown(obj, &["cmd", "pane", "last", "lines"])?;
            let pane = get_pane(obj, "pane")?;
            let last = get_bool(obj, "last")?;
            let lines = get_lines(obj, "lines")?;
            Ok(Cmd::Text { pane, last, lines })
        }
        "wait" => {
            check_unknown(obj, &["cmd", "pane", "next", "timeout_ms"])?;
            let pane = get_pane(obj, "pane")?;
            let next = get_bool(obj, "next")?;
            let timeout_ms = get_timeout(obj, "timeout_ms")?;
            Ok(Cmd::Wait {
                pane,
                next,
                timeout_ms,
            })
        }
        "new-tab" => {
            check_unknown(obj, &["cmd", "cwd", "title", "run"])?;
            let cwd = get_str(obj, "cwd")?;
            if let Some(ref p) = cwd {
                check_path(p, "cwd")?;
            }
            let title = match get_str(obj, "title")? {
                Some(t) => Some(one_line(&t, 80)),
                None => None,
            };
            let run = match get_str(obj, "run")? {
                Some(r) => Some(clean_run_line(&r)?),
                None => None,
            };
            Ok(Cmd::NewTab { cwd, title, run })
        }
        "split" => {
            check_unknown(obj, &["cmd", "pane", "down", "cwd", "run"])?;
            let pane = get_pane(obj, "pane")?;
            let down = get_bool(obj, "down")?;
            let cwd = get_str(obj, "cwd")?;
            if let Some(ref p) = cwd {
                check_path(p, "cwd")?;
            }
            let run = match get_str(obj, "run")? {
                Some(r) => Some(clean_run_line(&r)?),
                None => None,
            };
            Ok(Cmd::Split {
                pane,
                down,
                cwd,
                run,
            })
        }
        "focus" => {
            check_unknown(obj, &["cmd", "pane", "tab"])?;
            let pane = get_pane(obj, "pane")?;
            let tab = get_tab(obj, "tab")?;
            if pane.is_none() && tab.is_none() {
                return Err(refuse("usage", "focus needs pane or tab"));
            }
            Ok(Cmd::Focus { pane, tab })
        }
        "title" => {
            check_unknown(obj, &["cmd", "tab", "text"])?;
            let tab = get_tab(obj, "tab")?;
            let raw = req_str(obj, "text")?;
            let text = one_line(&raw, 80);
            Ok(Cmd::Title { tab, text })
        }
        "theme" => {
            check_unknown(obj, &["cmd", "name"])?;
            let raw = req_str(obj, "name")?;
            let name = one_line(&raw, 40);
            Ok(Cmd::Theme { name })
        }
        "put" => {
            check_unknown(obj, &["cmd", "pane", "text"])?;
            let pane = get_pane(obj, "pane")?;
            let raw = req_str(obj, "text")?;
            let text = one_line(&raw, 4096);
            if text.is_empty() {
                return Err(refuse("usage", "empty put text"));
            }
            Ok(Cmd::Put { pane, text })
        }
        "run" => {
            check_unknown(obj, &["cmd", "pane", "line", "wait", "timeout_ms"])?;
            let pane = get_pane(obj, "pane")?;
            let raw = req_str(obj, "line")?;
            let line = clean_run_line(&raw)?;
            let wait = get_bool(obj, "wait")?;
            let timeout_ms = get_timeout(obj, "timeout_ms")?;
            Ok(Cmd::Run {
                pane,
                line,
                wait,
                timeout_ms,
            })
        }
        "notice" => {
            check_unknown(obj, &["cmd", "text"])?;
            let raw = req_str(obj, "text")?;
            let text = one_line(&raw, 200);
            if text.is_empty() {
                return Err(refuse("usage", "empty notice text"));
            }
            Ok(Cmd::Notice { text })
        }
        "open" => {
            check_unknown(obj, &["cmd", "text", "base"])?;
            let text = req_str(obj, "text")?;
            let base = req_str(obj, "base")?;
            check_path(&base, "base")?;
            Ok(Cmd::Open { text, base })
        }
        _ => Err(refuse("usage", format!("unknown cmd {}", cmd_name))),
    }
}

pub fn allowed(level: Level, cmd: &Cmd) -> Result<(), Refusal> {
    if level < cmd.need() {
        return Err(refuse(
            "refused",
            format!(
                "control is \"{}\", this needs \"{}\": Settings, Privacy, Control from scripts",
                level.name(),
                cmd.need().name()
            ),
        ));
    }
    Ok(())
}

pub fn may_read(all: bool, own: Option<i32>, pane: i32) -> bool {
    all || own == Some(pane)
}

pub fn ok(data: Value) -> String {
    serde_json::json!({"ok": true, "data": data}).to_string()
}

pub fn no(r: &Refusal) -> String {
    serde_json::json!({"ok": false, "code": r.code, "error": r.text}).to_string()
}

fn known_code(code: &str) -> &'static str {
    match code {
        "usage" => "usage",
        "refused" => "refused",
        "nowindow" => "nowindow",
        "timeout" => "timeout",
        "busy" => "busy",
        "notfound" => "notfound",
        "error" => "error",
        _ => "error",
    }
}

pub fn read_answer(line: &str) -> Result<Value, Refusal> {
    let value: Value = serde_json::from_str(line)
        .map_err(|_| refuse("error", "bad answer"))?;
    let obj = value
        .as_object()
        .ok_or_else(|| refuse("error", "bad answer"))?;
    let ok_flag = match obj.get("ok") {
        Some(Value::Bool(b)) => *b,
        _ => return Err(refuse("error", "bad answer")),
    };
    if ok_flag {
        Ok(obj.get("data").cloned().unwrap_or(Value::Null))
    } else {
        let code = obj
            .get("code")
            .and_then(|v| v.as_str())
            .unwrap_or("error");
        let text = obj
            .get("error")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        Err(refuse(known_code(code), text))
    }
}

pub fn exit_code(code: &str) -> i32 {
    match code {
        "usage" => 2,
        "refused" => 3,
        "nowindow" => 4,
        "timeout" => 5,
        "busy" => 6,
        "notfound" => 7,
        _ => 1,
    }
}

pub struct Rate {
    times: Vec<u64>,
}

impl Rate {
    pub fn new() -> Rate {
        Rate { times: Vec::new() }
    }

    pub fn take(&mut self, now_ms: u64) -> bool {
        self.times
            .retain(|&t| now_ms.saturating_sub(t) < 1000);
        if self.times.len() >= 20 {
            false
        } else {
            self.times.push(now_ms);
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn level_parse_odd() {
        let mut wrong = Vec::new();
        for s in ["Run", " run", "RUN", "", "off ", "look\n", "write!", "runx"] {
            if Level::parse(s) != Level::Off {
                wrong.push(format!("{:?} -> {:?}", s, Level::parse(s)));
            }
        }
        assert!(wrong.is_empty(), "{:?}", wrong);
    }

    #[test]
    fn level_names() {
        assert_eq!(Level::Off.name(), "off");
        assert_eq!(Level::Look.name(), "look");
        assert_eq!(Level::Write.name(), "write");
        assert_eq!(Level::Run.name(), "run");
    }

    #[test]
    fn parse_all_fields() {
        let mut wrong = Vec::new();
        let cases: Vec<(&str, Cmd)> = vec![
            (r#"{"cmd":"here"}"#, Cmd::Here),
            (r#"{"cmd":"ls"}"#, Cmd::List),
            (
                r#"{"cmd":"text","pane":7,"last":true,"lines":50}"#,
                Cmd::Text { pane: Some(7), last: true, lines: 50 },
            ),
            (
                r#"{"cmd":"wait","pane":7,"next":true,"timeout_ms":500}"#,
                Cmd::Wait { pane: Some(7), next: true, timeout_ms: 500 },
            ),
            (
                r#"{"cmd":"new-tab","cwd":"/tmp","title":"hi","run":"ls"}"#,
                Cmd::NewTab { cwd: Some("/tmp".into()), title: Some("hi".into()), run: Some("ls".into()) },
            ),
            (
                r#"{"cmd":"split","pane":7,"down":true,"cwd":"/tmp","run":"ls"}"#,
                Cmd::Split { pane: Some(7), down: true, cwd: Some("/tmp".into()), run: Some("ls".into()) },
            ),
            (
                r#"{"cmd":"focus","pane":7,"tab":2}"#,
                Cmd::Focus { pane: Some(7), tab: Some(2) },
            ),
            (
                r#"{"cmd":"title","tab":2,"text":"hello"}"#,
                Cmd::Title { tab: Some(2), text: "hello".into() },
            ),
            (
                r#"{"cmd":"theme","name":"dark"}"#,
                Cmd::Theme { name: "dark".into() },
            ),
            (
                r#"{"cmd":"put","pane":7,"text":"ls -la"}"#,
                Cmd::Put { pane: Some(7), text: "ls -la".into() },
            ),
            (
                r#"{"cmd":"run","pane":7,"line":"ls","wait":true,"timeout_ms":100}"#,
                Cmd::Run { pane: Some(7), line: "ls".into(), wait: true, timeout_ms: 100 },
            ),
            (
                r#"{"cmd":"notice","text":"hi"}"#,
                Cmd::Notice { text: "hi".into() },
            ),
            (
                r#"{"cmd":"open","text":"layout","base":"/tmp"}"#,
                Cmd::Open { text: "layout".into(), base: "/tmp".into() },
            ),
        ];
        for (s, want) in cases {
            match parse(s) {
                Ok(got) => {
                    if got != want {
                        wrong.push(format!("{}: got {:?} want {:?}", s, got, want));
                    }
                }
                Err(e) => wrong.push(format!("{}: err {:?}", s, e)),
            }
        }
        assert!(wrong.is_empty(), "{:?}", wrong);
    }

    #[test]
    fn parse_least_fields() {
        let mut wrong = Vec::new();
        let cases: Vec<(&str, Cmd)> = vec![
            (r#"{"cmd":"text"}"#, Cmd::Text { pane: None, last: false, lines: 200 }),
            (r#"{"cmd":"wait"}"#, Cmd::Wait { pane: None, next: false, timeout_ms: 0 }),
            (r#"{"cmd":"new-tab"}"#, Cmd::NewTab { cwd: None, title: None, run: None }),
            (r#"{"cmd":"split"}"#, Cmd::Split { pane: None, down: false, cwd: None, run: None }),
            (r#"{"cmd":"focus","pane":1}"#, Cmd::Focus { pane: Some(1), tab: None }),
            (r#"{"cmd":"focus","tab":0}"#, Cmd::Focus { pane: None, tab: Some(0) }),
            (r#"{"cmd":"title","text":"x"}"#, Cmd::Title { tab: None, text: "x".into() }),
            (r#"{"cmd":"theme","name":"x"}"#, Cmd::Theme { name: "x".into() }),
            (r#"{"cmd":"put","text":"x"}"#, Cmd::Put { pane: None, text: "x".into() }),
            (r#"{"cmd":"run","line":"x"}"#, Cmd::Run { pane: None, line: "x".into(), wait: false, timeout_ms: 0 }),
            (r#"{"cmd":"notice","text":"x"}"#, Cmd::Notice { text: "x".into() }),
            (r#"{"cmd":"open","text":"x","base":"/"}"#, Cmd::Open { text: "x".into(), base: "/".into() }),
        ];
        for (s, want) in cases {
            match parse(s) {
                Ok(got) => {
                    if got != want {
                        wrong.push(format!("{}: got {:?} want {:?}", s, got, want));
                    }
                }
                Err(e) => wrong.push(format!("{}: err {:?}", s, e)),
            }
        }
        assert!(wrong.is_empty(), "{:?}", wrong);
    }

    #[test]
    fn parse_wrong_types_and_unknown() {
        let mut wrong = Vec::new();
        let bad = [
            r#"{"cmd":"put","text":5}"#,
            r#"{"cmd":"put","text":"x","pane":"7"}"#,
            r#"{"cmd":"put","text":"x","pane":0}"#,
            r#"{"cmd":"put","text":"x","pane":-1}"#,
            r#"{"cmd":"put","text":"x","pane":2147483648}"#,
            r#"{"cmd":"put","text":"x","extra":1}"#,
            r#"{"cmd":"nope"}"#,
            r#"{"cmd":"put","text":""}"#,
            r#"{"cmd":"put","text":null}"#,
            r#"{"cmd":"put","text":"x","pane":null}"#,
            r#"{"cmd":"title","text":null}"#,
            r#"{"cmd":"run","line":""}"#,
            r#"{"cmd":"run","line":"ls\nrm"}"#,
            r#"{"cmd":"notice","text":""}"#,
            r#"{"cmd":"new-tab","run":""}"#,
            r#"{"cmd":"split","run":""}"#,
            r#"{"cmd":"focus"}"#,
            r#"{"cmd":"open","text":"x","base":"relative"}"#,
            r#"{"cmd":"open","text":"x","base":"/tmp\n"}"#,
            r#"{"cmd":"text","lines":"5"}"#,
            r#"{"cmd":"wait","timeout_ms":-1}"#,
            r#"{"cmd":"focus","tab":-1}"#,
            r#"{"cmd":"focus","tab":1.5}"#,
            r#"{"cmd":"text","last":"yes"}"#,
            r#"{"cmd":"put","text":"x","pane":1.0}"#,
            r#"[]"#,
            r#"not json"#,
        ];
        for s in bad {
            match parse(s) {
                Ok(c) => wrong.push(format!("{}: expected err, got {:?}", s, c)),
                Err(e) => {
                    if e.code != "usage" && e.code != "refused" {
                        wrong.push(format!("{}: unexpected code {}", s, e.code));
                    }
                }
            }
        }
        assert!(wrong.is_empty(), "{:?}", wrong);
    }

    #[test]
    fn parse_clamping() {
        let mut wrong = Vec::new();
        match parse(r#"{"cmd":"text","lines":0}"#) {
            Ok(Cmd::Text { lines, .. }) if lines == 1 => {}
            other => wrong.push(format!("lines 0: {:?}", other)),
        }
        match parse(r#"{"cmd":"text","lines":99999}"#) {
            Ok(Cmd::Text { lines, .. }) if lines == 20000 => {}
            other => wrong.push(format!("lines big: {:?}", other)),
        }
        match parse(r#"{"cmd":"wait","timeout_ms":999999999}"#) {
            Ok(Cmd::Wait { timeout_ms, .. }) if timeout_ms == 86_400_000 => {}
            other => wrong.push(format!("timeout big: {:?}", other)),
        }
        assert!(wrong.is_empty(), "{:?}", wrong);
    }

    #[test]
    fn need_and_allowed_table() {
        let mut wrong = Vec::new();
        let cmds: Vec<Cmd> = vec![
            Cmd::Here,
            Cmd::List,
            Cmd::Text { pane: None, last: false, lines: 200 },
            Cmd::Wait { pane: None, next: false, timeout_ms: 0 },
            Cmd::NewTab { cwd: None, title: None, run: None },
            Cmd::NewTab { cwd: None, title: None, run: Some("ls".into()) },
            Cmd::Split { pane: None, down: false, cwd: None, run: None },
            Cmd::Split { pane: None, down: false, cwd: None, run: Some("ls".into()) },
            Cmd::Focus { pane: Some(1), tab: None },
            Cmd::Title { tab: None, text: "x".into() },
            Cmd::Theme { name: "x".into() },
            Cmd::Put { pane: None, text: "x".into() },
            Cmd::Run { pane: None, line: "x".into(), wait: false, timeout_ms: 0 },
            Cmd::Notice { text: "x".into() },
            Cmd::Open { text: "x".into(), base: "/".into() },
        ];
        let levels = [Level::Off, Level::Look, Level::Write, Level::Run];
        for cmd in &cmds {
            let need = cmd.need();
            for &lvl in &levels {
                let res = allowed(lvl, cmd);
                let should_ok = lvl >= need;
                if should_ok && res.is_err() {
                    wrong.push(format!("{:?} at {:?} should pass, got {:?}", cmd, lvl, res));
                }
                if !should_ok && res.is_ok() {
                    wrong.push(format!("{:?} at {:?} should fail", cmd, lvl));
                }
            }
        }
        assert!(wrong.is_empty(), "{:?}", wrong);
    }

    #[test]
    fn need_values() {
        let mut wrong = Vec::new();
        let cases: Vec<(Cmd, Level)> = vec![
            (Cmd::Here, Level::Look),
            (Cmd::List, Level::Look),
            (Cmd::Text { pane: None, last: false, lines: 200 }, Level::Look),
            (Cmd::Wait { pane: None, next: false, timeout_ms: 0 }, Level::Look),
            (Cmd::NewTab { cwd: None, title: None, run: None }, Level::Write),
            (Cmd::NewTab { cwd: None, title: None, run: Some("ls".into()) }, Level::Run),
            (Cmd::Split { pane: None, down: false, cwd: None, run: None }, Level::Write),
            (Cmd::Split { pane: None, down: false, cwd: None, run: Some("ls".into()) }, Level::Run),
            (Cmd::Focus { pane: Some(1), tab: None }, Level::Write),
            (Cmd::Title { tab: None, text: "x".into() }, Level::Write),
            (Cmd::Theme { name: "x".into() }, Level::Write),
            (Cmd::Put { pane: None, text: "x".into() }, Level::Write),
            (Cmd::Run { pane: None, line: "x".into(), wait: false, timeout_ms: 0 }, Level::Run),
            (Cmd::Notice { text: "x".into() }, Level::Write),
            (Cmd::Open { text: "x".into(), base: "/".into() }, Level::Write),
        ];
        for (cmd, want) in cases {
            if cmd.need() != want {
                wrong.push(format!("{:?}: got {:?} want {:?}", cmd, cmd.need(), want));
            }
        }
        assert!(wrong.is_empty(), "{:?}", wrong);
    }

    #[test]
    fn moves_keyboard_values() {
        let mut wrong = Vec::new();
        let cases: Vec<(Cmd, bool)> = vec![
            (Cmd::Here, false),
            (Cmd::List, false),
            (Cmd::Text { pane: None, last: false, lines: 200 }, false),
            (Cmd::Wait { pane: None, next: false, timeout_ms: 0 }, false),
            (Cmd::NewTab { cwd: None, title: None, run: None }, true),
            (Cmd::Split { pane: None, down: false, cwd: None, run: None }, true),
            (Cmd::Focus { pane: Some(1), tab: None }, true),
            (Cmd::Title { tab: None, text: "x".into() }, false),
            (Cmd::Theme { name: "x".into() }, false),
            (Cmd::Put { pane: None, text: "x".into() }, true),
            (Cmd::Run { pane: None, line: "x".into(), wait: false, timeout_ms: 0 }, true),
            (Cmd::Notice { text: "x".into() }, false),
            (Cmd::Open { text: "x".into(), base: "/".into() }, true),
        ];
        for (cmd, want) in cases {
            if cmd.moves_keyboard() != want {
                wrong.push(format!("{:?}: got {} want {}", cmd, cmd.moves_keyboard(), want));
            }
        }
        assert!(wrong.is_empty(), "{:?}", wrong);
    }

    #[test]
    fn one_line_cases() {
        let mut wrong = Vec::new();
        let cases: Vec<(&str, usize, &str)> = vec![
            ("rm -rf /\n", 100, "rm -rf /"),
            ("\x1b[201~\rls", 100, "[201~ ls"),
            ("a\u{202e}b", 100, "ab"),
            ("\u{9b}201~x", 100, "201~x"),
            ("வணக்கம்", 100, "வணக்கம்"),
            ("😀😀", 100, "😀😀"),
            ("abcdef", 3, "abc"),
            ("a\n\nb", 100, "a b"),
            ("a\t\tb", 100, "a b"),
            ("  hi  ", 100, "hi"),
            ("a\u{200d}b", 100, "ab"),
        ];
        for (input, max, want) in cases {
            let got = one_line(input, max);
            if got != want {
                wrong.push(format!("{:?} -> {:?} want {:?}", input, got, want));
            }
        }
        assert!(wrong.is_empty(), "{:?}", wrong);
    }

    #[test]
    fn run_control_refused() {
        let mut wrong = Vec::new();
        match parse(r#"{"cmd":"run","line":"ls\nrm"}"#) {
            Err(e) if e.code == "refused" => {}
            other => wrong.push(format!("run newline: {:?}", other)),
        }
        match parse(r#"{"cmd":"run","line":"ls\u001b"}"#) {
            Err(e) if e.code == "refused" => {}
            other => wrong.push(format!("run esc: {:?}", other)),
        }
        match parse(r#"{"cmd":"run","line":"  ls  "}"#) {
            Ok(Cmd::Run { line, .. }) if line == "ls" => {}
            other => wrong.push(format!("run spaces: {:?}", other)),
        }
        assert!(wrong.is_empty(), "{:?}", wrong);
    }

    #[test]
    fn answers_round_trip() {
        let mut wrong = Vec::new();
        let data = serde_json::json!({"a": 1});
        let s = ok(data.clone());
        match read_answer(&s) {
            Ok(v) if v == data => {}
            other => wrong.push(format!("ok round trip: {:?}", other)),
        }
        let r = refuse("busy", "try later");
        let s = no(&r);
        match read_answer(&s) {
            Err(e) if e.code == "busy" && e.text == "try later" => {}
            other => wrong.push(format!("no round trip: {:?}", other)),
        }
        match read_answer(r#"{"ok":false,"code":"weird","error":"x"}"#) {
            Err(e) if e.code == "error" && e.text == "x" => {}
            other => wrong.push(format!("foreign code: {:?}", other)),
        }
        match read_answer("not json") {
            Err(e) if e.code == "error" => {}
            other => wrong.push(format!("bad json: {:?}", other)),
        }
        assert!(wrong.is_empty(), "{:?}", wrong);
    }

    #[test]
    fn exit_codes() {
        let mut wrong = Vec::new();
        let cases = [
            ("usage", 2),
            ("refused", 3),
            ("nowindow", 4),
            ("timeout", 5),
            ("busy", 6),
            ("notfound", 7),
            ("error", 1),
            ("other", 1),
        ];
        for (code, want) in cases {
            if exit_code(code) != want {
                wrong.push(format!("{}: got {} want {}", code, exit_code(code), want));
            }
        }
        assert!(wrong.is_empty(), "{:?}", wrong);
    }

    #[test]
    fn rate_limit() {
        let mut wrong = Vec::new();
        let mut r = Rate::new();
        for i in 0..20 {
            if !r.take(i) {
                wrong.push(format!("take {} should pass", i));
            }
        }
        if r.take(20) {
            wrong.push("21st take should fail".to_string());
        }
        if !r.take(1000) {
            wrong.push("take at 1000 should pass".to_string());
        }
        if !r.take(1001) {
            wrong.push("take at 1001 should pass".to_string());
        }
        assert!(wrong.is_empty(), "{:?}", wrong);
    }

    #[test]
    fn may_read_cases() {
        assert!(may_read(true, None, 5));
        assert!(may_read(false, Some(5), 5));
        assert!(!may_read(false, Some(5), 6));
        assert!(!may_read(false, None, 5));
    }
}
