//! Named workspaces: a picture of all windows (tabs, panes, folders, tab names, proposed lines).
//! Pure code: no GTK, no process control. Files only through the functions here.

use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::session::{self, Layout, Session};

#[derive(Debug, Clone, PartialEq)]
pub struct Win {
    pub session: Session,
    /// The line of each pane, tab by tab, in the order of `Layout::panes`; None = a shell that waits.
    pub lines: Vec<Vec<Option<String>>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Workspace {
    pub name: String,
    pub saved_at: i64,
    pub windows: Vec<Win>,
}

/// A safe file name: letters and digits of every language, space, '-', '_', '.'.
/// Tamil vowel signs and other characters of U+0B80..U+0BFF stay.
pub fn clean_name(text: &str) -> Option<String> {
    let cleaned = crate::voiceplan::clean_line(text);
    let mut out = String::new();
    let mut last_space = false;
    for ch in cleaned.chars() {
        let keep = ch.is_alphanumeric()
            || ('\u{0B80}'..='\u{0BFF}').contains(&ch)
            || ch == ' '
            || ch == '-'
            || ch == '_'
            || ch == '.';
        if !keep {
            continue;
        }
        if ch == ' ' {
            if out.is_empty() || last_space {
                continue;
            }
            last_space = true;
            out.push(' ');
        } else {
            last_space = false;
            out.push(ch);
        }
    }
    let mut s = out.trim().to_string();
    loop {
        let t = s.trim_start_matches('.').trim_start().to_string();
        if t == s {
            break;
        }
        s = t;
    }
    let limited: String = s.chars().take(40).collect();
    let limited = limited.trim_end().to_string();
    if limited.is_empty() {
        None
    } else {
        Some(limited)
    }
}

pub fn dir(data: &Path) -> PathBuf {
    data.join("workspaces")
}

pub fn file(data: &Path, name: &str) -> Option<PathBuf> {
    clean_name(name).map(|n| dir(data).join(format!("{}.json", n)))
}

/// What may be saved as a proposed line. None when empty, too long, has a control character,
/// or contains a secret that `redact_scrollback` would change.
pub fn keep_line(line: &str) -> Option<String> {
    if line.chars().any(|c| c.is_control()) {
        return None;
    }
    if session::redact_scrollback(line) != line {
        return None;
    }
    let cleaned = crate::voiceplan::clean_line(line).trim().to_string();
    if cleaned.is_empty() || cleaned.chars().count() > 400 {
        return None;
    }
    Some(cleaned)
}

fn strip_layout(layout: &mut Layout) {
    match layout {
        Layout::Pane { scrollback, .. } => {
            *scrollback = None;
        }
        Layout::Split { first, second, .. } => {
            strip_layout(first);
            strip_layout(second);
        }
    }
}

/// A workspace holds no screen text and no process numbers.
pub fn strip(mut session: Session) -> Session {
    for tab in &mut session.tabs {
        strip_layout(&mut tab.layout);
    }
    session.pids.clear();
    session
}

pub fn win_to_value(w: &Win) -> Value {
    let session = strip(w.session.clone());
    let session_val: Value = serde_json::from_str(&session::to_json(&session))
        .unwrap_or(Value::Null);
    let lines_val: Vec<Value> = w
        .lines
        .iter()
        .map(|row| {
            Value::Array(
                row.iter()
                    .map(|opt| match opt {
                        Some(s) => match keep_line(s) {
                            Some(clean) => Value::String(clean),
                            None => Value::Null,
                        },
                        None => Value::Null,
                    })
                    .collect(),
            )
        })
        .collect();
    let mut obj = serde_json::Map::new();
    obj.insert("session".into(), session_val);
    obj.insert("lines".into(), Value::Array(lines_val));
    Value::Object(obj)
}

pub fn win_from_value(v: &Value) -> Option<Win> {
    let obj = v.as_object()?;
    let session_val = obj.get("session")?;
    let session = session::from_json(&session_val.to_string())?;
    let session = strip(session);
    let lines_val = obj.get("lines").and_then(|x| x.as_array());
    let mut lines: Vec<Vec<Option<String>>> = Vec::with_capacity(session.tabs.len());
    for (i, tab) in session.tabs.iter().enumerate() {
        let count = tab.layout.pane_count();
        let mut row: Vec<Option<String>> = Vec::with_capacity(count);
        if let Some(arr) = lines_val {
            if let Some(tab_arr) = arr.get(i).and_then(|x| x.as_array()) {
                for j in 0..count {
                    let opt = tab_arr
                        .get(j)
                        .and_then(|x| x.as_str())
                        .and_then(keep_line);
                    row.push(opt);
                }
            } else {
                row.resize(count, None);
            }
        } else {
            row.resize(count, None);
        }
        lines.push(row);
    }
    Some(Win { session, lines })
}

pub fn to_json(w: &Workspace) -> String {
    let mut root = serde_json::Map::new();
    root.insert("version".into(), json!(1));
    root.insert("name".into(), Value::String(w.name.clone()));
    root.insert("saved_at".into(), json!(w.saved_at));
    root.insert(
        "windows".into(),
        Value::Array(w.windows.iter().map(win_to_value).collect()),
    );
    serde_json::to_string_pretty(&Value::Object(root))
        .unwrap_or_else(|_| "{}".to_string())
}

pub fn from_json(text: &str) -> Option<Workspace> {
    let v: Value = serde_json::from_str(text).ok()?;
    let obj = v.as_object()?;
    let version = obj.get("version").and_then(|x| x.as_i64())?;
    if version != 1 {
        return None;
    }
    let windows_val = obj.get("windows")?.as_array()?;
    if windows_val.is_empty() || windows_val.len() > 20 {
        return None;
    }
    let name = obj
        .get("name")
        .and_then(|x| x.as_str())
        .and_then(clean_name)
        .unwrap_or_default();
    let saved_at = obj.get("saved_at").and_then(|x| x.as_i64()).unwrap_or(0);
    let windows: Vec<Win> = windows_val.iter().filter_map(win_from_value).collect();
    if windows.is_empty() {
        return None;
    }
    Some(Workspace {
        name,
        saved_at,
        windows,
    })
}

pub fn save(data: &Path, w: &Workspace) -> std::io::Result<PathBuf> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};

    let name = clean_name(&w.name).ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::InvalidInput, "invalid workspace name")
    })?;
    let d = dir(data);
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&d)?;
    let path = d.join(format!("{}.json", name));
    let text = to_json(w);
    session::save_atomic(&path, &text)?;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
    Ok(path)
}

