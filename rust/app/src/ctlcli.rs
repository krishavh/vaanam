use std::io::{IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{Map, Value};

use crate::ctlproto::{exit_code, refuse, Refusal};
use crate::ctlsock;
use crate::optable::{parse_ctl, Parsed};

const MAX_OPEN_BYTES: u64 = 1024 * 1024 - 4096;

pub fn run(args: &[String]) -> i32 {
    let parsed = match parse_ctl(args) {
        Ok(p) => p,
        Err(msg) => {
            eprintln!("{}", msg);
            eprintln!("vaanam ctl --help shows all commands");
            return 2;
        }
    };
    if parsed.help {
        print_line(&crate::optable::ctl_help());
        return 0;
    }

    let here = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let home = std::env::var("HOME").unwrap_or_default();

    if parsed.sub.name == "ls" && !parsed.has("window") {
        return run_ls_all(&parsed, &here, &home);
    }

    let pid = match choose_window(&parsed) {
        Ok(pid) => pid,
        Err(r) => {
            eprintln!("vaanam ctl: {}", r.text);
            return exit_code(r.code);
        }
    };

    let req = match request(&parsed, &here, &home) {
        Ok(v) => v,
        Err(r) => {
            eprintln!("vaanam ctl: {}", r.text);
            return exit_code(r.code);
        }
    };

    let line = match serde_json::to_string(&req) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("vaanam ctl: {}", e);
            return 2;
        }
    };

    let limit = ask_limit(&parsed);
    let answer = match ctlsock::ask(&ctlsock::dir(), pid, &line, limit) {
        Ok(v) => v,
        Err(r) => {
            eprintln!("vaanam ctl: {}", r.text);
            return exit_code(r.code);
        }
    };

    print_answer(&parsed, &answer)
}

fn run_ls_all(p: &Parsed, here: &Path, home: &str) -> i32 {
    let req = match request(p, here, home) {
        Ok(v) => v,
        Err(r) => {
            eprintln!("vaanam ctl: {}", r.text);
            return exit_code(r.code);
        }
    };
    let line = match serde_json::to_string(&req) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("vaanam ctl: {}", e);
            return 2;
        }
    };

    let dir = ctlsock::dir();
    let mut answers: Vec<Value> = Vec::new();
    let mut last_refusal: Option<Refusal> = None;
    for pid in ctlsock::windows_in(&dir) {
        match ctlsock::ask(&dir, pid, &line, Some(Duration::from_secs(30))) {
            Ok(v) => answers.push(v),
            Err(r) => {
                last_refusal = Some(r);
            }
        }
    }

    if answers.is_empty() {
        if let Some(r) = last_refusal {
            eprintln!("vaanam ctl: {}", crate::ctlproto::one_line(&r.text, 500));
            return exit_code(r.code);
        }
        let r = refuse(
            "nowindow",
            "no window listens. Turn it on: Settings, Privacy, Control from scripts",
        );
        eprintln!("vaanam ctl: {}", crate::ctlproto::one_line(&r.text, 500));
        return exit_code(r.code);
    }

    print_json(&Value::Array(answers));
    0
}

fn choose_window(p: &Parsed) -> Result<i32, Refusal> {
    if let Some(raw) = p.value("window") {
        return raw
            .parse::<i32>()
            .map_err(|_| refuse("badarg", format!("bad window pid: {}", raw)));
    }

    let dir = ctlsock::dir();
    let pids = ctlsock::windows_in(&dir);
    if pids.is_empty() {
        return Err(no_window_refusal());
    }

    let mut answers: Vec<(i32, Value)> = Vec::new();
    for pid in pids {
        if let Ok(v) = ctlsock::ask(&dir, pid, r#"{"cmd":"here"}"#, Some(Duration::from_secs(2))) {
            answers.push((pid, v));
        }
    }
    if answers.is_empty() {
        return Err(no_window_refusal());
    }

    let with_pane: Vec<&(i32, Value)> = answers
        .iter()
        .filter(|(_, v)| v.get("pane").map(|x| !x.is_null()).unwrap_or(false))
        .collect();
    if with_pane.len() == 1 {
        return Ok(with_pane[0].0);
    }
    if with_pane.len() > 1 {
        let focused: Vec<&(i32, Value)> = with_pane
            .iter()
            .copied()
            .filter(|(_, v)| v.get("focused").and_then(|x| x.as_bool()).unwrap_or(false))
            .collect();
        if focused.len() == 1 {
            return Ok(focused[0].0);
        }
        return Err(many_windows_refusal(&answers));
    }

    if answers.len() == 1 {
        return Ok(answers[0].0);
    }
    let focused: Vec<&(i32, Value)> = answers
        .iter()
        .filter(|(_, v)| v.get("focused").and_then(|x| x.as_bool()).unwrap_or(false))
        .collect();
    if focused.len() == 1 {
        return Ok(focused[0].0);
    }
    Err(many_windows_refusal(&answers))
}

