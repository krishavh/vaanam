// Discover terminal settings already on this machine (local files only).

use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use regex::Regex;
use serde_json::{Map, Value};

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Found {
    pub source: String,
    pub path: String,
    pub font: Option<String>,
    pub font_size: Option<f64>,
    pub scrollback: Option<i64>,
    pub cursor_shape: Option<String>,
    pub cursor_blink: Option<bool>,
    pub shell: Option<String>,
    pub opacity: Option<f64>,
    pub installed_only: bool,
    pub keys: Option<Value>,
    pub key_prefix: Option<String>,
    pub keys_note: String,
    pub keys_skipped: Vec<String>,
}

fn strip_quotes(s: &str) -> &str {
    let t = s.trim();
    if t.len() >= 2 {
        let b = t.as_bytes();
        if (b[0] == b'\'' && b[t.len() - 1] == b'\'')
            || (b[0] == b'"' && b[t.len() - 1] == b'"')
        {
            return &t[1..t.len() - 1];
        }
    }
    t
}

fn parse_f64_opt(s: &str) -> Option<f64> {
    s.trim().parse::<f64>().ok()
}

fn parse_i64_opt(s: &str) -> Option<i64> {
    s.trim().parse::<i64>().ok()
}

fn parse_bool_opt(s: &str) -> Option<bool> {
    match s.trim().to_ascii_lowercase().as_str() {
        "true" | "yes" | "on" | "1" => Some(true),
        "false" | "no" | "off" | "0" => Some(false),
        _ => None,
    }
}

fn parse_leading_f64(s: &str) -> Option<f64> {
    let t = s.trim();
    let bytes = t.as_bytes();
    let mut end = 0usize;
    let mut seen_digit = false;
    while end < bytes.len() {
        let c = bytes[end] as char;
        if c.is_ascii_digit() {
            seen_digit = true;
            end += 1;
        } else if c == '.' || c == '-' || c == '+' {
            end += 1;
        } else {
            break;
        }
    }
    if !seen_digit {
        return None;
    }
    t[..end].parse::<f64>().ok()
}

pub(crate) fn parse_font_with_size(s: &str) -> (Option<String>, Option<f64>) {
    let t = strip_quotes(s).trim();
    if t.is_empty() {
        return (None, None);
    }
    let parts: Vec<&str> = t.split_whitespace().collect();
    if parts.is_empty() {
        return (None, None);
    }
    if let Ok(size) = parts[parts.len() - 1].parse::<f64>() {
        let family = parts[..parts.len() - 1].join(" ");
        let family = if family.trim().is_empty() {
            None
        } else {
            Some(family.trim().to_string())
        };
        (family, Some(size))
    } else {
        (Some(t.to_string()), None)
    }
}

fn map_cursor_shape(s: &str) -> Option<String> {
    match s.trim().to_ascii_lowercase().as_str() {
        "block" | "2" => Some("block".to_string()),
        "ibeam" | "beam" | "bar" | "1" => Some("ibeam".to_string()),
        "underline" | "0" => Some("underline".to_string()),
        _ => None,
    }
}

fn map_blink_mode(s: &str) -> Option<bool> {
    match s.trim().to_ascii_lowercase().as_str() {
        "on" | "true" | "yes" | "always" => Some(true),
        "off" | "false" | "no" | "never" => Some(false),
        _ => None,
    }
}

fn parse_ini(text: &str) -> Vec<(String, HashMap<String, String>)> {
    let mut sections: Vec<(String, HashMap<String, String>)> = Vec::new();
    let mut current: Option<usize> = None;
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            let name = line[1..line.len() - 1].trim().to_string();
            sections.push((name, HashMap::new()));
            current = Some(sections.len() - 1);
        } else if let Some(idx) = current {
            if let Some((k, v)) = line.split_once('=') {
                let key = k.trim().to_string();
                let val = strip_quotes(v.trim()).to_string();
                sections[idx].1.insert(key, val);
            }
        }
    }
    sections
}

fn clean_toml_value(v: &str) -> String {
    let t = v.trim();
    if t.starts_with('"') || t.starts_with('\'') {
        let quote = t.as_bytes()[0] as char;
        let mut out = String::new();
        let mut escaped = false;
        for ch in t.chars().skip(1) {
            if escaped {
                out.push(ch);
                escaped = false;
                continue;
            }
            if ch == '\\' && quote == '"' {
                escaped = true;
                continue;
            }
            if ch == quote {
                break;
            }
            out.push(ch);
        }
        return out;
    }
    let mut out = String::new();
    for ch in t.chars() {
        if ch == '#' {
            break;
        }
        out.push(ch);
    }
    out.trim().to_string()
}

const GSETTINGS_FONT_CMD: &str =
    "gsettings get org.gnome.desktop.interface monospace-font-name";

pub fn parse_gsettings_font(text: &str) -> Found {
    let mut f = Found {
        source: "GNOME system font".to_string(),
        path: GSETTINGS_FONT_CMD.to_string(),
        ..Default::default()
    };
    let (fam, size) = parse_font_with_size(text);
    f.font = fam;
    f.font_size = size;
    f
}

pub fn gnome_with_system_font(
    dconf_text: &str,
    _gsettings_text: &str,
    has_gnome_terminal: bool,
) -> Option<Found> {
    let empty = dconf_text.trim().is_empty();
    if empty && !has_gnome_terminal {
        return None;
    }
    Some(parse_gnome(dconf_text))
}

fn ini_has_any_key(text: &str) -> bool {
    parse_ini(text).iter().any(|(_, m)| !m.is_empty())
}

fn ptyxis_present(dump: Option<&str>, has_program: bool) -> bool {
    let has_key = dump.map(ini_has_any_key).unwrap_or(false);
    has_key || has_program
}

