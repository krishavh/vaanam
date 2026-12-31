use serde_json::Value;

use crate::ctlproto::one_line;
use crate::session::{self, Layout};

#[derive(Debug, Clone, PartialEq, Default)]
pub struct LPane {
    pub cwd: Option<String>,
    pub line: Option<String>,
    pub enter: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LTab {
    pub name: Option<String>,
    /// All panes, depth first; panes[0] is the pane that the tab starts with.
    pub panes: Vec<LPane>,
    /// One step for each pane after the first, as `session::Layout::build_steps` gives them:
    /// (index of the pane to split, vertical divider, ratio).
    pub steps: Vec<(usize, bool, f64)>,
    pub active: usize,
}

const MAX_TABS: usize = 20;
const MAX_PANES: usize = 16;
const MAX_LINE_CHARS: usize = 4096;
const MAX_NAME_CHARS: usize = 80;

pub fn parse(text: &str, base: &str, home: &str) -> Result<Vec<LTab>, String> {
    let root: Value = serde_json::from_str(text).map_err(|e| format!("not JSON: {e}"))?;
    let obj = root
        .as_object()
        .ok_or_else(|| "top level must be an object".to_string())?;

    if obj.contains_key("windows") {
        parse_workspace(obj, base, home)
    } else if obj.contains_key("tabs") {
        parse_hand(obj, base, home)
    } else {
        Err("no tabs".to_string())
    }
}

pub fn runs(tabs: &[LTab]) -> bool {
    tabs.iter()
        .any(|t| t.panes.iter().any(|p| p.line.is_some() && p.enter))
}

fn parse_hand(
    obj: &serde_json::Map<String, Value>,
    base: &str,
    home: &str,
) -> Result<Vec<LTab>, String> {
    for key in obj.keys() {
        match key.as_str() {
            "tabs" | "version" | "active_tab" | "width" | "height" | "maximized"
            | "theme" | "font_scale" | "saved_at" | "pids" => {}
            _ => return Err(format!("unknown field {key}")),
        }
    }
    let tabs_val = obj
        .get("tabs")
        .ok_or_else(|| "no tabs".to_string())?;
    let tabs_arr = tabs_val
        .as_array()
        .ok_or_else(|| "tabs must be an array".to_string())?;
    if tabs_arr.is_empty() {
        return Err("no tabs".to_string());
    }
    if tabs_arr.len() > MAX_TABS {
        return Err(format!(
            "too many tabs ({} > {})",
            tabs_arr.len(),
            MAX_TABS
        ));
    }

    let mut out = Vec::with_capacity(tabs_arr.len());
    for (idx, tab_val) in tabs_arr.iter().enumerate() {
        let n = idx + 1;
        let tab_obj = tab_val
            .as_object()
            .ok_or_else(|| format!("tab {n}: must be an object"))?;
        if tab_obj.contains_key("layout") {
            out.push(parse_layout_tab(tab_obj, n, base, home)?);
        } else if tab_obj.contains_key("panes") {
            out.push(parse_panes_tab(tab_obj, n, base, home)?);
        } else {
            out.push(parse_single_tab(tab_obj, n, base, home)?);
        }
    }
    Ok(out)
}

fn parse_layout_tab(
    tab_obj: &serde_json::Map<String, Value>,
    n: usize,
    base: &str,
    home: &str,
) -> Result<LTab, String> {
    let wrapper = serde_json::json!({ "tabs": [Value::Object(tab_obj.clone())] });
    let text = serde_json::to_string(&wrapper)
        .map_err(|e| format!("tab {n}: cannot encode layout: {e}"))?;
    let sess = session::from_json(&text)
        .ok_or_else(|| format!("tab {n}: invalid layout"))?;
    let tab = sess
        .tabs
        .first()
        .ok_or_else(|| format!("tab {n}: invalid layout"))?;
    let panes = layout_panes(&tab.layout, base, home, n)?;
    let steps = tab.layout.build_steps();
    if steps.len() + 1 != panes.len() {
        return Err(format!("tab {n}: layout steps do not match panes"));
    }
    let active = tab.active_pane;
    if active >= panes.len() {
        return Err(format!("tab {n}: active pane out of range"));
    }
    let name = clean_name(tab.name.as_deref(), n)?;
    Ok(LTab {
        name,
        panes,
        steps,
        active,
    })
}

fn parse_panes_tab(
    tab_obj: &serde_json::Map<String, Value>,
    n: usize,
    base: &str,
    home: &str,
) -> Result<LTab, String> {
    for key in tab_obj.keys() {
        if key != "name" && key != "panes" {
            return Err(format!("tab {n}: unknown field {key}"));
        }
    }
    let name = match tab_obj.get("name") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => clean_name(Some(s.as_str()), n)?,
        Some(_) => return Err(format!("tab {n}: name must be a string")),
    };
    let panes_val = tab_obj
        .get("panes")
        .ok_or_else(|| format!("tab {n}: panes must be an array"))?;
    let panes_arr = panes_val
        .as_array()
        .ok_or_else(|| format!("tab {n}: panes must be an array"))?;
    if panes_arr.is_empty() {
        return Err(format!("tab {n}: panes must not be empty"));
    }
    if panes_arr.len() > MAX_PANES {
        return Err(format!(
            "tab {n}: too many panes ({} > {})",
            panes_arr.len(),
            MAX_PANES
        ));
    }