fn no_window_refusal() -> Refusal {
    refuse(
        "nowindow",
        "no window listens. Turn it on: Settings, Privacy, Control from scripts",
    )
}

fn many_windows_refusal(answers: &[(i32, Value)]) -> Refusal {
    let mut pids: Vec<String> = answers.iter().map(|(pid, _)| pid.to_string()).collect();
    pids.sort();
    refuse(
        "nowindow",
        format!(
            "more than one window: use --window PID ({})",
            pids.join(", ")
        ),
    )
}

fn ask_limit(p: &Parsed) -> Option<Duration> {
    let is_wait = p.sub.name == "wait" || (p.sub.name == "run" && p.has("wait"));
    if !is_wait {
        return Some(Duration::from_secs(30));
    }
    match p.value("timeout") {
        Some(raw) => match raw.parse::<f64>() {
            Ok(secs) if secs.is_finite() && secs >= 0.0 => {
                let total = (secs + 5.0).min(86_400.0);
                Some(Duration::from_secs_f64(total))
            }
            _ => Some(Duration::from_secs(30)),
        },
        None => None,
    }
}

fn print_answer(p: &Parsed, value: &Value) -> i32 {
    if p.has("json") {
        print_json(value);
        if p.sub.name == "wait" || (p.sub.name == "run" && p.has("wait")) {
            return wait_status(value);
        }
        return 0;
    }

    match p.sub.name {
        "text" => {
            if let Some(s) = value.get("text").and_then(|v| v.as_str()) {
                print_text(s);
            }
            0
        }
        "ls" => {
            print_json(value);
            0
        }
        "wait" => wait_status(value),
        "run" if p.has("wait") => wait_status(value),
        "new-tab" | "split" => {
            if let Some(id) = value.get("pane").and_then(|v| v.as_i64()) {
                print_line(&id.to_string());
            }
            0
        }
        _ => 0,
    }
}

fn wait_status(value: &Value) -> i32 {
    let code = value
        .get("exit")
        .and_then(|v| v.as_i64())
        .unwrap_or(1);
    let secs = value
        .get("seconds")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    print_line(&format!("exit {}  {:.1} s", code, secs));
    if code == 0 { 0 } else { 1 }
}

fn print_json(value: &Value) {
    if let Ok(s) = serde_json::to_string_pretty(value) {
        print_line(&s);
    }
}

fn print_line(s: &str) {
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    let _ = writeln!(out, "{}", s);
}

fn print_text(s: &str) {
    let text = if std::io::stdout().is_terminal() {
        clean_terminal_text(s)
    } else {
        s.to_string()
    };
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    let _ = write!(out, "{}", text);
    if !text.ends_with('\n') {
        let _ = writeln!(out);
    }
}

fn clean_terminal_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if c.is_control() && c != '\n' && c != '\t' {
            continue;
        }
        out.push(c);
    }
    out
}