fn load_path(path: &Path) -> Option<Workspace> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > 2 * 1024 * 1024 {
        return None;
    }
    let text = std::fs::read_to_string(path).ok()?;
    from_json(&text)
}

pub fn load(data: &Path, name: &str) -> Option<Workspace> {
    let path = file(data, name)?;
    load_path(&path)
}

/// True when a workspace with this name is on disk.
pub fn exists(data: &Path, name: &str) -> bool {
    match file(data, name) {
        Some(p) => p.is_file(),
        None => false,
    }
}

/// Remove the file of a workspace. Only a plain file is removed.
pub fn delete(data: &Path, name: &str) -> std::io::Result<()> {
    let path = file(data, name).ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::InvalidInput, "invalid workspace name")
    })?;
    let meta = std::fs::symlink_metadata(&path)?;
    if !meta.is_file() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "not a plain file",
        ));
    }
    std::fs::remove_file(&path)
}

/// Give a workspace a new name. The file is moved first, then written with the new name inside.
pub fn rename(data: &Path, from: &str, to: &str) -> std::io::Result<String> {
    let clean_to = clean_name(to).ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::InvalidInput, "invalid workspace name")
    })?;
    let w = load(data, from).ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::NotFound, "workspace not found")
    })?;
    let old_path = file(data, from).ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::InvalidInput, "invalid workspace name")
    })?;
    let new_path = file(data, &clean_to).ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::InvalidInput, "invalid workspace name")
    })?;
    if old_path != new_path {
        std::fs::rename(&old_path, &new_path)?;
    }
    let new_w = Workspace {
        name: clean_to.clone(),
        saved_at: w.saved_at,
        windows: w.windows,
    };
    save(data, &new_w)?;
    Ok(clean_to)
}