    let mut panes = Vec::with_capacity(panes_arr.len());
    let mut steps = Vec::with_capacity(panes_arr.len().saturating_sub(1));
    let mut active = 0usize;

    for (i, pane_val) in panes_arr.iter().enumerate() {
        let pane_obj = pane_val
            .as_object()
            .ok_or_else(|| format!("tab {n}: pane {} must be an object", i + 1))?;
        for key in pane_obj.keys() {
            match key.as_str() {
                "cwd" | "line" | "enter" | "split" | "size" | "focus" => {}
                _ => return Err(format!("tab {n}: unknown field {key}")),
            }
        }

        let cwd = match pane_obj.get("cwd") {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) => Some(resolve_cwd(s, base, home, n)?),
            Some(_) => return Err(format!("tab {n}: cwd must be a string")),
        };

        let enter = match pane_obj.get("enter") {
            None => false,
            Some(Value::Bool(b)) => *b,
            Some(_) => return Err(format!("tab {n}: enter must be true or false")),
        };

        let line = match pane_obj.get("line") {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) => clean_line(s, enter, n)?,
            Some(_) => return Err(format!("tab {n}: line must be a string")),
        };
        let enter = enter && line.is_some();

        if let Some(Value::Bool(true)) = pane_obj.get("focus") {
            active = i;
        } else if let Some(v) = pane_obj.get("focus") {
            if !v.is_boolean() {
                return Err(format!("tab {n}: focus must be true or false"));
            }
        }

        let split = match pane_obj.get("split") {
            None | Some(Value::Null) => "right",
            Some(Value::String(s)) => s.as_str(),
            Some(_) => return Err(format!("tab {n}: split must be a string")),
        };
        let vertical = match split {
            "right" => true,
            "down" => false,
            _ => return Err(format!("tab {n}: split must be right or down")),
        };
        let size = match pane_obj.get("size") {
            None | Some(Value::Null) => 0.5,
            Some(v) => v
                .as_f64()
                .ok_or_else(|| format!("tab {n}: size must be a number"))?,
        };
        let size = size.clamp(0.1, 0.9);
        if i > 0 {
            steps.push((i - 1, vertical, 1.0 - size));
        } else {
            let _ = (vertical, size);
        }

        panes.push(LPane { cwd, line, enter });
    }

    if active >= panes.len() {
        return Err(format!("tab {n}: active pane out of range"));
    }
    Ok(LTab {
        name,
        panes,
        steps,
        active,
    })
}

fn parse_single_tab(
    tab_obj: &serde_json::Map<String, Value>,
    n: usize,
    base: &str,
    home: &str,
) -> Result<LTab, String> {
    for key in tab_obj.keys() {
        match key.as_str() {
            "name" | "cwd" | "line" | "enter" => {}
            _ => return Err(format!("tab {n}: unknown field {key}")),
        }
    }
    let name = match tab_obj.get("name") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => clean_name(Some(s.as_str()), n)?,
        Some(_) => return Err(format!("tab {n}: name must be a string")),
    };
    let cwd = match tab_obj.get("cwd") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => Some(resolve_cwd(s, base, home, n)?),
        Some(_) => return Err(format!("tab {n}: cwd must be a string")),
    };
    let enter = match tab_obj.get("enter") {
        None => false,
        Some(Value::Bool(b)) => *b,
        Some(_) => return Err(format!("tab {n}: enter must be true or false")),
    };
    let line = match tab_obj.get("line") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => clean_line(s, enter, n)?,
        Some(_) => return Err(format!("tab {n}: line must be a string")),
    };
    let enter = enter && line.is_some();
    Ok(LTab {
        name,
        panes: vec![LPane { cwd, line, enter }],
        steps: Vec::new(),
        active: 0,
    })
}

