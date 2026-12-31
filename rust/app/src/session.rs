//! Session persistence: data model, JSON form, and the rules for restoring a window.
//! Pure code: no GTK, no file access except `save_atomic` and `load`.

use std::sync::OnceLock;

use regex::Regex;
use serde_json::{json, Value};

#[derive(Debug, Clone, PartialEq)]
pub enum Layout {
    Pane {
        cwd: Option<String>,
        title: Option<String>,
        scrollback: Option<String>,
    },
    Split {
        vertical_divider: bool,
        ratio: f64,
        first: Box<Layout>,
        second: Box<Layout>,
    },
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct PaneLook {
    pub profile: Option<String>,
    pub colours: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TabState {
    pub layout: Layout,
    pub active_pane: usize,
    pub name: Option<String>,
    pub looks: Vec<PaneLook>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Session {
    pub version: u32,
    pub tabs: Vec<TabState>,
    pub active_tab: usize,
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub maximized: bool,
    pub theme: Option<String>,
    pub font_scale: Option<f64>,
    pub saved_at: i64,
    /// The shell of each pane, tab by tab, depth first. A shell that is still held goes back to its place.
    pub pids: Vec<Vec<i32>>,
}

impl Layout {
    /// Depth-first list of pane leaves, first before second.
    #[allow(dead_code)]
    pub fn panes(&self) -> Vec<&Layout> {
        let mut out = Vec::new();
        self.collect_panes(&mut out);
        out
    }

    fn collect_panes<'a>(&'a self, out: &mut Vec<&'a Layout>) {
        match self {
            Layout::Pane { .. } => out.push(self),
            Layout::Split { first, second, .. } => {
                first.collect_panes(out);
                second.collect_panes(out);
            }
        }
    }

    #[allow(dead_code)]
    pub fn pane_count(&self) -> usize {
        self.panes().len()
    }

    #[allow(dead_code)]
    pub fn depth(&self) -> usize {
        match self {
            Layout::Pane { .. } => 0,
            Layout::Split { first, second, .. } => 1 + first.depth().max(second.depth()),
        }
    }

    /// Split steps that rebuild this layout from one pane, in replay order.
    /// Each step = (index of the existing pane to split, vertical_divider, ratio).
    /// After a step the new pane sits directly after the split pane in depth-first order.
    #[allow(dead_code)]
    pub fn build_steps(&self) -> Vec<(usize, bool, f64)> {
        let mut steps = Vec::new();
        self.collect_steps(0, &mut steps);
        steps
    }

    fn collect_steps(&self, base: usize, steps: &mut Vec<(usize, bool, f64)>) {
        match self {
            Layout::Pane { .. } => {}
            Layout::Split {
                vertical_divider,
                ratio,
                first,
                second,
            } => {
                steps.push((base, *vertical_divider, *ratio));
                first.collect_steps(base, steps);
                second.collect_steps(base + first.pane_count(), steps);
            }
        }
    }
}

fn opt_i32(v: Option<i32>) -> Value {
    match v {
        Some(n) => json!(n),
        None => Value::Null,
    }
}

fn opt_f64(v: Option<f64>) -> Value {
    match v {
        Some(n) => json!(n),
        None => Value::Null,
    }
}

fn opt_str(v: &Option<String>) -> Value {
    match v {
        Some(s) => Value::String(s.clone()),
        None => Value::Null,
    }
}

fn layout_to_json(l: &Layout) -> Value {
    match l {
        Layout::Pane {
            cwd,
            title,
            scrollback,
        } => {
            let mut m = serde_json::Map::new();
            m.insert("type".into(), Value::String("pane".into()));
            if let Some(c) = cwd {
                m.insert("cwd".into(), Value::String(c.clone()));
            }
            if let Some(t) = title {
                m.insert("title".into(), Value::String(t.clone()));
            }
            if let Some(s) = scrollback {
                m.insert("scrollback".into(), Value::String(s.clone()));
            }
            Value::Object(m)
        }
        Layout::Split {
            vertical_divider,
            ratio,
            first,
            second,
        } => {
            let mut m = serde_json::Map::new();
            m.insert("type".into(), Value::String("split".into()));
            m.insert("vertical".into(), Value::Bool(*vertical_divider));
            m.insert("ratio".into(), json!(ratio));
            m.insert("first".into(), layout_to_json(first));
            m.insert("second".into(), layout_to_json(second));
            Value::Object(m)
        }
    }
}

fn looks_to_json(looks: &[PaneLook]) -> Option<Value> {
    if looks.iter().all(|l| l.profile.is_none() && l.colours.is_none()) {
        return None;
    }
    let arr: Vec<Value> = looks
        .iter()
        .map(|l| {
            let mut m = serde_json::Map::new();
            if let Some(p) = &l.profile {
                m.insert("profile".into(), Value::String(p.clone()));
            }
            if let Some(c) = &l.colours {
                m.insert("colours".into(), Value::String(c.clone()));
            }
            Value::Object(m)
        })
        .collect();
    Some(Value::Array(arr))
}

fn tab_to_json(t: &TabState) -> Value {
    let mut m = serde_json::Map::new();
    m.insert("layout".into(), layout_to_json(&t.layout));
    m.insert("active_pane".into(), json!(t.active_pane));
    if let Some(n) = &t.name {
        if !n.is_empty() {
            m.insert("name".into(), Value::String(n.clone()));
        }
    }
    if let Some(looks) = looks_to_json(&t.looks) {
        m.insert("looks".into(), looks);
    }
    Value::Object(m)
}

#[allow(dead_code)]
pub fn to_json(s: &Session) -> String {
    let mut root = serde_json::Map::new();
    root.insert("version".into(), json!(s.version));
    root.insert(
        "tabs".into(),
        Value::Array(s.tabs.iter().map(tab_to_json).collect()),
    );
    root.insert("active_tab".into(), json!(s.active_tab));
    root.insert("width".into(), opt_i32(s.width));
    root.insert("height".into(), opt_i32(s.height));
    root.insert("maximized".into(), json!(s.maximized));
    root.insert("theme".into(), opt_str(&s.theme));
    root.insert("font_scale".into(), opt_f64(s.font_scale));
    root.insert("saved_at".into(), json!(s.saved_at));
    if !s.pids.is_empty() {
        root.insert("pids".into(), json!(s.pids));
    }
    serde_json::to_string_pretty(&Value::Object(root))
        .unwrap_or_else(|_| "{}".to_string())
}

fn clamp_index(raw: i64, len: usize) -> usize {
    if len == 0 {
        0
    } else if raw < 0 {
        0
    } else if (raw as usize) >= len {
        len - 1
    } else {
        raw as usize
    }
}

fn collapse_to_first_leaf(l: Layout) -> Layout {
    match l {
        Layout::Pane { .. } => l,
        Layout::Split { first, .. } => collapse_to_first_leaf(*first),
    }
}

fn parse_layout(v: &Value, depth: usize) -> Option<Layout> {
    let obj = v.as_object()?;
    let kind = obj.get("type").and_then(|x| x.as_str());
    let is_split = match kind {
        Some("split") => true,
        Some("pane") => false,
        _ => obj.contains_key("first") && obj.contains_key("second"),
    };
    if is_split {
        let vertical = obj
            .get("vertical")
            .or_else(|| obj.get("vertical_divider"))
            .and_then(|x| x.as_bool())
            .unwrap_or(false);
        let ratio = obj
            .get("ratio")
            .and_then(|x| x.as_f64())
            .unwrap_or(0.5)
            .clamp(0.1, 0.9);
        let first = parse_layout(obj.get("first")?, depth + 1)?;
        let second = parse_layout(obj.get("second")?, depth + 1)?;
        let split = Layout::Split {
            vertical_divider: vertical,
            ratio,
            first: Box::new(first),
            second: Box::new(second),
        };
        if depth >= 8 {
            Some(collapse_to_first_leaf(split))
        } else {
            Some(split)
        }
    } else {
        let cwd = obj
            .get("cwd")
            .and_then(|x| x.as_str())
            .filter(|s| !s.is_empty())
            .map(String::from);
        let title = obj
            .get("title")
            .and_then(|x| x.as_str())
            .filter(|s| !s.is_empty())
            .map(String::from);
        let scrollback = obj
            .get("scrollback")
            .and_then(|x| x.as_str())
            .map(String::from);
        Some(Layout::Pane {
            cwd,
            title,
            scrollback,
        })
    }
}

fn clean_look_name(v: Option<&Value>) -> Option<String> {
    let s = v?.as_str()?;
    if s.is_empty() || s.chars().count() > 80 || s.chars().any(|c| c.is_control()) {
        return None;
    }
    Some(s.to_string())
}

fn parse_looks(v: Option<&Value>, panes: usize) -> Vec<PaneLook> {
    let Some(arr) = v.and_then(|x| x.as_array()) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in arr.iter().take(panes) {
        let obj = item.as_object();
        let profile = obj.and_then(|o| clean_look_name(o.get("profile")));
        let colours = obj.and_then(|o| clean_look_name(o.get("colours")));
        out.push(PaneLook { profile, colours });
    }
    out
}

fn parse_tab(v: &Value) -> Option<TabState> {
    match v {
        Value::String(s) => {
            let cwd = if s.is_empty() { None } else { Some(s.clone()) };
            Some(TabState {
                layout: Layout::Pane {
                    cwd,
                    title: None,
                    scrollback: None,
                },
                active_pane: 0,
                name: None,
                looks: Vec::new(),
            })
        }
        Value::Null => Some(TabState {
            layout: Layout::Pane {
                cwd: None,
                title: None,
                scrollback: None,
            },
            active_pane: 0,
            name: None,
            looks: Vec::new(),
        }),
        Value::Object(obj) => {
            let layout_val = obj.get("layout").unwrap_or(v);
            let layout = parse_layout(layout_val, 0)?;
            let count = layout.pane_count();
            let raw = obj
                .get("active_pane")
                .and_then(|x| x.as_i64())
                .unwrap_or(0);
            let active_pane = clamp_index(raw, count);
            let name = obj
                .get("name")
                .and_then(|x| x.as_str())
                .filter(|s| !s.is_empty())
                .map(String::from);
            let looks = parse_looks(obj.get("looks"), count);
            Some(TabState {
                layout,
                active_pane,
                name,
                looks,
            })
        }
        _ => None,
    }
}

#[allow(dead_code)]
pub fn from_json(text: &str) -> Option<Session> {
    let v: Value = serde_json::from_str(text).ok()?;
    let obj = v.as_object()?;
    let tabs_val = obj.get("tabs")?.as_array()?;
    let mut tabs: Vec<TabState> = Vec::new();
    for tv in tabs_val {
        if tabs.len() >= 64 {
            break;
        }
        if let Some(tab) = parse_tab(tv) {
            tabs.push(tab);
        }
    }
    if tabs.is_empty() {
        return None;
    }
    let active_raw = obj
        .get("active_tab")
        .or_else(|| obj.get("active"))
        .and_then(|x| x.as_i64())
        .unwrap_or(0);
    let active_tab = clamp_index(active_raw, tabs.len());
    let width = obj
        .get("width")
        .and_then(|x| x.as_i64())
        .and_then(|n| i32::try_from(n).ok());
    let height = obj
        .get("height")
        .and_then(|x| x.as_i64())
        .and_then(|n| i32::try_from(n).ok());
    let maximized = obj
        .get("maximized")
        .and_then(|x| x.as_bool())
        .unwrap_or(false);
    let theme = obj
        .get("theme")
        .and_then(|x| x.as_str())
        .map(String::from);
    let font_scale = obj.get("font_scale").and_then(|x| x.as_f64());
    let saved_at = obj
        .get("saved_at")
        .and_then(|x| x.as_i64())
        .unwrap_or(0);
    Some(Session {
        version: 2,
        tabs,
        active_tab,
        width,
        height,
        maximized,
        theme,
        font_scale,
        saved_at,
        pids: obj.get("pids").and_then(|p| serde_json::from_value(p.clone()).ok()).unwrap_or_default(),
    })
}

fn sanitize_controls(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control() || *c == '\n' || *c == '\t')
        .collect()
}

#[allow(dead_code)]
pub fn trim_scrollback(text: &str, max_lines: usize, max_bytes: usize) -> String {
    let clean = sanitize_controls(text);
    let mut lines: Vec<&str> = clean.split('\n').collect();
    if max_lines == 0 || max_bytes == 0 {
        return String::new();
    }
    if lines.len() > max_lines {
        lines = lines.split_off(lines.len() - max_lines);
    }
    while lines.last() == Some(&"") {
        lines.pop();
    }
    if lines.is_empty() {
        return String::new();
    }
    let mut first = 0usize;
    while first < lines.len() && lines[first].trim().is_empty() {
        first += 1;
    }
    if first > 0 {
        lines.drain(0..first);
    }
    if lines.is_empty() {
        return String::new();
    }
    let mut squeezed: Vec<&str> = Vec::with_capacity(lines.len());
    let mut i = 0usize;
    while i < lines.len() {
        if lines[i].trim().is_empty() {
            let start = i;
            while i < lines.len() && lines[i].trim().is_empty() {
                i += 1;
            }
            if i - start > 3 {
                squeezed.push(lines[start]);
            } else {
                squeezed.extend_from_slice(&lines[start..i]);
            }
        } else {
            squeezed.push(lines[i]);
            i += 1;
        }
    }
    let mut lines = squeezed;
    let mut total: usize = lines.iter().map(|l| l.len()).sum::<usize>() + lines.len() - 1;
    while total > max_bytes && lines.len() > 1 {
        let removed = lines.remove(0);
        total -= removed.len() + 1;
    }
    if total > max_bytes {
        let line = lines[0];
        let mut start = line.len().saturating_sub(max_bytes);
        while start < line.len() && !line.is_char_boundary(start) {
            start += 1;
        }
        return line[start..].to_string();
    }
    lines.join("\n")
}

fn secret_patterns() -> &'static Vec<(Regex, &'static str)> {
    static PATTERNS: OnceLock<Vec<(Regex, &'static str)>> = OnceLock::new();
    PATTERNS.get_or_init(|| {
        let mut v = Vec::new();
        let defs: [(&str, &str); 8] = [
            (
                r"(?s)-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----.*?(?:-----END [A-Z0-9 ]*PRIVATE KEY-----|\z)",
                "[hidden]",
            ),
            (r"AKIA[0-9A-Z]{16}", "[hidden]"),
            (r"gh[pousr]_[A-Za-z0-9]{30,}", "[hidden]"),
            (r"sk-[A-Za-z0-9_-]{20,}", "[hidden]"),
            (r"xox[baprs]-[A-Za-z0-9-]{10,}", "[hidden]"),
            (
                r"eyJ[A-Za-z0-9_-]*\.[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+",
                "[hidden]",
            ),
            (
                r"(?i)(password|passwd|token|secret|api_key)(\s*[=:]\s*)(\S+)",
                "${1}${2}[hidden]",
            ),
            (
                r"(?i)(Authorization:\s*Bearer\s+)(\S+)",
                "${1}[hidden]",
            ),
        ];
        for (pat, rep) in defs {
            if let Ok(re) = Regex::new(pat) {
                v.push((re, rep));
            }
        }
        v
    })
}

#[allow(dead_code)]
pub fn redact_scrollback(text: &str) -> String {
    let mut out = text.to_string();
    for (re, rep) in secret_patterns() {
        out = re.replace_all(&out, *rep).into_owned();
    }
    let mut lines: Vec<String> = out.split('\n').map(String::from).collect();
    let mut i = 0;
    while i + 1 < lines.len() {
        if lines[i].trim_end().ends_with("assword:") {
            if !lines[i + 1].trim().is_empty() {
                lines[i + 1] = "[hidden]".to_string();
            }
            i += 2;
        } else {
            i += 1;
        }
    }
    lines.join("\n")
}

/// The banner line as it appears on screen: `── <banner> ──`.
pub fn banner_line(banner: &str) -> String {
    format!("\u{2500}\u{2500} {} \u{2500}\u{2500}", banner)
}

fn is_banner_line(line: &str) -> bool {
    let t = line.trim();
    t.starts_with("\u{2500}\u{2500} restored") && t.ends_with("\u{2500}\u{2500}")
}

/// Removes what an earlier restore put on the screen, so a save does not keep it:
/// every banner line (a line that, trimmed, starts with "── restored" and ends with "──"),
/// and the line directly before a banner when it is equal (compared trimmed at the end) to the
/// next line after the banner that is not empty (the old empty prompt and the new empty prompt
/// are the same line twice). Works for several banners in one text, also banners that follow
/// each other. Text without a banner comes back unchanged.
pub fn strip_restored(text: &str) -> String {
    if !text.contains("\u{2500}\u{2500} restored") {
        return text.to_string();
    }
    let lines: Vec<&str> = text.split('\n').collect();
    let n = lines.len();
    let mut remove = vec![false; n];
    for i in 0..n {
        if !is_banner_line(lines[i]) {
            continue;
        }
        remove[i] = true;
        let mut j = i + 1;
        while j < n && (lines[j].trim().is_empty() || is_banner_line(lines[j])) {
            j += 1;
        }
        if i > 0 && j < n {
            let before = lines[i - 1].trim_end();
            let after = lines[j].trim_end();
            if before == after {
                remove[i - 1] = true;
            }
        }
    }
    let mut out: Vec<&str> = Vec::with_capacity(n);
    for (i, line) in lines.iter().enumerate() {
        if !remove[i] {
            out.push(line);
        }
    }
    out.join("\n")
}

#[allow(dead_code)]
pub fn restore_banner(saved_at: i64, now: i64) -> String {
    let diff = (now - saved_at).max(0);
    let rel = if diff < 60 {
        "just now".to_string()
    } else if diff < 3600 {
        let m = diff / 60;
        if m == 1 {
            "1 minute ago".to_string()
        } else {
            format!("{} minutes ago", m)
        }
    } else if diff < 86400 {
        let h = diff / 3600;
        if h == 1 {
            "1 hour ago".to_string()
        } else {
            format!("{} hours ago", h)
        }
    } else if diff < 172800 {
        "yesterday".to_string()
    } else {
        let d = diff / 86400;
        if d == 1 {
            "1 day ago".to_string()
        } else {
            format!("{} days ago", d)
        }
    };
    format!("restored \u{00b7} saved {}", rel)
}

#[allow(dead_code)]
pub fn worth_restoring(s: &Session) -> bool {
    let mut total = 0usize;
    let mut single: Option<&Layout> = None;
    for t in &s.tabs {
        let n = t.layout.pane_count();
        total += n;
        if n == 1 {
            single = Some(&t.layout);
        }
    }
    if total > 1 {
        return true;
    }
    if let Some(Layout::Pane {
        cwd, scrollback, ..
    }) = single
    {
        let has_cwd = cwd.as_ref().map(|c| !c.is_empty()).unwrap_or(false);
        let has_scroll = scrollback
            .as_ref()
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false);
        return has_cwd || has_scroll;
    }
    false
}