pub fn summary(w: &Workspace) -> String {
    let windows = w.windows.len();
    let mut tabs = 0usize;
    let mut panes = 0usize;
    for win in &w.windows {
        tabs += win.session.tabs.len();
        for tab in &win.session.tabs {
            panes += tab.layout.pane_count();
        }
    }
    let win_part = if windows == 1 {
        "1 window".to_string()
    } else {
        format!("{} windows", windows)
    };
    let tab_part = if tabs == 1 {
        "1 tab".to_string()
    } else {
        format!("{} tabs", tabs)
    };
    let mut out = format!("{}, {}", win_part, tab_part);
    if panes > tabs {
        out.push_str(&format!(", {} panes", panes));
    }
    out
}

pub fn list(data: &Path) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    let rd = match std::fs::read_dir(dir(data)) {
        Ok(r) => r,
        Err(_) => return out,
    };
    for entry in rd.flatten() {
        let path = entry.path();
        let ft = match entry.file_type() {
            Ok(ft) => ft,
            Err(_) => continue,
        };
        if !ft.is_file() {
            continue;
        }
        let fname = match path.file_name().and_then(|s| s.to_str()) {
            Some(s) => s,
            None => continue,
        };
        let stem = match fname.strip_suffix(".json") {
            Some(s) => s,
            None => continue,
        };
        if let Some(w) = load_path(&path) {
            out.push((stem.to_string(), summary(&w)));
        }
    }
    out.sort_by(|a, b| {
        a.0.to_lowercase()
            .cmp(&b.0.to_lowercase())
            .then_with(|| a.0.cmp(&b.0))
    });
    out.truncate(50);
    out
}