fn parse_workspace(
    obj: &serde_json::Map<String, Value>,
    base: &str,
    home: &str,
) -> Result<Vec<LTab>, String> {
    let windows_val = obj
        .get("windows")
        .ok_or_else(|| "windows must be an array".to_string())?;
    let windows = windows_val
        .as_array()
        .ok_or_else(|| "windows must be an array".to_string())?;
    let mut out = Vec::new();
    for (wi, win_val) in windows.iter().enumerate() {
        let wn = wi + 1;
        let win_obj = win_val
            .as_object()
            .ok_or_else(|| format!("window {wn}: must be an object"))?;
        let sess_val = win_obj
            .get("session")
            .ok_or_else(|| format!("window {wn}: session is required"))?;
        let sess_text = serde_json::to_string(sess_val)
            .map_err(|e| format!("window {wn}: cannot encode session: {e}"))?;
        let sess = session::from_json(&sess_text)
            .ok_or_else(|| format!("window {wn}: invalid session"))?;
        let lines_val = win_obj.get("lines");
        let lines_arr = match lines_val {
            None | Some(Value::Null) => None,
            Some(v) => Some(
                v.as_array()
                    .ok_or_else(|| format!("window {wn}: lines must be an array"))?,
            ),
        };

        for (ti, tab) in sess.tabs.iter().enumerate() {
            let tn = out.len() + 1;
            if tn > MAX_TABS {
                return Err(format!("too many tabs ({tn} > {MAX_TABS})"));
            }
            let panes = layout_panes(&tab.layout, base, home, tn)?;
            let steps = tab.layout.build_steps();
            if steps.len() + 1 != panes.len() {
                return Err(format!("tab {tn}: layout steps do not match panes"));
            }
            let active = tab.active_pane;
            if active >= panes.len() {
                return Err(format!("tab {tn}: active pane out of range"));
            }
            let name = clean_name(tab.name.as_deref(), tn)?;
            let mut panes = panes;
            if let Some(arr) = lines_arr {
                if let Some(tab_lines_val) = arr.get(ti) {
                    let tab_lines = tab_lines_val.as_array().ok_or_else(|| {
                        format!("window {wn}: lines for tab {} must be an array", ti + 1)
                    })?;
                    for (pi, pane) in panes.iter_mut().enumerate() {
                        if let Some(line_val) = tab_lines.get(pi) {
                            match line_val {
                                Value::Null => {}
                                Value::String(s) => {
                                    pane.line = clean_line(s, false, tn)?;
                                    pane.enter = false;
                                }
                                _ => {
                                    return Err(format!(
                                        "window {wn}: line for tab {} pane {} must be a string or null",
                                        ti + 1,
                                        pi + 1
                                    ));
                                }
                            }
                        }
                    }
                }
            }
            out.push(LTab {
                name,
                panes,
                steps,
                active,
            });
        }
    }
    if out.is_empty() {
        return Err("no tabs".to_string());
    }
    Ok(out)
}

fn layout_panes(
    layout: &Layout,
    base: &str,
    home: &str,
    n: usize,
) -> Result<Vec<LPane>, String> {
    let mut out = Vec::new();
    for pane in layout.panes() {
        if let Layout::Pane { cwd, .. } = pane {
            let cwd = match cwd {
                None => None,
                Some(s) => Some(resolve_cwd(s, base, home, n)?),
            };
            out.push(LPane {
                cwd,
                line: None,
                enter: false,
            });
        }
    }
    if out.is_empty() {
        return Err(format!("tab {n}: layout has no panes"));
    }
    if out.len() > MAX_PANES {
        return Err(format!(
            "tab {n}: too many panes ({} > {})",
            out.len(),
            MAX_PANES
        ));
    }
    Ok(out)
}

fn clean_name(s: Option<&str>, n: usize) -> Result<Option<String>, String> {
    match s {
        None => Ok(None),
        Some(text) => {
            let cleaned = one_line(text, MAX_NAME_CHARS);
            if cleaned.is_empty() {
                Ok(None)
            } else {
                let _ = n;
                Ok(Some(cleaned))
            }
        }
    }
}