fn request(p: &Parsed, here: &Path, home: &str) -> Result<Value, Refusal> {
    let mut obj = Map::new();
    obj.insert("cmd".to_string(), Value::String(p.sub.name.to_string()));

    match p.sub.name {
        "here" | "ls" => {}
        "text" => {
            insert_opt_i32(&mut obj, p, "pane")?;
            if p.has("last") {
                obj.insert("last".to_string(), Value::Bool(true));
            }
            insert_opt_usize(&mut obj, p, "lines")?;
        }
        "wait" => {
            insert_opt_i32(&mut obj, p, "pane")?;
            if p.has("next") {
                obj.insert("next".to_string(), Value::Bool(true));
            }
            insert_timeout_ms(&mut obj, p)?;
        }
        "new-tab" => {
            insert_cwd(&mut obj, p, here, home)?;
            insert_opt_string(&mut obj, p, "title", "title");
            insert_words_run(&mut obj, p);
        }
        "split" => {
            insert_opt_i32(&mut obj, p, "pane")?;
            if p.has("down") {
                obj.insert("down".to_string(), Value::Bool(true));
            }
            insert_cwd(&mut obj, p, here, home)?;
            insert_words_run(&mut obj, p);
        }
        "focus" => {
            insert_opt_i32(&mut obj, p, "pane")?;
            insert_opt_usize(&mut obj, p, "tab")?;
        }
        "title" => {
            insert_opt_usize(&mut obj, p, "tab")?;
            obj.insert("text".to_string(), Value::String(p.words.join(" ")));
        }
        "theme" => {
            obj.insert("name".to_string(), Value::String(p.words.join(" ")));
        }
        "put" => {
            insert_opt_i32(&mut obj, p, "pane")?;
            obj.insert("text".to_string(), Value::String(p.words.join(" ")));
        }
        "run" => {
            insert_opt_i32(&mut obj, p, "pane")?;
            obj.insert("line".to_string(), Value::String(p.words.join(" ")));
            if p.has("wait") {
                obj.insert("wait".to_string(), Value::Bool(true));
            }
            insert_timeout_ms(&mut obj, p)?;
        }
        "notice" => {
            obj.insert("text".to_string(), Value::String(p.words.join(" ")));
        }
        "open" => {
            let x = p.words.join(" ");
            let (text, base) = read_open(&x, here)?;
            obj.insert("text".to_string(), Value::String(text));
            obj.insert("base".to_string(), Value::String(base));
        }
        _ => {}
    }

    Ok(Value::Object(obj))
}

fn insert_words_run(obj: &mut Map<String, Value>, p: &Parsed) {
    if !p.words.is_empty() {
        obj.insert("run".to_string(), Value::String(p.words.join(" ")));
    }
}

fn insert_opt_string(obj: &mut Map<String, Value>, p: &Parsed, long: &str, key: &str) {
    if let Some(v) = p.value(long) {
        obj.insert(key.to_string(), Value::String(v.to_string()));
    }
}

fn insert_opt_i32(obj: &mut Map<String, Value>, p: &Parsed, long: &str) -> Result<(), Refusal> {
    if let Some(raw) = p.value(long) {
        let n = raw
            .parse::<i32>()
            .map_err(|_| refuse("usage", format!("bad {}: {}", long, raw)))?;
        obj.insert(long.to_string(), Value::Number(n.into()));
    }
    Ok(())
}

fn insert_opt_usize(obj: &mut Map<String, Value>, p: &Parsed, long: &str) -> Result<(), Refusal> {
    if let Some(raw) = p.value(long) {
        let n = raw
            .parse::<usize>()
            .map_err(|_| refuse("usage", format!("bad {}: {}", long, raw)))?;
        obj.insert(long.to_string(), Value::Number((n as u64).into()));
    }
    Ok(())
}

fn insert_timeout_ms(obj: &mut Map<String, Value>, p: &Parsed) -> Result<(), Refusal> {
    if let Some(raw) = p.value("timeout") {
        let secs = raw
            .parse::<f64>()
            .map_err(|_| refuse("usage", format!("bad timeout: {}", raw)))?;
        if !secs.is_finite() || secs < 0.0 {
            return Err(refuse("usage", format!("bad timeout: {}", raw)));
        }
        let ms = (secs * 1000.0).round() as u64;
        obj.insert("timeout_ms".to_string(), Value::Number(ms.into()));
    }
    Ok(())
}