pub fn is_real_home(home: &Path, env_home: Option<&str>) -> bool {
    let env_home = match env_home {
        Some(h) if !h.is_empty() => h,
        _ => return false,
    };
    match (fs::canonicalize(home), fs::canonicalize(env_home)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

pub fn parse_ptyxis(text: &str) -> Found {
    let mut f = Found {
        source: "Ptyxis".to_string(),
        ..Default::default()
    };
    let sections = parse_ini(text);
    let top = sections.iter().find(|(n, _)| n == "/");
    if let Some((_, m)) = top {
        if let Some(v) = m.get("cursor-shape") {
            f.cursor_shape = map_cursor_shape(v);
        }
        if let Some(v) = m.get("cursor-blink-mode") {
            f.cursor_blink = map_blink_mode(v);
        }
        let use_sys = m
            .get("use-system-font")
            .map(|s| !s.eq_ignore_ascii_case("false"))
            .unwrap_or(true);
        if !use_sys {
            if let Some(font) = m.get("font-name") {
                let (fam, size) = parse_font_with_size(font);
                f.font = fam;
                f.font_size = size;
            }
        }
    }
    let default_uuid = top.and_then(|(_, m)| m.get("default-profile-uuid")).cloned();
    let profile = if let Some(uuid) = default_uuid {
        sections
            .iter()
            .find(|(n, _)| n == &format!("Profiles/{}", uuid))
            .or_else(|| sections.iter().find(|(n, _)| n.starts_with("Profiles/")))
    } else {
        sections.iter().find(|(n, _)| n.starts_with("Profiles/"))
    };
    if let Some((_, m)) = profile {
        if let Some(v) = m.get("limit-scrollback") {
            if v.eq_ignore_ascii_case("false") {
                f.scrollback = Some(-1);
            }
        }
        if f.scrollback.is_none() {
            if let Some(v) = m.get("scrollback-lines") {
                f.scrollback = parse_i64_opt(v);
            }
        }
        if let Some(v) = m.get("opacity") {
            f.opacity = parse_f64_opt(v).map(|x| x.clamp(0.0, 1.0));
        }
    }
    f
}

fn has_program(name: &str) -> bool {
    if let Ok(path) = std::env::var("PATH") {
        for dir in path.split(':') {
            if dir.is_empty() {
                continue;
            }
            if Path::new(dir).join(name).is_file() {
                return true;
            }
        }
    }
    false
}

pub(crate) fn parse_gnome(text: &str) -> Found {
    let mut f = Found {
        source: "GNOME Terminal".to_string(),
        ..Default::default()
    };
    let sections = parse_ini(text);
    let default_uuid = sections
        .iter()
        .find(|(n, _)| n == "/")
        .and_then(|(_, m)| m.get("default"))
        .cloned();
    let profile = if let Some(uuid) = default_uuid {
        sections
            .iter()
            .find(|(n, _)| n == &format!(":{}", uuid))
            .or_else(|| sections.iter().find(|(n, _)| n.starts_with(':')))
    } else {
        sections.iter().find(|(n, _)| n.starts_with(':'))
    };
    if let Some((_, m)) = profile {
        let use_sys = m
            .get("use-system-font")
            .map(|s| s.as_str())
            .unwrap_or("true");
        if use_sys.eq_ignore_ascii_case("false") {
            if let Some(font) = m.get("font") {
                let (fam, size) = parse_font_with_size(font);
                f.font = fam;
                f.font_size = size;
            }
        }
        if let Some(v) = m.get("scrollback-unlimited") {
            if v.eq_ignore_ascii_case("true") {
                f.scrollback = Some(-1);
            }
        }
        if f.scrollback.is_none() {
            if let Some(v) = m.get("scrollback-lines") {
                f.scrollback = parse_i64_opt(v);
            }
        }
        if let Some(v) = m.get("cursor-shape") {
            f.cursor_shape = map_cursor_shape(v);
        }
        if let Some(v) = m.get("cursor-blink-mode") {
            f.cursor_blink = map_blink_mode(v);
        }
        if let Some(v) = m.get("use-transparent-background") {
            if v.eq_ignore_ascii_case("true") {
                if let Some(p) = m
                    .get("background-transparency-percent")
                    .and_then(|s| parse_f64_opt(s))
                {
                    f.opacity = Some((1.0 - p / 100.0).clamp(0.0, 1.0));
                }
            }
        }
    }
    f
}

pub(crate) fn parse_alacritty(text: &str) -> Found {
    let mut f = Found {
        source: "Alacritty".to_string(),
        ..Default::default()
    };
    let mut map: HashMap<String, String> = HashMap::new();
    let mut section = String::new();
    let mut yaml_stack: Vec<(usize, String)> = Vec::new();
    for raw in text.lines() {
        let line = raw.trim_end();
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            section = trimmed[1..trimmed.len() - 1].trim().to_ascii_lowercase();
            yaml_stack.clear();
            continue;
        }
        if trimmed.ends_with(':') && !trimmed.contains('=') {
            let indent = line.len() - line.trim_start().len();
            let name = trimmed[..trimmed.len() - 1].trim().to_ascii_lowercase();
            while let Some((i, _)) = yaml_stack.last() {
                if *i >= indent {
                    yaml_stack.pop();
                } else {
                    break;
                }
            }
            yaml_stack.push((indent, name));
            section = yaml_stack
                .iter()
                .map(|(_, n)| n.as_str())
                .collect::<Vec<_>>()
                .join(".");
            continue;
        }
        if let Some((k, v)) = trimmed.split_once('=') {
            let key = k.trim().to_ascii_lowercase();
            let val = clean_toml_value(v);
            let full = if section.is_empty() {
                key
            } else {
                format!("{}.{}", section, key)
            };
            map.insert(full, val);
        } else if let Some((k, v)) = trimmed.split_once(':') {
            let indent = line.len() - line.trim_start().len();
            while let Some((i, _)) = yaml_stack.last() {
                if *i >= indent {
                    yaml_stack.pop();
                } else {
                    break;
                }
            }
            let sec = yaml_stack
                .iter()
                .map(|(_, n)| n.as_str())
                .collect::<Vec<_>>()
                .join(".");
            let key = k.trim().to_ascii_lowercase();
            let val = clean_toml_value(v);
            if !val.is_empty() {
                let full = if sec.is_empty() {
                    key
                } else {
                    format!("{}.{}", sec, key)
                };
                map.insert(full, val);
            }
        }
    }
    f.font = map
        .get("font.normal.family")
        .or_else(|| map.get("font.family"))
        .cloned();
    f.font_size = map.get("font.size").and_then(|s| parse_f64_opt(s));
    f.scrollback = map.get("scrolling.history").and_then(|s| parse_i64_opt(s));
    f.cursor_shape = map
        .get("cursor.style.shape")
        .and_then(|s| map_cursor_shape(s));
    f.cursor_blink = map
        .get("cursor.style.blinking")
        .and_then(|s| map_blink_mode(s));
    f.opacity = map
        .get("window.opacity")
        .and_then(|s| parse_f64_opt(s))
        .map(|v| v.clamp(0.0, 1.0));
    f.shell = map
        .get("terminal.shell.program")
        .or_else(|| map.get("shell.program"))
        .cloned();
    f
}

pub(crate) fn parse_kitty(text: &str) -> Found {
    let mut f = Found {
        source: "kitty".to_string(),
        ..Default::default()
    };
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.splitn(2, |c: char| c.is_whitespace());
        let key = match parts.next() {
            Some(k) => k,
            None => continue,
        };
        let val = parts.next().unwrap_or("").trim();
        match key {
            "font_family" => {
                if !val.is_empty() && val != "auto" && val != "monospace" {
                    f.font = Some(val.to_string());
                }
            }
            "font_size" => {
                f.font_size = parse_f64_opt(val);
            }
            "scrollback_lines" => {
                f.scrollback = parse_i64_opt(val);
            }
            "cursor_shape" => {
                f.cursor_shape = map_cursor_shape(val);
            }
            "cursor_blink_interval" => {
                if let Some(v) = parse_f64_opt(val) {
                    f.cursor_blink = Some(v != 0.0);
                }
            }
            "background_opacity" => {
                f.opacity = parse_f64_opt(val).map(|v| v.clamp(0.0, 1.0));
            }
            "shell" => {
                if !val.is_empty() && val != "." {
                    f.shell = Some(val.to_string());
                }
            }
            _ => {}
        }
    }
    let imp = crate::importkeys::kitty(text);
    f.keys = imp.to_value();
    f.key_prefix = imp.prefix();
    f.keys_note = imp.describe();
    f.keys_skipped = imp.skipped.clone();
    f
}

fn parse_foot_font(s: &str) -> (Option<String>, Option<f64>) {
    let first = s.split(',').next().unwrap_or(s).trim();
    if let Some(idx) = first.find(":size=") {
        let fam = first[..idx].trim();
        let rest = &first[idx + 6..];
        let size = parse_leading_f64(rest);
        (
            if fam.is_empty() {
                None
            } else {
                Some(fam.to_string())
            },
            size,
        )
    } else if let Some(idx) = first.find("size=") {
        let fam = first[..idx].trim().trim_end_matches(':').trim();
        let rest = &first[idx + 5..];
        let size = parse_leading_f64(rest);
        (
            if fam.is_empty() {
                None
            } else {
                Some(fam.to_string())
            },
            size,
        )
    } else {
        (
            if first.is_empty() {
                None
            } else {
                Some(first.to_string())
            },
            None,
        )
    }
}