fn clean_line(text: &str, enter: bool, n: usize) -> Result<Option<String>, String> {
    if enter {
        if text.chars().any(|c| c.is_control()) {
            return Err(format!("tab {n}: line with enter has a control character"));
        }
        let cleaned = one_line(text, MAX_LINE_CHARS);
        if cleaned != text.trim() {
            return Err(format!("tab {n}: line with enter changed by one_line"));
        }
        if cleaned.is_empty() {
            return Ok(None);
        }
        return Ok(Some(cleaned));
    }
    let cleaned = one_line(text, MAX_LINE_CHARS);
    if cleaned.is_empty() {
        Ok(None)
    } else {
        Ok(Some(cleaned))
    }
}

fn resolve_cwd(cwd: &str, base: &str, home: &str, n: usize) -> Result<String, String> {
    if cwd.chars().any(|c| c.is_control()) {
        return Err(format!("tab {n}: cwd has a control character"));
    }
    let joined = if cwd == "~" {
        home.to_string()
    } else if let Some(rest) = cwd.strip_prefix("~/") {
        if home.ends_with('/') {
            format!("{home}{rest}")
        } else {
            format!("{home}/{rest}")
        }
    } else if cwd.starts_with('/') {
        cwd.to_string()
    } else if base.ends_with('/') {
        format!("{base}{cwd}")
    } else {
        format!("{base}/{cwd}")
    };
    Ok(normalize_path(&joined))
}