pub fn split_arg(arg: &str) -> (String, usize) {
    if let Some(pos) = arg.rfind('#') {
        let (name, rest) = arg.split_at(pos);
        let num_str = &rest[1..];
        if !num_str.is_empty() && num_str.chars().all(|c| c.is_ascii_digit()) {
            if let Ok(n) = num_str.parse::<usize>() {
                return (name.to_string(), n);
            }
        }
    }
    (arg.to_string(), 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::{Layout, Session, TabState};

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let p = std::env::temp_dir().join(format!(
                "vaanam-workspace-test-{}-{}",
                std::process::id(),
                tag
            ));
            let _ = std::fs::remove_dir_all(&p);
            let _ = std::fs::create_dir_all(&p);
            TempDir(p)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn pane(cwd: Option<&str>, scrollback: Option<&str>) -> Layout {
        Layout::Pane {
            cwd: cwd.map(String::from),
            title: None,
            scrollback: scrollback.map(String::from),
        }
    }

    fn split(vertical: bool, ratio: f64, first: Layout, second: Layout) -> Layout {
        Layout::Split {
            vertical_divider: vertical,
            ratio,
            first: Box::new(first),
            second: Box::new(second),
        }
    }

    fn tab(layout: Layout, active_pane: usize, name: Option<&str>) -> TabState {
        TabState {
            layout,
            active_pane,
            name: name.map(String::from),
            looks: Vec::new(),
        }
    }

    fn session(tabs: Vec<TabState>, pids: Vec<Vec<i32>>) -> Session {
        Session {
            version: 2,
            tabs,
            active_tab: 0,
            width: Some(1320),
            height: Some(820),
            maximized: false,
            theme: Some("sky".into()),
            font_scale: Some(1.0),
            saved_at: 1_700_000_000,
            pids,
        }
    }

    #[test]
    fn names() {
        let mut wrong = Vec::new();
        let cases: Vec<(&str, Option<&str>)> = vec![
            ("../../etc/passwd", Some("etcpasswd")),
            ("  my   work ", Some("my work")),
            ("வேலை", Some("வேலை")),
            ("...", None),
            ("", None),
            ("   ", None),
            ("a/b\\c:d*e?f\"g<h>i|j", Some("abcdefghij")),
            (".hidden", Some("hidden")),
            ("a..b", Some("a..b")),
            ("a\tb\nc", Some("a b c")),
        ];
        for (input, want) in cases {
            let got = clean_name(input);
            let want = want.map(String::from);
            if got != want {
                wrong.push(format!("{:?}: got {:?}, want {:?}", input, got, want));
            }
        }
        assert!(wrong.is_empty(), "wrong rows:\n{}", wrong.join("\n"));
    }

    #[test]
    fn keep_line_rules() {
        assert_eq!(keep_line("  ls -la  "), Some("ls -la".to_string()));
        assert_eq!(keep_line(""), None);
        assert_eq!(keep_line("   "), None);
        assert_eq!(keep_line("a\nb"), None);
        assert_eq!(keep_line("a\tb"), None);
        assert_eq!(keep_line("a\x07b"), None);
        assert_eq!(keep_line(&"x".repeat(401)), None);
        assert_eq!(keep_line(&"x".repeat(400)), Some("x".repeat(400)));
        // session::redact_scrollback catches password=...
        assert_eq!(keep_line("mysql --password=hunter2secret"), None);
        assert_eq!(keep_line("echo hello"), Some("echo hello".to_string()));
    }

    #[test]
    fn round_trip_and_strip() {
        let t1 = tab(
            split(
                true,
                0.5,
                pane(Some("/home/u"), Some("secret screen text")),
                split(
                    false,
                    0.3,
                    pane(Some("/tmp"), None),
                    pane(None, Some("tail")),
                ),
            ),
            2,
            None,
        );
        let t2 = tab(pane(Some("/var"), None), 0, Some("build"));
        let s = session(vec![t1, t2], vec![vec![111, 222], vec![333]]);
        let w = Workspace {
            name: "work".into(),
            saved_at: 1_700_000_000,
            windows: vec![
                Win {
                    session: s.clone(),
                    lines: vec![
                        vec![Some("htop".into()), None, Some("ls -la".into())],
                        vec![Some("make".into())],
                    ],
                },
                Win {
                    session: session(
                        vec![tab(pane(Some("/opt"), None), 0, None)],
                        vec![vec![444]],
                    ),
                    lines: vec![vec![None]],
                },
            ],
        };
        let text = to_json(&w);
        assert!(!text.contains("scrollback"));
        assert!(!text.contains("pids"));
        assert!(!text.contains("secret screen text"));
        let back = from_json(&text).expect("parse");
        assert_eq!(back.name, "work");
        assert_eq!(back.windows.len(), 2);
        assert_eq!(back.windows[0].lines[0][0].as_deref(), Some("htop"));
        assert_eq!(back.windows[0].lines[0][1], None);
        assert_eq!(back.windows[0].lines[0][2].as_deref(), Some("ls -la"));
        assert_eq!(back.windows[0].lines[1][0].as_deref(), Some("make"));
        assert_eq!(back.windows[1].lines[0][0], None);
        // no scrollback or pids after reading
        for win in &back.windows {
            assert!(win.session.pids.is_empty());
            for tab in &win.session.tabs {
                for p in tab.layout.panes() {
                    if let Layout::Pane { scrollback, .. } = p {
                        assert!(scrollback.is_none());
                    }
                }
            }
        }
    }

    #[test]
    fn bad_files() {
        assert!(from_json("not json").is_none());
        assert!(from_json(r#"{"version":2,"windows":[{}]}"#).is_none());
        assert!(from_json(r#"{"version":1,"windows":[]}"#).is_none());
        let mut many = Vec::new();
        for _ in 0..21 {
            many.push(json!({"session": {"tabs": ["/a"]}, "lines": [[null]]}));
        }
        let j = json!({"version": 1, "name": "x", "windows": many}).to_string();
        assert!(from_json(&j).is_none());
        // one unreadable window is left out
        let j2 = json!({
            "version": 1,
            "name": "x",
            "windows": [
                {"session": {"tabs": ["/a"]}, "lines": [[null]]},
                {"session": 42, "lines": []}
            ]
        })
        .to_string();
        let w = from_json(&j2).expect("parse");
        assert_eq!(w.windows.len(), 1);
        // all unreadable -> None
        let j3 = json!({
            "version": 1,
            "name": "x",
            "windows": [{"session": 42, "lines": []}]
        })
        .to_string();
        assert!(from_json(&j3).is_none());
    }

    #[test]
    fn save_mode_and_load() {
        use std::os::unix::fs::PermissionsExt;

        let tmp = TempDir::new("save");
        let w = Workspace {
            name: "my work".into(),
            saved_at: 123,
            windows: vec![Win {
                session: session(vec![tab(pane(Some("/home"), None), 0, None)], vec![]),
                lines: vec![vec![Some("ls".into())]],
            }],
        };
        let path = save(tmp.path(), &w).expect("save");
        let mode = std::fs::metadata(&path).expect("meta").permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        let dmode = std::fs::metadata(dir(tmp.path()))
            .expect("dir meta")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(dmode, 0o700);
        let back = load(tmp.path(), "my work").expect("load");
        assert_eq!(back.name, "my work");
        assert_eq!(back.windows.len(), 1);
        assert!(load(tmp.path(), "missing").is_none());
        assert!(save(tmp.path(), &Workspace { name: "...".into(), saved_at: 0, windows: vec![] }).is_err());
    }

    #[test]
    fn list_order_and_detail() {
        let tmp = TempDir::new("list");
        let one = Workspace {
            name: "beta".into(),
            saved_at: 1,
            windows: vec![Win {
                session: session(vec![tab(pane(Some("/a"), None), 0, None)], vec![]),
                lines: vec![vec![None]],
            }],
        };
        let two = Workspace {
            name: "Alpha".into(),
            saved_at: 2,
            windows: vec![Win {
                session: session(
                    vec![
                        tab(
                            split(
                                true,
                                0.5,
                                pane(Some("/a"), None),
                                split(false, 0.5, pane(Some("/b"), None), pane(Some("/c"), None)),
                            ),
                            0,
                            None,
                        ),
                        tab(pane(Some("/d"), None), 0, None),
                    ],
                    vec![],
                ),
                lines: vec![vec![None, None, None], vec![None]],
            }],
        };
        let three = Workspace {
            name: "gamma".into(),
            saved_at: 3,
            windows: vec![Win {
                session: session(vec![tab(pane(Some("/a"), None), 0, None)], vec![]),
                lines: vec![vec![None]],
            }],
        };
        save(tmp.path(), &one).expect("save one");
        save(tmp.path(), &two).expect("save two");
        save(tmp.path(), &three).expect("save three");
        let items = list(tmp.path());
        let names: Vec<&str> = items.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, vec!["Alpha", "beta", "gamma"]);
        assert_eq!(items[0].1, "1 window, 2 tabs, 4 panes");
        assert_eq!(items[1].1, "1 window, 1 tab");
        assert_eq!(summary(&two), "1 window, 2 tabs, 4 panes");
    }

    #[test]
    fn rename_keeps_content_and_changes_name() {
        let tmp = TempDir::new("rename");
        let w = Workspace {
            name: "old".into(),
            saved_at: 42,
            windows: vec![Win {
                session: session(vec![tab(pane(Some("/home"), None), 0, None)], vec![]),
                lines: vec![vec![Some("ls".into())]],
            }],
        };
        save(tmp.path(), &w).expect("save");
        let new_name = rename(tmp.path(), "old", "new").expect("rename");
        assert_eq!(new_name, "new");
        assert!(!exists(tmp.path(), "old"));
        assert!(exists(tmp.path(), "new"));
        let back = load(tmp.path(), "new").expect("load");
        assert_eq!(back.name, "new");
        assert_eq!(back.windows.len(), 1);
        assert_eq!(back.windows[0].lines[0][0].as_deref(), Some("ls"));
    }

    #[test]
    fn rename_case_only_keeps_one_file() {
        let tmp = TempDir::new("rename-case");
        let w = Workspace {
            name: "work".into(),
            saved_at: 7,
            windows: vec![Win {
                session: session(vec![tab(pane(Some("/a"), None), 0, None)], vec![]),
                lines: vec![vec![None]],
            }],
        };
        save(tmp.path(), &w).expect("save");
        let new_name = rename(tmp.path(), "work", "Work").expect("rename");
        assert_eq!(new_name, "Work");
        let mut files: Vec<String> = Vec::new();
        if let Ok(rd) = std::fs::read_dir(dir(tmp.path())) {
            for entry in rd.flatten() {
                if let Some(name) = entry.file_name().to_str() {
                    if name.ends_with(".json") {
                        files.push(name.to_string());
                    }
                }
            }
        }
        assert_eq!(files.len(), 1, "files: {:?}", files);
        assert_eq!(files[0], "Work.json");
        let back = load(tmp.path(), "Work").expect("load");
        assert_eq!(back.name, "Work");
        assert_eq!(back.windows.len(), 1);
    }

    #[test]
    fn rename_to_same_name_keeps_file() {
        let tmp = TempDir::new("rename-same");
        let w = Workspace {
            name: "same".into(),
            saved_at: 1,
            windows: vec![Win {
                session: session(vec![tab(pane(Some("/a"), None), 0, None)], vec![]),
                lines: vec![vec![None]],
            }],
        };
        save(tmp.path(), &w).expect("save");
        let new_name = rename(tmp.path(), "same", "same").expect("rename");
        assert_eq!(new_name, "same");
        assert!(exists(tmp.path(), "same"));
    }

    #[test]
    fn delete_then_exists_false() {
        let tmp = TempDir::new("delete");
        let w = Workspace {
            name: "gone".into(),
            saved_at: 1,
            windows: vec![Win {
                session: session(vec![tab(pane(Some("/a"), None), 0, None)], vec![]),
                lines: vec![vec![None]],
            }],
        };
        save(tmp.path(), &w).expect("save");
        assert!(exists(tmp.path(), "gone"));
        delete(tmp.path(), "gone").expect("delete");
        assert!(!exists(tmp.path(), "gone"));
    }

    #[test]
    fn delete_dotdot_keeps_folder() {
        let tmp = TempDir::new("delete-dotdot");
        let w = Workspace {
            name: "x".into(),
            saved_at: 1,
            windows: vec![Win {
                session: session(vec![tab(pane(Some("/a"), None), 0, None)], vec![]),
                lines: vec![vec![None]],
            }],
        };
        save(tmp.path(), &w).expect("save");
        delete(tmp.path(), "../x").expect("delete");
        assert!(!exists(tmp.path(), "x"));
        assert!(dir(tmp.path()).is_dir());
    }

    #[test]
    fn rename_missing_is_error() {
        let tmp = TempDir::new("rename-missing");
        let err = rename(tmp.path(), "missing", "new").expect_err("missing");
        assert_eq!(err.kind(), std::io::ErrorKind::NotFound);
    }

    #[test]
    fn split_arg_rules() {
        let mut wrong = Vec::new();
        let cases: Vec<(&str, (&str, usize))> = vec![
            ("work", ("work", 0)),
            ("work#2", ("work", 2)),
            ("a#b", ("a#b", 0)),
            ("a#b#3", ("a#b", 3)),
            ("a#", ("a#", 0)),
            ("#2", ("", 2)),
            ("a#02", ("a", 2)),
            ("a#x", ("a#x", 0)),
        ];
        for (input, want) in cases {
            let got = split_arg(input);
            let want = (want.0.to_string(), want.1);
            if got != want {
                wrong.push(format!("{:?}: got {:?}, want {:?}", input, got, want));
            }
        }
        assert!(wrong.is_empty(), "wrong rows:\n{}", wrong.join("\n"));
    }
}