pub(crate) fn parse_foot(text: &str) -> Found {
    let mut f = Found {
        source: "foot".to_string(),
        ..Default::default()
    };
    let sections = parse_ini(text);
    for (name, m) in sections {
        if name.eq_ignore_ascii_case("main") {
            if let Some(font) = m.get("font") {
                let (fam, size) = parse_foot_font(font);
                f.font = fam;
                f.font_size = size;
            }
            if let Some(shell) = m.get("shell") {
                if !shell.is_empty() {
                    f.shell = Some(shell.clone());
                }
            }
        } else if name.eq_ignore_ascii_case("scrollback") {
            if let Some(v) = m.get("lines") {
                f.scrollback = parse_i64_opt(v);
            }
        } else if name.eq_ignore_ascii_case("cursor") {
            if let Some(v) = m.get("style") {
                f.cursor_shape = map_cursor_shape(v);
            }
            if let Some(v) = m.get("blink") {
                f.cursor_blink = map_blink_mode(v);
            }
        } else if name.eq_ignore_ascii_case("colors") {
            if let Some(v) = m.get("alpha") {
                f.opacity = parse_f64_opt(v).map(|x| x.clamp(0.0, 1.0));
            }
        }
    }
    f
}

pub(crate) fn parse_ghostty(text: &str) -> Found {
    let mut f = Found {
        source: "Ghostty".to_string(),
        ..Default::default()
    };
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            let key = k.trim();
            let val = v.trim();
            match key {
                "font-family" => {
                    if !val.is_empty() {
                        f.font = Some(val.to_string());
                    }
                }
                "font-size" => {
                    f.font_size = parse_f64_opt(val);
                }
                "scrollback-limit" => {
                    if let Some(bytes) = parse_i64_opt(val) {
                        f.scrollback = Some(bytes / 200);
                    }
                }
                "cursor-style" => {
                    f.cursor_shape = map_cursor_shape(val);
                }
                "cursor-style-blink" => {
                    f.cursor_blink = parse_bool_opt(val);
                }
                "background-opacity" => {
                    f.opacity = parse_f64_opt(val).map(|x| x.clamp(0.0, 1.0));
                }
                "command" => {
                    if !val.is_empty() {
                        f.shell = Some(val.to_string());
                    }
                }
                _ => {}
            }
        }
    }
    let imp = crate::importkeys::ghostty(text);
    f.keys = imp.to_value();
    f.key_prefix = imp.prefix();
    f.keys_note = imp.describe();
    f.keys_skipped = imp.skipped.clone();
    f
}

fn regex_capture_string(text: &str, pattern: &str) -> Option<String> {
    let re = Regex::new(pattern).ok()?;
    let caps = re.captures(text)?;
    caps.get(1).map(|m| m.as_str().to_string())
}

pub(crate) fn parse_wezterm(text: &str) -> Found {
    let mut f = Found {
        source: "WezTerm".to_string(),
        ..Default::default()
    };
    if let Some(v) = regex_capture_string(text, r#"font_size\s*=\s*([0-9]+(?:\.[0-9]+)?)"#) {
        f.font_size = parse_f64_opt(&v);
    }
    if let Some(v) = regex_capture_string(
        text,
        r#"[A-Za-z_][A-Za-z0-9_]*\.font(?:_with_fallback)?\s*\(\s*\{?\s*["']([^"']+)["']"#,
    ) {
        f.font = Some(v);
    }
    if let Some(v) = regex_capture_string(text, r#"scrollback_lines\s*=\s*([0-9]+)"#) {
        f.scrollback = parse_i64_opt(&v);
    }
    if let Some(v) = regex_capture_string(
        text,
        r#"window_background_opacity\s*=\s*([0-9]+(?:\.[0-9]+)?)"#,
    ) {
        f.opacity = parse_f64_opt(&v).map(|x| x.clamp(0.0, 1.0));
    }
    let imp = crate::importkeys::wezterm(text);
    f.keys = imp.to_value();
    f.key_prefix = imp.prefix();
    f.keys_note = imp.describe();
    f.keys_skipped = imp.skipped.clone();
    f
}

pub(crate) fn parse_konsolerc(text: &str) -> Option<String> {
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            if k.trim() == "DefaultProfile" {
                let val = strip_quotes(v.trim()).trim();
                if !val.is_empty() {
                    return Some(val.to_string());
                }
            }
        }
    }
    None
}

pub(crate) fn parse_konsole_profile(text: &str) -> Found {
    let mut f = Found {
        source: "Konsole".to_string(),
        ..Default::default()
    };
    let sections = parse_ini(text);
    for (name, m) in sections {
        if name.eq_ignore_ascii_case("Appearance") {
            if let Some(font) = m.get("Font") {
                let mut parts = font.split(',');
                let fam = parts.next().map(|s| s.trim()).unwrap_or("");
                let size = parts.next().and_then(|s| parse_f64_opt(s));
                if !fam.is_empty() {
                    f.font = Some(fam.to_string());
                }
                f.font_size = size;
            }
        } else if name.eq_ignore_ascii_case("Scrolling") {
            if let Some(mode) = m.get("HistoryMode") {
                if mode.trim() == "2" {
                    f.scrollback = Some(-1);
                }
            }
            if f.scrollback.is_none() {
                if let Some(v) = m.get("HistorySize") {
                    f.scrollback = parse_i64_opt(v);
                }
            }
        } else if name.eq_ignore_ascii_case("Cursor Options") {
            if let Some(v) = m.get("CursorShape") {
                f.cursor_shape = map_cursor_shape(v);
            }
        } else if name.eq_ignore_ascii_case("General") {
            if let Some(v) = m.get("Command") {
                if !v.is_empty() {
                    f.shell = Some(v.clone());
                }
            }
        }
    }
    f
}

fn normalize_iterm_family(family: &str) -> String {
    let mut s = family.trim().to_string();
    if s.ends_with("-Regular") {
        s.truncate(s.len() - "-Regular".len());
    }
    if !s.contains(' ') {
        s = s.replace('-', " ");
    }
    s
}

fn json_str(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(|x| x.as_str()).map(|s| s.to_string())
}

fn json_i64(v: &Value, key: &str) -> Option<i64> {
    v.get(key).and_then(|x| x.as_i64())
}

fn json_f64(v: &Value, key: &str) -> Option<f64> {
    v.get(key).and_then(|x| x.as_f64())
}

fn json_bool(v: &Value, key: &str) -> Option<bool> {
    v.get(key).and_then(|x| x.as_bool())
}

pub(crate) fn parse_iterm2(text: &str) -> Found {
    let mut f = Found {
        source: "iTerm2".to_string(),
        ..Default::default()
    };
    let root: Value = match serde_json::from_str(text) {
        Ok(v) => v,
        Err(_) => return f,
    };
    let (bookmarks, default_guid) = if let Some(a) = root.as_array() {
        (a, String::new())
    } else {
        let b = match root.get("New Bookmarks").and_then(|v| v.as_array()) {
            Some(a) => a,
            None => return f,
        };
        let g = root
            .get("Default Bookmark Guid")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        (b, g)
    };
    let profile = bookmarks
        .iter()
        .find(|p| p.get("Guid").and_then(|v| v.as_str()) == Some(default_guid.as_str()))
        .or_else(|| bookmarks.first());
    let profile = match profile {
        Some(p) => p,
        None => return f,
    };
    if let Some(font) = json_str(profile, "Normal Font") {
        let (fam, size) = parse_font_with_size(&font);
        f.font = fam.map(|s| normalize_iterm_family(&s));
        f.font_size = size;
    }
    if let Some(v) = json_bool(profile, "Unlimited Scrollback") {
        if v {
            f.scrollback = Some(-1);
        }
    }
    if f.scrollback.is_none() {
        f.scrollback = json_i64(profile, "Scrollback Lines");
    }
    if let Some(v) = json_i64(profile, "Cursor Type") {
        f.cursor_shape = match v {
            0 => Some("underline".to_string()),
            1 => Some("ibeam".to_string()),
            2 => Some("block".to_string()),
            _ => None,
        };
    }
    f.cursor_blink = json_bool(profile, "Blinking Cursor");
    if let Some(t) = json_f64(profile, "Transparency") {
        f.opacity = Some((1.0 - t).clamp(0.0, 1.0));
    }
    if let Some(custom) = json_str(profile, "Custom Command") {
        if custom.eq_ignore_ascii_case("Yes") {
            f.shell = json_str(profile, "Command");
        }
    }
    f
}