#[allow(dead_code)]
pub fn save_atomic(path: &std::path::Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};

    let mut tmp_os = path.as_os_str().to_os_string();
    tmp_os.push(".tmp");
    let tmp = std::path::PathBuf::from(tmp_os);

    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&tmp)?;
    f.write_all(text.as_bytes())?;
    f.sync_all()?;
    drop(f);
    std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600))?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

#[allow(dead_code)]
pub fn load(path: &std::path::Path) -> Option<Session> {
    let meta = std::fs::metadata(path).ok()?;
    if meta.len() > 8 * 1024 * 1024 {
        return None;
    }
    let text = std::fs::read_to_string(path).ok()?;
    from_json(&text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pane(cwd: Option<&str>, sb: Option<&str>) -> Layout {
        Layout::Pane {
            cwd: cwd.map(String::from),
            title: None,
            scrollback: sb.map(String::from),
        }
    }

    fn split(v: bool, r: f64, a: Layout, b: Layout) -> Layout {
        Layout::Split {
            vertical_divider: v,
            ratio: r,
            first: Box::new(a),
            second: Box::new(b),
        }
    }

    fn sample_session() -> Session {
        let t1 = TabState {
            layout: split(
                true,
                0.5,
                pane(Some("/home/u"), Some("hello\nworld")),
                split(
                    false,
                    0.3,
                    pane(Some("/tmp"), None),
                    pane(None, Some("tail")),
                ),
            ),
            active_pane: 2,
            name: None,
            looks: Vec::new(),
        };
        let t2 = TabState {
            layout: pane(Some("/var"), None),
            active_pane: 0,
            name: Some("build".into()),
            looks: Vec::new(),
        };
        let t3 = TabState {
            layout: split(
                false,
                0.7,
                split(true, 0.4, pane(None, None), pane(Some("/etc"), None)),
                pane(Some("/opt"), Some("x")),
            ),
            active_pane: 1,
            name: None,
            looks: Vec::new(),
        };
        Session {
            version: 2,
            tabs: vec![t1, t2, t3],
            active_tab: 1,
            width: Some(1320),
            height: Some(820),
            maximized: false,
            theme: Some("sky".into()),
            font_scale: Some(1.1),
            saved_at: 1_700_000_000,
            pids: Vec::new(),
        }
    }

    #[test]
    fn round_trip() {
        let s = sample_session();
        let j = to_json(&s);
        let back = from_json(&j).expect("parse");
        assert_eq!(s, back);
        assert_eq!(back.tabs.len(), 3);
        assert_eq!(back.tabs[0].layout.pane_count(), 3);
        assert_eq!(back.tabs[0].active_pane, 2);
        assert_eq!(back.tabs[1].name.as_deref(), Some("build"));
        assert_eq!(back.active_tab, 1);
        assert_eq!(back.width, Some(1320));
        assert_eq!(back.theme.as_deref(), Some("sky"));
        assert_eq!(back.font_scale, Some(1.1));
    }

    #[test]
    fn old_form() {
        let j = r#"{"tabs":["/a",null],"active":1}"#;
        let s = from_json(j).expect("old");
        assert_eq!(s.tabs.len(), 2);
        assert_eq!(s.tabs[0].name, None);
        assert_eq!(s.active_tab, 1);
        match &s.tabs[0].layout {
            Layout::Pane { cwd, .. } => assert_eq!(cwd.as_deref(), Some("/a")),
            _ => panic!("expected pane"),
        }
        match &s.tabs[1].layout {
            Layout::Pane { cwd, .. } => assert!(cwd.is_none()),
            _ => panic!("expected pane"),
        }
        assert_eq!(s.version, 2);
    }

    #[test]
    fn forgiving_rules() {
        // wrong type in one tab drops that tab only
        let j = r#"{"tabs":[{"layout":{"type":"pane","cwd":"/a"}}, 42, {"layout":{"type":"pane","cwd":"/b"}}],"active_tab":99}"#;
        let s = from_json(j).expect("parse");
        assert_eq!(s.tabs.len(), 2);
        assert_eq!(s.active_tab, 1);
        // unknown keys ignored
        let j2 = r#"{"tabs":[{"layout":{"type":"pane","cwd":"/a","zzz":1},"active_pane":5,"foo":true}],"active_tab":-3,"bar":9}"#;
        let s2 = from_json(j2).expect("parse");
        assert_eq!(s2.tabs.len(), 1);
        assert_eq!(s2.active_tab, 0);
        assert_eq!(s2.tabs[0].active_pane, 0);
        // no tabs -> None
        assert!(from_json(r#"{"tabs":[]}"#).is_none());
        assert!(from_json(r#"{"tabs":"nope"}"#).is_none());
        assert!(from_json("not json").is_none());
    }

    #[test]
    fn clamps() {
        let j = r#"{"tabs":[{"layout":{"type":"split","vertical":true,"ratio":5.0,"first":{"type":"pane"},"second":{"type":"pane"}},"active_pane":99}],"active_tab":99}"#;
        let s = from_json(j).expect("parse");
        assert_eq!(s.active_tab, 0);
        assert_eq!(s.tabs[0].active_pane, 1);
        match &s.tabs[0].layout {
            Layout::Split { ratio, .. } => assert!((*ratio - 0.9).abs() < 1e-9),
            _ => panic!("expected split"),
        }
        let j2 = r#"{"tabs":[{"layout":{"type":"split","ratio":-1.0,"first":{"type":"pane"},"second":{"type":"pane"}}}]}"#;
        let s2 = from_json(j2).expect("parse");
        match &s2.tabs[0].layout {
            Layout::Split { ratio, .. } => assert!((*ratio - 0.1).abs() < 1e-9),
            _ => panic!("expected split"),
        }
        let j3 = r#"{"tabs":[{"layout":{"type":"split","first":{"type":"pane"},"second":{"type":"pane"}}}]}"#;
        let s3 = from_json(j3).expect("parse");
        match &s3.tabs[0].layout {
            Layout::Split { ratio, .. } => assert!((*ratio - 0.5).abs() < 1e-9),
            _ => panic!("expected split"),
        }
    }

    #[test]
    fn tab_and_depth_cuts() {
        let mut tabs = Vec::new();
        for i in 0..80 {
            tabs.push(format!(r#"{{"layout":{{"type":"pane","cwd":"/t{}"}}}}"#, i));
        }
        let j = format!(r#"{{"tabs":[{}]}}"#, tabs.join(","));
        let s = from_json(&j).expect("parse");
        assert_eq!(s.tabs.len(), 64);

        // build a layout of depth 12
        let mut l = pane(Some("/deep"), None);
        for _ in 0..12 {
            l = split(true, 0.5, l, pane(None, None));
        }
        let mut m = serde_json::Map::new();
        m.insert("tabs".into(), json!([{"layout": layout_to_json(&l)}]));
        let s2 = from_json(&Value::Object(m).to_string()).expect("parse");
        assert!(s2.tabs[0].layout.depth() <= 8);
        assert_eq!(s2.tabs[0].layout.pane_count(), 9);
    }

    #[test]
    fn trim_lines() {
        let t = "a\nb\nc\nd\ne";
        assert_eq!(trim_scrollback(t, 3, 1000), "c\nd\ne");
        assert_eq!(trim_scrollback(t, 10, 1000), t);
        assert_eq!(trim_scrollback("a\nb\n\n\n", 10, 1000), "a\nb");
    }

    #[test]
    fn trim_bytes_and_utf8() {
        // multi-byte char at the cut
        let t = "aaaa\n\u{00e9}\u{00e9}\u{00e9}\u{00e9}\nbb";
        let r = trim_scrollback(t, 10, 6);
        assert!(r.len() <= 6);
        assert!(r.is_char_boundary(0));
        assert!(r.ends_with("bb"));
        // single long line cut at a char boundary
        let long = "\u{00e9}".repeat(10);
        let r2 = trim_scrollback(&long, 10, 5);
        assert!(r2.len() <= 5);
        assert!(r2.chars().all(|c| c == '\u{00e9}'));
        assert_eq!(r2.chars().count(), 2);
    }

    #[test]
    fn trim_controls() {
        let t = "\x1b[31mred\x1b[0m\tok\nnext\x07";
        let r = trim_scrollback(t, 10, 1000);
        assert_eq!(r, "[31mred[0m\tok\nnext");
        assert!(!r.contains('\x1b'));
        assert!(!r.contains('\x07'));
    }

    #[test]
    fn redact_secrets() {
        let key = "-----BEGIN RSA PRIVATE KEY-----\nMIIEow\nabc\n-----END RSA PRIVATE KEY-----";
        let r = redact_scrollback(key);
        assert_eq!(r, "[hidden]");
        assert!(redact_scrollback("AKIAABCDEFGHIJKLMNOP").contains("[hidden]"));
        assert!(redact_scrollback("ghp_aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa").contains("[hidden]"));
        assert!(redact_scrollback("sk-aaaaaaaaaaaaaaaaaaaaaaaaaa").contains("[hidden]"));
        assert!(redact_scrollback("xoxb-1234567890-abc").contains("[hidden]"));
        let jwt = "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.abcdefghijklmnop";
        assert!(redact_scrollback(jwt).contains("[hidden]"));
        assert_eq!(
            redact_scrollback("password=hunter2"),
            "password=[hidden]"
        );
        assert_eq!(redact_scrollback("api_key: abc123"), "api_key: [hidden]");
        assert_eq!(
            redact_scrollback("Authorization: Bearer abc.def"),
            "Authorization: Bearer [hidden]"
        );
        let prompt = "Password:\nsecret123\nok";
        assert_eq!(redact_scrollback(prompt), "Password:\n[hidden]\nok");
        let clean = "hello world\nls -la\n";
        assert_eq!(redact_scrollback(clean), clean);
    }

    #[test]
    fn build_steps_examples() {
        let a = pane(Some("/a"), None);
        let b = pane(Some("/b"), None);
        let c = pane(Some("/c"), None);
        let l1 = split(true, 0.5, a.clone(), split(false, 0.3, b.clone(), c.clone()));
        assert_eq!(l1.build_steps(), vec![(0, true, 0.5), (1, false, 0.3)]);
        let l2 = split(true, 0.5, split(false, 0.3, a.clone(), b.clone()), c.clone());
        assert_eq!(l2.build_steps(), vec![(0, true, 0.5), (0, false, 0.3)]);
    }

    fn replay(steps: &[(usize, bool, f64)]) -> Vec<usize> {
        let mut ids: Vec<usize> = vec![0];
        let mut next = 1;
        for (idx, _, _) in steps {
            let pos = (*idx + 1).min(ids.len());
            ids.insert(pos, next);
            next += 1;
        }
        ids
    }

    #[test]
    fn build_steps_property() {
        let a = pane(None, None);
        let b = pane(None, None);
        let c = pane(None, None);
        let d = pane(None, None);
        let e = pane(None, None);
        let trees = vec![
            split(true, 0.5, a.clone(), b.clone()),
            split(true, 0.5, a.clone(), split(false, 0.3, b.clone(), c.clone())),
            split(true, 0.5, split(false, 0.3, a.clone(), b.clone()), c.clone()),
            split(
                true,
                0.5,
                split(false, 0.3, a.clone(), b.clone()),
                split(true, 0.7, c.clone(), d.clone()),
            ),
            split(
                false,
                0.4,
                split(true, 0.5, split(false, 0.2, a.clone(), b.clone()), c.clone()),
                split(true, 0.6, d.clone(), e.clone()),
            ),
        ];
        for t in trees {
            let steps = t.build_steps();
            let ids = replay(&steps);
            assert_eq!(ids.len(), t.pane_count());
        }
    }

    #[test]
    fn strip_restored_evidence() {
        let banner = banner_line(&restore_banner(1_000_000, 1_000_000));
        let text = format!(
            "user@host dir % echo PANE-3\nPANE-3\nuser@host dir %\n{}\nuser@host dir %\n{}\nuser@host dir %\n{}\nuser@host dir %",
            banner, banner, banner
        );
        let got = strip_restored(&text);
        assert_eq!(
            got,
            "user@host dir % echo PANE-3\nPANE-3\nuser@host dir %"
        );
    }

    #[test]
    fn strip_restored_round_trip() {
        let t = "user@host dir % echo PANE-3\nPANE-3\nuser@host dir %";
        let banner = banner_line(&restore_banner(1_000_000, 1_000_000));
        let p = "user@host dir %";
        let mut cur = t.to_string();
        for _ in 0..3 {
            let screen = format!("{}\n{}\n{}", cur, banner, p);
            cur = strip_restored(&screen);
            assert_eq!(cur, t);
        }
    }

    #[test]
    fn strip_restored_typed_after() {
        let banner = banner_line(&restore_banner(1_000_000, 1_000_000));
        let p = "user@host dir %";
        let text = format!(
            "{}\n{}\n{} ls\nout\n{}",
            p, banner, p, p
        );
        let got = strip_restored(&text);
        assert_eq!(got, format!("{}\n{} ls\nout\n{}", p, p, p));
    }

    // adjacent restore banners leave a duplicate prompt line
    #[test]
    fn strip_restored_adjacent_banners() {
        let banner = banner_line(&restore_banner(1_000_000, 1_000_000));
        let p = "user@host dir %";
        let text = format!("{}\n{}\n{}\n{}", p, banner, banner, p);
        assert_eq!(strip_restored(&text), p);
    }

    #[test]
    fn strip_restored_no_banner() {
        let t = "a\nb\nc";
        assert_eq!(strip_restored(t), t);
    }

    #[test]
    fn strip_restored_banner_first() {
        let banner = banner_line(&restore_banner(1_000_000, 1_000_000));
        let text = format!("{}\nuser@host dir %", banner);
        assert_eq!(strip_restored(&text), "user@host dir %");
    }

    #[test]
    fn strip_restored_non_ascii_prompt() {
        let banner = banner_line(&restore_banner(1_000_000, 1_000_000));
        let p = "\u{00e9}@host dir %";
        let text = format!("{}\n{}\n{}", p, banner, p);
        assert_eq!(strip_restored(&text), p);
    }

    #[test]
    fn banner_steps() {
        let now = 1_000_000;
        assert_eq!(restore_banner(now - 10, now), "restored \u{00b7} saved just now");
        assert_eq!(restore_banner(now - 60, now), "restored \u{00b7} saved 1 minute ago");
        assert_eq!(restore_banner(now - 120, now), "restored \u{00b7} saved 2 minutes ago");
        assert_eq!(restore_banner(now - 3600, now), "restored \u{00b7} saved 1 hour ago");
        assert_eq!(restore_banner(now - 7200, now), "restored \u{00b7} saved 2 hours ago");
        assert_eq!(restore_banner(now - 86400, now), "restored \u{00b7} saved yesterday");
        assert_eq!(restore_banner(now - 3 * 86400, now), "restored \u{00b7} saved 3 days ago");
    }

    #[test]
    fn worth_restoring_rules() {
        let one_empty = Session {
            version: 2,
            tabs: vec![TabState {
                layout: pane(None, None),
                active_pane: 0,
                name: None,
                looks: Vec::new(),
            }],
            active_tab: 0,
            width: None,
            height: None,
            maximized: false,
            theme: None,
            font_scale: None,
            saved_at: 0,
            pids: Vec::new(),
        };
        assert!(!worth_restoring(&one_empty));
        let one_cwd = Session {
            tabs: vec![TabState {
                layout: pane(Some("/home"), None),
                active_pane: 0,
                name: None,
                looks: Vec::new(),
            }],
            ..one_empty.clone()
        };
        assert!(worth_restoring(&one_cwd));
        let one_sb = Session {
            tabs: vec![TabState {
                layout: pane(None, Some("text")),
                active_pane: 0,
                name: None,
                looks: Vec::new(),
            }],
            ..one_empty.clone()
        };
        assert!(worth_restoring(&one_sb));
        let two = Session {
            tabs: vec![
                TabState {
                    layout: pane(None, None),
                    active_pane: 0,
                    name: None,
                    looks: Vec::new(),
                },
                TabState {
                    layout: pane(None, None),
                    active_pane: 0,
                    name: None,
                    looks: Vec::new(),
                },
            ],
            ..one_empty.clone()
        };
        assert!(worth_restoring(&two));
    }

    #[test]
    fn looks_round_trip() {
        let mut s = sample_session();
        s.tabs[0].looks = vec![
            PaneLook {
                profile: Some("Work".into()),
                colours: Some("nord".into()),
            },
            PaneLook::default(),
            PaneLook {
                profile: None,
                colours: Some("sky".into()),
            },
        ];
        let j = to_json(&s);
        let back = from_json(&j).expect("parse");
        assert_eq!(back.tabs[0].looks, s.tabs[0].looks);
        let old = r#"{"tabs":[{"layout":{"type":"pane","cwd":"/a"}}]}"#;
        let s2 = from_json(old).expect("parse");
        assert!(s2.tabs[0].looks.is_empty());
        let bad = r#"{"tabs":[{"layout":{"type":"split","first":{"type":"pane"},"second":{"type":"pane"}},"looks":[{"profile":"","colours":42},{"profile":"a\nb","colours":"ok"},{"profile":"x"}]}]}"#;
        let s3 = from_json(bad).expect("parse");
        assert_eq!(s3.tabs[0].looks.len(), 2);
        assert_eq!(s3.tabs[0].looks[0], PaneLook::default());
        assert_eq!(
            s3.tabs[0].looks[1],
            PaneLook {
                profile: None,
                colours: Some("ok".into())
            }
        );
    }

    #[test]
    fn save_and_load() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("vaanam-session-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("session.json");
        let s = sample_session();
        let j = to_json(&s);
        save_atomic(&path, &j).expect("save");
        let mode = std::fs::metadata(&path).expect("meta").permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        let back = load(&path).expect("load");
        assert_eq!(s, back);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn trim_blank_lines() {
        assert_eq!(trim_scrollback("\n\n\na\nb", 10, 1000), "a\nb");
        assert_eq!(trim_scrollback("a\n\n\n\n\n\nb", 10, 1000), "a\n\nb");
        assert_eq!(trim_scrollback("a\n\n\nb", 10, 1000), "a\n\n\nb");
    }
}