fn insert_cwd(
    obj: &mut Map<String, Value>,
    p: &Parsed,
    here: &Path,
    home: &str,
) -> Result<(), Refusal> {
    if let Some(raw) = p.value("cwd") {
        obj.insert("cwd".to_string(), Value::String(abs_path(raw, here, home)));
    }
    Ok(())
}

fn abs_path(raw: &str, here: &Path, home: &str) -> String {
    if raw == "~" {
        return home.to_string();
    }
    if let Some(rest) = raw.strip_prefix("~/") {
        return Path::new(home).join(rest).to_string_lossy().to_string();
    }
    let p = Path::new(raw);
    if p.is_absolute() {
        raw.to_string()
    } else {
        here.join(p).to_string_lossy().to_string()
    }
}

fn read_open(x: &str, here: &Path) -> Result<(String, String), Refusal> {
    if x.is_empty() {
        return Err(refuse("notfound", "open: empty name"));
    }

    let looks_file = x.contains('/') || x.ends_with(".json") || here.join(x).is_file();
    let path = if looks_file {
        let p = Path::new(x);
        if p.is_absolute() {
            p.to_path_buf()
        } else {
            here.join(p)
        }
    } else {
        if x.starts_with('.') {
            return Err(refuse("notfound", format!("no such workspace: {}", x)));
        }
        crate::focus_data_dir()
            .join("workspaces")
            .join(format!("{}.json", x))
    };

    let path = if path.is_absolute() {
        path
    } else {
        here.join(path)
    };

    let meta = std::fs::metadata(&path)
        .map_err(|_| refuse("notfound", format!("cannot read {}", path.display())))?;
    if !meta.is_file() {
        return Err(refuse("notfound", format!("not a file: {}", path.display())));
    }

    if meta.len() > MAX_OPEN_BYTES {
        return Err(refuse("usage", "the file is too large"));
    }

    let mut file = std::fs::File::open(&path)
        .map_err(|_| refuse("notfound", format!("cannot read {}", path.display())))?;
    let mut bytes = Vec::new();
    (&mut file)
        .take(MAX_OPEN_BYTES)
        .read_to_end(&mut bytes)
        .map_err(|_| refuse("notfound", format!("cannot read {}", path.display())))?;
    let text = String::from_utf8(bytes)
        .map_err(|_| refuse("notfound", format!("not UTF-8: {}", path.display())))?;

    let base = path
        .parent()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default();
    Ok((text, base))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ctlproto;
    use crate::optable;

    fn parsed(args: &[&str]) -> Parsed {
        let v: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        optable::parse_ctl(&v).expect("parse")
    }

    fn req(args: &[&str], here: &Path, home: &str) -> Value {
        let p = parsed(args);
        request(&p, here, home).expect("request")
    }

    #[test]
    fn requests_match_ctlproto() {
        let here = Path::new("/tmp/here");
        let home = "/home/u";
        let dir = std::env::temp_dir().join(format!("vaanam-ctlcli-req-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let file = dir.join("a.json");
        std::fs::write(&file, "hello").expect("write");
        let file_s = file.to_string_lossy().to_string();
        let base_s = dir.to_string_lossy().to_string();

        let cases: Vec<(Vec<&str>, ctlproto::Cmd)> = vec![
            (vec!["ls"], ctlproto::Cmd::List),
            (
                vec!["text", "--pane", "2", "--last", "--lines", "10"],
                ctlproto::Cmd::Text {
                    pane: Some(2),
                    last: true,
                    lines: 10,
                },
            ),
            (
                vec!["wait", "--pane", "1", "--next", "--timeout", "1.5"],
                ctlproto::Cmd::Wait {
                    pane: Some(1),
                    next: true,
                    timeout_ms: 1500,
                },
            ),
            (
                vec!["new-tab", "--cwd", "sub", "--title", "t", "make", "all"],
                ctlproto::Cmd::NewTab {
                    cwd: Some("/tmp/here/sub".to_string()),
                    title: Some("t".to_string()),
                    run: Some("make all".to_string()),
                },
            ),
            (
                vec!["split", "--pane", "1", "--down", "--cwd", "~/x", "ls", "-la"],
                ctlproto::Cmd::Split {
                    pane: Some(1),
                    down: true,
                    cwd: Some("/home/u/x".to_string()),
                    run: Some("ls -la".to_string()),
                },
            ),
            (
                vec!["focus", "--pane", "1"],
                ctlproto::Cmd::Focus {
                    pane: Some(1),
                    tab: None,
                },
            ),
            (
                vec!["title", "--tab", "1", "hello", "world"],
                ctlproto::Cmd::Title {
                    tab: Some(1),
                    text: "hello world".to_string(),
                },
            ),
            (
                vec!["theme", "aurora"],
                ctlproto::Cmd::Theme {
                    name: "aurora".to_string(),
                },
            ),
            (
                vec!["put", "--pane", "1", "hi", "there"],
                ctlproto::Cmd::Put {
                    pane: Some(1),
                    text: "hi there".to_string(),
                },
            ),
            (
                vec!["run", "--pane", "1", "--wait", "--timeout", "2", "ls", "-la"],
                ctlproto::Cmd::Run {
                    pane: Some(1),
                    line: "ls -la".to_string(),
                    wait: true,
                    timeout_ms: 2000,
                },
            ),
            (
                vec!["notice", "hello"],
                ctlproto::Cmd::Notice {
                    text: "hello".to_string(),
                },
            ),
            (
                vec!["open", file_s.as_str()],
                ctlproto::Cmd::Open {
                    text: "hello".to_string(),
                    base: base_s.clone(),
                },
            ),
        ];

        for (args, want) in &cases {
            let p = parsed(args);
            let v = request(&p, here, home).expect("request");
            let line = serde_json::to_string(&v).expect("json");
            let got = ctlproto::parse(&line).expect("ctlproto parse");
            assert_eq!(&got, want, "args {:?}", args);
        }

        for sub in optable::subs() {
            let covered = cases
                .iter()
                .any(|(a, _)| a.first().copied() == Some(sub.name));
            assert!(covered, "no test case for command {}", sub.name);
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn words_keep_spaces() {
        let here = Path::new("/tmp/here");
        let home = "/home/u";
        let v = req(&["run", "ls", "-la", "|", "wc"], here, home);
        assert_eq!(v["line"], "ls -la | wc");
    }

    #[test]
    fn cwd_relative_and_home() {
        let here = Path::new("/tmp/here");
        let home = "/home/u";
        let v = req(&["new-tab", "--cwd", "sub"], here, home);
        assert_eq!(v["cwd"], "/tmp/here/sub");
        let v = req(&["new-tab", "--cwd", "~"], here, home);
        assert_eq!(v["cwd"], "/home/u");
        let v = req(&["new-tab", "--cwd", "~/x"], here, home);
        assert_eq!(v["cwd"], "/home/u/x");
    }

    #[test]
    fn timeout_fraction() {
        let here = Path::new("/tmp/here");
        let home = "/home/u";
        let v = req(&["wait", "--timeout", "1.25"], here, home);
        assert_eq!(v["timeout_ms"], 1250);
    }

    #[test]
    fn open_file_and_missing() {
        let dir = std::env::temp_dir().join(format!("vaanam-ctlcli-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let file = dir.join("a.json");
        std::fs::write(&file, "hello").expect("write");
        let here = dir.as_path();
        let home = "/home/u";
        let v = req(&["open", file.to_str().expect("path")], here, home);
        assert_eq!(v["text"], "hello");
        assert_eq!(v["base"], dir.to_string_lossy().as_ref());
        let p = parsed(&["open", "missing-file.json"]);
        let r = request(&p, here, home).expect_err("missing");
        assert_eq!(r.code, "notfound");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn workspace_name_rejects_slash_and_dot() {
        let here = Path::new("/tmp/here");
        let home = "/home/u";
        let p = parsed(&["open", ".hidden"]);
        let r = request(&p, here, home).expect_err("dot");
        assert_eq!(r.code, "notfound");
        let p = parsed(&["open", "a/b"]);
        let r = request(&p, here, home).expect_err("slash");
        assert_eq!(r.code, "notfound");
    }
}