pub(crate) fn clean_defaults_value(s: &str) -> String {
    s.trim().trim_matches('"').to_string()
}

fn read_file(path: &Path) -> Option<String> {
    fs::read_to_string(path).ok()
}

fn run_cmd_timeout(program: &str, args: &[&str], timeout: Duration) -> Option<String> {
    let mut child = Command::new(program)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let stdout = child.stdout.take()?;
    let (tx, rx) = mpsc::channel::<Vec<u8>>();
    std::thread::spawn(move || {
        let mut reader = stdout.take(8 * 1024 * 1024);
        let mut buf = Vec::new();
        let _ = reader.read_to_end(&mut buf);
        let _ = tx.send(buf);
    });
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) => {
                if start.elapsed() > timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    };
    let elapsed = start.elapsed();
    let remaining = timeout.saturating_sub(elapsed) + Duration::from_millis(200);
    let bytes = match rx.recv_timeout(remaining) {
        Ok(b) => b,
        Err(_) => return None,
    };
    if status.success() {
        String::from_utf8(bytes).ok()
    } else {
        None
    }
}

fn has_any_value(f: &Found) -> bool {
    f.font.is_some()
        || f.font_size.is_some()
        || f.scrollback.is_some()
        || f.cursor_shape.is_some()
        || f.cursor_blink.is_some()
        || f.shell.is_some()
        || f.opacity.is_some()
        || f.keys.is_some()
}

fn push_if_any(out: &mut Vec<Found>, mut f: Found, path: String) {
    f.path = path;
    if has_any_value(&f) {
        out.push(f);
    }
}

fn push_installed_only(out: &mut Vec<Found>, mut f: Found, path: String) {
    f.path = path;
    f.installed_only = true;
    out.push(f);
}

pub fn discover(home: &Path, mac: bool) -> Vec<Found> {
    let mut out: Vec<Found> = Vec::new();
    let timeout = Duration::from_secs(2);

    if mac {
        // iTerm2
        let plist = home.join("Library/Preferences/com.googlecode.iterm2.plist");
        if plist.exists() {
            let p = plist.to_string_lossy().to_string();
            let text = run_cmd_timeout(
                "plutil",
                &["-convert", "json", "-o", "-", &p],
                timeout,
            )
            .or_else(|| {
                run_cmd_timeout(
                    "plutil",
                    &["-extract", "New Bookmarks", "json", "-o", "-", &p],
                    timeout,
                )
            });
            if let Some(t) = text {
                push_if_any(&mut out, parse_iterm2(&t), p);
            }
        }
        // Ghostty
        let ghostty_mac = home.join("Library/Application Support/com.mitchellh.ghostty/config");
        if let Some(t) = read_file(&ghostty_mac) {
            push_if_any(
                &mut out,
                parse_ghostty(&t),
                ghostty_mac.to_string_lossy().to_string(),
            );
        }
        let ghostty_cfg = home.join(".config/ghostty/config");
        if let Some(t) = read_file(&ghostty_cfg) {
            push_if_any(
                &mut out,
                parse_ghostty(&t),
                ghostty_cfg.to_string_lossy().to_string(),
            );
        }
        // WezTerm
        let wez_home = home.join(".wezterm.lua");
        if let Some(t) = read_file(&wez_home) {
            push_if_any(
                &mut out,
                parse_wezterm(&t),
                wez_home.to_string_lossy().to_string(),
            );
        }
        let wez_cfg = home.join(".config/wezterm/wezterm.lua");
        if let Some(t) = read_file(&wez_cfg) {
            push_if_any(
                &mut out,
                parse_wezterm(&t),
                wez_cfg.to_string_lossy().to_string(),
            );
        }
        // kitty
        let kitty_cfg = home.join(".config/kitty/kitty.conf");
        let kitty_mac = home.join("Library/Preferences/kitty/kitty.conf");
        let kitty = if kitty_cfg.exists() {
            Some(kitty_cfg)
        } else if kitty_mac.exists() {
            Some(kitty_mac)
        } else {
            None
        };
        if let Some(k) = kitty {
            if let Some(t) = read_file(&k) {
                push_if_any(&mut out, parse_kitty(&t), k.to_string_lossy().to_string());
            }
        }
        // Alacritty
        let alac_toml = home.join(".config/alacritty/alacritty.toml");
        if let Some(t) = read_file(&alac_toml) {
            push_if_any(
                &mut out,
                parse_alacritty(&t),
                alac_toml.to_string_lossy().to_string(),
            );
        }
        let alac_yml = home.join(".config/alacritty/alacritty.yml");
        if let Some(t) = read_file(&alac_yml) {
            push_if_any(
                &mut out,
                parse_alacritty(&t),
                alac_yml.to_string_lossy().to_string(),
            );
        }
        // Terminal.app
        let real_home = is_real_home(home, std::env::var("HOME").ok().as_deref());
        if real_home {
            if let Some(name) = run_cmd_timeout(
                "defaults",
                &["read", "com.apple.Terminal", "Default Window Settings"],
                timeout,
            ) {
                let name = clean_defaults_value(&name);
                if !name.is_empty() {
                    out.push(Found {
                        source: "Terminal.app".to_string(),
                        path: format!("profile {}", name),
                        installed_only: true,
                        ..Default::default()
                    });
                }
            }
        }
    } else {
        // Session commands answer for the logged-in session, not for an arbitrary home.
        let real_home = is_real_home(home, std::env::var("HOME").ok().as_deref());
        // GNOME system font
        let gsettings_text = if real_home {
            run_cmd_timeout(
                "gsettings",
                &[
                    "get",
                    "org.gnome.desktop.interface",
                    "monospace-font-name",
                ],
                timeout,
            )
            .unwrap_or_default()
        } else {
            String::new()
        };
        let sys_font = parse_gsettings_font(&gsettings_text);
        // GNOME Terminal
        let dconf_text = if real_home {
            run_cmd_timeout(
                "dconf",
                &["dump", "/org/gnome/terminal/legacy/profiles:/"],
                timeout,
            )
            .unwrap_or_default()
        } else {
            String::new()
        };
        if let Some(f) = gnome_with_system_font(
            &dconf_text,
            &gsettings_text,
            has_program("gnome-terminal"),
        ) {
            let path = "dconf /org/gnome/terminal/legacy/profiles:/".to_string();
            if has_any_value(&f) {
                push_if_any(&mut out, f, path);
            } else {
                push_installed_only(&mut out, f, path);
            }
        }
        // Ptyxis
        let ptyxis_dump = if real_home {
            run_cmd_timeout("dconf", &["dump", "/org/gnome/Ptyxis/"], timeout)
        } else {
            None
        };
        if ptyxis_present(ptyxis_dump.as_deref(), has_program("ptyxis")) {
            let t = ptyxis_dump.unwrap_or_default();
            let f = parse_ptyxis(&t);
            let path = "dconf /org/gnome/Ptyxis/".to_string();
            if has_any_value(&f) {
                push_if_any(&mut out, f, path);
            } else {
                push_installed_only(&mut out, f, path);
            }
        }
        // Ghostty
        let ghostty = home.join(".config/ghostty/config");
        if let Some(t) = read_file(&ghostty) {
            push_if_any(
                &mut out,
                parse_ghostty(&t),
                ghostty.to_string_lossy().to_string(),
            );
        }
        // kitty
        let kitty = home.join(".config/kitty/kitty.conf");
        if let Some(t) = read_file(&kitty) {
            push_if_any(
                &mut out,
                parse_kitty(&t),
                kitty.to_string_lossy().to_string(),
            );
        }
        // Alacritty
        let alac_toml = home.join(".config/alacritty/alacritty.toml");
        if let Some(t) = read_file(&alac_toml) {
            push_if_any(
                &mut out,
                parse_alacritty(&t),
                alac_toml.to_string_lossy().to_string(),
            );
        }
        let alac_yml = home.join(".config/alacritty/alacritty.yml");
        if let Some(t) = read_file(&alac_yml) {
            push_if_any(
                &mut out,
                parse_alacritty(&t),
                alac_yml.to_string_lossy().to_string(),
            );
        }
        // foot
        let foot = home.join(".config/foot/foot.ini");
        if let Some(t) = read_file(&foot) {
            push_if_any(&mut out, parse_foot(&t), foot.to_string_lossy().to_string());
        }
        // Konsole
        let konsolerc = home.join(".config/konsolerc");
        if let Some(t) = read_file(&konsolerc) {
            if let Some(profile) = parse_konsolerc(&t) {
                let prof_path = home.join(".local/share/konsole").join(profile);
                if let Some(pt) = read_file(&prof_path) {
                    push_if_any(
                        &mut out,
                        parse_konsole_profile(&pt),
                        prof_path.to_string_lossy().to_string(),
                    );
                }
            }
        }
        // WezTerm
        let wez_home = home.join(".wezterm.lua");
        if let Some(t) = read_file(&wez_home) {
            push_if_any(
                &mut out,
                parse_wezterm(&t),
                wez_home.to_string_lossy().to_string(),
            );
        }
        let wez_cfg = home.join(".config/wezterm/wezterm.lua");
        if let Some(t) = read_file(&wez_cfg) {
            push_if_any(
                &mut out,
                parse_wezterm(&t),
                wez_cfg.to_string_lossy().to_string(),
            );
        }
        // GNOME system font (last before login shell)
        push_if_any(
            &mut out,
            sys_font,
            GSETTINGS_FONT_CMD.to_string(),
        );
    }

    // login shell
    if let Ok(shell) = std::env::var("SHELL") {
        if !shell.is_empty() && Path::new(&shell).exists() {
            out.push(Found {
                source: "login shell".to_string(),
                path: shell.clone(),
                shell: Some(shell),
                ..Default::default()
            });
        }
    }

    out
}