fn normalize_path(path: &str) -> String {
    let absolute = path.starts_with('/');
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            if let Some(last) = parts.last() {
                if *last != ".." {
                    parts.pop();
                    continue;
                }
            }
            if !absolute {
                parts.push("..");
            }
        } else {
            parts.push(part);
        }
    }
    if absolute {
        if parts.is_empty() {
            "/".to_string()
        } else {
            format!("/{}", parts.join("/"))
        }
    } else if parts.is_empty() {
        ".".to_string()
    } else {
        parts.join("/")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hand_written_form() {
        let text = r#"{"tabs":[{"name":"api","panes":[{"cwd":"~/api","line":"npm run dev"},{"cwd":"log","split":"down","size":0.3},{"split":"right"}]}]}"#;
        let tabs = parse(text, "/work", "/home/u").expect("parse");
        assert_eq!(tabs.len(), 1);
        let t = &tabs[0];
        assert_eq!(t.name.as_deref(), Some("api"));
        assert_eq!(t.panes.len(), 3);
        assert_eq!(t.panes[0].cwd.as_deref(), Some("/home/u/api"));
        assert_eq!(t.panes[0].line.as_deref(), Some("npm run dev"));
        assert!(!t.panes[0].enter);
        assert_eq!(t.panes[1].cwd.as_deref(), Some("/work/log"));
        assert_eq!(t.steps.len(), 2);
        assert_eq!(t.steps[0], (0, false, 0.7));
        assert_eq!(t.steps[1], (1, true, 0.5));
        assert_eq!(t.active, 0);
    }

    #[test]
    fn single_pane_tab() {
        let text = r#"{"tabs":[{"name":"one","cwd":"sub","line":"ls","enter":true}]}"#;
        let tabs = parse(text, "/base", "/home/u").expect("parse");
        assert_eq!(tabs.len(), 1);
        assert_eq!(tabs[0].panes.len(), 1);
        assert_eq!(tabs[0].panes[0].cwd.as_deref(), Some("/base/sub"));
        assert_eq!(tabs[0].panes[0].line.as_deref(), Some("ls"));
        assert!(tabs[0].panes[0].enter);
        assert!(runs(&tabs));
    }

    #[test]
    fn focus_and_limits() {
        let text = r#"{"tabs":[{"panes":[{"focus":true},{"focus":true}]}]}"#;
        let tabs = parse(text, "/base", "/home/u").expect("parse");
        assert_eq!(tabs[0].active, 1);
        let many = format!(
            r#"{{"tabs":[{{"panes":[{}]}}]}}"#,
            (0..17).map(|_| "{}").collect::<Vec<_>>().join(",")
        );
        let err = parse(&many, "/base", "/home/u").expect_err("too many");
        assert!(err.contains("17") && err.contains("16"));
    }

    #[test]
    fn unknown_field_and_types() {
        let text = r#"{"tabs":[{"panes":[{"enterr":true}]}]}"#;
        let err = parse(text, "/base", "/home/u").expect_err("unknown");
        assert!(err.contains("tab 1") && err.contains("enterr"));
        let text = r#"{"tabs":[{"panes":[{"size":"big"}]}]}"#;
        let err = parse(text, "/base", "/home/u").expect_err("size");
        assert!(err.contains("tab 1") && err.contains("size"));
        let text = r#"{"tabs":[{"panes":[{"split":"sideways"}]}]}"#;
        let err = parse(text, "/base", "/home/u").expect_err("split");
        assert!(err.contains("tab 1") && err.contains("split"));
        let text = r#"{"tabs":[{"panes":[{"split":"down","size":0.3},{"split":"right"}]}]}"#;
        let tabs = parse(text, "/base", "/home/u").expect("first pane split and size allowed");
        assert_eq!(tabs[0].steps.len(), 1);
        assert_eq!(tabs[0].steps[0], (0, true, 0.5));
    }

    fn pane(cwd: &str) -> Layout {
        Layout::Pane {
            cwd: Some(cwd.to_string()),
            title: None,
            scrollback: None,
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

    fn session_with(layout: Layout, name: Option<&str>) -> session::Session {
        session::Session {
            version: 1,
            tabs: vec![session::TabState {
                layout,
                active_pane: 0,
                name: name.map(|s| s.to_string()),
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
        }
    }

    #[test]
    fn layout_form() {
        let sess = session_with(pane("/tmp"), Some("s"));
        let text = session::to_json(&sess);
        let tabs = parse(&text, "/base", "/home/u").expect("parse");
        assert_eq!(tabs.len(), 1);
        assert_eq!(tabs[0].panes.len(), 1);
        assert_eq!(tabs[0].panes[0].cwd.as_deref(), Some("/tmp"));
        assert!(tabs[0].panes[0].line.is_none());
        assert_eq!(tabs[0].name.as_deref(), Some("s"));
    }

    #[test]
    fn workspace_form() {
        let layout = split(
            true,
            0.7,
            pane("/tmp"),
            split(false, 0.4, pane("/var"), pane("/etc")),
        );
        let sess = session_with(layout, Some("w"));
        let sess_text = session::to_json(&sess);
        let sess_val: Value = serde_json::from_str(&sess_text).expect("session json");
        let wrapper = serde_json::json!({
            "windows": [{
                "session": sess_val,
                "lines": [["echo hi", null, null]]
            }]
        });
        let text = serde_json::to_string(&wrapper).expect("encode");
        let tabs = parse(&text, "/base", "/home/u").expect("parse");
        assert_eq!(tabs.len(), 1);
        let t = &tabs[0];
        assert_eq!(t.name.as_deref(), Some("w"));
        assert_eq!(t.panes.len(), 3);
        assert_eq!(t.panes[0].cwd.as_deref(), Some("/tmp"));
        assert_eq!(t.panes[1].cwd.as_deref(), Some("/var"));
        assert_eq!(t.panes[2].cwd.as_deref(), Some("/etc"));
        assert_eq!(t.panes[0].line.as_deref(), Some("echo hi"));
        assert!(t.panes[1].line.is_none());
        assert!(t.panes[2].line.is_none());
        assert!(!t.panes[0].enter);
        assert_eq!(t.steps.len(), 2);
        assert_eq!(t.steps[0], (0, true, 0.7));
        assert_eq!(t.steps[1], (1, false, 0.4));
    }

    #[test]
    fn cwd_rules() {
        assert_eq!(resolve_cwd("~", "/b", "/h", 1).expect("ok"), "/h");
        assert_eq!(resolve_cwd("~/x", "/b", "/h", 1).expect("ok"), "/h/x");
        assert_eq!(resolve_cwd("a/../b", "/base", "/h", 1).expect("ok"), "/base/b");
        assert_eq!(resolve_cwd("/a/./b/..", "/base", "/h", 1).expect("ok"), "/a");
        assert!(resolve_cwd("a\nb", "/base", "/h", 1).is_err());
    }

    #[test]
    fn line_rules() {
        assert!(clean_line("a\nb", true, 1).is_err());
        assert_eq!(clean_line("a  b", true, 1).expect("ok").as_deref(), Some("a  b"));
        assert_eq!(clean_line("  ls  ", true, 1).expect("ok").as_deref(), Some("ls"));
        assert_eq!(clean_line("   ", true, 1).expect("ok"), None);
        assert_eq!(clean_line("a\nb", false, 1).expect("ok").as_deref(), Some("a b"));
    }
}