pub fn merge(found: &[Found]) -> Found {
    let mut m = Found::default();
    for f in found {
        if f.installed_only {
            continue;
        }
        if m.source.is_empty() && has_any_value(f) {
            m.source = f.source.clone();
            m.path = f.path.clone();
        }
        if m.font.is_none() {
            m.font = f.font.clone();
        }
        if m.font_size.is_none() {
            m.font_size = f.font_size;
        }
        if m.scrollback.is_none() {
            m.scrollback = f.scrollback;
        }
        if m.cursor_shape.is_none() {
            m.cursor_shape = f.cursor_shape.clone();
        }
        if m.cursor_blink.is_none() {
            m.cursor_blink = f.cursor_blink;
        }
        if m.shell.is_none() {
            m.shell = f.shell.clone();
        }
        if m.opacity.is_none() {
            m.opacity = f.opacity;
        }
        if m.keys.is_none() && f.keys.is_some() {
            m.keys = f.keys.clone();
            m.key_prefix = f.key_prefix.clone();
            m.keys_note = f.keys_note.clone();
            m.keys_skipped = f.keys_skipped.clone();
        }
    }
    m
}

pub fn to_config_patch(f: &Found) -> Value {
    let mut map = Map::new();
    if let Some(font) = &f.font {
        map.insert("font".to_string(), Value::String(font.clone()));
    }
    if let Some(size) = f.font_size {
        let scale = ((size / 12.0) * 100.0).round() / 100.0;
        let scale = scale.clamp(0.6, 2.5);
        map.insert("font_scale".to_string(), serde_json::json!(scale));
    }
    if let Some(sb) = f.scrollback {
        let sb = crate::scrollval::from_other(sb);
        map.insert("scrollback".to_string(), serde_json::json!(sb));
    }
    if let Some(shape) = &f.cursor_shape {
        map.insert("cursor_shape".to_string(), Value::String(shape.clone()));
    }
    if let Some(blink) = f.cursor_blink {
        map.insert("cursor_blink".to_string(), Value::Bool(blink));
    }
    // `fish --login` or a program that is gone is no shell to start: leave it out.
    if let Some(shell) = f.shell.as_ref().filter(|s| crate::os::has_program(s)) {
        map.insert("shell".to_string(), Value::String(shell.clone()));
    }
    if let Some(op) = f.opacity {
        let op = op.clamp(0.3, 1.0);
        map.insert("opacity".to_string(), serde_json::json!(op));
    }
    if let Some(keys) = &f.keys {
        map.insert("keys".to_string(), keys.clone());
        if let Some(prefix) = &f.key_prefix {
            map.insert("key_prefix".to_string(), Value::String(prefix.clone()));
        }
    }
    Value::Object(map)
}

pub fn apply_patch(old_text: &str, patch: &Value, force: bool) -> (String, Vec<String>, Vec<String>) {
    let mut map: Map<String, Value> = if old_text.trim().is_empty() {
        Map::new()
    } else {
        match serde_json::from_str::<Value>(old_text) {
            Ok(Value::Object(m)) => m,
            _ => Map::new(),
        }
    };
    let mut applied: Vec<String> = Vec::new();
    let mut kept: Vec<String> = Vec::new();
    if let Some(p) = patch.as_object() {
        for (k, v) in p {
            if map.contains_key(k) && !force {
                kept.push(k.clone());
            } else {
                map.insert(k.clone(), v.clone());
                applied.push(k.clone());
            }
        }
    }
    let text = serde_json::to_string_pretty(&Value::Object(map))
        .unwrap_or_else(|_| "{}".to_string());
    (text, applied, kept)
}

fn describe_found(f: &Found) -> String {
    let mut parts: Vec<String> = Vec::new();
    match (&f.font, f.font_size) {
        (Some(fam), Some(sz)) => parts.push(format!("font={} {}", fam, sz)),
        (Some(fam), None) => parts.push(format!("font={}", fam)),
        (None, Some(sz)) => parts.push(format!("size={}", sz)),
        (None, None) => {}
    }
    if let Some(sb) = f.scrollback {
        if sb == -1 {
            parts.push("scrollback=no limit".to_string());
        } else {
            parts.push(format!("scrollback={}", sb));
        }
    }
    if let Some(c) = &f.cursor_shape {
        parts.push(format!("cursor={}", c));
    }
    if let Some(b) = f.cursor_blink {
        parts.push(format!("blink={}", b));
    }
    if let Some(s) = &f.shell {
        parts.push(format!("shell={}", s));
    }
    if let Some(o) = f.opacity {
        parts.push(format!("opacity={:.2}", o));
    }
    if !f.keys_note.is_empty() {
        parts.push(format!("keys: {}", f.keys_note));
    }
    if parts.is_empty() {
        "(no readable values)".to_string()
    } else {
        parts.join(", ")
    }
}

fn describe_merged_system(f: &Found, font: &str) -> String {
    let mut parts: Vec<String> = vec![format!(
        "font = {} (system monospace font)",
        font
    )];
    if let Some(sb) = f.scrollback {
        if sb == -1 {
            parts.push("scrollback=no limit".to_string());
        } else {
            parts.push(format!("scrollback={}", sb));
        }
    }
    if let Some(c) = &f.cursor_shape {
        parts.push(format!("cursor={}", c));
    }
    if let Some(b) = f.cursor_blink {
        parts.push(format!("blink={}", b));
    }
    if let Some(s) = &f.shell {
        parts.push(format!("shell={}", s));
    }
    if let Some(o) = f.opacity {
        parts.push(format!("opacity={:.2}", o));
    }
    if !f.keys_note.is_empty() {
        parts.push(format!("keys: {}", f.keys_note));
    }
    parts.join(", ")
}

pub fn report(found: &[Found], merged: &Found) -> String {
    let mut out = String::new();
    for f in found {
        if f.installed_only {
            continue;
        }
        out.push_str(&format!(
            "{} ({}) : {}\n",
            f.source,
            f.path,
            describe_found(f)
        ));
    }
    for f in found {
        if f.installed_only {
            out.push_str(&format!(
                "also found (default settings): {}\n",
                f.source
            ));
        }
    }
    let sys_font = found
        .iter()
        .find(|f| f.source == "GNOME system font")
        .and_then(|f| f.font.clone());
    let merged_desc = match (merged.font.as_deref(), sys_font.as_deref()) {
        (Some(mf), Some(sf)) if mf == sf => describe_merged_system(merged, mf),
        _ => describe_found(merged),
    };
    out.push_str(&format!("Merged: {}\n", merged_desc));
    let patch = to_config_patch(merged);
    let empty = patch
        .as_object()
        .map(|m| m.is_empty())
        .unwrap_or(true);
    if empty {
        out.push_str("Would apply: nothing\n");
    } else {
        out.push_str(&format!(
            "Would apply: {}\n",
            serde_json::to_string(&patch).unwrap_or_default()
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gnome_parses_profile() {
        let text = "[/]\ndefault='abc'\n[:abc]\nfont='JetBrains Mono 12'\nuse-system-font=false\nscrollback-lines=10000\ncursor-shape='ibeam'\ncursor-blink-mode='on'\nuse-transparent-background=true\nbackground-transparency-percent=10\n";
        let f = parse_gnome(text);
        assert_eq!(f.font.as_deref(), Some("JetBrains Mono"));
        assert_eq!(f.font_size, Some(12.0));
        assert_eq!(f.scrollback, Some(10000));
        assert_eq!(f.cursor_shape.as_deref(), Some("ibeam"));
        assert_eq!(f.cursor_blink, Some(true));
        assert_eq!(f.opacity, Some(0.9));
    }

    #[test]
    fn gnome_system_font_none() {
        let text = "[:abc]\nfont='JetBrains Mono 12'\nuse-system-font=true\n";
        let f = parse_gnome(text);
        assert_eq!(f.font, None);
        assert_eq!(f.font_size, None);
    }

    #[test]
    fn gnome_default_profile_chosen() {
        let text = "[/]\ndefault='two'\n[:one]\nfont='One 10'\nuse-system-font=false\n[:two]\nfont='Two 14'\nuse-system-font=false\n";
        let f = parse_gnome(text);
        assert_eq!(f.font.as_deref(), Some("Two"));
        assert_eq!(f.font_size, Some(14.0));
    }

    #[test]
    fn alacritty_toml_parses() {
        let text = "[font.normal]\nfamily = \"Fira Code\"\n[font]\nsize = 13.0\n[scrolling]\nhistory = 10000\n[cursor.style]\nshape = \"Beam\"\nblinking = \"On\"\n[window]\nopacity = 0.95\n[terminal.shell]\nprogram = \"/bin/zsh\"\n";
        let f = parse_alacritty(text);
        assert_eq!(f.font.as_deref(), Some("Fira Code"));
        assert_eq!(f.font_size, Some(13.0));
        assert_eq!(f.scrollback, Some(10000));
        assert_eq!(f.cursor_shape.as_deref(), Some("ibeam"));
        assert_eq!(f.cursor_blink, Some(true));
        assert_eq!(f.opacity, Some(0.95));
        assert_eq!(f.shell.as_deref(), Some("/bin/zsh"));
    }

    #[test]
    fn alacritty_yaml_parses() {
        let text = "font:\n  normal:\n    family: Fira Code\n  size: 13.0\nscrolling:\n  history: 10000\ncursor:\n  style:\n    shape: Beam\n    blinking: On\nwindow:\n  opacity: 0.95\nshell:\n  program: /bin/zsh\n";
        let f = parse_alacritty(text);
        assert_eq!(f.font.as_deref(), Some("Fira Code"));
        assert_eq!(f.font_size, Some(13.0));
        assert_eq!(f.scrollback, Some(10000));
        assert_eq!(f.cursor_shape.as_deref(), Some("ibeam"));
        assert_eq!(f.cursor_blink, Some(true));
        assert_eq!(f.opacity, Some(0.95));
        assert_eq!(f.shell.as_deref(), Some("/bin/zsh"));
    }

    #[test]
    fn kitty_parses_and_ignores_comments() {
        let text = "# comment\nfont_family JetBrains Mono\nfont_size 13.0\nscrollback_lines 10000\ncursor_shape beam\ncursor_blink_interval 0\nbackground_opacity 0.9\nshell /bin/zsh\n";
        let f = parse_kitty(text);
        assert_eq!(f.font.as_deref(), Some("JetBrains Mono"));
        assert_eq!(f.font_size, Some(13.0));
        assert_eq!(f.scrollback, Some(10000));
        assert_eq!(f.cursor_shape.as_deref(), Some("ibeam"));
        assert_eq!(f.cursor_blink, Some(false));
        assert_eq!(f.opacity, Some(0.9));
        assert_eq!(f.shell.as_deref(), Some("/bin/zsh"));
    }

    #[test]
    fn foot_parses() {
        let text = "[main]\nfont=JetBrains Mono:size=11\nshell=/bin/zsh\n[scrollback]\nlines=10000\n[cursor]\nstyle=beam\nblink=yes\n[colors]\nalpha=0.9\n";
        let f = parse_foot(text);
        assert_eq!(f.font.as_deref(), Some("JetBrains Mono"));
        assert_eq!(f.font_size, Some(11.0));
        assert_eq!(f.scrollback, Some(10000));
        assert_eq!(f.cursor_shape.as_deref(), Some("ibeam"));
        assert_eq!(f.cursor_blink, Some(true));
        assert_eq!(f.opacity, Some(0.9));
        assert_eq!(f.shell.as_deref(), Some("/bin/zsh"));
    }

    #[test]
    fn ghostty_bytes_to_lines() {
        let text = "font-family = JetBrains Mono\nfont-size = 14\nscrollback-limit = 10000000\ncursor-style = bar\ncursor-style-blink = true\nbackground-opacity = 0.9\ncommand = /bin/zsh\n";
        let f = parse_ghostty(text);
        assert_eq!(f.font.as_deref(), Some("JetBrains Mono"));
        assert_eq!(f.font_size, Some(14.0));
        assert_eq!(f.scrollback, Some(50000));
        assert_eq!(f.cursor_shape.as_deref(), Some("ibeam"));
        assert_eq!(f.cursor_blink, Some(true));
        assert_eq!(f.opacity, Some(0.9));
        assert_eq!(f.shell.as_deref(), Some("/bin/zsh"));
    }

    #[test]
    fn wezterm_parses() {
        let text = "local w = require('wezterm')\nreturn {\n  font_size = 13.0,\n  font = w.font('JetBrains Mono'),\n  scrollback_lines = 10000,\n  window_background_opacity = 0.9,\n}\n";
        let f = parse_wezterm(text);
        assert_eq!(f.font.as_deref(), Some("JetBrains Mono"));
        assert_eq!(f.font_size, Some(13.0));
        assert_eq!(f.scrollback, Some(10000));
        assert_eq!(f.opacity, Some(0.9));
    }

    #[test]
    fn konsole_profile_parses() {
        let text = "[Appearance]\nFont=JetBrains Mono,11,-1,5,50,0,0,0,0,0\n[Scrolling]\nHistorySize=10000\nHistoryMode=2\n[Cursor Options]\nCursorShape=1\n[General]\nCommand=/bin/zsh\n";
        let f = parse_konsole_profile(text);
        assert_eq!(f.font.as_deref(), Some("JetBrains Mono"));
        assert_eq!(f.font_size, Some(11.0));
        assert_eq!(f.scrollback, Some(-1));
        assert_eq!(f.cursor_shape.as_deref(), Some("ibeam"));
        assert_eq!(f.shell.as_deref(), Some("/bin/zsh"));
    }

    #[test]
    fn iterm2_default_profile_chosen() {
        let text = r#"{
            "Default Bookmark Guid": "B",
            "New Bookmarks": [
                {"Guid":"A","Normal Font":"Menlo-Regular 12","Scrollback Lines":1000,"Cursor Type":2,"Blinking Cursor":true,"Transparency":0.1,"Custom Command":"Yes","Command":"/bin/zsh"},
                {"Guid":"B","Normal Font":"MesloLGS-NF-Regular 13","Scrollback Lines":10000,"Cursor Type":1,"Blinking Cursor":false,"Transparency":0.2,"Custom Command":"No","Command":"/bin/bash"}
            ]
        }"#;
        let f = parse_iterm2(text);
        assert_eq!(f.font.as_deref(), Some("MesloLGS NF"));
        assert_eq!(f.font_size, Some(13.0));
        assert_eq!(f.scrollback, Some(10000));
        assert_eq!(f.cursor_shape.as_deref(), Some("ibeam"));
        assert_eq!(f.cursor_blink, Some(false));
        assert_eq!(f.opacity, Some(0.8));
        assert_eq!(f.shell, None);
    }

    #[test]
    fn kitty_keys_in_patch_and_merge_first_only() {
        let text = "font_family JetBrains Mono\nfont_size 13.0\nmap ctrl+alt+t new_tab\nmap ctrl+alt+w close_tab\n";
        let f = parse_kitty(text);
        assert!(f.keys.is_some());
        assert_eq!(f.keys_note, "2 keys, 0 own entries, 0 skipped");
        let patch = to_config_patch(&f);
        assert!(patch.get("keys").is_some());
        assert_eq!(
            patch
                .get("keys")
                .and_then(|v| v.get("new-tab"))
                .and_then(|v| v.as_str()),
            Some("Ctrl+Alt+T")
        );
        let g = parse_ghostty("keybind = ctrl+alt+q=quit\n");
        let m = merge(&[f, g]);
        assert_eq!(
            m.keys
                .as_ref()
                .and_then(|v| v.get("new-tab"))
                .and_then(|v| v.as_str()),
            Some("Ctrl+Alt+T")
        );
        assert!(m.keys.as_ref().and_then(|v| v.get("quit")).is_none());
        assert_eq!(m.keys_note, "2 keys, 0 own entries, 0 skipped");
    }

    #[test]
    fn unlimited_scrollback_is_minus_one() {
        let f = Found {
            scrollback: Some(-1),
            ..Default::default()
        };
        let p = to_config_patch(&f);
        assert_eq!(p.get("scrollback").and_then(|v| v.as_i64()), Some(-1));
        let k = parse_kitty("scrollback_lines -1\n");
        assert_eq!(k.scrollback, Some(-1));
    }

    #[test]
    fn merge_takes_first_value_per_field() {
        let a = Found {
            source: "A".to_string(),
            font: Some("A Font".to_string()),
            scrollback: Some(1000),
            ..Default::default()
        };
        let b = Found {
            source: "B".to_string(),
            font: Some("B Font".to_string()),
            font_size: Some(14.0),
            scrollback: Some(2000),
            ..Default::default()
        };
        let m = merge(&[a, b]);
        assert_eq!(m.font.as_deref(), Some("A Font"));
        assert_eq!(m.font_size, Some(14.0));
        assert_eq!(m.scrollback, Some(1000));
    }

    #[test]
    fn to_config_patch_scales_and_clamps() {
        let f = Found {
            font: Some("X".to_string()),
            font_size: Some(14.0),
            scrollback: Some(100),
            opacity: Some(2.0),
            ..Default::default()
        };
        let p = to_config_patch(&f);
        assert_eq!(p.get("font").and_then(|v| v.as_str()), Some("X"));
        assert_eq!(p.get("font_scale").and_then(|v| v.as_f64()), Some(1.17));
        assert_eq!(p.get("scrollback").and_then(|v| v.as_i64()), Some(500));
        assert_eq!(p.get("opacity").and_then(|v| v.as_f64()), Some(1.0));
        assert!(p.get("cursor_shape").is_none());
    }

    #[test]
    fn apply_patch_keeps_existing_and_adds_missing() {
        let old = r#"{"font":"Old","fps":60}"#;
        let patch = serde_json::json!({"font":"New","scrollback":10000});
        let (text, applied, kept) = apply_patch(old, &patch, false);
        let v: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v.get("font").and_then(|x| x.as_str()), Some("Old"));
        assert_eq!(v.get("scrollback").and_then(|x| x.as_i64()), Some(10000));
        assert_eq!(v.get("fps").and_then(|x| x.as_i64()), Some(60));
        assert!(applied.contains(&"scrollback".to_string()));
        assert!(kept.contains(&"font".to_string()));
    }

    #[test]
    fn apply_patch_force_overwrites() {
        let old = r#"{"font":"Old"}"#;
        let patch = serde_json::json!({"font":"New"});
        let (text, applied, kept) = apply_patch(old, &patch, true);
        let v: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v.get("font").and_then(|x| x.as_str()), Some("New"));
        assert!(applied.contains(&"font".to_string()));
        assert!(kept.is_empty());
    }

    #[test]
    fn apply_patch_bad_old_text() {
        let patch = serde_json::json!({"font":"New"});
        let (text, applied, kept) = apply_patch("{not json", &patch, false);
        let v: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v.get("font").and_then(|x| x.as_str()), Some("New"));
        assert!(applied.contains(&"font".to_string()));
        assert!(kept.is_empty());
    }

    #[test]
    fn report_names_sources() {
        let a = Found {
            source: "GNOME Terminal".to_string(),
            path: "dconf".to_string(),
            font: Some("X".to_string()),
            ..Default::default()
        };
        let b = Found {
            source: "kitty".to_string(),
            path: "kitty.conf".to_string(),
            scrollback: Some(10000),
            ..Default::default()
        };
        let m = merge(&[a.clone(), b.clone()]);
        let r = report(&[a, b], &m);
        assert!(r.contains("GNOME Terminal"));
        assert!(r.contains("kitty"));
    }

    #[test]
    fn gsettings_font_parses_family_and_size() {
        let f = parse_gsettings_font("'Ubuntu Sans Mono 11'\n");
        assert_eq!(f.source, "GNOME system font");
        assert_eq!(f.font.as_deref(), Some("Ubuntu Sans Mono"));
        assert_eq!(f.font_size, Some(11.0));
    }

    #[test]
    fn gsettings_font_parses_decimal_size() {
        let f = parse_gsettings_font("'Monospace 10.5'");
        assert_eq!(f.font.as_deref(), Some("Monospace"));
        assert_eq!(f.font_size, Some(10.5));
    }

    #[test]
    fn gsettings_font_empty() {
        let f = parse_gsettings_font("");
        assert_eq!(f.font, None);
        assert_eq!(f.font_size, None);
    }

    #[test]
    fn gsettings_font_no_size() {
        let f = parse_gsettings_font("'Ubuntu Sans Mono'");
        assert_eq!(f.font.as_deref(), Some("Ubuntu Sans Mono"));
        assert_eq!(f.font_size, None);
    }

    #[test]
    fn ptyxis_default_profile_chosen() {
        let text = "[/]\nfont-name='JetBrains Mono 12'\nuse-system-font=false\ncursor-shape='block'\ncursor-blink-mode='on'\ndefault-profile-uuid='two'\n[Profiles/one]\nscrollback-lines=1000\n[Profiles/two]\nscrollback-lines=10000\nopacity=0.9\n";
        let f = parse_ptyxis(text);
        assert_eq!(f.source, "Ptyxis");
        assert_eq!(f.font.as_deref(), Some("JetBrains Mono"));
        assert_eq!(f.font_size, Some(12.0));
        assert_eq!(f.cursor_shape.as_deref(), Some("block"));
        assert_eq!(f.cursor_blink, Some(true));
        assert_eq!(f.scrollback, Some(10000));
        assert_eq!(f.opacity, Some(0.9));
    }

    #[test]
    fn ptyxis_use_system_font_leaves_font_none() {
        let text = "[/]\nfont-name='JetBrains Mono 12'\nuse-system-font=true\n[Profiles/a]\nscrollback-lines=5000\n";
        let f = parse_ptyxis(text);
        assert_eq!(f.font, None);
        assert_eq!(f.font_size, None);
        assert_eq!(f.scrollback, Some(5000));
    }

    #[test]
    fn ptyxis_limit_scrollback_false() {
        let text = "[/]\nuse-system-font=false\nfont-name='Mono 10'\n[Profiles/a]\nscrollback-lines=1000\nlimit-scrollback=false\n";
        let f = parse_ptyxis(text);
        assert_eq!(f.scrollback, Some(-1));
    }

    #[test]
    fn gnome_with_system_font_uses_system_when_profile_default() {
        let dconf = "[/]\ndefault='abc'\n[:abc]\nuse-system-font=true\nscrollback-lines=10000\n";
        let gs = "'Ubuntu Sans Mono 11'";
        let f = gnome_with_system_font(dconf, gs, false).unwrap();
        assert_eq!(f.source, "GNOME Terminal");
        assert_eq!(f.font, None);
        assert_eq!(f.font_size, None);
        assert_eq!(f.scrollback, Some(10000));
    }

    #[test]
    fn gnome_with_system_font_missing_key_uses_system() {
        let dconf = "[:abc]\nscrollback-lines=10000\n";
        let gs = "'Ubuntu Sans Mono 11'";
        let f = gnome_with_system_font(dconf, gs, false).unwrap();
        assert_eq!(f.font, None);
        assert_eq!(f.font_size, None);
        assert_eq!(f.scrollback, Some(10000));
    }

    #[test]
    fn gnome_with_system_font_empty_dconf_needs_program() {
        let gs = "'Ubuntu Sans Mono 11'";
        assert!(gnome_with_system_font("", gs, false).is_none());
        let f = gnome_with_system_font("", gs, true).unwrap();
        assert_eq!(f.font, None);
        assert_eq!(f.font_size, None);
    }

    #[test]
    fn gnome_with_system_font_explicit_font_kept() {
        let dconf = "[:abc]\nuse-system-font=false\nfont='Fira Code 13'\n";
        let gs = "'Ubuntu Sans Mono 11'";
        let f = gnome_with_system_font(dconf, gs, false).unwrap();
        assert_eq!(f.font.as_deref(), Some("Fira Code"));
        assert_eq!(f.font_size, Some(13.0));
    }

    #[test]
    fn merge_system_font_last_fills_missing_font() {
        let kitty = Found {
            source: "kitty".to_string(),
            scrollback: Some(10000),
            ..Default::default()
        };
        let sys = parse_gsettings_font("'Ubuntu Sans Mono 11'");
        let m = merge(&[kitty, sys]);
        assert_eq!(m.font.as_deref(), Some("Ubuntu Sans Mono"));
        assert_eq!(m.font_size, Some(11.0));
        assert_eq!(m.scrollback, Some(10000));
    }

    #[test]
    fn is_real_home_matches_same_folder() {
        let dir = std::env::temp_dir();
        let s = dir.to_string_lossy().to_string();
        assert!(is_real_home(&dir, Some(&s)));
    }

    #[test]
    fn is_real_home_rejects_other_or_missing() {
        let dir = std::env::temp_dir();
        assert!(!is_real_home(&dir, None));
        assert!(!is_real_home(&dir, Some("")));
        assert!(!is_real_home(&dir, Some("/nonexistent-vaanam-home")));
        assert!(!is_real_home(
            Path::new("/nonexistent-vaanam-home"),
            Some("/nonexistent-vaanam-home")
        ));
    }

    #[test]
    fn merge_explicit_font_beats_system_font() {
        let kitty = Found {
            source: "kitty".to_string(),
            font: Some("JetBrains Mono".to_string()),
            font_size: Some(13.0),
            ..Default::default()
        };
        let sys = parse_gsettings_font("'Ubuntu Sans Mono 11'");
        let m = merge(&[kitty, sys]);
        assert_eq!(m.font.as_deref(), Some("JetBrains Mono"));
        assert_eq!(m.font_size, Some(13.0));
    }

    #[test]
    fn ptyxis_present_rule() {
        assert!(!ptyxis_present(None, false));
        assert!(!ptyxis_present(Some(""), false));
        assert!(!ptyxis_present(Some("[/]\n"), false));
        assert!(ptyxis_present(Some("[/]\nfont-name='Mono 10'\n"), false));
        assert!(ptyxis_present(None, true));
        assert!(ptyxis_present(Some(""), true));
    }

    #[test]
    fn iterm2_bare_array() {
        let text = r#"[{"Guid":"A","Normal Font":"Menlo-Regular 12"}]"#;
        let f = parse_iterm2(text);
        assert_eq!(f.font.as_deref(), Some("Menlo"));
        assert_eq!(f.font_size, Some(12.0));
    }

    #[test]
    fn defaults_value_quotes() {
        assert_eq!(clean_defaults_value("\"Basic\"\n"), "Basic");
        assert_eq!(clean_defaults_value("Basic\n"), "Basic");
        assert_eq!(clean_defaults_value("  \"Dark\"  "), "Dark");
    }

    #[test]
    fn discover_mac_kitty_library_prefs() {
        let dir = std::env::temp_dir().join(format!(
            "vaanam-kitty-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let kdir = dir.join("Library/Preferences/kitty");
        let _ = fs::create_dir_all(&kdir);
        let _ = fs::write(kdir.join("kitty.conf"), "font_family TestMono\nfont_size 13.0\n");
        let found = discover(&dir, true);
        let _ = fs::remove_dir_all(&dir);
        assert!(found
            .iter()
            .any(|f| f.source == "kitty" && f.font.as_deref() == Some("TestMono")));
    }

    #[test]
    fn discover_mac_ghostty_config_dir() {
        let dir = std::env::temp_dir().join(format!(
            "vaanam-ghostty-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let gdir = dir.join(".config/ghostty");
        let _ = fs::create_dir_all(&gdir);
        let _ = fs::write(gdir.join("config"), "font-family = TestMono\n");
        let found = discover(&dir, true);
        let _ = fs::remove_dir_all(&dir);
        assert!(found
            .iter()
            .any(|f| f.source == "Ghostty" && f.font.as_deref() == Some("TestMono")));
    }

    #[test]
    fn discover_empty_home_does_not_panic() {
        let dir = std::env::temp_dir().join(format!(
            "vaanam-import-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = fs::create_dir_all(&dir);
        let found = discover(&dir, false);
        for f in &found {
            assert!(!f.source.is_empty());
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn run_cmd_timeout_reads_large_output() {
        let out = run_cmd_timeout(
            "sh",
            &["-c", "head -c 200000 /dev/zero"],
            Duration::from_secs(5),
        );
        let out = out.expect("output expected");
        assert_eq!(out.len(), 200000);
    }

    #[cfg(unix)]
    #[test]
    fn run_cmd_timeout_kills_slow_child() {
        let start = std::time::Instant::now();
        let out = run_cmd_timeout("sh", &["-c", "sleep 5"], Duration::from_millis(300));
        assert!(out.is_none());
        assert!(start.elapsed() < Duration::from_secs(2));
    }
}
